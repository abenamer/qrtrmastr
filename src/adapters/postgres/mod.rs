//! `PostgresStore`: the PostgreSQL adapter behind every store port (REAS-DATA-001).
//!
//! Each port operation is one specific SQL statement in this module. Writes that must succeed
//! or fail together run inside one transaction that this adapter owns (REAS-DATA-002).

use std::time::Duration;

use sqlx::migrate::Migrator;
use sqlx::postgres::{PgPool, PgPoolOptions};

use crate::application::ports::{MigrationReport, SchemaStore, StoreError};

/// The migrations under `migrations/`, embedded at compile time.
pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// The store in PostgreSQL: one connection pool behind every store port. A clone shares the
/// pool, so the import and the parse step of one command use the same connections.
#[derive(Clone)]
pub struct PostgresStore {
    pool: PgPool,
}

impl PostgresStore {
    /// Opens a pool of at most `max_connections` connections to the database at
    /// `database_url`. The first connection is made here, so a wrong URL or a database that
    /// is down fails here and not at the first query: a URL that is not valid at once, a
    /// database that does not answer after the pool has tried for 30 seconds. Later, an
    /// operation waits at most 30 seconds for a free connection. The URL is a secret; this
    /// function does not log it.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] with the operation `connect` when the URL is not valid or no
    /// connection to the database can be made within 30 seconds.
    ///
    /// # Panics
    ///
    /// When `max_connections` is zero: the pool of the database library refuses a capacity of
    /// zero. `Settings::load` gives a number above zero.
    pub async fn connect(database_url: &str, max_connections: u32) -> Result<Self, StoreError> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(30))
            .connect(database_url)
            .await
            .map_err(|source| database_error("connect", source))?;
        Ok(Self { pool })
    }

    /// Wraps a pool a test harness created.
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The connection pool of this store. No code of the crate or of its tests calls this
    /// method today.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

fn database_error(operation: &'static str, source: sqlx::Error) -> StoreError {
    StoreError::Database {
        operation,
        source: Box::new(source),
    }
}

/// The versions SQLx has recorded as applied, or none when the table does not exist yet.
async fn applied_migrations(pool: &PgPool) -> Result<Vec<(i64, String)>, StoreError> {
    let (table,): (Option<String>,) =
        sqlx::query_as("select to_regclass('_sqlx_migrations')::text")
            .fetch_one(pool)
            .await
            .map_err(|source| database_error("check the migrations table", source))?;
    if table.is_none() {
        return Ok(Vec::new());
    }
    sqlx::query_as::<_, (i64, String)>(
        "select version, description from _sqlx_migrations where success order by version",
    )
    .fetch_all(pool)
    .await
    .map_err(|source| database_error("list applied migrations", source))
}

