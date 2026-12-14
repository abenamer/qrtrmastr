//! Ports: what the use cases need from the outside world, as traits (REAS-ARCH-001, 004).
//!
//! Adapters implement them. No SQLx, file or network type appears here (REAS-ARCH-002); an
//! adapter maps its own errors into [`StoreError`] or [`MailError`]. Async ports use native
//! `async fn`. The use cases are statically dispatched and awaited on the composition root's
//! runtime without `tokio::spawn`, so the returned futures are not required to be `Send`
//! (REAS-ARCH-006); the lint that warns about that is allowed for that reason.

use std::collections::HashSet;

use jiff::Timestamp;
use jiff::civil::Date;
use thiserror::Error;

use crate::domain::close::Closeness;
use crate::domain::eaten::DishLine;
use crate::domain::identity::Normalized;
pub use crate::domain::ids::AliasId;
use crate::domain::ids::{
    AdditionId, DaysAwayId, LeaveOutEventId, MessageKey, OrderListId, OrderNumber, ProductId,
    RawMessageId,
};
use crate::domain::leave_out::{DaysAway, Happened, LeaveOutEvent, StoredDaysAway};
use crate::domain::list::{Addition, ItemText};
use crate::domain::meal::{MealName, MealReceipt};
use crate::domain::merge::{AliasFacts, Move};
use crate::domain::order_list::{NamedProduct, NewOrderList, OpenDifferences, StoredOrderList};
use crate::domain::receipt::Receipt;
use crate::domain::recipe_page::{DishName, ItemName, KeptRecipe, PageAddress, PageRecipe};
use crate::domain::recommend::Purchase;
use crate::domain::states::{
    AddReason, BoughtBy, Grocer, MessageKind, NotBoughtAnswer, OrderListState, PairAnswer,
    PairSource, ParseOutcome, ParseState, Platform, SenderCheck, SetAside, SoldBy, SyncKind,
};
use crate::domain::swap::Swap;

/// A failure inside a store adapter, with the adapter's error kept as the source.
#[derive(Debug, Error)]
pub enum StoreError {
    /// The connection failed, or the database could not run a statement.
    #[error("database, {operation}: {source}")]
    Database {
        /// What the adapter was doing, as a short fixed text such as `insert order line`. It
        /// holds no stored value.
        operation: &'static str,
        /// The error of the adapter's database library.
        #[source]
        source: Box<dyn std::error::Error + Send + Sync + 'static>,
    },
    /// A migration could not be applied. The text is the message of the migration runner.
    #[error("migration: {0}")]
    Migration(String),
    /// A stored row did not satisfy a domain invariant (REAS-DATA-001: rows map to the domain
    /// through validation).
    #[error("stored row {table}#{id} is invalid: {reason}")]
    InvalidRow {
        /// The table or the view that the row was read from.
        table: &'static str,
        /// The identity of the row. For a row of the `purchases` view and of
        /// `product_preferences` it is the identity of the product.
        id: i64,
        /// The text of the domain error that refused the value.
        reason: String,
    },
    /// A conditional state update changed no row: the message moved on since it was read
    /// (REAS-STATE-003).
    #[error("message {message} is no longer {expected} at version {version}")]
    Conflict {
        /// The message that the update was for.
        message: RawMessageId,
        /// The parse state that the message had when it was read.
        expected: ParseState,
        /// The value of `raw_messages.version` when the message was read. Each state
        /// transition adds one to it.
        version: i32,
    },
}

/// A failure reading or preparing mail.
#[derive(Debug, Error)]
pub enum MailError {
    /// The source could not be read: a path that cannot be opened, a folder or an archive
    /// without mail, a broken archive, or a request to the mailbox that failed. The text says
    /// which. It ends the run; no message follows it in the stream.
    #[error("cannot read the mail source: {0}")]
    Read(String),
    /// One message cannot be used: its bytes are not an RFC 5322 message, it has no `Date`
    /// header that reads as a date, or a part of it that would be stored holds a NUL
    /// character. The import records it and reads on.
    #[error("message {key} cannot be parsed as mail: {reason}")]
    Malformed {
        /// The message key, written as its kind, a colon and its text. It is the SHA-256 of
        /// the raw bytes when the bytes are not a message.
        key: String,
        /// What is wrong with the message, as a fixed text.
        reason: String,
    },
}

/// What a migration run did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MigrationReport {
    /// Migrations applied by this run, as `version description`.
    pub applied: Vec<String>,
    /// Migrations that were already applied before this run.
    pub already_applied: usize,
}

/// The schema of the store: the only port the `migrate` command needs.
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait SchemaStore {
    /// Applies the pending migrations. Idempotent: a second call applies nothing.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the list of the applied migrations cannot be read.
    /// - [`StoreError::Migration`] when a migration cannot be applied.
    async fn migrate(&self) -> Result<MigrationReport, StoreError>;
}

/// One message as the source holds it: the raw RFC 5322 bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMail {
    /// The whole message, headers and body, as the source delivered it. It is read once to
    /// prepare the message and is never stored.
    pub bytes: Vec<u8>,
}

/// The messages of a source, one at a time, through a bounded channel: the source is never
/// held in memory whole. A failure to read arrives as an item; the stream ends after it.
pub type MailStream = tokio::sync::mpsc::Receiver<Result<RawMail, MailError>>;