impl SchemaStore for PostgresStore {
    async fn migrate(&self) -> Result<MigrationReport, StoreError> {
        let before = applied_migrations(&self.pool).await?;
        MIGRATOR
            .run(&self.pool)
            .await
            .map_err(|error| StoreError::Migration(error.to_string()))?;
        let after = applied_migrations(&self.pool).await?;
        let applied = after
            .iter()
            .filter(|(version, _)| !before.iter().any(|(known, _)| known == version))
            .map(|(version, description)| format!("{version} {description}"))
            .collect();
        Ok(MigrationReport {
            applied,
            already_applied: before.len(),
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Raw messages, orders and the catalog.
// ---------------------------------------------------------------------------------------------

use std::collections::HashSet;
use std::str::FromStr;

use jiff::civil::Date;
use jiff_sqlx::ToSqlx;
use rust_decimal::Decimal;

use crate::application::ports::{
    AliasOverview, AliasRequest, Catalog, GroceryStore, HomeSwaps, InsertOutcome, KnownShops,
    MealFinish, MealStore, MealWritten, NewAddition, NewRawMessage, ParseFinish, PendingMessage,
    ProductLabel, RawMessageStore, ShopChanged, ShopChoice, ShopChoices, ShoppingList,
};
use crate::domain::eaten::DishLine;
use crate::domain::ids::{AdditionId, AliasId, MessageKey, OrderNumber, ProductId, RawMessageId};
use crate::domain::list::{Addition, ItemText};
use crate::domain::meal::MealName;
use crate::domain::merge::{AliasFacts, Move};
use crate::domain::money::{Money, Quantity};
use crate::domain::recommend::Purchase;
use crate::domain::states::{AddReason, KeyKind, MessageKind, ParseState, Platform, SoldBy};
use crate::domain::swap::Swap;

fn invalid_row(table: &'static str, id: i64, reason: &dyn std::fmt::Display) -> StoreError {
    StoreError::InvalidRow {
        table,
        id,
        reason: reason.to_string(),
    }
}

/// The key of a stored message from its two columns. A row read back is outside data
/// (REAS-SEC-002): a kind that the domain does not know, or a text that does not fit its
/// kind, makes the row invalid. The reason names the rule and never the text.
fn stored_key(id: i64, kind: &str, text: &str) -> Result<MessageKey, StoreError> {
    let kind = KeyKind::from_str(kind).map_err(|e| invalid_row("raw_messages", id, &e))?;
    MessageKey::from_parts(kind, text).map_err(|e| invalid_row("raw_messages", id, &e))
}

#[derive(sqlx::FromRow)]
struct PendingRow {
    id: i64,
    message_key: String,
    key_kind: String,
    kind: String,
    dkim_pass: bool,
    received_at: jiff_sqlx::Timestamp,
    body_html: Option<String>,
    parse_state: String,
    version: i32,
}

impl PendingRow {
    fn into_domain(self) -> Result<PendingMessage, StoreError> {
        let id = self.id;
        let key = stored_key(id, &self.key_kind, &self.message_key)?;
        Ok(PendingMessage {
            id: RawMessageId::new(id).map_err(|e| invalid_row("raw_messages", id, &e))?,
            key,
            kind: MessageKind::from_str(&self.kind)
                .map_err(|e| invalid_row("raw_messages", id, &e))?,
            dkim_pass: self.dkim_pass,
            received_at: self.received_at.to_jiff(),
            body_html: self.body_html,
            parse_state: ParseState::from_str(&self.parse_state)
                .map_err(|e| invalid_row("raw_messages", id, &e))?,
            version: self.version,
        })
    }
}

/// How many rows hold text of a mail that a version of before 2026-11-24 stored: the redacted
/// subject and bodies of a message, and the cells of a row of a receipt that no parser rule
/// read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredMailText {
    /// The rows of `raw_messages` with a subject, an HTML body or a text body.
    pub messages: u64,
    /// The rows of `order_line_anomalies` with a cell.
    pub anomalies: u64,
    /// How many of the messages are receipts that no parser has read yet and that have a
    /// stored page. The next import parses them from that page. Once the page is emptied,
    /// they wait for an import that reads their mail again.
    pub never_parsed: u64,
}

impl PostgresStore {
    /// Counts the rows that still hold text of a mail. An import of today writes none
    /// (ADR 0021), so a count above zero is of rows of before.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] when the connection or a statement fails.
    pub async fn stored_mail_text(&self) -> Result<StoredMailText, StoreError> {
        let (messages,): (i64,) = sqlx::query_as(
            "select count(*) from raw_messages \
             where subject <> '' or body_html is not null or body_text is not null",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| database_error("count stored mail text", e))?;
        let (anomalies,): (i64,) = sqlx::query_as(
            "select count(*) from order_line_anomalies where raw_cells <> '[]'::jsonb",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| database_error("count stored anomaly cells", e))?;
        let (never_parsed,): (i64,) = sqlx::query_as(
            "select count(*) from raw_messages \
             where parse_state = 'fetched' and kind = 'receipt' and body_html is not null",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| database_error("count stored pages of receipts that were never parsed", e))?;
        Ok(StoredMailText {
            messages: u64::try_from(messages).unwrap_or(0),
            anomalies: u64::try_from(anomalies).unwrap_or(0),
            never_parsed: u64::try_from(never_parsed).unwrap_or(0),
        })
    }

    /// Sets the stored subject and bodies of each message, and the stored cells of each
    /// anomaly, to nothing, in one transaction. The record of each message stays, with its key
    /// and its parse state, and so does each order with its lines. Gives the number of rows
    /// that it changed; `never_parsed` is how many of the messages were receipts that no
    /// parser had read. A second run changes none.
    ///
    /// The subject and the bodies cannot be read back from the database after this. Two short
    /// texts of older rows stay: the error of a parse attempt and the reason of an anomaly
    /// can quote one cell, a date or the digits of an order number. The mail is in the mailbox
    /// and in the export. The space of the old rows is free for the database after a `VACUUM`,
    /// and a backup that was made before still holds the text.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] when the connection or a statement fails; nothing is changed
    /// then.
    pub async fn erase_stored_mail_text(&self) -> Result<StoredMailText, StoreError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| database_error("begin", e))?;
        let (never_parsed,): (i64,) = sqlx::query_as(
            "select count(*) from raw_messages \
             where parse_state = 'fetched' and kind = 'receipt' and body_html is not null",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| database_error("count stored pages of receipts that were never parsed", e))?;
        let messages = sqlx::query(
            "update raw_messages \
             set subject = '', body_html = null, body_text = null, redaction_version = 0 \
             where subject <> '' or body_html is not null or body_text is not null",
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("erase stored mail text", e))?
        .rows_affected();
        let anomalies = sqlx::query(
            "update order_line_anomalies set raw_cells = '[]'::jsonb \
             where raw_cells <> '[]'::jsonb",
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("erase stored anomaly cells", e))?
        .rows_affected();
        tx.commit().await.map_err(|e| database_error("commit", e))?;
        Ok(StoredMailText {
            messages,
            anomalies,
            never_parsed: u64::try_from(never_parsed).unwrap_or(0),
        })
    }
}

impl RawMessageStore for PostgresStore {
    async fn newest_received_at(&self) -> Result<Option<jiff::Timestamp>, StoreError> {
        let (newest,): (Option<jiff_sqlx::Timestamp>,) =
            sqlx::query_as("select max(received_at) from raw_messages")
                .fetch_one(&self.pool)
                .await
                .map_err(|e| database_error("find the newest message", e))?;
        Ok(newest.map(jiff_sqlx::Timestamp::to_jiff))
    }

    async fn known_keys(&self) -> Result<HashSet<MessageKey>, StoreError> {
        let rows: Vec<(i64, String, String)> =
            sqlx::query_as("select id, key_kind, message_key from raw_messages")
                .fetch_all(&self.pool)
                .await
                .map_err(|e| database_error("list message keys", e))?;
        rows.into_iter()
            .map(|(id, kind, text)| stored_key(id, &kind, &text))
            .collect()
    }

    async fn insert(&self, message: &NewRawMessage) -> Result<InsertOutcome, StoreError> {
        // The columns for the subject, the two bodies and the redaction version are of the
        // time when the mail was stored. A new row has an empty subject, no body, and the
        // version 0: nothing of the mail is in it.
        let row: Option<(i64,)> = sqlx::query_as(
            "insert into raw_messages \
               (platform, message_key, key_kind, received_at, subject, kind, dkim_pass, \
                source_sha256, redaction_version) \
             values ($1, $2, $3, $4, '', $5, $6, $7, 0) \
             on conflict do nothing \
             returning id",
        )
        .bind(message.platform.as_str())
        .bind(message.key.as_str())
        .bind(message.key.kind().as_str())
        .bind(message.received_at.to_sqlx())
        .bind(message.kind.as_str())
        .bind(message.dkim_pass)
        .bind(&message.source_sha256[..])
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| database_error("insert raw message", e))?;
        match row {
            Some((id,)) => Ok(InsertOutcome::Inserted(
                RawMessageId::new(id).map_err(|e| invalid_row("raw_messages", id, &e))?,
            )),
            None => Ok(InsertOutcome::AlreadyKnown),
        }
    }

    async fn pending(&self, platform: Platform) -> Result<Vec<PendingMessage>, StoreError> {
        let rows: Vec<PendingRow> = sqlx::query_as(
            "select id, message_key, key_kind, kind, dkim_pass, received_at, body_html, parse_state, version \
             from raw_messages \
             where platform = $1 and parse_state in ('fetched', 'partial', 'failed', 'unsupported') \
             order by received_at, id",
        )
        .bind(platform.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list pending messages", e))?;
        rows.into_iter().map(PendingRow::into_domain).collect()
    }
}

#[derive(sqlx::FromRow)]
struct PurchaseRow {
    product_id: i64,
    order_number: String,
    delivery_date: jiff_sqlx::Date,
    billed_qty: Decimal,
    final_price: Decimal,
}

impl GroceryStore for PostgresStore {
    async fn finish_parse(&self, finish: &ParseFinish<'_>) -> Result<(), StoreError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| database_error("begin", e))?;
        let message_id = finish.message.get();
        sqlx::query(
            "insert into parse_attempts (raw_message_id, parser_name, parser_version, outcome, error, anomaly_count) \
             values ($1, $2, $3, $4, $5, $6)",
        )
        .bind(message_id)
        .bind(finish.attempt.parser.name)
        .bind(finish.attempt.parser.version)
        .bind(finish.attempt.outcome.as_str())
        .bind(&finish.attempt.error)
        .bind(finish.attempt.anomaly_count)
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("insert parse attempt", e))?;

        let mut order_number: Option<&str> = None;
        if let Some(order) = &finish.order {
            let receipt = order.receipt;
            let number = receipt.order_number.as_str();
            order_number = Some(number);
            sqlx::query(
                "delete from order_line_anomalies where order_number = $1 or raw_message_id = $2",
            )
            .bind(number)
            .bind(message_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("delete anomalies", e))?;
            sqlx::query("delete from grocery_orders where order_number = $1")
                .bind(number)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("delete order", e))?;
            sqlx::query(
                "insert into grocery_orders \
                   (order_number, delivery_date, delivery_window, receipt_raw_message_id, parser_name, parser_version, \
                    subtotal, tax, bottle_deposit, delivery_fee, service_fee, tip, total, reconciled, sender_check) \
                 values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
            )
            .bind(number)
            .bind(receipt.delivery_date.to_sqlx())
            .bind(&receipt.delivery_window)
            .bind(message_id)
            .bind(finish.attempt.parser.name)
            .bind(finish.attempt.parser.version)
            .bind(receipt.totals.subtotal.as_decimal())
            .bind(receipt.totals.tax.map(Money::as_decimal))
            .bind(receipt.totals.bottle_deposit.map(Money::as_decimal))
            .bind(receipt.totals.delivery_fee.map(Money::as_decimal))
            .bind(receipt.totals.service_fee.map(Money::as_decimal))
            .bind(receipt.totals.tip.map(Money::as_decimal))
            .bind(receipt.totals.total.as_decimal())
            .bind(order.reconciled)
            .bind(order.sender_check.as_str())
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("insert order", e))?;