/// Where mail comes from: a Takeout export, or the Gmail API.
pub trait MailSource {
    /// Starts to read the source and returns the stream of its messages.
    ///
    /// The source reads ahead of the use case by no more than the channel holds, and it stops
    /// when the receiver is dropped. A [`MailError::Read`] is the last item of the stream.
    /// Both adapters read on a blocking task, so the caller must be on a Tokio runtime.
    fn messages(&self) -> MailStream;
}

/// What the store keeps of a mail: enough to know the mail again and to hold the state of its
/// parse. Nothing that the mail says is in it: no subject and no body. Since 2026-11-24 the
/// program stores what a parser extracts from a receipt and not the mail
/// ([ADR 0021](../../docs/decisions/0021-store-the-extracted-items-and-not-the-mail.md)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRawMessage {
    /// The platform whose configured sender address is the exact `From` address of the mail.
    pub platform: Platform,
    /// The message key: the `Message-ID` header, or the SHA-256 of the raw bytes when the
    /// header is missing, is empty or is no key.
    pub key: MessageKey,
    /// The moment in the `Date` header. The sender wrote it: it is not the moment of the
    /// import, and it can be in the future.
    pub received_at: Timestamp,
    /// Which of the platform's mails this is, classified from the subject.
    pub kind: MessageKind,
    /// `true` when an `Authentication-Results` header with the server name that Gmail writes,
    /// `mx.google.com`, says a DKIM signature verified for the domain of the sender or one of
    /// its subdomains. The header is read as it stands in the mail; nothing proves who wrote
    /// it. `false` also when the mail has no such header.
    pub dkim_pass: bool,
    /// The SHA-256 of the raw bytes. The store keeps it unique, so a mail that arrives again
    /// under another key is stored once.
    pub source_sha256: [u8; 32],
}

/// A mail of a configured sender as the reader hands it to the import: the record for the
/// store, and the page of the mail, which stays in memory until a parser has read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedMessage {
    /// What the store keeps of the mail.
    pub record: NewRawMessage,
    /// The HTML body as the mail has it. For a mail with a text part only, the mail library
    /// gives that text as HTML, so this is `None` only when the mail has neither part. It is
    /// never stored.
    pub html: Option<String>,
}

/// What preparing one raw message produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prepared {
    /// The mail is from a configured sender.
    Message(PreparedMessage),
    /// Not from the platform's sender; counted, never stored.
    OtherSender {
        /// The address of the `From` header; empty when the mail has none. The import does
        /// not read it.
        from: String,
    },
}

/// The pages of the receipts that one import run read, by message key. A parse run reads a
/// page from here; the store has none. A page is a mail as its sender wrote it, with the name
/// and the address of the maintainer in it, so the `Debug` form prints the count only.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ReceivedPages(std::collections::HashMap<MessageKey, Option<String>>);

impl ReceivedPages {
    /// Keeps the page of a message; `None` for a mail that has no HTML body and no text body.
    /// A second page for the same key takes the place of the first.
    pub fn insert(&mut self, key: MessageKey, page: Option<String>) {
        self.0.insert(key, page);
    }

    /// The page of a message of this run: `None` when the run did not read the mail,
    /// `Some(None)` when it did and the mail has no body.
    pub fn get(&self, key: &MessageKey) -> Option<Option<&str>> {
        self.0.get(key).map(Option::as_deref)
    }

    /// How many messages of this run have an entry.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the run read no receipt.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for ReceivedPages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ReceivedPages({} pages, not shown)", self.0.len())
    }
}

/// Turns raw mail into a classified message. The one implementation reads the mail of every
/// platform; it holds the sender rules and the subject rules.
pub trait MailReader {
    /// Reads the headers and the HTML body of one raw mail and finds its key, platform and
    /// kind.
    ///
    /// # Errors
    ///
    /// An error is about this one message. The import records it and reads on.
    ///
    /// [`MailError::Malformed`] when the bytes are not an RFC 5322 message, or when a mail of
    /// a configured sender has no `Date` header that reads as a date.
    fn prepare(&self, raw: &RawMail) -> Result<Prepared, MailError>;
}

/// What [`RawMessageStore::insert`] did with a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertOutcome {
    /// The message is new. The value is the identity of its row in `raw_messages`.
    Inserted(RawMessageId),
    /// The key or the source hash was stored before. No row was written.
    AlreadyKnown,
}

/// A stored message that waits for a parser: it was never parsed, or its last attempt gave
/// no order that reconciles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMessage {
    /// The identity of the row in `raw_messages`.
    pub id: RawMessageId,
    /// The message key that the message is stored under.
    pub key: MessageKey,
    /// The kind that the import classified from the subject. Only a `receipt` is parsed; a
    /// message of another kind stays in `fetched`.
    pub kind: MessageKind,
    /// Whether the mail had a DKIM pass when it was imported. The order of a receipt without
    /// one is tagged `non-verified`.
    pub dkim_pass: bool,
    /// The moment in the `Date` header of the mail. The pending messages are ordered by it.
    pub received_at: Timestamp,
    /// The HTML body that a row of before 2026-11-24 holds, as the redactor of that time left it. `None` for each row
    /// since then: the page of a mail is not stored, and a parse run reads it from the mail
    /// that the import of the same run read.
    pub body_html: Option<String>,
    /// The parse state when the row was read. The transition changes the row only if this
    /// and `version` still hold.
    pub parse_state: ParseState,
    /// The value of `raw_messages.version` when the row was read: the number of state
    /// transitions so far, zero for a message that was never parsed.
    pub version: i32,
}