            for (line, alias) in receipt.lines.iter().zip(&order.alias_ids) {
                let flags: Vec<String> = line
                    .flags
                    .as_letters()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                sqlx::query(
                    "insert into grocery_order_lines \
                       (order_number, line_no, department, raw_name, alias_id, qty_first, qty_second, weight, weight_unit, \
                        unit_price, unit_price_per, options_price, final_price, flags, billed_qty) \
                     values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
                )
                .bind(number)
                .bind(i32::try_from(line.line_no).unwrap_or(i32::MAX))
                .bind(&line.department)
                .bind(&line.raw_name)
                .bind(alias.get())
                .bind(line.qty_first.as_decimal())
                .bind(line.qty_second.as_decimal())
                .bind(line.weight.as_ref().map(|w| w.value.as_decimal()))
                .bind(line.weight.as_ref().map(|w| w.unit.as_str()))
                .bind(line.unit_price.map(|u| u.amount.as_decimal()))
                .bind(line.unit_price.map(|u| u.per.as_str()))
                .bind(line.options_price.map(Money::as_decimal))
                .bind(line.final_price.as_decimal())
                .bind(&flags)
                .bind(line.billed_qty().as_decimal())
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("insert order line", e))?;
            }
            for anomaly in &receipt.anomalies {
                sqlx::query(
                    "insert into order_line_anomalies (raw_message_id, order_number, row_index, raw_cells, reason) \
                     values ($1, $2, $3, $4, $5)",
                )
                .bind(message_id)
                .bind(number)
                .bind(i32::try_from(anomaly.row_index).unwrap_or(i32::MAX))
                // The cells of a row that no rule read are text of the mail as it came: in
                // the real layout one such row holds the line of the payment card. The
                // store keeps what the parser extracted, so it keeps the place and the
                // reason of the anomaly and no cell (ADR 0021).
                .bind(serde_json::Value::Array(Vec::new()))
                .bind(&anomaly.reason)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("insert anomaly", e))?;
            }
        }

        // The guarded transition (REAS-STATE-003): exactly one row, or nothing happened.
        let result = sqlx::query(
            "update raw_messages \
             set parse_state = $1, version = version + 1, order_number = coalesce($2, order_number) \
             where id = $3 and parse_state = $4 and version = $5",
        )
        .bind(finish.next_state.as_str())
        .bind(order_number)
        .bind(message_id)
        .bind(finish.expected_state.as_str())
        .bind(finish.expected_version)
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("transition message", e))?;
        if result.rows_affected() != 1 {
            // Dropping the transaction rolls it back.
            return Err(StoreError::Conflict {
                message: finish.message,
                expected: finish.expected_state,
                version: finish.expected_version,
            });
        }
        tx.commit().await.map_err(|e| database_error("commit", e))
    }

    async fn purchases(&self) -> Result<Vec<Purchase>, StoreError> {
        let rows: Vec<PurchaseRow> = sqlx::query_as(
            "select product_id, order_number, delivery_date, billed_qty, final_price from purchases",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list purchases", e))?;
        rows.into_iter()
            .map(|row| {
                let id = row.product_id;
                Ok(Purchase {
                    product: ProductId::new(id).map_err(|e| invalid_row("purchases", id, &e))?,
                    order_number: OrderNumber::parse(&row.order_number)
                        .map_err(|e| invalid_row("purchases", id, &e))?,
                    delivery_date: row.delivery_date.to_jiff(),
                    quantity: Quantity::new(row.billed_qty)
                        .map_err(|e| invalid_row("purchases", id, &e))?,
                    price: Money::from_decimal(row.final_price)
                        .map_err(|e| invalid_row("purchases", id, &e))?,
                    units: row.billed_qty,
                })
            })
            .collect()
    }

    async fn delivery_dates(&self) -> Result<Vec<Date>, StoreError> {
        let rows: Vec<(jiff_sqlx::Date,)> =
            sqlx::query_as("select delivery_date from grocery_orders order by delivery_date")
                .fetch_all(&self.pool)
                .await
                .map_err(|e| database_error("list delivery dates", e))?;
        Ok(rows.into_iter().map(|(d,)| d.to_jiff()).collect())
    }

    async fn muted_products(&self) -> Result<HashSet<ProductId>, StoreError> {
        let rows: Vec<(i64,)> =
            sqlx::query_as("select product_id from product_preferences where muted")
                .fetch_all(&self.pool)
                .await
                .map_err(|e| database_error("list muted products", e))?;
        rows.into_iter()
            .map(|(id,)| ProductId::new(id).map_err(|e| invalid_row("product_preferences", id, &e)))
            .collect()
    }
}

#[derive(sqlx::FromRow)]
struct AliasRow {
    id: i64,
    product_id: i64,
    home_product_id: i64,
    name_norm: String,
    size_norm: String,
    first_seen_raw_name: String,
    sold_by: String,
    orders: i64,
    first: Option<jiff_sqlx::Date>,
    last: Option<jiff_sqlx::Date>,
}

#[derive(sqlx::FromRow)]
struct LabelRow {
    id: i64,
    display_name: String,
    size_text: Option<String>,
    sold_by: String,
    department: Option<String>,
    latest_raw_name: Option<String>,
}

impl ShoppingList for PostgresStore {
    async fn add_addition(&self, addition: &NewAddition<'_>) -> Result<AdditionId, StoreError> {
        let (id,): (i64,) = sqlx::query_as(
            "insert into list_additions (item_text, product_id, reason, added_on) \
             values ($1, $2, $3, $4) returning id",
        )
        .bind(addition.item.as_str())
        .bind(addition.product.map(ProductId::get))
        .bind(addition.reason.as_str())
        .bind(addition.added_on.to_sqlx())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| database_error("add an addition", e))?;
        AdditionId::new(id).map_err(|e| invalid_row("list_additions", id, &e))
    }

    async fn open_additions(&self) -> Result<Vec<Addition>, StoreError> {
        let rows: Vec<(i64, String, Option<i64>, String, jiff_sqlx::Date)> = sqlx::query_as(
            "select id, item_text, product_id, reason, added_on from list_additions \
              where added_on >= coalesce((select max(delivery_date) from grocery_orders), added_on) \
              order by added_on, id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list open additions", e))?;
        rows.into_iter()
            .map(|(id, item, product, reason, added_on)| {
                let invalid = |e: &dyn std::fmt::Display| invalid_row("list_additions", id, e);
                Ok(Addition {
                    id: AdditionId::new(id).map_err(|e| invalid(&e))?,
                    item: ItemText::parse(&item).map_err(|e| invalid(&e))?,
                    product: product
                        .map(ProductId::new)
                        .transpose()
                        .map_err(|e| invalid(&e))?,
                    reason: reason.parse::<AddReason>().map_err(|e| invalid(&e))?,
                    added_on: added_on.to_jiff(),
                })
            })
            .collect()
    }

    async fn drop_addition(&self, id: AdditionId) -> Result<bool, StoreError> {
        let done = sqlx::query("delete from list_additions where id = $1")
            .bind(id.get())
            .execute(&self.pool)
            .await
            .map_err(|e| database_error("drop an addition", e))?;
        Ok(done.rows_affected() == 1)
    }
}

impl HomeSwaps for PostgresStore {
    async fn swaps(&self) -> Result<Vec<Swap>, StoreError> {
        let rows: Vec<(i64, String, String, bool)> =
            sqlx::query_as("select id, recipe_says, at_home, dietary from home_swaps order by id")
                .fetch_all(&self.pool)
                .await
                .map_err(|e| database_error("list home swaps", e))?;
        rows.into_iter()
            .map(|(id, says, at_home, dietary)| {
                Swap::new(&says, &at_home, dietary).map_err(|e| invalid_row("home_swaps", id, &e))
            })
            .collect()
    }

    async fn put_swap(&self, swap: &Swap) -> Result<bool, StoreError> {
        // `xmax = 0` is true for a row that this statement inserted and false for one that
        // it updated.
        let (new,): (bool,) = sqlx::query_as(
            "insert into home_swaps (recipe_says, at_home, dietary) values ($1, $2, $3) \
             on conflict (recipe_says) do update \
             set at_home = excluded.at_home, dietary = excluded.dietary \
             returning (xmax = 0)",
        )
        .bind(swap.says())
        .bind(swap.at_home())
        .bind(swap.dietary())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| database_error("store home swap", e))?;
        Ok(new)
    }

    async fn remove_swap(&self, says: &str) -> Result<bool, StoreError> {
        let removed = sqlx::query("delete from home_swaps where recipe_says = lower($1)")
            .bind(says.split_whitespace().collect::<Vec<_>>().join(" "))
            .execute(&self.pool)
            .await
            .map_err(|e| database_error("remove home swap", e))?
            .rows_affected();
        Ok(removed > 0)
    }
}