#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
/// The raw messages: what the import writes, and what the parse step and a fetch read.
pub trait RawMessageStore {
    /// The key of every stored message. The import reads the set once when it starts, and
    /// skips a message whose key is in it. Two keys are equal when their kind and their text
    /// are equal; [`RawMessageStore::insert`] refuses a text that is stored under the other
    /// kind.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when the stored kind of a key is not a value that the
    ///   domain knows, or the stored text does not fit its kind.
    async fn known_keys(&self) -> Result<HashSet<MessageKey>, StoreError>;
    /// When the newest stored message was received; `None` for an empty store. A fetch asks
    /// the mailbox for what came after it.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn newest_received_at(&self) -> Result<Option<Timestamp>, StoreError>;
    /// Inserts unless the key or the source hash is already stored.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when the identity of the new row is not positive.
    async fn insert(&self, message: &NewRawMessage) -> Result<InsertOutcome, StoreError>;
    /// Messages of the platform in state `fetched`, `partial`, `failed` or `unsupported`,
    /// oldest first: each message for which a parse attempt can give a better result.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity, kind of key, text of a key, kind
    ///   of message or parse state is not a value that the domain accepts.
    async fn pending(&self, platform: Platform) -> Result<Vec<PendingMessage>, StoreError>;
}

/// Which parser produced a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParserTag {
    /// The fixed name of the parser, such as `fd_receipt_2026`. It is `refused` when no
    /// parser ran. Stored with each parse attempt and with the order.
    pub name: &'static str,
    /// The version of that parser. Stored beside the name.
    pub version: i32,
}

/// One parser run over one message, as a row of `parse_attempts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptRecord {
    /// The parser that ran. It is the tag `refused` when the receipt has no stored HTML body
    /// or no parser recognizes the layout.
    pub parser: ParserTag,
    /// How the run ended. The next parse state of the message follows from it.
    pub outcome: ParseOutcome,
    /// Why the run made no order: the error of the parser, the text `no HTML part` for a
    /// receipt with no stored HTML body, or that no parser recognizes the layout. `None` when
    /// the run made an order.
    pub error: Option<String>,
    /// How many anomalies the order carries: the rows that no parser rule classified and the
    /// mismatches of the reconciliation. Zero when the run made no order.
    pub anomaly_count: i32,
}

/// An order to write, with the alias each line resolved to, in line order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderWrite<'a> {
    /// The grocer whose receipt this is (ADR 0041, R1).
    pub grocer: Grocer,
    /// The receipt as the parser read it, with one anomaly added for each mismatch of the
    /// reconciliation.
    pub receipt: &'a Receipt,
    /// `true` when the line prices sum to the subtotal, the subtotal and its additions sum to
    /// the total, and each priced line is its unit price times its billed quantity, each
    /// within one cent.
    pub reconciled: bool,
    /// `verified` when the mail of the receipt had a DKIM pass, `non-verified` when not.
    pub sender_check: SenderCheck,
    /// The alias of each line: one for each element of `receipt.lines`, in the same order.
    pub alias_ids: Vec<AliasId>,
}

/// Everything one parse attempt changes, written in one transaction (REAS-DATA-002): the
/// attempt row, the conditional state transition, and the order with its lines and anomalies
/// when the attempt produced one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseFinish<'a> {
    /// The message that the attempt ran over.
    pub message: RawMessageId,
    /// The parse state that the message had when it was read.
    pub expected_state: ParseState,
    /// The value of `raw_messages.version` when the message was read. The transition changes
    /// the row only if the state and the version are still these.
    pub expected_version: i32,
    /// The parse state after the attempt: `parsed`, `partial`, `failed` or `unsupported`.
    pub next_state: ParseState,
    /// The row of `parse_attempts` to add.
    pub attempt: AttemptRecord,
    /// The order that the attempt made. It replaces a stored order with the same order
    /// number. `None` when the attempt made no order; no order row changes then.
    pub order: Option<OrderWrite<'a>>,
}