// The key of a shop is the SHA-256 of its name in small letters, made by the database:
// `sha256(convert_to(lower($2), 'UTF8'))` in each statement below.
impl ShopChoices for PostgresStore {
    async fn choice_of(
        &self,
        platform: Platform,
        shop: &MealName,
    ) -> Result<ShopChoice, StoreError> {
        sqlx::query(
            "insert into shop_choices (platform, name_sha256, name) \
             values ($1, sha256(convert_to(lower($2), 'UTF8')), $2) \
             on conflict (platform, name_sha256) do nothing",
        )
        .bind(platform.as_str())
        .bind(shop.as_str())
        .execute(&self.pool)
        .await
        .map_err(|e| database_error("remember shop", e))?;
        let (food,): (Option<bool>,) = sqlx::query_as(
            "select food from shop_choices \
             where platform = $1 and name_sha256 = sha256(convert_to(lower($2), 'UTF8'))",
        )
        .bind(platform.as_str())
        .bind(shop.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| database_error("read shop choice", e))?;
        Ok(match food {
            Some(true) => ShopChoice::Food,
            Some(false) => ShopChoice::NoFood,
            None => ShopChoice::Waiting,
        })
    }

    async fn choose(
        &self,
        platform: Platform,
        shop: &MealName,
        food: bool,
    ) -> Result<ShopChanged, StoreError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| database_error("begin", e))?;
        let (was_known,): (bool,) = sqlx::query_as(
            "select exists (select 1 from shop_choices \
             where platform = $1 and name_sha256 = sha256(convert_to(lower($2), 'UTF8')))",
        )
        .bind(platform.as_str())
        .bind(shop.as_str())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| database_error("look for the shop", e))?;
        // The name stays for a shop that sells food and goes for one that sells none, and
        // with it the time when the store saw the shop first.
        sqlx::query(
            "insert into shop_choices (platform, name_sha256, name, food, first_seen) \
             values ($1, sha256(convert_to(lower($2), 'UTF8')), case when $3 then $2 end, $3, \
                     case when $3 then now() else to_timestamp(0) end) \
             on conflict (platform, name_sha256) do update \
             set food = excluded.food, name = excluded.name, \
                 first_seen = case when excluded.food then shop_choices.first_seen \
                                   else to_timestamp(0) end",
        )
        .bind(platform.as_str())
        .bind(shop.as_str())
        .bind(food)
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("store shop choice", e))?;
        let mut orders_removed = 0;
        if !food {
            // The messages of the orders wait again: when the user says "food" later, the
            // next import reads them. A message in the state `parsed` is not read again.
            sqlx::query(
                "update raw_messages set parse_state = 'unsupported', version = version + 1 \
                 where id in (select receipt_raw_message_id from restaurant_orders \
                              where platform = $1 and lower(restaurant_name) = lower($2))",
            )
            .bind(platform.as_str())
            .bind(shop.as_str())
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("let the messages of the shop wait again", e))?;
            orders_removed = sqlx::query(
                "delete from restaurant_orders where platform = $1 and lower(restaurant_name) = lower($2)",
            )
            .bind(platform.as_str())
            .bind(shop.as_str())
            .execute(&mut *tx)
            .await
            .map_err(|e| database_error("delete the orders of a shop without food", e))?
            .rows_affected();
        }
        tx.commit().await.map_err(|e| database_error("commit", e))?;
        Ok(ShopChanged {
            was_known,
            orders_removed,
        })
    }

    async fn known_shops(&self, platform: Platform) -> Result<KnownShops, StoreError> {
        let rows: Vec<(Option<String>, Option<bool>)> = sqlx::query_as(
            "select name, food from shop_choices where platform = $1 order by lower(name), first_seen",
        )
        .bind(platform.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list shops", e))?;
        let mut known = KnownShops::default();
        for (name, food) in rows {
            let parsed = |name: Option<String>| {
                MealName::parse(name.as_deref().unwrap_or_default())
                    .map_err(|e| invalid_row("shop_choices", 0, &e))
            };
            match food {
                Some(true) => known.food.push(parsed(name)?),
                None => known.waiting.push(parsed(name)?),
                Some(false) => known.no_food = known.no_food.saturating_add(1),
            }
        }
        Ok(known)
    }
}

impl MealStore for PostgresStore {
    async fn finish_meal_parse(&self, finish: &MealFinish<'_>) -> Result<MealWritten, StoreError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| database_error("begin", e))?;
        let message_id = finish.message.get();
        sqlx::query(
            "insert into parse_attempts (raw_message_id, parser_name, parser_version, outcome, error, anomaly_count) \
             values ($1, $2, $3, $4, $5, $6)",
        )
        .bind(message_id)
        .bind(finish.attempt.parser.name)
        .bind(finish.attempt.parser.version)
        .bind(finish.attempt.outcome.as_str())
        .bind(&finish.attempt.error)
        .bind(finish.attempt.anomaly_count)
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("insert parse attempt", e))?;