#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
/// The orders: what a parse attempt writes, and the history that the recommendation reads.
pub trait GroceryStore {
    /// Fails with [`StoreError::Conflict`] when the message is no longer in the expected state
    /// and version; nothing is written then.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Conflict`] when the state or the version of the message is not the
    ///   expected one.
    /// - [`StoreError::Database`] when the connection or a statement fails. Nothing is
    ///   written then: the attempt, the order and the transition are one transaction.
    async fn finish_parse(&self, finish: &ParseFinish<'_>) -> Result<(), StoreError>;
    /// Every purchase at `grocer`, from the `purchases` view: one for each line of each
    /// stored order of that grocer, read through its alias to a product. In no promised
    /// order. No purchase of another grocer is in it (ADR 0041).
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when the product, the order number, the billed quantity
    ///   or the price of a row is not a value that the domain accepts.
    async fn purchases(&self, grocer: Grocer) -> Result<Vec<Purchase>, StoreError>;
    /// The delivery date of each stored order of `grocer`, earliest first. Two orders delivered on one
    /// day give that day twice, so the length is the number of orders. Empty when no order
    /// is stored.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn delivery_dates(&self, grocer: Grocer) -> Result<Vec<Date>, StoreError>;
    /// The products that the user muted (`product_preferences.muted`). The recommendation
    /// leaves them out of every list.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored product identity is not positive.
    async fn muted_products(&self) -> Result<HashSet<ProductId>, StoreError>;
}

/// What a line offers the catalog to find or create its alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliasRequest<'a> {
    /// The grocer of the receipt. An alias is of one grocer: the same name and size at
    /// another grocer is another alias with a product of its own (ADR 0041, R3).
    pub grocer: Grocer,
    /// The normalized name and size of the line's printed name. The alias is found by the
    /// pair of the two; the display name and the size text go to a new product.
    pub normalized: &'a Normalized,
    /// The name as the receipt printed it, with its size. A new alias keeps it as the first
    /// name seen.
    pub raw_name: &'a str,
    /// Whether the line is priced by the piece or by weight. Only a new product takes it.
    pub sold_by: SoldBy,
    /// The department that the receipt lists the line under; `None` when it names none. Only
    /// a new product takes it.
    pub department: Option<&'a str>,
    /// The path of the product link in the row of the line, without host, query string and
    /// fragment; `None` when the row has no link with a path. Only a new alias takes it.
    pub product_url_path: Option<&'a str>,
}

/// How a product is shown: its name, size and department, and the name the most recent receipt
/// printed, which is what the FreshDirect search box wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductLabel {
    /// The product that the label is for.
    pub id: ProductId,
    /// The stored name of the product, without the size. For a product that the import
    /// created it is the printed name of the line that created it.
    pub display_name: String,
    /// The size as that line printed it, without the parentheses; `None` when the printed
    /// name had no size.
    pub size_text: Option<String>,
    /// Whether the product is priced by the piece or by weight. The habit rule reads the
    /// amount of a pack from the size only for a product sold by the piece.
    pub sold_by: SoldBy,
    /// The department that the receipt listed that line under; `None` when it named none.
    pub department: Option<String>,
    /// The name, with its size, as the receipt of the latest delivery date printed it. The
    /// display name when no order line points at the product.
    pub latest_raw_name: String,
}

/// One addition to store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewAddition<'a> {
    /// What the user typed for the item: one line, trimmed.
    pub item: &'a ItemText,
    /// The product that the text names, when it names exactly one product of the catalog.
    /// `None` when it names none or several.
    pub product: Option<ProductId>,
    /// Why the user adds the item.
    pub reason: AddReason,
    /// The day the item was added; the caller supplies it. The addition is open until an
    /// order of its grocer is delivered after this day.
    pub added_on: Date,
    /// The grocer whose next order the addition is for.
    pub grocer: Grocer,
}

/// The user's own additions to the next order (ADR 0011).
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait ShoppingList {
    /// Stores one addition and returns its number, which `qm drop` takes.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when the identity of the new row is not positive.
    async fn add_addition(&self, addition: &NewAddition<'_>) -> Result<AdditionId, StoreError>;
    /// The additions no order has been delivered after: added on or after the latest delivery
    /// date, oldest first.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity, item text or reason is not a
    ///   value that the domain accepts.
    async fn open_additions(&self, grocer: Grocer) -> Result<Vec<Addition>, StoreError>;
    /// `false` when no addition has this id.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn drop_addition(&self, id: AdditionId) -> Result<bool, StoreError>;
}

/// One event of the question "Why?" to store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewLeaveOutEvent {
    /// The product whose tick the event is about.
    pub product: ProductId,
    /// What the person did.
    pub happened: Happened,
    /// The day of the event; the caller supplies it. The event belongs to the next order
    /// until an order is delivered after this day.
    pub on: Date,
}

/// Why a person left a suggested product out of the next order, and the days on which the
/// household is not at home (ADR 0038). Each event is kept; none is deleted.
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait LeaveOuts {
    /// Stores one event with the time of the call, and returns its number. An event
    /// [`Happened::TickBack`] also marks each earlier event of the product for the next
    /// order as taken back, in the same transaction.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails, such as for a
    ///   product that the store does not hold.
    /// - [`StoreError::InvalidRow`] when the identity of the new row is not positive.
    async fn record_leave_out(
        &self,
        event: &NewLeaveOutEvent,
    ) -> Result<LeaveOutEventId, StoreError>;
    /// The events no order has been delivered after: on or after the latest delivery date,
    /// oldest first, also the ones that were taken back.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity, kind, reason or day is not a
    ///   value that the domain accepts.
    async fn open_leave_outs(&self, grocer: Grocer) -> Result<Vec<LeaveOutEvent>, StoreError>;
    /// Stores the days away and returns the number of the row.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when the identity of the new row is not positive.
    async fn record_days_away(&self, days: &DaysAway) -> Result<DaysAwayId, StoreError>;
    /// Puts other days in the row `id`: the person changed them, or said that they are back.
    /// `false` when no row has this id.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn change_days_away(&self, id: DaysAwayId, days: &DaysAway) -> Result<bool, StoreError>;
    /// Removes the row `id`: the person said that they are back on the first day, so the
    /// household was away on no day. `false` when no row has this id.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn drop_days_away(&self, id: DaysAwayId) -> Result<bool, StoreError>;
    /// The days away that hold `day`: the row that was stored last. `None` when the household
    /// is at home on that day.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity or day is not a value that the
    ///   domain accepts.
    async fn days_away_on(&self, day: Date) -> Result<Option<StoredDaysAway>, StoreError>;
    /// The days away that are not over on `day`: the ones that hold it, else the ones that
    /// start first after it. `None` when each trip is over.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity or day is not a value that the
    ///   domain accepts.
    async fn next_days_away(&self, day: Date) -> Result<Option<StoredDaysAway>, StoreError>;
}