        let mut written = MealWritten::NoOrder;
        if let Some(order) = &finish.order {
            let receipt = order.receipt;
            // The order of a message is replaced: its dishes go with it.
            sqlx::query("delete from restaurant_orders where receipt_raw_message_id = $1")
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("delete restaurant order", e))?;
            // One order number of a platform is one order: when another message has it, no
            // row comes back, and this mail is a second mail of that order.
            let inserted: Option<(i64,)> = sqlx::query_as(
                "insert into restaurant_orders \
                   (receipt_raw_message_id, platform, order_ref, restaurant_name, ordered_on, subtotal, total, \
                    reconciled, parser_name, parser_version) \
                 values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
                 on conflict (platform, order_ref) where order_ref is not null do nothing \
                 returning id",
            )
            .bind(message_id)
            .bind(order.platform.as_str())
            .bind(&receipt.order_ref)
            .bind(receipt.restaurant.as_str())
            .bind(order.ordered_on.to_sqlx())
            .bind(receipt.subtotal.as_decimal())
            .bind(receipt.total.map(Money::as_decimal))
            .bind(order.reconciled)
            .bind(finish.attempt.parser.name)
            .bind(finish.attempt.parser.version)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| database_error("insert restaurant order", e))?;
            // The dishes go with the order: a second mail of an order writes none.
            if let Some((order_id,)) = inserted {
                written = MealWritten::Order;
                for dish in &receipt.dishes {
                    sqlx::query(
                        "insert into restaurant_order_lines (order_id, line_no, dish_name, detail, quantity, price) \
                         values ($1, $2, $3, $4, $5, $6)",
                    )
                    .bind(order_id)
                    .bind(i32::try_from(dish.line_no).unwrap_or(i32::MAX))
                    .bind(dish.name.as_str())
                    .bind(&dish.detail)
                    .bind(dish.quantity.as_decimal())
                    .bind(dish.price.as_decimal())
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| database_error("insert restaurant order line", e))?;
                }
            } else {
                written = MealWritten::SecondMail;
            }
        }

        // The guarded transition (REAS-STATE-003): exactly one row, or nothing happened.
        let result = sqlx::query(
            "update raw_messages set parse_state = $1, version = version + 1 \
             where id = $2 and parse_state = $3 and version = $4",
        )
        .bind(finish.next_state.as_str())
        .bind(message_id)
        .bind(finish.expected_state.as_str())
        .bind(finish.expected_version)
        .execute(&mut *tx)
        .await
        .map_err(|e| database_error("transition message", e))?;
        if result.rows_affected() != 1 {
            // Dropping the transaction rolls it back.
            return Err(StoreError::Conflict {
                message: finish.message,
                expected: finish.expected_state,
                version: finish.expected_version,
            });
        }
        tx.commit().await.map_err(|e| database_error("commit", e))?;
        Ok(written)
    }

    async fn dish_lines(&self) -> Result<Vec<DishLine>, StoreError> {
        let rows: Vec<DishRow> = sqlx::query_as(
            "select o.id as order_id, o.restaurant_name, o.ordered_on, l.dish_name, l.detail, \
                    l.quantity, l.price \
             from restaurant_order_lines l join restaurant_orders o on o.id = l.order_id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list dish lines", e))?;
        rows.into_iter()
            .map(|row| {
                let id = row.order_id;
                Ok(DishLine {
                    order: id,
                    restaurant: row.restaurant_name,
                    ordered_on: row.ordered_on.to_jiff(),
                    name: row.dish_name,
                    detail: row.detail,
                    quantity: Quantity::new(row.quantity)
                        .map_err(|e| invalid_row("restaurant_order_lines", id, &e))?,
                    price: Money::from_decimal(row.price)
                        .map_err(|e| invalid_row("restaurant_order_lines", id, &e))?,
                })
            })
            .collect()
    }
}

#[derive(sqlx::FromRow)]
struct DishRow {
    order_id: i64,
    restaurant_name: String,
    ordered_on: jiff_sqlx::Date,
    dish_name: String,
    detail: Option<String>,
    quantity: Decimal,
    price: Decimal,
}