/// The products and the aliases that point at them.
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait Catalog {
    /// The alias for a normalized name and size, created with a new product when unseen.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails.
    /// - [`StoreError::InvalidRow`] when the identity of the alias is not positive.
    async fn resolve_alias(&self, request: &AliasRequest<'_>) -> Result<AliasId, StoreError>;
    /// The label of every product of the catalog, also of one that no order line points at.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity is not positive, or a stored
    ///   `sold_by` is not a value that the domain knows.
    async fn product_labels(&self, grocer: Grocer) -> Result<Vec<ProductLabel>, StoreError>;
    /// Every alias of one grocer, with what the merge page shows of it, in the order of
    /// their numbers. A merge is of the products of one grocer (ADR 0041).
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity is not positive, or a stored
    ///   `sold_by` is not a value that the domain knows.
    async fn alias_overviews(&self, grocer: Grocer) -> Result<Vec<AliasOverview>, StoreError>;
    /// Points each alias at its new product, all of them or none.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails, also when a
    ///   product of a move is not in the store.
    /// - [`StoreError::InvalidRow`] when an alias of a move is not in the store, or its new
    ///   product is of another grocer.
    async fn move_aliases(&self, moves: &[Move]) -> Result<(), StoreError>;
}

/// An alias with what the merge page shows of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliasOverview {
    /// What the merge rules read of the alias.
    pub facts: AliasFacts,
    /// The name, with its size, as the receipt printed it when the alias was made.
    pub printed_name: String,
    /// On how many orders a line has this alias.
    pub orders: u64,
    /// The delivery date of the first such order; `None` when no line has the alias.
    pub first: Option<Date>,
    /// The delivery date of the last such order.
    pub last: Option<Date>,
}

/// Runs the receipt parsers over one HTML body. The registry of format adapters implements it;
/// it is a trait so a use-case test can use a fixed double.
pub trait ReceiptParsing {
    /// Parses the HTML body of one mail with the parser that recognizes its layout best. The
    /// call does not fail: an unknown layout and an error of the parser are variants of the
    /// result.
    fn parse(&self, html: &str) -> ParseAttempt;
}

/// Runs the parser of a restaurant platform over one page. It is a trait so that a use-case
/// test can use a fixed double.
pub trait MealParsing {
    /// Parses the page of one receipt of the platform. The call does not fail: a platform
    /// without a parser, a form that the parser does not know and an error of the parser are
    /// variants of the result.
    fn parse(&self, platform: Platform, html: &str) -> MealAttempt;
}

/// What the parser of a restaurant platform made of one page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MealAttempt {
    /// The platform has no parser, or the page has not the form that its parser reads.
    Unsupported,
    /// The page has the form and the parser could not read it.
    Failed {
        /// The parser that knew the form.
        parser: ParserTag,
        /// What the parser did not find, as a fixed text of the parser. It holds no text of
        /// the page.
        error: String,
    },
    /// The parser read the receipt.
    Parsed {
        /// The parser that read the page.
        parser: ParserTag,
        /// What the receipt says.
        receipt: Box<MealReceipt>,
    },
}

/// A restaurant order to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MealWrite<'a> {
    /// What the parser read.
    pub receipt: &'a MealReceipt,
    /// The platform of the mail.
    pub platform: Platform,
    /// The day of the order: the day that the receipt prints, or else the day of the mail.
    pub ordered_on: Date,
    /// Whether the prices of the dishes sum to the subtotal of the receipt.
    pub reconciled: bool,
}

/// Everything that one parse attempt over a restaurant receipt changes, written in one
/// transaction (REAS-DATA-002), as [`ParseFinish`] does for a grocery receipt: the attempt
/// row, the conditional state transition, and the order with its dishes when the attempt
/// made one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MealFinish<'a> {
    /// The message that the attempt ran over.
    pub message: RawMessageId,
    /// The parse state that the message had when it was read.
    pub expected_state: ParseState,
    /// The value of `raw_messages.version` when the message was read.
    pub expected_version: i32,
    /// The parse state after the attempt.
    pub next_state: ParseState,
    /// The row of `parse_attempts` to add.
    pub attempt: AttemptRecord,
    /// The order that the attempt made. It replaces a stored order of the same message.
    /// `None` when the attempt made no order; no order row changes then.
    pub order: Option<MealWrite<'a>>,
}