impl Catalog for PostgresStore {
    async fn resolve_alias(&self, request: &AliasRequest<'_>) -> Result<AliasId, StoreError> {
        let name_norm = request.normalized.name_norm.as_str();
        let size_norm = request.normalized.size_norm.as_str();
        let existing: Option<(i64,)> = sqlx::query_as(
            "select id from product_aliases where name_norm = $1 and size_norm = $2",
        )
        .bind(name_norm)
        .bind(size_norm)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| database_error("find alias", e))?;
        if let Some((id,)) = existing {
            return AliasId::new(id).map_err(|e| invalid_row("product_aliases", id, &e));
        }

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| database_error("begin", e))?;
        let (product_id,): (i64,) = sqlx::query_as(
            "insert into products (display_name, size_text, sold_by, department) values ($1, $2, $3, $4) returning id",
        )
        .bind(&request.normalized.display_name)
        .bind(&request.normalized.size_text)
        .bind(request.sold_by.as_str())
        .bind(request.department)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| database_error("insert product", e))?;
        let inserted: Option<(i64,)> = sqlx::query_as(
            "insert into product_aliases (name_norm, size_norm, product_url_path, product_id, home_product_id, source, first_seen_raw_name) \
             values ($1, $2, $3, $4, $4, 'auto', $5) on conflict (name_norm, size_norm) do nothing returning id",
        )
        .bind(name_norm)
        .bind(size_norm)
        .bind(request.product_url_path)
        .bind(product_id)
        .bind(request.raw_name)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| database_error("insert alias", e))?;
        match inserted {
            Some((id,)) => {
                tx.commit().await.map_err(|e| database_error("commit", e))?;
                AliasId::new(id).map_err(|e| invalid_row("product_aliases", id, &e))
            }
            None => {
                // Someone else inserted the same alias meanwhile: keep theirs, drop our product.
                drop(tx);
                let (id,): (i64,) = sqlx::query_as(
                    "select id from product_aliases where name_norm = $1 and size_norm = $2",
                )
                .bind(name_norm)
                .bind(size_norm)
                .fetch_one(&self.pool)
                .await
                .map_err(|e| database_error("find alias again", e))?;
                AliasId::new(id).map_err(|e| invalid_row("product_aliases", id, &e))
            }
        }
    }

    async fn product_labels(&self) -> Result<Vec<ProductLabel>, StoreError> {
        let rows: Vec<LabelRow> = sqlx::query_as(
            "select p.id, p.display_name, p.size_text, p.sold_by, p.department, \
                    (select l.raw_name from grocery_order_lines l \
                       join product_aliases a on a.id = l.alias_id \
                       join grocery_orders o on o.order_number = l.order_number \
                      where a.product_id = p.id order by o.delivery_date desc, l.line_no limit 1) as latest_raw_name \
             from products p order by p.id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list product labels", e))?;
        rows.into_iter()
            .map(|row| {
                let id = row.id;
                Ok(ProductLabel {
                    id: ProductId::new(id).map_err(|e| invalid_row("products", id, &e))?,
                    latest_raw_name: row
                        .latest_raw_name
                        .unwrap_or_else(|| row.display_name.clone()),
                    display_name: row.display_name,
                    size_text: row.size_text,
                    sold_by: row
                        .sold_by
                        .parse::<SoldBy>()
                        .map_err(|e| invalid_row("products", id, &e))?,
                    department: row.department,
                })
            })
            .collect()
    }

    async fn alias_overviews(&self) -> Result<Vec<AliasOverview>, StoreError> {
        let rows: Vec<AliasRow> = sqlx::query_as(
            "select a.id, a.product_id, a.home_product_id, a.name_norm, a.size_norm, \
                    a.first_seen_raw_name, h.sold_by, \
                    count(distinct l.order_number) as orders, \
                    min(o.delivery_date) as first, max(o.delivery_date) as last \
             from product_aliases a \
             join products h on h.id = a.home_product_id \
             left join grocery_order_lines l on l.alias_id = a.id \
             left join grocery_orders o on o.order_number = l.order_number \
             group by a.id, h.sold_by order by a.id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| database_error("list aliases", e))?;
        rows.into_iter()
            .map(|row| {
                let id = row.id;
                let invalid = |e: &dyn std::fmt::Display| invalid_row("product_aliases", id, e);
                Ok(AliasOverview {
                    facts: AliasFacts {
                        alias: AliasId::new(id).map_err(|e| invalid(&e))?,
                        product: ProductId::new(row.product_id).map_err(|e| invalid(&e))?,
                        home: ProductId::new(row.home_product_id).map_err(|e| invalid(&e))?,
                        name_norm: row.name_norm,
                        size_norm: row.size_norm,
                        sold_by: row.sold_by.parse::<SoldBy>().map_err(|e| invalid(&e))?,
                    },
                    printed_name: row.first_seen_raw_name,
                    orders: u64::try_from(row.orders).unwrap_or(0),
                    first: row.first.map(jiff_sqlx::Date::to_jiff),
                    last: row.last.map(jiff_sqlx::Date::to_jiff),
                })
            })
            .collect()
    }

    async fn move_aliases(&self, moves: &[Move]) -> Result<(), StoreError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| database_error("begin", e))?;
        for change in moves {
            let done = sqlx::query("update product_aliases set product_id = $2 where id = $1")
                .bind(change.alias.get())
                .bind(change.to.get())
                .execute(&mut *tx)
                .await
                .map_err(|e| database_error("move alias", e))?
                .rows_affected();
            if done != 1 {
                // The alias was there when the plan was made. Nothing is committed.
                return Err(StoreError::InvalidRow {
                    table: "product_aliases",
                    id: change.alias.get(),
                    reason: "the alias to move is not in the store".to_owned(),
                });
            }
        }
        tx.commit().await.map_err(|e| database_error("commit", e))
    }
}