/// The home swaps of the user.
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait HomeSwaps {
    /// The swaps, in the order in which the user made them.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored swap is not a value that the domain accepts.
    async fn swaps(&self) -> Result<Vec<Swap>, StoreError>;
    /// Stores a swap. A swap for the same words of a recipe takes the place of the one
    /// before; `true` when the store had none for these words.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] when the connection or the statement fails.
    async fn put_swap(&self, swap: &Swap) -> Result<bool, StoreError>;
    /// Removes the swap for these words of a recipe; `false` when there is none.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] when the connection or the statement fails.
    async fn remove_swap(&self, says: &str) -> Result<bool, StoreError>;
}

/// What the user said about a shop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopChoice {
    /// The shop sells food: its receipts are stored.
    Food,
    /// The shop sells no food: nothing of its receipts is stored.
    NoFood,
    /// The user has not said yet. Nothing is stored until then.
    Waiting,
}

/// What [`ShopChoices::choose`] changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShopChanged {
    /// Whether the store knew a shop with this name before the choice.
    pub was_known: bool,
    /// How many orders of the shop were removed. Zero for a choice of "food".
    pub orders_removed: u64,
}

/// The shops that the store knows of one platform, for `qm shops --list`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KnownShops {
    /// The shops that sell food, by name.
    pub food: Vec<MealName>,
    /// The shops that wait for a choice, by name.
    pub waiting: Vec<MealName>,
    /// How many shops sell no food. The store does not hold their names.
    pub no_food: u64,
}

/// The choices of the user about the shops of a platform whose shops are of many kinds.
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait ShopChoices {
    /// The choice for a shop. A shop that the store does not know is remembered by name as
    /// one that waits.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] when the connection or a statement fails.
    async fn choice_of(
        &self,
        platform: Platform,
        shop: &MealName,
    ) -> Result<ShopChoice, StoreError>;
    /// Stores the choice of the user for a shop, known or not. For "no food" the name of the
    /// shop and the time when the store saw it first are removed from the store, and so is
    /// each order of the shop; the messages of those orders wait for a parser again, so that
    /// a later "food" reads them again. The result says whether the store knew the shop
    /// and how many orders went: a name with another spelling is another shop.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] when the connection or a statement fails; nothing changes
    /// then.
    async fn choose(
        &self,
        platform: Platform,
        shop: &MealName,
        food: bool,
    ) -> Result<ShopChanged, StoreError>;
    /// The shops of a platform that the store knows.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored name is not a name.
    async fn known_shops(&self, platform: Platform) -> Result<KnownShops, StoreError>;
}

/// What [`MealStore::finish_meal_parse`] did with the order of an attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MealWritten {
    /// The attempt had no order.
    NoOrder,
    /// The order is stored, in place of an earlier order of the same message.
    Order,
    /// Another message has an order with the same number: no second order is stored.
    SecondMail,
}

/// The restaurant orders.
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait MealStore {
    /// Writes an attempt, the transition of its message and its order, all of them or none.
    ///
    /// One order number of a platform is one order. When another message has an order with
    /// the number of this one, the attempt and the transition are written and the order is
    /// not: the result is [`MealWritten::SecondMail`].
    ///
    /// # Errors
    ///
    /// - [`StoreError::Conflict`] when the state or the version of the message is not the
    ///   expected one; nothing is written then.
    /// - [`StoreError::Database`] when the connection or a statement fails; nothing is
    ///   written then.
    async fn finish_meal_parse(&self, finish: &MealFinish<'_>) -> Result<MealWritten, StoreError>;
    /// Every dish line of every restaurant order, in no promised order.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when the quantity or the price of a line is not a value
    ///   that the domain accepts.
    async fn dish_lines(&self) -> Result<Vec<DishLine>, StoreError>;
}

/// What the parsers made of one body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseAttempt {
    /// No parser recognized the layout.
    Unsupported,
    /// A parser recognized the layout and could not read it.
    Failed {
        /// The parser that recognized the layout.
        parser: ParserTag,
        /// The text of the parser's error, such as a missing order number or delivery date.
        error: String,
    },
    /// A parser read the layout. The receipt is not reconciled yet.
    Parsed {
        /// The parser that read the layout.
        parser: ParserTag,
        /// What the receipt says: the order number, the delivery date, the lines, the totals
        /// and the rows that no parser rule classified.
        receipt: Box<Receipt>,
    },
}

/// Why the recipe of a page could not be read (ADR 0036). No variant holds a text of the
/// page or of the site.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum PageError {
    /// The page did not answer: the name of the site was not found, the connection failed
    /// or took too long, or the site answered with an error. The value is a fixed text
    /// that says which.
    #[error("the page cannot be reached: {0}")]
    Unreachable(&'static str),
    /// The site answered that the page is at another address. The program follows no
    /// redirect: the person gives the new address.
    #[error("the page moved; open it in your browser and paste the address that it has now")]
    Moved,
    /// The name of the site leads to a machine of this computer or of its network. The
    /// program reads pages of the open web only.
    #[error("the address leads to this computer or its network, not to a site")]
    NotPublic,
    /// The page is larger than the program reads.
    #[error("the page is larger than a recipe page")]
    TooLarge,
    /// The page was read, and it holds no recipe in the form that the program reads: no
    /// recipe block, a block that is not a recipe, or a recipe without an ingredient.
    #[error("the page holds no recipe that the program can read")]
    NoRecipe,
}

/// The recipe pages of the open web. The one implementation reads a page over HTTPS.
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); a test double answers without a connection"
)]
pub trait RecipePages {
    /// Reads the page at `address` and gives the recipe in it.
    ///
    /// # Errors
    ///
    /// - [`PageError::NotPublic`] when the name of the site leads to this computer or to
    ///   its network.
    /// - [`PageError::Unreachable`] when the page does not answer, or answers with an error.
    /// - [`PageError::Moved`] when the site answers with a redirect.
    /// - [`PageError::TooLarge`] when the page is larger than the program reads.
    /// - [`PageError::NoRecipe`] when the page holds no recipe that the program can read.
    async fn recipe(&self, address: &PageAddress) -> Result<PageRecipe, PageError>;
}

/// The recipes that the person kept, one for a dish (ADR 0036).
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the caller"
)]
pub trait KeptRecipes {
    /// Stores a recipe for its dish, with its lines, in one transaction. A recipe that the
    /// dish had is replaced, with its lines and their corrected items. `true` when the dish
    /// had none before.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] when the connection or a statement fails; nothing of the
    /// new recipe is stored then, and the old one stays.
    async fn keep(&self, recipe: &KeptRecipe) -> Result<bool, StoreError>;
    /// The recipe that the dish has; `None` when it has none.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored recipe or line is not a value that the
    ///   domain accepts.
    async fn kept(&self, dish: &DishName) -> Result<Option<KeptRecipe>, StoreError>;
    /// Each kept recipe, in the order of the names of the dishes.
    ///
    /// # Errors
    ///
    /// As [`KeptRecipes::kept`].
    async fn all_kept(&self) -> Result<Vec<KeptRecipe>, StoreError>;
    /// Gives the line `line_no` of the recipe of a dish the item of a person, or no item.
    /// The first line has the number 1. `false` when the dish has no recipe or the recipe
    /// has no such line.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] when the connection or the statement fails.
    async fn correct_item(
        &self,
        dish: &DishName,
        line_no: usize,
        item: Option<&ItemName>,
    ) -> Result<bool, StoreError>;
}

/// The order lists of a person (ADR 0039). No list and no line is deleted.
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait OrderLists {
    /// Stores a list in the state `waiting`, with its lines and the time of the call, and
    /// returns its number.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails, such as for a
    ///   line with a product that the store does not hold. Nothing of the list is stored.
    /// - [`StoreError::InvalidRow`] when the identity of the new row is not positive.
    async fn add_order_list(&self, list: &NewOrderList) -> Result<OrderListId, StoreError>;
    /// The list `id` with its lines; `None` when no list has this id.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails.
    /// - [`StoreError::InvalidRow`] when a stored value is not one that the domain accepts.
    async fn order_list(&self, id: OrderListId) -> Result<Option<StoredOrderList>, StoreError>;
    /// The lists that wait for a receipt, the oldest first, each with its lines.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails.
    /// - [`StoreError::InvalidRow`] when a stored value is not one that the domain accepts.
    async fn waiting_order_lists(&self, grocer: Grocer)
    -> Result<Vec<StoredOrderList>, StoreError>;
    /// Puts the list `id` in the state `to` when it waits. `false` when the list does not
    /// wait or is not there: nothing changes then. A list leaves the state `waiting` one
    /// time; the caller takes `to` from a transition of [`OrderListState`].
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn move_order_list(
        &self,
        id: OrderListId,
        to: OrderListState,
    ) -> Result<bool, StoreError>;
    /// Sets the list `id` aside when it waits and holds the screen. `false` when it does
    /// not wait, is set aside already or is not there: nothing changes then.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn set_order_list_aside(
        &self,
        id: OrderListId,
        why: SetAside,
    ) -> Result<bool, StoreError>;
}

/// When the window was opened and when the receipts were last read (ADR 0039). The times
/// are in the store and in no log.
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait Usage {
    /// Stores that the window was opened at `at`. The caller supplies the time.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn record_opening(&self, at: Timestamp) -> Result<(), StoreError>;
    /// Stores that a sync of `kind` ended at `at`. The caller supplies the time.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn record_sync(&self, kind: SyncKind, at: Timestamp) -> Result<(), StoreError>;
    /// The latest opening that is before `at`; `None` when the window was not opened
    /// before.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored time is no time.
    async fn last_opening_before(&self, at: Timestamp) -> Result<Option<Timestamp>, StoreError>;
    /// The time at which the latest sync ended; `None` when no sync ended yet.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored time is no time.
    async fn last_sync(&self) -> Result<Option<Timestamp>, StoreError>;
}

/// A grocery order that no order list was compared with yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnpairedOrder {
    /// The order.
    pub order_number: OrderNumber,
    /// The grocer of the order. Only an order list of this grocer is compared with it.
    pub grocer: Grocer,
    /// The day of its delivery.
    pub delivered_on: Date,
}

/// The result of one comparison to store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewPairing<'a> {
    /// The grocery order whose receipt was read.
    pub order_number: &'a OrderNumber,
    /// The order list that the receipt was compared with, and for each of its lines, in
    /// their order, how the receipt has it. `None` for an order with no list.
    pub list: Option<(OrderListId, &'a [Option<BoughtBy>])>,
    /// The products of the receipt that no line of the list names.
    pub unlisted: &'a [ProductId],
    /// The lines that the receipt does not have and that count as bought by a purchase on
    /// no line, because the person said "Yes" for that pair before (ADR 0042, R8): the
    /// number of the line, from 1, and the purchase.
    pub instead: &'a [(i64, ProductId)],
}

/// An answer to "Did you buy A instead?" to store (ADR 0042): for a line that was not
/// bought, and a purchase of the same receipt that was on no line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewPairAnswer {
    /// The order list of the line.
    pub list: OrderListId,
    /// The line, counted from 1.
    pub line_no: i64,
    /// The purchase that the question names.
    pub bought: ProductId,
    /// What the person answered.
    pub answer: PairAnswer,
    /// The score of the names of the two products when the person answered.
    pub closeness: Closeness,
    /// If the program asked, or the person named the purchase.
    pub source: PairSource,
}

/// The latest answer about a pair of products. A pair has no direction: `one` was on the
/// order list at that answer and `other` on the receipt, and the answer counts the other
/// way round too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairVerdict {
    /// The product that was on the order list.
    pub one: ProductId,
    /// The product that was on the receipt.
    pub other: ProductId,
    /// The answer.
    pub answer: PairAnswer,
}

/// The comparison of an order list with its receipt (ADR 0039).
#[expect(
    async_fn_in_trait,
    reason = "a native async fn in a port (REAS-ARCH-006); each use case runs on the task of the composition root, so no caller needs the future to be Send"
)]
pub trait Comparisons {
    /// The grocery orders that were compared with no order list yet, in the order of their
    /// delivery dates.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored order number or day is not a value that
    ///   the domain accepts.
    async fn unpaired_orders(&self) -> Result<Vec<UnpairedOrder>, StoreError>;
    /// The products that the receipt of an order has, each one time.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity is not positive.
    async fn products_of_order(&self, order: &OrderNumber)
    -> Result<Vec<NamedProduct>, StoreError>;
    /// The names of the products `ids`. A product that the store does not hold is left out.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity is not positive.
    async fn named_products(&self, ids: &[ProductId]) -> Result<Vec<NamedProduct>, StoreError>;
    /// Stores one comparison in one transaction: which list the order was compared with,
    /// how the receipt has each line, the products that no line names, and the state
    /// `received` of the list. `false` when the list does not wait any more: nothing is
    /// stored then.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails, such as for an
    ///   order that has a pairing already. Nothing of the comparison is stored.
    async fn record_pairing(&self, pairing: &NewPairing<'_>) -> Result<bool, StoreError>;
    /// Marks each of `orders` as an order with no list, in one transaction. On the first
    /// run this is each order that the store has.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails. No order of
    ///   the call is marked then.
    async fn record_without_list(&self, orders: &[OrderNumber]) -> Result<(), StoreError>;
    /// The compared order lists of `grocer` that have lines that the receipt does not have
    /// and that the person did not put away, the oldest first, each with those lines, their
    /// latest answers and the purchase that the person said a line was bought by.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails.
    /// - [`StoreError::InvalidRow`] when a stored value is not one that the domain accepts.
    async fn open_differences(&self, grocer: Grocer) -> Result<Vec<OpenDifferences>, StoreError>;
    /// The purchases on no line of the receipt that `list` was compared with, each with its
    /// name, in the order of their numbers. Empty for a list with no comparison.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored identity is not positive.
    async fn unlisted_of(&self, list: OrderListId) -> Result<Vec<NamedProduct>, StoreError>;
    /// Stores an answer for a line that was not bought, with the time of the call. The
    /// earlier answers of the line are kept. `false` when the list has no such line that
    /// was not bought: nothing is stored then.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails.
    async fn answer_not_bought(
        &self,
        list: OrderListId,
        line_no: i64,
        answer: NotBoughtAnswer,
    ) -> Result<bool, StoreError>;
    /// Stores an answer about a line that was not bought and a purchase on no line of its
    /// receipt, in one transaction: the answer for the pair of the two products, with the
    /// time of the call, and for a "Yes" the purchase as what the line was bought by. A
    /// "No" takes that purchase off the line when the line had it. The earlier answers of
    /// the pair are kept. `false` when the list has no such line with a product, shown and
    /// not matched by the program, or its receipt has no such purchase on no line, or
    /// another line of the list was bought by that purchase: nothing is stored then. A
    /// "Yes" for a line that has a purchase already gives the line the new one.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails. Nothing of the
    ///   answer is stored.
    async fn answer_pair(&self, answer: &NewPairAnswer) -> Result<bool, StoreError>;
    /// The latest answer of each pair of products of `grocer`, in the order of the answers.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored value is not one that the domain accepts.
    async fn pair_answers(&self, grocer: Grocer) -> Result<Vec<PairVerdict>, StoreError>;
    /// Puts the lines of a compared list away: the screen shows them no more. The answers
    /// are kept. `false` when the list has no comparison that is still shown.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn finish_differences(&self, list: OrderListId) -> Result<bool, StoreError>;
    /// Stores that the person said at `at` that the order of a list that waits is still
    /// coming. `false` when the list does not wait.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    async fn say_still_coming(&self, list: OrderListId, at: Timestamp) -> Result<bool, StoreError>;
}
