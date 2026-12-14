//! The tests of `tests/database.rs` against the store in SQLite (ADR 0032): the use cases over
//! `SqliteStore`. They need no server. A test of a thing that only PostgreSQL has, such as
//! the stored page of an older row, is not here.
use qrtrmastr::adapters::sqlite::SqliteStore;
use qrtrmastr::application::migrate::Migrate;
use sqlx::SqlitePool;

/// A new database in memory. The pool has one connection, and each clone of it is the same
/// database.
async fn fresh() -> SqlitePool {
    SqliteStore::in_memory().await.expect("open").pool().clone()
}

// ---------------------------------------------------------------------------------------------
// The import path end to end: raw mail in, redacted rows, orders, aliases and recommendations.
// ---------------------------------------------------------------------------------------------

use qrtrmastr::adapters::mail::PlatformMail;
use qrtrmastr::adapters::receipts::registry::Registry;
use qrtrmastr::application::import::ImportMail;
use qrtrmastr::application::parse::ParsePending;
use qrtrmastr::application::ports::{
    AliasId, AttemptRecord, GroceryStore, InsertOutcome, MailSource, MailStream, NewRawMessage,
    OrderWrite, ParseAttempt, ParseFinish, ParserTag, PendingMessage, RawMail, RawMessageStore,
    ReceiptParsing, ReceivedPages, StoreError,
};
use qrtrmastr::application::recommend::{Due, DueOptions};
use qrtrmastr::domain::ids::{IdError, MessageKey};
use qrtrmastr::domain::recommend::{Status, Thresholds};
use qrtrmastr::domain::states::{
    KeyKind, MessageKind, ParseOutcome, ParseState, Platform, SenderCheck,
};
use std::collections::HashSet;

const FIXTURE: &str = include_str!("fixtures/synthetic/input/freshdirect/2026/receipt-basic.html");

/// A receipt mail for `order` delivered on `date`, built from the synthetic fixture.
fn receipt_mail(order: &str, date: &str, message_id: &str) -> RawMail {
    let html = FIXTURE
        .replace("12345678901", order)
        .replace("Tuesday, March 3, 2026", date);
    let bytes = format!(
        "From: FreshDirect <service@freshdirect.com>\r\nTo: pat.example@example.com\r\n\
         Subject: Your FreshDirect order is in the works! Here's your receipt\r\n\
         Date: Tue, 3 Mar 2026 06:15:00 -0500\r\nMessage-ID: <{message_id}@mail.example>\r\n\
         Authentication-Results: mx.google.com; dkim=pass header.i=@freshdirect.com\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n{html}"
    );
    RawMail {
        bytes: bytes.into_bytes(),
    }
}

/// Inserts a raw message row with the given key columns, past the store: what a row from an
/// older version, or a row that someone changed by hand, looks like.
async fn insert_raw_row(pool: &SqlitePool, kind: &str, text: &str, hash: &[u8]) -> i64 {
    let (id,): (i64,) = sqlx::query_as(
        "insert into raw_messages \
           (platform, message_key, key_kind, received_at, kind, dkim_pass, source_sha256, \
            imported_at) \
         values ('freshdirect', ?1, ?2, '2026-03-03T11:15:00.000000Z', 'receipt', 1, ?3, \
                 '2026-03-04T00:00:00.000000Z') \
         returning id",
    )
    .bind(text)
    .bind(kind)
    .bind(hash)
    .fetch_one(pool)
    .await
    .expect("the row is inserted");
    id
}

#[tokio::test]
async fn a_stored_message_is_found_by_its_key_and_only_under_its_kind() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    assert_eq!(store.known_keys().await.expect("the keys"), HashSet::new());
    assert_eq!(store.newest_received_at().await.expect("the newest"), None);
    let report = ImportMail::new(
        Mails(vec![receipt_mail(
            "12345678901",
            "Tuesday, March 3, 2026",
            "r1",
        )]),
        reader(),
        store.clone(),
    )
    .run()
    .await
    .expect("import");
    assert_eq!(report.inserted, 1);
    // The Date header of the mail, 06:15 at five hours behind UTC.
    assert_eq!(
        store.newest_received_at().await.expect("the newest"),
        Some("2026-03-03T11:15:00Z".parse().expect("a timestamp"))
    );
    let digest = "0123456789abcdef".repeat(4);
    insert_raw_row(&pool, "sha256", &digest, b"hash of the second row").await;

    let from_header = MessageKey::from_message_id("<r1@mail.example>").expect("a key");
    let from_bytes = MessageKey::from_parts(KeyKind::Sha256, &digest).expect("a key");
    assert_eq!(
        store.known_keys().await.expect("the keys"),
        HashSet::from([from_header.clone(), from_bytes.clone()])
    );

    let digest_as_header = MessageKey::from_parts(KeyKind::MessageId, &digest).expect("a key");
    // The text is unique in the table whatever its kind, so the insert of the same text
    // under the other kind stores nothing and says that the message is known.
    let outcome = store
        .insert(&NewRawMessage {
            platform: Platform::Freshdirect,
            key: digest_as_header,
            received_at: jiff::Timestamp::UNIX_EPOCH,
            kind: MessageKind::Receipt,
            dkim_pass: true,
            source_sha256: [7; 32],
        })
        .await
        .expect("the insert");
    assert_eq!(outcome, InsertOutcome::AlreadyKnown);
    assert_eq!(count(&pool, "select count(*) from raw_messages").await, 2);
}

/// The synthetic receipt with the final prices of its first two lines replaced by `price`.
fn receipt_mail_with_two_prices(order: &str, message_id: &str, price: &str) -> RawMail {
    let mail = receipt_mail(order, "Tuesday, March 3, 2026", message_id);
    let text = String::from_utf8(mail.bytes).expect("the mail is text");
    let changed = text
        .replace("<td>$17.37</td>", &format!("<td>{price}</td>"))
        .replace("<td>$6.49</td>", &format!("<td>{price}</td>"));
    assert_eq!(changed.matches(price).count(), 2, "two prices are replaced");
    RawMail {
        bytes: changed.into_bytes(),
    }
}

#[tokio::test]
async fn a_receipt_whose_amounts_cannot_be_added_is_a_failed_attempt_and_no_order() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // Two line prices at the end of the range of an amount: each is an amount, and their sum
    // is none.
    let mails = Mails(vec![
        receipt_mail_with_two_prices("12345678901", "big", "$99,999,999.99"),
        // The control: a receipt beside it is parsed and stored.
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "small"),
    ]);
    let imported = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    assert_eq!(imported.inserted, 2);

    let parsed = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    assert_eq!(
        (parsed.pending, parsed.parsed, parsed.partial, parsed.failed),
        (2, 1, 0, 1)
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from grocery_orders where order_number = '12345678902'"
        )
        .await,
        1
    );
    assert_eq!(count(&pool, "select count(*) from grocery_orders").await, 1);
    let (outcome, error): (String, Option<String>) = sqlx::query_as(
        "select a.outcome, a.error from parse_attempts a \
         join raw_messages m on m.id = a.raw_message_id \
         where m.message_key = 'big@mail.example'",
    )
    .fetch_one(&pool)
    .await
    .expect("the attempt of the first receipt");
    assert_eq!(outcome, "failed");
    assert_eq!(
        error.as_deref(),
        Some(
            "the amounts of the receipt cannot be checked: an amount of money is outside the range of 99,999,999.99"
        )
    );
    // A run that did not read the mail again has no page for the message. The message
    // waits, and nothing is written for it.
    let again = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &ReceivedPages::default())
        .await
        .expect("parse");
    assert_eq!(
        (again.pending, again.not_in_this_run, again.failed),
        (1, 1, 0)
    );
    // The two attempts of the first run: one for each receipt.
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 2);
    // A run that reads the mail again gives it a new attempt, from the mail.
    let retried = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    assert_eq!((retried.pending, retried.failed), (1, 1));
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 3);
}

#[tokio::test]
async fn a_price_that_no_column_holds_does_not_stop_the_messages_after_it() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // One cent more than a `numeric(10,2)` column holds. Before 2026-11-21 such a price was
    // an amount, the insert of its line failed in the database, and each run of the parse
    // step stopped at this message with that error: no later message was parsed.
    let mails = Mails(vec![
        receipt_mail_with_two_prices("12345678901", "too-big", "$100,000,000.00"),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "after"),
    ]);
    let imported = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");

    let parsed = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("the run goes on after the receipt with the price");
    assert_eq!(
        (parsed.pending, parsed.parsed, parsed.partial, parsed.failed),
        (2, 1, 1, 0)
    );
    // The message after it has its order, and nothing waits.
    assert_eq!(
        count(
            &pool,
            "select count(*) from grocery_orders where order_number = '12345678902'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where parse_state = 'fetched'"
        )
        .await,
        0
    );
    // No stored price is the price that is no amount.
    assert_eq!(
        count(
            &pool,
            "select count(*) from grocery_order_lines where final_price_cents >= 9999999999"
        )
        .await,
        0
    );
    let outcome: (String, Option<String>, i32) = sqlx::query_as(
        "select a.outcome, a.error, a.anomaly_count from parse_attempts a \
         join raw_messages m on m.id = a.raw_message_id \
         where m.message_key = 'too-big@mail.example'",
    )
    .fetch_one(&pool)
    .await
    .expect("the attempt of the first receipt");
    // Its two rows with the price are rows that the parser cannot read, and the lines that
    // are left do not sum to the subtotal: an order that does not reconcile, with anomalies.
    assert_eq!(outcome, ("partial".to_owned(), None, 4));
}

/// A text of `length` letters that does not compress: the store keeps a long text in a
/// shorter form when it repeats, and then an index takes a longer one.
fn letters_that_do_not_repeat(length: usize) -> String {
    let mut state: u32 = 0x2545_f491;
    (0..length)
        .map(|_| {
            // One step of a small generator; the same letters on each run.
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let letter = usize::try_from(state % 26).expect("below 26");
            char::from(*b"abcdefghijklmnopqrstuvwxyz".get(letter).expect("a letter"))
        })
        .collect()
}

#[tokio::test]
async fn a_product_name_that_no_index_holds_does_not_stop_the_messages_after_it() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // Before 2026-11-21 the line with this name was read, the unique index of the aliases
    // refused its key, and each run of the parse step stopped at this message with the
    // database error: no later message was parsed.
    let name = letters_that_do_not_repeat(3000);
    let mail = receipt_mail("12345678901", "Tuesday, March 3, 2026", "long-name");
    let text = String::from_utf8(mail.bytes).expect("the mail is text");
    let changed = text.replace("Beefsteak Tomatoes, Large", &name);
    assert!(changed.contains(&name), "the name is replaced");
    let mails = Mails(vec![
        RawMail {
            bytes: changed.into_bytes(),
        },
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "after"),
    ]);
    let imported = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");

    let parsed = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("the run goes on after the receipt with the name");
    // The row with the name is a row that the parser cannot read: an order of five lines
    // that do not sum to the subtotal. The message after it has its order of six.
    assert_eq!(
        (parsed.pending, parsed.parsed, parsed.partial, parsed.failed),
        (2, 1, 1, 0)
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from grocery_order_lines where order_number = '12345678901'"
        )
        .await,
        5
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from grocery_order_lines where order_number = '12345678902'"
        )
        .await,
        6
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where parse_state = 'fetched'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from product_aliases where length(name_norm) > 1024"
        )
        .await,
        0
    );
    // The anomaly says the limit and not the name.
    assert_eq!(
        count(
            &pool,
            "select count(*) from order_line_anomalies \
             where reason = 'product name longer than 1024 bytes'"
        )
        .await,
        1
    );
}

/// A parser that reads the synthetic receipt and gives its first line a name that is too long
/// for an alias: what a parser without the limit of its own would give. The name for the
/// first order is longer than any index holds. The name for each other order is 96 bytes on
/// the receipt and more than 1,024 after it is normalized, which the index would hold: the
/// limit is on the normalized name.
struct ParserWithoutTheLimit;

impl ReceiptParsing for ParserWithoutTheLimit {
    fn parse(&self, html: &str) -> ParseAttempt {
        let mut attempt = Registry::default().parse(html);
        if let ParseAttempt::Parsed { receipt, .. } = &mut attempt
            && let Some(line) = receipt.lines.first_mut()
        {
            line.raw_name = if html.contains("12345678901") {
                letters_that_do_not_repeat(3000)
            } else {
                "\u{fdfa}".repeat(32)
            };
        }
        attempt
    }
}

#[tokio::test]
async fn a_name_too_long_for_an_alias_from_any_parser_is_a_failed_attempt() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mails = Mails(vec![
        receipt_mail("12345678901", "Tuesday, March 3, 2026", "r1"),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "r2"),
    ]);
    let imported = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");

    let parsed = ParsePending::new(store.clone(), ParserWithoutTheLimit)
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("the use case has the limit too");
    assert_eq!(
        (parsed.pending, parsed.parsed, parsed.partial, parsed.failed),
        (2, 0, 0, 2)
    );
    // No order, no alias and no product is left from a failed attempt, and nothing waits.
    for (table, sql) in [
        ("grocery_orders", "select count(*) from grocery_orders"),
        ("product_aliases", "select count(*) from product_aliases"),
        ("products", "select count(*) from products"),
    ] {
        assert_eq!(count(&pool, sql).await, 0, "{table}");
    }
    assert_eq!(
        count(
            &pool,
            "select count(*) from parse_attempts \
             where outcome = 'failed' and error = 'a product name is longer than 1024 bytes'"
        )
        .await,
        2
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where parse_state = 'fetched'"
        )
        .await,
        0
    );
    // The control: the real parser reads the same two messages into two orders. The
    // messages are failed now, so they are imported into a second, empty state through a
    // fresh pair of mails.
    let more = Mails(vec![receipt_mail(
        "12345678903",
        "Tuesday, March 17, 2026",
        "r3",
    )]);
    let imported = ImportMail::new(more, reader(), store.clone())
        .run()
        .await
        .expect("import");
    let real = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    // The two messages of the first run failed and wait for their mail; this run has the
    // page of the third only.
    assert_eq!((real.pending, real.not_in_this_run, real.parsed), (3, 2, 1));
    // The two had an attempt, so they are not among the receipts that were never read.
    assert_eq!(real.never_read, 0);
}

#[tokio::test]
async fn a_message_id_that_no_index_holds_is_stored_under_the_hash() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // Before 2026-11-21 this header was the key, the unique index of the keys refused it,
    // and the import stopped at this mail on each run.
    let long = letters_that_do_not_repeat(3000);
    let mails = Mails(vec![
        receipt_mail("12345678901", "Tuesday, March 3, 2026", &long),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "after"),
    ]);
    let first = ImportMail::new(mails.clone(), reader(), store.clone())
        .run()
        .await
        .expect("the import goes on after the mail with the header");
    assert_eq!((first.read, first.inserted), (2, 2), "{first:?}");
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages \
             where key_kind = 'sha256' and message_key = lower(hex(source_sha256))"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages \
             where key_kind = 'message_id' and message_key = 'after@mail.example'"
        )
        .await,
        1
    );
    // The same mails again: each is known by its key, also the one under the hash.
    let second = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    assert_eq!(
        (second.inserted, second.already_known),
        (0, 2),
        "{second:?}"
    );
}

#[tokio::test]
async fn a_mail_with_a_nul_character_in_its_body_does_not_stop_the_import() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // PostgreSQL holds no NUL character in a text. Before 2026-11-21 the insert of such a
    // mail failed and the import stopped at it on each run. Until 2026-11-24 the mail was
    // refused. Now no text of a mail is stored, so the character has no place to go.
    let with_nul = |message_id: &str, body: &str| {
        let mail = receipt_mail("12345678901", "Tuesday, March 3, 2026", message_id);
        let text = String::from_utf8(mail.bytes).expect("the mail is text");
        let changed = text.replace("<body", &format!("{body}<body"));
        assert!(changed.contains(body), "the body is changed");
        RawMail {
            bytes: changed.into_bytes(),
        }
    };
    let mails = Mails(vec![
        with_nul("nul-byte", "<p>a\0b</p>"),
        with_nul("nul-entity", "<p>a&#0;b</p>"),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "after"),
    ]);
    let first = ImportMail::new(mails.clone(), reader(), store.clone())
        .run()
        .await
        .expect("the import goes on after the two mails");
    assert_eq!(first.read, 3);
    assert_eq!((first.inserted, first.malformed.len()), (3, 0), "{first:?}");
    assert_eq!(count(&pool, "select count(*) from raw_messages").await, 3);
    // A second run knows the three.
    let second = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    assert_eq!(
        (second.inserted, second.already_known),
        (0, 3),
        "{second:?}"
    );
}

#[tokio::test]
async fn a_stored_key_that_does_not_fit_its_kind_is_an_invalid_row() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // The control: a row whose key fits its kind is read.
    insert_raw_row(&pool, "message_id", "good@mail.example", b"first").await;
    assert_eq!(store.known_keys().await.expect("the keys").len(), 1);
    assert_eq!(
        store
            .pending(Platform::Freshdirect)
            .await
            .expect("the pending messages")
            .len(),
        1
    );

    // The check constraint admits the kind; only the domain knows what a digest is.
    let id = insert_raw_row(&pool, "sha256", "not-a-digest", b"second").await;
    let invalid = StoreError::InvalidRow {
        table: "raw_messages",
        id,
        reason: IdError::NotSha256.to_string(),
    };
    assert_eq!(
        store
            .known_keys()
            .await
            .expect_err("the row is invalid")
            .to_string(),
        invalid.to_string()
    );
    assert_eq!(
        store
            .pending(Platform::Freshdirect)
            .await
            .expect_err("the row is invalid")
            .to_string(),
        invalid.to_string()
    );
    // The reason names the rule and not the stored text.
    assert!(!invalid.to_string().contains("not-a-digest"));
}

#[tokio::test]
async fn a_long_key_that_an_older_version_stored_does_not_stop_a_run() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // A key from a mail is at most 998 bytes since 2026-11-21. A version before that stored
    // a longer `Message-ID` when the index could hold it. Such a row is still a row.
    let long = letters_that_do_not_repeat(2000);
    insert_raw_row(&pool, "message_id", &long, b"older").await;
    let keys = store.known_keys().await.expect("the keys are read");
    assert_eq!(keys.len(), 1);
    assert!(keys.iter().all(|key| key.as_str() == long));
    assert_eq!(
        store
            .pending(Platform::Freshdirect)
            .await
            .expect("the pending messages are read")
            .len(),
        1
    );
}

#[derive(Clone)]
struct Mails(Vec<RawMail>);

impl MailSource for Mails {
    fn messages(&self) -> MailStream {
        let (tx, rx) = tokio::sync::mpsc::channel(self.0.len().max(1));
        for mail in &self.0 {
            tx.try_send(Ok(mail.clone()))
                .expect("the channel holds every mail");
        }
        rx
    }
}

fn reader() -> PlatformMail {
    PlatformMail::new(vec![
        ("service@freshdirect.com".to_owned(), Platform::Freshdirect),
        ("orders@eat.seamless.com".to_owned(), Platform::Seamless),
        (
            "receipts@messaging.squareup.com".to_owned(),
            Platform::Square,
        ),
    ])
}

/// How many columns of the table of the messages could hold the text of a mail. The control
/// of the statement is in `the_table_of_the_messages_has_no_column_for_the_text_of_a_mail`.
const COLUMNS_FOR_MAIL_TEXT: &str = "select count(*) from pragma_table_info('raw_messages') \
     where name in ('subject', 'body_html', 'body_text', 'body', 'html', 'text')";

#[tokio::test]
async fn the_table_of_the_messages_has_no_column_for_the_text_of_a_mail() {
    let pool = fresh().await;
    Migrate::new(SqliteStore::from_pool(pool.clone()))
        .run()
        .await
        .expect("migrations");
    assert_eq!(count(&pool, COLUMNS_FOR_MAIL_TEXT).await, 0);
    // The control: the same statement finds a column that is there.
    let found = count(
        &pool,
        "select count(*) from pragma_table_info('raw_messages') where name in ('message_key')",
    )
    .await;
    assert_eq!(found, 1);
}

async fn count(pool: &SqlitePool, sql: &'static str) -> i64 {
    let (n,): (i64,) = sqlx::query_as(sql).fetch_one(pool).await.expect(sql);
    n
}

#[tokio::test]
async fn importing_the_same_export_twice_stores_everything_once() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mails = Mails(vec![
        receipt_mail("12345678901", "Tuesday, March 3, 2026", "r1"),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "r2"),
        receipt_mail("12345678903", "Tuesday, March 17, 2026", "r3"),
    ]);

    let first = ImportMail::new(mails.clone(), reader(), store.clone())
        .run()
        .await
        .expect("import");
    assert_eq!((first.read, first.inserted, first.already_known), (3, 3, 0));
    let parsed = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &first.pages)
        .await
        .expect("parse");
    assert_eq!(
        (parsed.pending, parsed.parsed, parsed.partial, parsed.failed),
        (3, 3, 0, 0)
    );
    assert_eq!(parsed.anomalies, 3, "one thank-you row per receipt");
    // Each of those rows is in the report as its shape, with the order of its receipt, and
    // no letter and no digit of the row is in the shape.
    assert_eq!(parsed.unread_rows.len(), 3);
    for row in &parsed.unread_rows {
        assert_eq!(row.reason, "no rule matched");
        assert!(row.order_number.starts_with("1234567890"), "{row:?}");
        assert!(!row.shape.is_empty() && row.shape.iter().any(|cell| cell.contains('a')));
        for cell in &row.shape {
            assert!(
                cell.chars()
                    .all(|c| !c.is_alphanumeric() || matches!(c, 'a' | 'A' | '9')),
                "{cell}"
            );
        }
    }

    assert_eq!(count(&pool, "select count(*) from raw_messages").await, 3);
    assert_eq!(count(&pool, "select count(*) from grocery_orders").await, 3);
    assert_eq!(
        count(&pool, "select count(*) from grocery_order_lines").await,
        18
    );
    assert_eq!(
        count(&pool, "select count(*) from products").await,
        6,
        "the same six products across three orders"
    );
    assert_eq!(
        count(&pool, "select count(*) from product_aliases").await,
        6
    );
    assert_eq!(
        count(&pool, "select count(*) from order_line_anomalies").await,
        3
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where parse_state = 'parsed' and version = 1"
        )
        .await,
        3
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from grocery_orders where reconciled"
        )
        .await,
        3
    );

    // Nothing that a mail says reached the table of the messages: the table has no column
    // for a subject or a body. The receipts of the fixture hold the name, the address, the
    // phone number and the card of a made-up person.
    assert!(count(&pool, "select count(*) from raw_messages").await > 0);
    assert_eq!(count(&pool, COLUMNS_FOR_MAIL_TEXT).await, 0);
    // And what the parser extracted holds none of it: the lines are products.
    let personal = count(
        &pool,
        "select count(*) from grocery_order_lines \
         where raw_name like '%Imaginary Street%' or raw_name like '%555-0199%' \
            or raw_name like '%pat.example@%' or raw_name like '%Pat Example%'",
    )
    .await;
    assert_eq!(personal, 0);
    // A row of a receipt that no rule of the parser read is text of the mail as it came. Its
    // place and the reason are stored, and no cell of it. The fixture has such rows.
    assert!(count(&pool, "select count(*) from order_line_anomalies").await > 0);
    assert_eq!(
        count(
            &pool,
            "select count(*) from order_line_anomalies where raw_cells <> '[]'"
        )
        .await,
        0
    );

    let second = ImportMail::new(mails.clone(), reader(), store.clone())
        .run()
        .await
        .expect("second import");
    assert_eq!(
        (second.read, second.inserted, second.already_known),
        (3, 0, 3)
    );
    let parsed_again = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &second.pages)
        .await
        .expect("parse again");
    assert_eq!(parsed_again.pending, 0);
    assert_eq!(
        count(&pool, "select count(*) from grocery_order_lines").await,
        18
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 3);
}

#[tokio::test]
async fn the_gap_rule_reads_the_stored_purchases() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mails = Mails(vec![
        receipt_mail("12345678901", "Tuesday, March 3, 2026", "r1"),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "r2"),
        receipt_mail("12345678903", "Tuesday, March 17, 2026", "r3"),
    ]);
    let imported = ImportMail::new(mails.clone(), reader(), store.clone())
        .run()
        .await
        .expect("import");
    ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");

    let due = Due::new(store, Thresholds::default());
    let as_of = jiff::civil::date(2026, 3, 27);
    let report = due.run(as_of, DueOptions::default()).await.expect("due");
    assert_eq!(report.orders, 3);
    assert_eq!(report.order_cadence_days, Some(7));
    // Every product was bought weekly for three weeks; ten days after the last order all six are
    // overdue by three days.
    assert_eq!(report.rows.len(), 6, "{report:?}");
    for row in &report.rows {
        assert_eq!(
            row.recommendation.status,
            Status::Overdue { days_overdue: 3 }
        );
        assert_eq!(row.recommendation.usual_gap_days, Some(7));
        assert_eq!(row.recommendation.times_bought, 3);
    }
    let milk = report
        .rows
        .iter()
        .find(|r| r.product.display_name.starts_with("Lactaid"))
        .expect("milk is a product");
    assert_eq!(milk.product.size_text.as_deref(), Some("1/2 gallon"));
    assert_eq!(milk.product.department.as_deref(), Some("Dairy"));
    assert_eq!(milk.recommendation.typical_quantity.to_string(), "3");

    // The simple rule finds nothing: every product is in the last order.
    let simple = Due::new(SqliteStore::from_pool(pool), Thresholds::default())
        .run_simple()
        .await
        .expect("simple");
    assert!(simple.rows.is_empty());
}

#[tokio::test]
async fn the_simple_rule_names_the_product_that_the_last_order_lacks() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // Three orders. The last one has another kind of tomato in the place of the usual one,
    // so the usual one is in two of three orders and not in the last.
    let last = receipt_mail("12345678903", "Tuesday, March 17, 2026", "r3");
    let text = String::from_utf8(last.bytes).expect("the mail is text");
    assert!(text.contains("Beefsteak Tomatoes, Large"));
    let mails = Mails(vec![
        receipt_mail("12345678901", "Tuesday, March 3, 2026", "r1"),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "r2"),
        RawMail {
            bytes: text
                .replace("Beefsteak Tomatoes, Large", "Plum Tomatoes")
                .into_bytes(),
        },
    ]);
    let imported = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    let parsed = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    assert_eq!((parsed.pending, parsed.parsed), (3, 3));
    // The unit of a unit price is stored as one of two texts.
    let units: Vec<(String,)> = sqlx::query_as(
        "select distinct unit_price_per from grocery_order_lines \
         where unit_price_per is not null order by 1",
    )
    .fetch_all(&pool)
    .await
    .expect("the units");
    assert_eq!(units, vec![("ea".to_owned(),), ("lb".to_owned(),)]);

    let simple = Due::new(store, Thresholds::default())
        .run_simple()
        .await
        .expect("simple");
    assert_eq!(simple.orders, 3);
    assert_eq!(simple.rows.len(), 1, "{:?}", simple.rows);
    let row = &simple.rows[0];
    // The label is the one of the product of the row, among the labels of all products.
    assert_eq!(row.product.display_name, "Beefsteak Tomatoes, Large");
    assert_eq!(row.product.id, row.recommendation.product);
    assert_eq!(
        (
            row.recommendation.orders_with_product,
            row.recommendation.orders_total
        ),
        (2, 3)
    );
}

#[tokio::test]
async fn a_muted_product_is_in_no_report_and_each_row_has_the_label_of_its_product() {
    let pool = fresh().await;
    use qrtrmastr::application::recommend::HabitOptions;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // Three orders; the last has another tomato, so the simple rule has one row.
    let last = receipt_mail("12345678903", "Tuesday, March 17, 2026", "r3");
    let text = String::from_utf8(last.bytes).expect("the mail is text");
    let mails = Mails(vec![
        receipt_mail("12345678901", "Tuesday, March 3, 2026", "r1"),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "r2"),
        RawMail {
            bytes: text
                .replace("Beefsteak Tomatoes, Large", "Plum Tomatoes")
                .into_bytes(),
        },
    ]);
    let imported = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");

    let due = Due::new(store, Thresholds::default());
    let as_of = jiff::civil::date(2026, 3, 27);
    let options = HabitOptions {
        extras: 20,
        remember: 5,
        seed: 1,
    };
    // The names of the rows of each report. Each row carries the label of its own product.
    let gap_names = || async {
        let report = due.run(as_of, DueOptions::default()).await.expect("due");
        for row in &report.rows {
            assert_eq!(row.product.id, row.recommendation.product);
        }
        let mut names: Vec<String> = report
            .rows
            .iter()
            .map(|row| row.product.display_name.clone())
            .collect();
        names.sort();
        names
    };
    let habit_names = || async {
        let report = due.run_habit(options, as_of).await.expect("habit");
        let rows: Vec<_> = report
            .essentials
            .iter()
            .chain(&report.extras)
            .chain(&report.stocked)
            .collect();
        for row in &rows {
            assert_eq!(row.product.id, row.recommendation.product);
        }
        let mut names: Vec<String> = rows
            .iter()
            .map(|row| row.product.display_name.clone())
            .collect();
        names.sort();
        names
    };
    let simple_names = || async {
        let report = due.run_simple().await.expect("simple");
        report
            .rows
            .iter()
            .map(|row| row.product.display_name.clone())
            .collect::<Vec<String>>()
    };

    let gap_before = gap_names().await;
    let habit_before = habit_names().await;
    // The habit rule lists seven products: the six of the receipt and the other tomato. The
    // gap rule leaves out the two tomatoes, which were bought twice and once.
    assert_eq!(habit_before.len(), 7, "{habit_before:?}");
    assert_eq!(gap_before.len(), 5, "{gap_before:?}");
    assert!(gap_before.iter().any(|name| name.starts_with("Lactaid")));
    assert!(
        habit_before
            .iter()
            .any(|name| name == "Beefsteak Tomatoes, Large")
    );
    assert_eq!(simple_names().await, ["Beefsteak Tomatoes, Large"]);

    // Mute the milk and the tomato. A row that is there and not muted changes nothing.
    let muted = sqlx::query(
        "insert into product_preferences (product_id, muted, updated_at) \
         select id, display_name not like 'Plum%', '2026-03-04T00:00:00.000000Z' from products \
         where display_name like 'Lactaid%' or display_name like '%Tomatoes%'",
    )
    .execute(&pool)
    .await
    .expect("the preferences");
    assert_eq!(muted.rows_affected(), 3);

    let is_muted =
        |name: &String| name.starts_with("Lactaid") || name == "Beefsteak Tomatoes, Large";
    let gap_after: Vec<String> = gap_before
        .iter()
        .filter(|name| !is_muted(name))
        .cloned()
        .collect();
    let habit_after: Vec<String> = habit_before
        .iter()
        .filter(|name| !is_muted(name))
        .cloned()
        .collect();
    assert_eq!((gap_after.len(), habit_after.len()), (4, 5));
    assert_eq!(gap_names().await, gap_after);
    assert_eq!(habit_names().await, habit_after);
    assert!(simple_names().await.is_empty());
}

#[tokio::test]
async fn a_muted_product_is_not_among_the_reminders() {
    let pool = fresh().await;
    use qrtrmastr::application::recommend::HabitOptions;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // 24 weekly orders. The first three have a tomato that the 21 after them do not have: it
    // was bought three times and is in none of the latest 20, so it is a reminder.
    let first_day = jiff::civil::date(2025, 10, 7);
    let mails: Vec<RawMail> = (0..24i64)
        .map(|week| {
            let day = first_day
                .checked_add(jiff::Span::new().weeks(week))
                .expect("a day");
            let mail = receipt_mail(
                &format!("123456789{week:02}"),
                &day.strftime("%A, %B %-d, %Y").to_string(),
                &format!("week-{week}"),
            );
            let text = String::from_utf8(mail.bytes).expect("the mail is text");
            let name = if week < 3 {
                "Plum Tomatoes"
            } else {
                "Beefsteak Tomatoes, Large"
            };
            RawMail {
                bytes: text.replace("Beefsteak Tomatoes, Large", name).into_bytes(),
            }
        })
        .collect();
    let imported = ImportMail::new(Mails(mails), reader(), store.clone())
        .run()
        .await
        .expect("import");
    let parsed = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    assert_eq!((parsed.pending, parsed.parsed), (24, 24), "{parsed:?}");

    let due = Due::new(store, Thresholds::default());
    let options = HabitOptions {
        extras: 20,
        remember: 5,
        seed: 1,
    };
    let reminders = || async {
        let report = due
            .run_habit(options, jiff::civil::date(2026, 3, 20))
            .await
            .expect("habit");
        for row in &report.remember {
            assert_eq!(row.product.id, row.reminder.product);
        }
        report
            .remember
            .iter()
            .map(|row| row.product.display_name.clone())
            .collect::<Vec<String>>()
    };
    assert_eq!(reminders().await, ["Plum Tomatoes"]);
    sqlx::query(
        "insert into product_preferences (product_id, muted, updated_at) \
         select id, 1, '2026-03-04T00:00:00.000000Z' from products \
         where display_name = 'Plum Tomatoes'",
    )
    .execute(&pool)
    .await
    .expect("the preference");
    assert!(reminders().await.is_empty());
}

#[tokio::test]
async fn a_stale_version_changes_no_row() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mails = Mails(vec![receipt_mail(
        "12345678901",
        "Tuesday, March 3, 2026",
        "r1",
    )]);
    ImportMail::new(mails.clone(), reader(), store.clone())
        .run()
        .await
        .expect("import");
    let pending = store.pending(Platform::Freshdirect).await.expect("pending");
    assert_eq!(pending.len(), 1);
    let message = &pending[0];

    let stale = ParseFinish {
        message: message.id,
        expected_state: ParseState::Fetched,
        expected_version: message
            .version
            .checked_add(1)
            .expect("a version above the stored one"),
        next_state: ParseState::Failed,
        attempt: AttemptRecord {
            parser: ParserTag {
                name: "test",
                version: 1,
            },
            outcome: ParseOutcome::Failed,
            error: Some("stale".to_owned()),
            anomaly_count: 0,
        },
        order: None,
    };
    let result = store.finish_parse(&stale).await;
    assert!(
        matches!(result, Err(StoreError::Conflict { .. })),
        "{result:?}"
    );
    assert_eq!(
        count(&pool, "select count(*) from parse_attempts").await,
        0,
        "the attempt row rolled back too"
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where parse_state = 'fetched' and version = 0"
        )
        .await,
        1
    );
}

/// The record of an attempt that failed, for a message as a writer read it.
fn failed_attempt(message: &PendingMessage, error: &str) -> ParseFinish<'static> {
    ParseFinish {
        message: message.id,
        expected_state: ParseState::Fetched,
        expected_version: message.version,
        next_state: ParseState::Failed,
        attempt: AttemptRecord {
            parser: ParserTag {
                name: "test",
                version: 1,
            },
            outcome: ParseOutcome::Failed,
            error: Some(error.to_owned()),
            anomaly_count: 0,
        },
        order: None,
    }
}

#[tokio::test]
async fn of_two_writers_that_read_one_message_exactly_one_changes_it() {
    // A database in a file, so that the pool has more than one connection: a database in
    // memory has one, and two writers on one connection are no two writers.
    let folder = tempfile::tempdir().expect("a folder");
    let pool = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open")
        .pool()
        .clone();
    // REAS-STATE-003: the expected version is a fencing token. Two writers read the same row
    // and write at the same time, each on its own connection; one changes the row and the
    // other gets a conflict and leaves nothing.
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mails = Mails(
        (1..=8)
            .map(|n| {
                receipt_mail(
                    &format!("1234567890{n}"),
                    "Tuesday, March 3, 2026",
                    &format!("race-{n}"),
                )
            })
            .collect(),
    );
    ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    // Each writer reads the messages for itself, before the other one writes.
    let read_by_a = store.pending(Platform::Freshdirect).await.expect("pending");
    let read_by_b = store.pending(Platform::Freshdirect).await.expect("pending");
    assert_eq!((read_by_a.len(), read_by_b.len()), (8, 8));

    let mut winners = Vec::new();
    for (for_a, for_b) in read_by_a.iter().zip(&read_by_b) {
        assert_eq!((for_a.id, for_a.version), (for_b.id, for_b.version));
        let write_a = failed_attempt(for_a, "writer a");
        let write_b = failed_attempt(for_b, "writer b");
        let (a, b) = tokio::join!(store.finish_parse(&write_a), store.finish_parse(&write_b));
        let (winner, loser) = match (&a, &b) {
            (Ok(()), Err(error)) => ("writer a", error),
            (Err(error), Ok(())) => ("writer b", error),
            other => panic!("not exactly one writer changed the message: {other:?}"),
        };
        assert!(
            matches!(loser, StoreError::Conflict { version, .. } if *version == for_a.version),
            "{loser:?}"
        );
        // The row of the attempt of the writer that lost is rolled back: one attempt, the
        // winner's, and one step of the version.
        let attempts: Vec<(Option<String>,)> =
            sqlx::query_as("select error from parse_attempts where raw_message_id = $1")
                .bind(for_a.id.get())
                .fetch_all(&pool)
                .await
                .expect("the attempts");
        assert_eq!(attempts, vec![(Some(winner.to_owned()),)]);
        winners.push(winner);
        let state: (String, i32) =
            sqlx::query_as("select parse_state, version from raw_messages where id = $1")
                .bind(for_a.id.get())
                .fetch_one(&pool)
                .await
                .expect("the message");
        assert_eq!(
            state,
            (
                "failed".to_owned(),
                for_a.version.checked_add(1).expect("a version")
            )
        );
    }
    assert_eq!(winners.len(), 8, "{winners:?}");
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 8);
    // The state is part of the token too: a writer that expects another state than the row
    // has, with the version that the row has, changes nothing.
    let now: (i32,) = sqlx::query_as("select version from raw_messages where id = $1")
        .bind(read_by_a[0].id.get())
        .fetch_one(&pool)
        .await
        .expect("the version");
    let mut other_state = failed_attempt(&read_by_a[0], "the right version, another state");
    other_state.expected_version = now.0;
    let result = store.finish_parse(&other_state).await;
    assert!(
        matches!(result, Err(StoreError::Conflict { .. })),
        "{result:?}"
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 8);
    // A writer that comes later with what it read before is refused too.
    let late = failed_attempt(&read_by_a[0], "a late writer");
    let result = store.finish_parse(&late).await;
    assert!(
        matches!(result, Err(StoreError::Conflict { .. })),
        "{result:?}"
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 8);
}

#[tokio::test]
async fn a_write_that_fails_late_in_the_transaction_leaves_nothing_of_it() {
    let pool = fresh().await;
    // REAS-DATA-002: the attempt, the order, its lines and the state of the message are one
    // transaction. Here the version is right and the order is written; the first line then
    // names an alias that does not exist, which the database refuses.
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mails = Mails(vec![receipt_mail(
        "12345678901",
        "Tuesday, March 3, 2026",
        "r1",
    )]);
    let imported = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    let pending = store.pending(Platform::Freshdirect).await.expect("pending");
    let message = &pending[0];
    let ParseAttempt::Parsed { parser, receipt } = Registry::default().parse(FIXTURE) else {
        panic!("the synthetic receipt parses");
    };
    let no_such_alias = AliasId::new(999_999).expect("a positive id");
    let finish = ParseFinish {
        message: message.id,
        expected_state: ParseState::Fetched,
        expected_version: message.version,
        next_state: ParseState::Parsed,
        attempt: AttemptRecord {
            parser,
            outcome: ParseOutcome::Ok,
            error: None,
            anomaly_count: 0,
        },
        order: Some(OrderWrite {
            grocer: Grocer::FIRST,
            receipt: &receipt,
            reconciled: true,
            sender_check: SenderCheck::Verified,
            alias_ids: vec![no_such_alias; receipt.lines.len()],
        }),
    };
    let result = store.finish_parse(&finish).await;
    assert!(
        matches!(
            result,
            Err(StoreError::Database {
                operation: "insert order line",
                ..
            })
        ),
        "{result:?}"
    );
    // The two writes before the one that failed are gone, and the message is as it was.
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 0);
    assert_eq!(count(&pool, "select count(*) from grocery_orders").await, 0);
    assert_eq!(
        count(&pool, "select count(*) from grocery_order_lines").await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where parse_state = 'fetched' and version = 0"
        )
        .await,
        1
    );
    // The control: the same message, still at the version that was read, is parsed by the
    // use case, which makes the aliases first. The failed write left nothing in its way.
    let parsed = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    assert_eq!((parsed.pending, parsed.parsed), (1, 1));
    assert_eq!(count(&pool, "select count(*) from grocery_orders").await, 1);
    assert_eq!(
        count(&pool, "select count(*) from grocery_order_lines").await,
        i64::try_from(receipt.lines.len()).expect("a count")
    );
}

#[tokio::test]
async fn a_restaurant_receipt_is_stored_under_its_platform_and_waits_for_a_parser() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let seamless = RawMail {
        bytes: b"From: Seamless <orders@eat.seamless.com>\r\nTo: pat.example@example.com\r\n\
            Subject: Thanks for your Example Noodle Bar order\r\n\
            Date: Fri, 6 Mar 2026 19:05:00 -0500\r\nMessage-ID: <s1@mail.example>\r\n\
            Authentication-Results: mx.google.com; dkim=pass header.i=@eat.seamless.com\r\n\
            Content-Type: text/html; charset=utf-8\r\n\r\n\
            <html><body><p>Deliver to 123 Imaginary Street Apt 4B</p>\
            <p>1 Dan Dan Noodles $14.50</p></body></html>"
            .to_vec(),
    };
    let mails = Mails(vec![
        receipt_mail("12345678901", "Tuesday, March 3, 2026", "r1"),
        seamless,
    ]);

    let report = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    assert_eq!(report.inserted, 2);
    assert_eq!(
        report.inserted_by_platform,
        std::collections::BTreeMap::from([(Platform::Freshdirect, 1), (Platform::Seamless, 1)])
    );
    let parsed = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &report.pages)
        .await
        .expect("parse");
    assert_eq!(parsed.pending, 1, "the parse step reads FreshDirect only");

    let waiting = store.pending(Platform::Seamless).await.expect("pending");
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].parse_state, ParseState::Fetched);
    // The record of the mail is there. Its page is not: no parser reads this platform.
    assert_eq!(waiting[0].body_html, None);

    let unknown = sqlx::query(
        "insert into raw_messages \
           (platform, message_key, key_kind, received_at, kind, dkim_pass, source_sha256, imported_at) \
         values ('ubereats', 'k9', 'message_id', 't', 'receipt', 1, x'09', 't')",
    )
    .execute(&pool)
    .await;
    let message = unknown.expect_err("the insert must fail").to_string();
    assert!(message.contains("raw_messages_platform_check"), "{message}");
}

#[tokio::test]
async fn a_receipt_without_a_dkim_pass_is_parsed_and_its_order_is_tagged_non_verified() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let signed = receipt_mail("12345678901", "Tuesday, March 3, 2026", "v1");
    let unsigned = RawMail {
        bytes: String::from_utf8(
            receipt_mail("12345678902", "Tuesday, March 10, 2026", "v2").bytes,
        )
        .expect("utf8")
        .replace(
            "Authentication-Results: mx.google.com; dkim=pass header.i=@freshdirect.com\r\n",
            "",
        )
        .into_bytes(),
    };
    let imported = ImportMail::new(Mails(vec![signed, unsigned]), reader(), store.clone())
        .run()
        .await
        .expect("import");
    let parsed = ParsePending::new(store, Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    assert_eq!((parsed.parsed, parsed.failed), (2, 0), "{parsed:?}");

    let tags: Vec<(String, String)> =
        sqlx::query_as("select order_number, sender_check from grocery_orders order by 1")
            .fetch_all(&pool)
            .await
            .expect("orders");
    assert_eq!(
        tags,
        [
            ("12345678901".to_owned(), "verified".to_owned()),
            ("12345678902".to_owned(), "non-verified".to_owned()),
        ]
    );
}

#[tokio::test]
async fn an_addition_keeps_its_reason_and_is_listed_until_a_later_order() {
    let pool = fresh().await;
    use qrtrmastr::application::list::ManageList;
    use qrtrmastr::application::recommend::HabitOptions;
    use qrtrmastr::domain::list::ItemText;
    use qrtrmastr::domain::states::AddReason;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mails = Mails(vec![receipt_mail(
        "12345678901",
        "Tuesday, March 3, 2026",
        "r1",
    )]);
    let imported = ImportMail::new(mails.clone(), reader(), store.clone())
        .run()
        .await
        .expect("import");
    ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");

    let list = ManageList::new(store.clone());
    let day = |d| jiff::civil::date(2026, 3, d);
    let text = |t: &str| ItemText::parse(t).expect("text");
    // Added before the order of March 3 was delivered: that order closed it.
    list.add(text("old thing"), AddReason::OutOfStock, day(1))
        .await
        .expect("add");
    let miso = list
        .add(text("miso  paste"), AddReason::NewFood, day(5))
        .await
        .expect("add");
    assert_eq!(miso.product, None);
    let milk = list
        .add(text("lactaid"), AddReason::Recipe, day(6))
        .await
        .expect("add");
    assert!(
        milk.product
            .as_ref()
            .is_some_and(|p| p.display_name.starts_with("Lactaid")),
        "{milk:?}"
    );

    let due = Due::new(store, Thresholds::default());
    let options = HabitOptions {
        extras: 10,
        remember: 5,
        seed: 1,
    };
    let report = due.run_habit(options, day(7)).await.expect("due");
    let listed: Vec<(&str, AddReason)> = report
        .additions
        .iter()
        .map(|a| (a.item.as_str(), a.reason))
        .collect();
    assert_eq!(
        listed,
        [
            ("miso paste", AddReason::NewFood),
            ("lactaid", AddReason::Recipe)
        ]
    );
    assert_eq!(report.additions[1].product, milk.product.map(|p| p.id));
    // One order: every product of it is in a quarter of the latest orders.
    assert!(!report.essentials.is_empty());
    assert!(report.extras.is_empty() && report.remember.is_empty());

    assert!(list.drop(miso.id).await.expect("drop"));
    assert!(!list.drop(miso.id).await.expect("drop again"));

    // Every reason of the enum is one the database admits.
    for reason in AddReason::ALL {
        list.add(text("ketchup"), *reason, day(7))
            .await
            .expect("add");
    }
    // The database refuses a reason the enum does not have.
    let refused = sqlx::query(
        "insert into list_additions (item_text, reason, added_on) values ('x', 'whim', '2026-03-07')",
    )
    .execute(&pool)
    .await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn a_text_with_the_characters_of_sql_is_stored_and_read_back_as_that_text() {
    let pool = fresh().await;
    use qrtrmastr::application::list::ManageList;
    use qrtrmastr::application::ports::ShoppingList;
    use qrtrmastr::domain::list::ItemText;
    use qrtrmastr::domain::states::AddReason;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let list = ManageList::new(store.clone());
    let day = jiff::civil::date(2026, 3, 5);

    // A quote that would end a string, a statement of its own, a comment, an identifier
    // quote, a backslash, the wildcards of LIKE and a parameter marker.
    let hostile = r#"x'); drop table list_additions; -- "q" \ %_ $1"#;
    let plain = "miso paste";
    for item in [hostile, plain] {
        list.add(
            ItemText::parse(item).expect("text"),
            AddReason::NewFood,
            day,
        )
        .await
        .expect("add");
    }

    // The table is there, and it holds the two texts as they were given: SQL is a sink where
    // a value goes as a parameter, never as a piece of the statement (REAS-SEC-006).
    let stored: Vec<(String,)> = sqlx::query_as("select item_text from list_additions order by id")
        .fetch_all(&pool)
        .await
        .expect("the table exists");
    let stored: Vec<&str> = stored.iter().map(|(text,)| text.as_str()).collect();
    assert_eq!(stored, [hostile, plain]);

    let open = store
        .open_additions(Grocer::FIRST)
        .await
        .expect("open additions");
    let read_back: Vec<&str> = open.iter().map(|a| a.item.as_str()).collect();
    assert_eq!(read_back, [hostile, plain]);
}

#[tokio::test]
async fn a_merge_makes_two_names_one_product_and_can_be_taken_apart() {
    let pool = fresh().await;
    use qrtrmastr::application::merge::{ApplyError, MergeProducts};
    use qrtrmastr::application::ports::{AliasRequest, Catalog};
    use qrtrmastr::domain::identity::normalize;
    use qrtrmastr::domain::merge::{MergeError, Wanted};
    use qrtrmastr::domain::states::SoldBy;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mut made = Vec::new();
    for raw_name in [
        "Homestyle Waffles - (24 ct)",
        "Waffles, Homestyle - (24 ct)",
        "Homestyle Waffles - (10 ct)",
    ] {
        let alias = store
            .resolve_alias(&AliasRequest {
                grocer: Grocer::FIRST,
                normalized: &normalize(raw_name),
                raw_name,
                sold_by: SoldBy::Each,
                department: None,
                product_url_path: None,
            })
            .await
            .expect("alias");
        made.push(alias);
    }
    let [first, renamed, smaller] = made.as_slice() else {
        panic!("three aliases");
    };
    let products = |pool: SqlitePool| async move {
        let rows: Vec<(i64, i64, i64)> = sqlx::query_as(
            "select id, product_id, home_product_id from product_aliases order by id",
        )
        .fetch_all(&pool)
        .await
        .expect("aliases");
        rows
    };
    // A new alias is at its home.
    let before = products(pool.clone()).await;
    assert!(before.iter().all(|(_, product, home)| product == home));

    let merge = MergeProducts::new(store.clone());
    let overview = merge.overview().await.expect("overview");
    assert_eq!(overview.aliases.len(), 3);
    // The two names of one size with the same words are the one suggestion.
    assert_eq!(overview.suggestions.len(), 1);
    assert_eq!(overview.suggestions[0].aliases, vec![*first, *renamed]);

    let applied = merge
        .apply(&Wanted {
            items: vec![vec![*first, *renamed]],
            apart: vec![],
        })
        .await
        .expect("merge");
    assert_eq!((applied.items, applied.apart, applied.moved), (1, 0, 1));
    let after = products(pool.clone()).await;
    assert_eq!(after[0].1, after[1].1, "the two names are one product");
    assert_eq!(
        after[0].1, after[0].2,
        "the product is the home of the first"
    );
    assert_eq!(after[2], before[2], "the third name is as it was");
    // The homes do not change.
    assert!(after.iter().zip(&before).all(|(a, b)| a.2 == b.2));
    // The merged names are no suggestion any more.
    assert!(
        merge
            .overview()
            .await
            .expect("overview")
            .suggestions
            .is_empty()
    );

    // Two sizes are refused, and nothing changes.
    let refused = merge
        .apply(&Wanted {
            items: vec![vec![*first, *smaller]],
            apart: vec![*renamed],
        })
        .await;
    assert!(matches!(
        refused,
        Err(ApplyError::Refused(MergeError::DifferentSizes(_, _)))
    ));
    assert_eq!(products(pool.clone()).await, after);

    // To take the name out puts it at its home again.
    let applied = merge
        .apply(&Wanted {
            items: vec![],
            apart: vec![*renamed],
        })
        .await
        .expect("apart");
    assert_eq!(applied.moved, 1);
    assert_eq!(products(pool.clone()).await, before);
}

#[tokio::test]
async fn a_move_to_a_product_that_is_not_there_changes_nothing() {
    let pool = fresh().await;
    use qrtrmastr::application::ports::{AliasRequest, Catalog, StoreError};
    use qrtrmastr::domain::identity::normalize;
    use qrtrmastr::domain::ids::ProductId;
    use qrtrmastr::domain::merge::Move;
    use qrtrmastr::domain::states::SoldBy;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mut made = Vec::new();
    for raw_name in ["Oat Milk - (1 qt)", "Milk, Oat - (1 qt)"] {
        let normalized = normalize(raw_name);
        let request = AliasRequest {
            grocer: Grocer::FIRST,
            normalized: &normalized,
            raw_name,
            sold_by: SoldBy::Each,
            department: None,
            product_url_path: None,
        };
        made.push(store.resolve_alias(&request).await.expect("alias"));
    }
    let overview = store.alias_overviews(Grocer::FIRST).await.expect("aliases");
    let home_of_second = overview[1].facts.home;
    // The first move is good; the second names a product that the store does not have
    // (REAS-DATA-002: the first write is rolled back).
    let result = store
        .move_aliases(&[
            Move {
                alias: made[0],
                to: home_of_second,
            },
            Move {
                alias: made[1],
                to: ProductId::new(999_999).expect("positive"),
            },
        ])
        .await;
    assert!(matches!(result, Err(StoreError::Database { .. })));
    assert_eq!(
        store.alias_overviews(Grocer::FIRST).await.expect("aliases"),
        overview
    );
}

/// A made-up Seamless receipt in the form that the parser reads.
fn seamless_mail(message_id: &str, restaurant: &str, dishes: &str, subtotal: &str) -> RawMail {
    // Each mail has an order number of its own: the last character of its message id.
    let number = message_id.chars().last().unwrap_or('0');
    RawMail {
        bytes: format!(
            "From: Seamless <orders@eat.seamless.com>\r\nTo: pat.example@example.com\r\n\
             Subject: Thanks for your {restaurant} order\r\n\
             Date: Fri, 6 Mar 2026 19:05:00 -0500\r\nMessage-ID: <{message_id}@mail.example>\r\n\
             Authentication-Results: mx.google.com; dkim=pass header.i=@eat.seamless.com\r\n\
             Content-Type: text/html; charset=utf-8\r\n\r\n\
             <html><body><div>Deliver to 123 Imaginary Street Apt 4B</div>\
             <div>{restaurant}</div><div>Total: $30.00</div>\
             <div>Ordered: Mar 5, 2026 7:01:02pm</div>\
             <div>Order number: #1234567{number}-7654321</div>\
             <table>{dishes}<tr><td>Items subtotal</td><td>{subtotal}</td></tr>\
             <tr><td>Tip</td><td>$2.00</td></tr></table></body></html>"
        )
        .into_bytes(),
    }
}

#[tokio::test]
async fn a_seamless_receipt_becomes_an_order_with_its_dishes_and_is_parsed_again_when_partial() {
    let pool = fresh().await;
    use qrtrmastr::adapters::receipts::seamless::MealParsers;
    use qrtrmastr::application::meals::ParseMeals;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let good = "<tr><td>1</td><td>Dan Dan Noodles</td><td>$14.50</td></tr>\
                <tr><td>2</td><td>Dumplings \u{2022} Chili oil</td><td>$13.00</td></tr>";
    let mails = Mails(vec![
        seamless_mail("m1", "Example Noodle Bar", good, "$27.50"),
        // The dishes of this receipt do not sum to its subtotal.
        seamless_mail("m2", "Example Diner", good, "$30.00"),
        // A page that the parser does not know.
        RawMail {
            bytes: b"From: Seamless <orders@eat.seamless.com>\r\n\
                Subject: Thanks for your Example Cafe order\r\n\
                Date: Fri, 6 Mar 2026 19:05:00 -0500\r\nMessage-ID: <m3@mail.example>\r\n\
                Content-Type: text/html; charset=utf-8\r\n\r\n<p>Your order is on its way</p>"
                .to_vec(),
        },
    ]);
    let report = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    assert_eq!(report.inserted, 3);
    let meals = ParseMeals::new(store.clone(), MealParsers);
    // Before the first attempt, a run without the mail: the three receipts were never read,
    // and nothing is written for them.
    let before = meals
        .run(Platform::Seamless, &ReceivedPages::default())
        .await
        .expect("meals before");
    assert_eq!(
        (
            before.pending,
            before.not_in_this_run,
            before.never_read,
            before.attempts()
        ),
        (3, 3, 3, 0)
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 0);
    let first = meals
        .run(Platform::Seamless, &report.pages)
        .await
        .expect("meals");
    assert_eq!(
        (
            first.pending,
            first.parsed,
            first.partial,
            first.failed,
            first.unsupported
        ),
        (3, 1, 1, 0, 1)
    );

    let orders: Vec<(String, String, String, bool, Option<String>, String)> = sqlx::query_as(
        "select platform, restaurant_name, ordered_on, reconciled, order_ref, parser_name \
         from restaurant_orders order by restaurant_name",
    )
    .fetch_all(&pool)
    .await
    .expect("orders");
    let order_ref = |number: &str| Some(format!("1234567{number}-7654321"));
    assert_eq!(
        orders,
        [
            (
                "seamless".to_owned(),
                "Example Diner".to_owned(),
                "2026-03-05".to_owned(),
                false,
                order_ref("2"),
                "seamless_receipt".to_owned()
            ),
            (
                "seamless".to_owned(),
                "Example Noodle Bar".to_owned(),
                "2026-03-05".to_owned(),
                true,
                order_ref("1"),
                "seamless_receipt".to_owned()
            ),
        ]
    );
    let dishes: Vec<(i32, String, Option<String>, i64, i64)> = sqlx::query_as(
        "select l.line_no, l.dish_name, l.detail, l.quantity_thousandths, l.price_cents \
         from restaurant_order_lines l join restaurant_orders o on o.id = l.order_id \
         where o.restaurant_name = 'Example Noodle Bar' order by l.line_no",
    )
    .fetch_all(&pool)
    .await
    .expect("dishes");
    assert_eq!(
        dishes,
        [
            (1, "Dan Dan Noodles".to_owned(), None, 1000, 1450),
            (
                2,
                "Dumplings".to_owned(),
                Some("Chili oil".to_owned()),
                2000,
                1300
            ),
        ]
    );
    // No text of the mail is stored beside what the parser read.
    assert_eq!(count(&pool, COLUMNS_FOR_MAIL_TEXT).await, 0);
    let states: Vec<(String,)> =
        sqlx::query_as("select parse_state from raw_messages order by message_key")
            .fetch_all(&pool)
            .await
            .expect("states");
    let states: Vec<&str> = states.iter().map(|(state,)| state.as_str()).collect();
    assert_eq!(states, ["parsed", "partial", "unsupported"]);

    // A second run with the same mail: the parsed receipt waits no more; the two others get
    // a new attempt, and each order is there one time.
    let again = meals
        .run(Platform::Seamless, &report.pages)
        .await
        .expect("meals again");
    assert_eq!(
        (
            again.pending,
            again.parsed,
            again.partial,
            again.unsupported
        ),
        (2, 0, 1, 1)
    );
    assert_eq!(
        count(&pool, "select count(*) from restaurant_orders").await,
        2
    );
    assert_eq!(
        count(&pool, "select count(*) from restaurant_order_lines").await,
        4
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 5);
    // A run without the mail writes nothing.
    let none = meals
        .run(Platform::Seamless, &ReceivedPages::default())
        .await
        .expect("meals without pages");
    // The two had an attempt: they wait, and they are not among the receipts never read.
    assert_eq!(
        (none.pending, none.not_in_this_run, none.never_read),
        (2, 2, 0)
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 5);
}

#[tokio::test]
async fn an_unsorted_mail_with_an_order_is_read_and_a_second_mail_of_an_order_writes_no_second_order()
 {
    let pool = fresh().await;
    use qrtrmastr::adapters::receipts::seamless::MealParsers;
    use qrtrmastr::application::meals::ParseMeals;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let dish = "<tr><td>1</td><td>Dan Dan Noodles</td><td>$14.50</td></tr>";
    // A mail with a subject that no rule knows: its kind is `unknown`.
    let unsorted = |message_id: &str, number: &str, body: &str| RawMail {
        bytes: format!(
            "From: Seamless <orders@eat.seamless.com>\r\nSubject: Your order is on the way\r\n\
             Date: Fri, 6 Mar 2026 19:05:00 -0500\r\nMessage-ID: <{message_id}@mail.example>\r\n\
             Content-Type: text/html; charset=utf-8\r\n\r\n\
             <html><body><span>Your delivery order from <b>Example Noodle Bar</b> is being \
             prepared.</span><div>Order placed Mar 5, 2026 7:01:02pm #1234567{number}-7654321</div>\
             {body}</body></html>"
        )
        .into_bytes(),
    };
    let order = format!("<table>{dish}<tr><td>Items subtotal</td><td>$14.50</td></tr></table>");
    let mails = Mails(vec![
        // The confirmation of order 1, and then its receipt.
        unsorted("u1", "1", &order),
        seamless_mail("r1", "Example Noodle Bar", dish, "$14.50"),
        // The confirmation of order 3, which has no receipt.
        unsorted("u3", "3", &order),
        // An unsorted mail that is no order.
        unsorted("u4", "4", "<p>Your driver is near</p>"),
    ]);
    let report = ImportMail::new(mails, reader(), store.clone())
        .keeping_unsorted_pages_of(&[Platform::Seamless])
        .run()
        .await
        .expect("import");
    assert_eq!(report.inserted, 4);
    let meals = ParseMeals::new(store.clone(), MealParsers);
    let first = meals
        .run(Platform::Seamless, &report.pages)
        .await
        .expect("meals");
    // Three mails hold an order and are read; the fourth is left as it is.
    assert_eq!(
        (
            first.pending,
            first.parsed,
            first.second_mails,
            first.left_for_later
        ),
        (4, 3, 1, 1),
        "{first:?}"
    );
    let orders: Vec<(String, String)> = sqlx::query_as(
        "select order_ref, restaurant_name from restaurant_orders order by order_ref",
    )
    .fetch_all(&pool)
    .await
    .expect("orders");
    assert_eq!(
        orders,
        [
            (
                "12345671-7654321".to_owned(),
                "Example Noodle Bar".to_owned()
            ),
            (
                "12345673-7654321".to_owned(),
                "Example Noodle Bar".to_owned()
            ),
        ]
    );
    // One order number is one order with its dishes one time.
    assert_eq!(
        count(&pool, "select count(*) from restaurant_order_lines").await,
        2
    );
    // The mail that is no order has no attempt and keeps its state.
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 3);
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where parse_state = 'fetched'"
        )
        .await,
        1
    );
    // Without the pages of the unsorted mails, the import keeps none of them and the step
    // leaves the one that waits.
    let later = meals
        .run(Platform::Seamless, &ReceivedPages::default())
        .await
        .expect("meals later");
    assert_eq!(
        (later.pending, later.left_for_later, later.never_read),
        (1, 1, 0)
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 3);
}

/// A made-up Square receipt of a shop.
fn square_mail(message_id: &str, shop: &str, item: &str) -> RawMail {
    RawMail {
        bytes: format!(
            "From: {shop} via Square <receipts@messaging.squareup.com>\r\n\
             Subject: Receipt from {shop}\r\n\
             Date: Sat, 14 Mar 2026 09:06:00 -0400\r\nMessage-ID: <{message_id}@mail.example>\r\n\
             Content-Type: text/html; charset=utf-8\r\n\r\n\
             <html><body><div>Receipt for $8.50 at {shop} on Mar 14 2026 at 9:05 AM.</div>\
             <table><tr><td>{item}</td><td>$5.50</td></tr>\
             <tr><td>Tip</td><td>$3.00</td></tr><tr><td>Total</td><td>$8.50</td></tr></table>\
             </body></html>"
        )
        .into_bytes(),
    }
}

#[tokio::test]
async fn a_square_receipt_is_stored_only_for_a_shop_that_the_user_named_as_food() {
    let pool = fresh().await;
    use qrtrmastr::adapters::receipts::seamless::MealParsers;
    use qrtrmastr::application::meals::ParseMeals;
    use qrtrmastr::application::ports::ShopChoices;
    use qrtrmastr::domain::meal::MealName;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let bakery = MealName::parse("Example Bakery").expect("name");
    let clinic = MealName::parse("Example Family Clinic").expect("name");
    let mails = Mails(vec![
        square_mail("q1", "Example Bakery", "Latte"),
        square_mail("q2", "Example Family Clinic", "Co Payment"),
    ]);
    let report = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    assert_eq!(report.inserted, 2);
    let meals = ParseMeals::new(store.clone(), MealParsers);

    // No choice yet: nothing is stored, no attempt is written, and the two shops wait.
    let first = meals
        .run(Platform::Square, &report.pages)
        .await
        .expect("first run");
    assert_eq!(
        (first.pending, first.waiting_for_a_choice, first.attempts()),
        (2, 2, 0),
        "{first:?}"
    );
    assert_eq!(
        count(&pool, "select count(*) from restaurant_orders").await,
        0
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 0);
    let known = store.known_shops(Platform::Square).await.expect("shops");
    assert_eq!(known.waiting, [bakery.clone(), clinic.clone()]);
    assert_eq!((known.food.len(), known.no_food), (0, 0));

    // The user answers. The name of the shop without food leaves the store.
    store
        .choose(Platform::Square, &bakery, true)
        .await
        .expect("food");
    store
        .choose(Platform::Square, &clinic, false)
        .await
        .expect("no food");
    let known = store.known_shops(Platform::Square).await.expect("shops");
    assert_eq!(known.food, std::slice::from_ref(&bakery));
    assert_eq!((known.waiting.len(), known.no_food), (0, 1));
    assert_eq!(
        count(
            &pool,
            "select count(*) from shop_choices where name like '%clinic%'"
        )
        .await,
        0
    );
    // The positive control of that count: the bakery is there by name.
    assert_eq!(
        count(
            &pool,
            "select count(*) from shop_choices where name like '%bakery%'"
        )
        .await,
        1
    );

    // The mail is read again: the bakery gives an order, the clinic gives none.
    let second = meals
        .run(Platform::Square, &report.pages)
        .await
        .expect("second run");
    assert_eq!(
        (
            second.parsed,
            second.no_food,
            second.unsupported,
            second.waiting_for_a_choice
        ),
        (1, 1, 1, 0),
        "{second:?}"
    );
    let orders: Vec<(String, String)> = sqlx::query_as(
        "select o.restaurant_name, l.dish_name from restaurant_orders o \
         join restaurant_order_lines l on l.order_id = o.id",
    )
    .fetch_all(&pool)
    .await
    .expect("orders");
    assert_eq!(orders, [("Example Bakery".to_owned(), "Latte".to_owned())]);
    // No text of the receipt of the clinic is in a table of the orders or of the attempts.
    assert_eq!(
        count(
            &pool,
            "select count(*) from restaurant_order_lines where dish_name like '%payment%'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from parse_attempts where error like '%clinic%'"
        )
        .await,
        0
    );
    // A shop is known again in other letters of its name.
    assert_eq!(
        store
            .choice_of(
                Platform::Square,
                &MealName::parse("EXAMPLE FAMILY CLINIC").expect("name")
            )
            .await
            .expect("choice"),
        qrtrmastr::application::ports::ShopChoice::NoFood
    );

    // The user changes the answer for the bakery: its order and its name go.
    let changed = store
        .choose(Platform::Square, &bakery, false)
        .await
        .expect("no food after all");
    assert_eq!((changed.was_known, changed.orders_removed), (true, 1));
    // A name with another spelling is a shop that the store has not seen: nothing goes.
    let other = store
        .choose(
            Platform::Square,
            &MealName::parse("Example Bakery Inc.").expect("name"),
            false,
        )
        .await
        .expect("another spelling");
    assert_eq!((other.was_known, other.orders_removed), (false, 0));
    // The time when the store saw a shop without food is not kept.
    assert_eq!(
        count(
            &pool,
            "select count(*) from shop_choices where food is false and first_seen <> '1970-01-01T00:00:00.000000Z'"
        )
        .await,
        0
    );
    // The message of the removed order waits again, so that a later "food" reads it.
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where parse_state = 'parsed'"
        )
        .await,
        0
    );
    store
        .choose(Platform::Square, &bakery, true)
        .await
        .expect("food again");
    let third = meals
        .run(Platform::Square, &report.pages)
        .await
        .expect("third run");
    assert_eq!(third.parsed, 1, "{third:?}");
    assert_eq!(
        count(&pool, "select count(*) from restaurant_orders").await,
        1
    );
    store
        .choose(Platform::Square, &bakery, false)
        .await
        .expect("no food at the end");
    assert_eq!(
        count(&pool, "select count(*) from restaurant_orders").await,
        0
    );
    assert_eq!(
        count(&pool, "select count(*) from restaurant_order_lines").await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from shop_choices where name is not null"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn the_dishes_of_the_stored_orders_are_counted_with_their_options() {
    let pool = fresh().await;
    use qrtrmastr::adapters::receipts::seamless::MealParsers;
    use qrtrmastr::application::eaten::{EatenOptions, WhatWeEat};
    use qrtrmastr::application::meals::ParseMeals;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let pizza = |options: &str| {
        format!(
            "<tr><td>1</td><td>12. Margherita Pizza \u{2022} {options}</td><td>$27.50</td></tr>"
        )
    };
    let soda = "<tr><td>2</td><td>Canned Soda</td><td>$3.00</td></tr>";
    let mails = Mails(vec![
        seamless_mail(
            "e1",
            "Example Pizzeria",
            &pizza("Large (+ $5.00) \u{2022} Pepperoni"),
            "$27.50",
        ),
        seamless_mail(
            "e2",
            "Example Pizzeria",
            &pizza("Pepperoni (Whole Pizza)"),
            "$27.50",
        ),
        seamless_mail(
            "e3",
            "Example Diner",
            &format!("{}{soda}", pizza("Pepperoni")),
            "$30.50",
        ),
    ]);
    let report = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    let meals = ParseMeals::new(store.clone(), MealParsers)
        .run(Platform::Seamless, &report.pages)
        .await
        .expect("meals");
    assert_eq!(meals.parsed, 3, "{meals:?}");

    let eaten = WhatWeEat::new(store.clone())
        .report(EatenOptions {
            top: 10,
            drinks: false,
        })
        .await
        .expect("report");
    // Two dishes in the store; the soda is a drink and is left out.
    assert_eq!(
        (eaten.all_dishes, eaten.drinks_left_out, eaten.dishes.len()),
        (2, 1, 1)
    );
    let dish = &eaten.dishes[0];
    assert_eq!(dish.name, "Margherita Pizza");
    assert_eq!((dish.orders, dish.places), (3, 2));
    let usually: Vec<&str> = dish.usually.iter().map(|o| o.text.as_str()).collect();
    assert_eq!(usually, ["Pepperoni"]);
    let sometimes: Vec<&str> = dish.sometimes.iter().map(|o| o.text.as_str()).collect();
    assert_eq!(sometimes, ["Large"]);
    assert_eq!(
        dish.price_of_one.map(|p| p.as_decimal().to_string()),
        Some("27.50".to_owned())
    );
    // With the drinks, the soda is listed, and one of it is half the price of the line.
    let with_drinks = WhatWeEat::new(store)
        .report(EatenOptions {
            top: 10,
            drinks: true,
        })
        .await
        .expect("report with drinks");
    assert_eq!(with_drinks.dishes.len(), 2);
    let soda = &with_drinks.dishes[1];
    assert!(soda.drink);
    assert_eq!(
        soda.price_of_one.map(|p| p.as_decimal().to_string()),
        Some("1.50".to_owned())
    );
}

#[tokio::test]
async fn a_home_swap_is_stored_changed_and_removed_by_its_words() {
    let pool = fresh().await;
    use qrtrmastr::application::ports::HomeSwaps;
    use qrtrmastr::domain::swap::Swap;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    assert!(store.swaps().await.expect("none").is_empty());

    let rice = Swap::new("Rice", "brown rice", false).expect("swap");
    let oil = Swap::new("coconut oil", "canola oil", true).expect("swap");
    assert!(store.put_swap(&rice).await.expect("put"));
    assert!(store.put_swap(&oil).await.expect("put"));
    assert_eq!(
        store.swaps().await.expect("two"),
        [rice.clone(), oil.clone()]
    );

    // The same words again: the swap is changed, and it keeps its place.
    let other = Swap::new("rice", "cauliflower rice", true).expect("swap");
    assert!(!store.put_swap(&other).await.expect("put again"));
    assert_eq!(store.swaps().await.expect("two"), [other, oil.clone()]);

    // Removed by its words, in other capitals and spaces; a second time there is none.
    assert!(store.remove_swap("  RICE ").await.expect("remove"));
    assert!(!store.remove_swap("rice").await.expect("remove again"));
    assert_eq!(store.swaps().await.expect("one"), [oil]);
    // A text with the signs of SQL is a text.
    let hostile = Swap::new("x'); drop table home_swaps; --", "y", false).expect("swap");
    assert!(store.put_swap(&hostile).await.expect("put"));
    assert_eq!(store.swaps().await.expect("two").len(), 2);
}

#[tokio::test]
async fn a_basket_names_the_product_that_the_stored_orders_have_and_the_swap_of_the_store() {
    let pool = fresh().await;
    use qrtrmastr::application::basket::FillBasket;
    use qrtrmastr::application::ports::HomeSwaps;
    use qrtrmastr::domain::recipe::{Ingredient, Recipe, RecipeBook};
    use qrtrmastr::domain::swap::Swap;

    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mails = Mails(vec![
        receipt_mail("12345678901", "Tuesday, March 3, 2026", "r1"),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "r2"),
    ]);
    let imported = ImportMail::new(mails, reader(), store.clone())
        .run()
        .await
        .expect("import");
    ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    let rice = Swap::new("rice", "brown rice", false).expect("swap");
    store.put_swap(&rice).await.expect("put");

    // The program has no recipe of its own: the test makes the one that it fills a basket for.
    let ingredient = |item: &str, amount: &str| Ingredient {
        part: None,
        item: item.to_owned(),
        amount: amount.to_owned(),
        detail: None,
        optional: false,
    };
    // The list of what the household buys counts the two orders, and each product one time.
    let bought = qrtrmastr::application::basket::WhatWeBuy::new(store.clone())
        .list()
        .await
        .expect("the list");
    assert_eq!(bought.orders, 2);
    let eggs_bought = bought
        .products
        .iter()
        .filter(|product| product.name == "Organic Large Brown Eggs")
        .collect::<Vec<_>>();
    assert_eq!(eggs_bought.len(), 1);
    assert_eq!(
        (eggs_bought[0].orders, eggs_bought[0].last),
        (2, jiff::civil::date(2026, 3, 10))
    );

    let book = RecipeBook::new(vec![Recipe {
        name: "Shrimp fried rice".to_owned(),
        dishes: vec!["Fried Rice".to_owned()],
        makes: "serves 4".to_owned(),
        source: "kitchen.example.com".to_owned(),
        title: "Shrimp Fried Rice".to_owned(),
        url: "https://kitchen.example.com/shrimp-fried-rice".to_owned(),
        read_on: jiff::civil::date(2026, 3, 1),
        note: None,
        uses: Vec::new(),
        ingredients: vec![
            ingredient("jasmine rice", "2 cups, uncooked"),
            ingredient("eggs", "2, beaten"),
            ingredient("shrimp", "12 ounces, peeled and deveined"),
            ingredient("onion", "1 medium, diced"),
            ingredient("scallion", "1, chopped"),
        ],
    }])
    .expect("a book");
    let chosen = [book.named("Shrimp fried rice").expect("a recipe")];
    let baskets = FillBasket::new(store)
        .baskets(&chosen, &book)
        .await
        .expect("baskets");
    let [basket] = baskets.as_slice() else {
        panic!("one dish, one basket: {baskets:?}");
    };
    let line = |want: &str| basket.to_buy.iter().find(|line| line.want == want);

    // The eggs are on the two orders; the product has the name and the date of the later one.
    let eggs = line("eggs").and_then(|l| l.bought.as_ref()).expect("eggs");
    assert_eq!(eggs.name, "Organic Large Brown Eggs");
    assert_eq!(eggs.shown, "Organic Large Brown Eggs - (12 Count)");
    assert_eq!(
        (eggs.last, eggs.orders),
        (jiff::civil::date(2026, 3, 10), 2)
    );
    // The cost at home has the price that the later receipt charged for the eggs, and no
    // other: no other thing of the dish has a product. No restaurant order is stored.
    assert_eq!(basket.at_home.priced, 1);
    assert_eq!(basket.at_home.sum, eggs.price);
    assert!(!eggs.price.is_negative() && eggs.price != qrtrmastr::domain::money::Money::ZERO);
    assert!(basket.at_home.things > 1 && basket.ordered.is_none());
    // The receipt has no shrimp: the thing is in plain words.
    assert_eq!(line("shrimp").map(|l| l.bought.is_none()), Some(true));
    // The swap of the store is applied, and the basket keeps what the recipe says.
    let brown = line("brown rice").expect("the swap");
    assert!(
        brown
            .recipe_says
            .as_deref()
            .is_some_and(|s| s.ends_with("rice"))
    );
    assert!(line("jasmine rice").is_none() && line("cooked rice").is_none());
}

// ---- A recipe from a page (ADR 0036).

/// A double for the recipe pages of the web: it reads the made-up page of the fixtures for
/// each address, with no connection, and counts how often it was asked.
struct OnePage(std::sync::atomic::AtomicUsize);

impl qrtrmastr::application::ports::RecipePages for OnePage {
    async fn recipe(
        &self,
        _address: &qrtrmastr::domain::recipe_page::PageAddress,
    ) -> Result<qrtrmastr::domain::recipe_page::PageRecipe, qrtrmastr::application::ports::PageError>
    {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        qrtrmastr::adapters::recipe_page::recipe_from_page(include_bytes!(
            "fixtures/synthetic/pages/fried-rice.html"
        ))
    }
}

#[tokio::test]
async fn a_recipe_of_a_page_is_kept_for_a_dish_read_back_and_corrected() {
    use qrtrmastr::application::recipe_kept::Recipes;
    use qrtrmastr::domain::recipe_page::ItemName;

    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let recipes = Recipes::new(OnePage(std::sync::atomic::AtomicUsize::new(0)), store);
    let day = jiff::civil::date(2026, 12, 3);

    assert!(recipes.kept("Fried Rice").await.expect("none").is_none());
    let (address, recipe) = recipes
        .read(" https://kitchen.example.com/fried-rice ")
        .await
        .expect("the page");
    let (kept, first) = recipes
        .keep("Fried Rice", address, recipe, day)
        .await
        .expect("kept");
    assert!(first);
    // Read back, it is the recipe that was kept.
    let stored = recipes
        .kept("Fried Rice")
        .await
        .expect("read")
        .expect("a recipe");
    assert_eq!(stored, kept);
    assert_eq!(stored.title, "Weeknight Fried Rice");
    assert_eq!(
        stored.address.as_str(),
        "https://kitchen.example.com/fried-rice"
    );
    assert_eq!(stored.read_on, day);
    assert_eq!(stored.lines.len(), 6);

    // The item of the fifth line, by hand.
    let corrected = recipes
        .correct("Fried Rice", 5, "  Jasmine  RICE ")
        .await
        .expect("corrected");
    let fifth = corrected.lines.get(4).expect("the fifth line");
    assert_eq!(fifth.text, "2 cups cold cooked white rice");
    assert_eq!(
        fifth.item.as_ref().map(ItemName::as_str),
        Some("jasmine rice")
    );
    assert!(fifth.corrected);
}

/// A kept recipe with the lines given, for a dish, from a made-up address.
fn kept_recipe(
    dish: &str,
    title: &str,
    lines: &[&str],
) -> qrtrmastr::domain::recipe_page::KeptRecipe {
    use qrtrmastr::domain::recipe_page::{
        DishName, IngredientLine, KeptRecipe, PageAddress, PageRecipe,
    };
    KeptRecipe::of_page(
        DishName::parse(dish).expect("a dish"),
        PageAddress::parse("https://kitchen.example.com/recipe").expect("an address"),
        PageRecipe {
            title: title.to_owned(),
            makes: None,
            lines: lines
                .iter()
                .map(|line| IngredientLine::of((*line).to_owned()))
                .collect(),
        },
        jiff::civil::date(2026, 12, 3),
    )
    .expect("a kept recipe")
}

#[tokio::test]
async fn a_dish_has_one_kept_recipe_and_a_new_one_takes_the_place_of_the_old_with_its_lines() {
    use qrtrmastr::application::ports::KeptRecipes;
    use qrtrmastr::domain::recipe_page::{DishName, ItemName};

    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let dish = |name: &str| DishName::parse(name).expect("a dish");
    assert!(store.all_kept().await.expect("none").is_empty());
    assert!(store.kept(&dish("Soup")).await.expect("none").is_none());

    let soup = kept_recipe("Soup", "Onion Soup", &["2 onions", "1 quart stock", "Salt"]);
    let stew = kept_recipe("A Stew", "Beef Stew", &["1 pound beef"]);
    assert!(store.keep(&soup).await.expect("kept"));
    assert!(store.keep(&stew).await.expect("kept"));
    // Each, in the order of the names of the dishes; the names are two dishes.
    assert_eq!(
        store.all_kept().await.expect("two"),
        [stew.clone(), soup.clone()]
    );
    assert_eq!(store.kept(&dish("Soup")).await.expect("read"), Some(soup));
    assert_eq!(
        (
            count(&pool, "select count(*) from kept_recipes").await,
            count(&pool, "select count(*) from kept_recipe_lines").await
        ),
        (2, 4)
    );

    // A corrected item, then a new recipe for the dish: the old lines and the corrected
    // item go, and the other dish is as it was.
    let item = ItemName::parse("yellow onions").expect("an item");
    assert!(
        store
            .correct_item(&dish("Soup"), 1, Some(&item))
            .await
            .expect("corrected")
    );
    let leek = kept_recipe("Soup", "Leek Soup", &["3 leeks"]);
    assert!(!store.keep(&leek).await.expect("kept again"));
    assert_eq!(store.kept(&dish("Soup")).await.expect("read"), Some(leek));
    assert_eq!(store.kept(&dish("A Stew")).await.expect("read"), Some(stew));
    assert_eq!(
        (
            count(&pool, "select count(*) from kept_recipes").await,
            count(&pool, "select count(*) from kept_recipe_lines").await
        ),
        (2, 2)
    );

    // A text with the signs of SQL is a text: a dish, a title and a line.
    let hostile = kept_recipe(
        "x'); drop table kept_recipes; --",
        "t\"; delete from kept_recipe_lines; --",
        &["1 cup '); drop table kept_recipe_lines; --"],
    );
    assert!(store.keep(&hostile).await.expect("kept"));
    assert_eq!(
        store.kept(&hostile.dish).await.expect("read"),
        Some(hostile)
    );
    assert_eq!(count(&pool, "select count(*) from kept_recipes").await, 3);
}

#[tokio::test]
async fn an_item_is_corrected_on_one_line_of_one_dish_and_not_where_there_is_no_line() {
    use qrtrmastr::application::ports::KeptRecipes;
    use qrtrmastr::domain::recipe_page::{DishName, ItemName};

    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let dish = |name: &str| DishName::parse(name).expect("a dish");
    store
        .keep(&kept_recipe(
            "Soup",
            "Onion Soup",
            &["2 onions", "1 quart stock"],
        ))
        .await
        .expect("kept");
    store
        .keep(&kept_recipe(
            "Stew",
            "Beef Stew",
            &["2 onions", "1 pound beef"],
        ))
        .await
        .expect("kept");
    let item = ItemName::parse("leeks").expect("an item");

    // No such line, and no such dish: nothing changes.
    for (name, line_no) in [("Soup", 0), ("Soup", 3), ("Soup", usize::MAX), ("Broth", 1)] {
        assert!(
            !store
                .correct_item(&dish(name), line_no, Some(&item))
                .await
                .expect("no line"),
            "{name} {line_no}"
        );
    }
    let (corrected,): (i64,) =
        sqlx::query_as("select count(*) from kept_recipe_lines where corrected = 1")
            .fetch_one(&pool)
            .await
            .expect("count");
    assert_eq!(corrected, 0);

    // The first and the last line of one dish; the same line of the other dish stays.
    assert!(
        store
            .correct_item(&dish("Soup"), 1, Some(&item))
            .await
            .expect("corrected")
    );
    assert!(
        store
            .correct_item(&dish("Soup"), 2, None)
            .await
            .expect("corrected")
    );
    let soup = store
        .kept(&dish("Soup"))
        .await
        .expect("read")
        .expect("a recipe");
    let lines: Vec<(Option<&str>, bool)> = soup
        .lines
        .iter()
        .map(|line| (line.item.as_ref().map(ItemName::as_str), line.corrected))
        .collect();
    assert_eq!(lines, vec![(Some("leeks"), true), (None, true)]);
    let stew = store
        .kept(&dish("Stew"))
        .await
        .expect("read")
        .expect("a recipe");
    assert!(stew.lines.iter().all(|line| !line.corrected));
    assert_eq!(
        stew.lines
            .first()
            .and_then(|line| line.item.as_ref())
            .map(ItemName::as_str),
        Some("onions")
    );
    // Each line has the version of the rule that read it.
    let versions: Vec<(i64,)> =
        sqlx::query_as("select distinct item_rule_version from kept_recipe_lines")
            .fetch_all(&pool)
            .await
            .expect("versions");
    assert_eq!(
        versions,
        vec![(i64::from(qrtrmastr::domain::recipe_page::ITEM_RULE_VERSION),)]
    );
}

#[tokio::test]
async fn a_kept_recipe_whose_line_cannot_be_stored_leaves_the_recipe_of_before() {
    use qrtrmastr::application::ports::KeptRecipes;

    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let before = kept_recipe("Soup", "Onion Soup", &["2 onions", "1 quart stock"]);
    store.keep(&before).await.expect("kept");
    // The store refuses one line by a trigger of the test, so that the second line of a
    // new recipe fails after its recipe and its first line were written
    // (REAS-DATA-002: the first writes are rolled back).
    sqlx::query(
        "create trigger refuse_a_line before insert on kept_recipe_lines \
         when new.line_text = 'refused by the test' \
         begin select raise(abort, 'refused'); end",
    )
    .execute(&pool)
    .await
    .expect("a trigger");
    let new = kept_recipe(
        "Soup",
        "Leek Soup",
        &["3 leeks", "refused by the test", "Salt"],
    );
    let result = store.keep(&new).await;
    assert!(
        matches!(result, Err(StoreError::Database { .. })),
        "{result:?}"
    );
    // The recipe of before is there with its lines, and nothing of the new one.
    assert_eq!(store.kept(&before.dish).await.expect("read"), Some(before));
    assert_eq!(
        (
            count(&pool, "select count(*) from kept_recipes").await,
            count(&pool, "select count(*) from kept_recipe_lines").await
        ),
        (1, 2)
    );
    // A positive control: without the refused line the same recipe is stored.
    let good = kept_recipe("Soup", "Leek Soup", &["3 leeks", "Salt"]);
    assert!(!store.keep(&good).await.expect("kept"));
    assert_eq!(store.kept(&good.dish).await.expect("read"), Some(good));
}

#[tokio::test]
async fn a_stored_recipe_that_the_domain_refuses_is_an_invalid_row_with_its_table_and_number() {
    use qrtrmastr::application::ports::KeptRecipes;

    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let soup = kept_recipe("Soup", "Onion Soup", &["2 onions"]);
    for change in [
        "update kept_recipes set address = 'http://127.0.0.1/recipe'",
        "update kept_recipes set title = ''",
        "update kept_recipes set read_on = 'tomorrow'",
        "update kept_recipes set dish_name = '---'",
        "update kept_recipe_lines set item = '123'",
        "update kept_recipe_lines set line_text = ' '",
        "delete from kept_recipe_lines",
    ] {
        store.keep(&soup).await.expect("kept");
        let (id,): (i64,) = sqlx::query_as("select id from kept_recipes")
            .fetch_one(&pool)
            .await
            .expect("id");
        sqlx::query(sqlx::AssertSqlSafe(change))
            .execute(&pool)
            .await
            .expect("the change");
        let result = store.all_kept().await;
        assert!(
            matches!(&result, Err(StoreError::InvalidRow { table: "kept_recipes", id: row, .. }) if *row == id),
            "{change}: {result:?}"
        );
        sqlx::query("delete from kept_recipes")
            .execute(&pool)
            .await
            .expect("clean");
    }
    // The lines of a recipe go with it: the foreign key removes them.
    store.keep(&soup).await.expect("kept");
    sqlx::query("delete from kept_recipes")
        .execute(&pool)
        .await
        .expect("clean");
    assert_eq!(
        count(&pool, "select count(*) from kept_recipe_lines").await,
        0
    );
}

// ---------------------------------------------------------------------------------------------
// The question "Why?" for a product that is left out of the next order (ADR 0038).
// ---------------------------------------------------------------------------------------------

use qrtrmastr::application::ports::{LeaveOuts, NewLeaveOutEvent};
use qrtrmastr::domain::ids::ProductId;
use qrtrmastr::domain::leave_out::{Answer, DaysAway, Happened, Standing, standing_answer};
use qrtrmastr::domain::states::LeaveOutReason;

/// A product of the synthetic fixtures, put in the store with no order.
async fn a_product(pool: &SqlitePool, name: &str) -> ProductId {
    let (id,): (i64,) = sqlx::query_as(
        "insert into products (display_name, size_text, sold_by, created_at) \
         values (?1, '1/2 gallon', 'each', 't') returning id",
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("a product");
    ProductId::new(id).expect("a positive id")
}

fn at_the_tick(product: ProductId, happened: Happened, day: i8) -> NewLeaveOutEvent {
    NewLeaveOutEvent {
        product,
        happened,
        on: jiff::civil::date(2026, 12, day),
    }
}

#[tokio::test]
async fn a_tick_off_and_its_reason_are_stored_and_read_back_in_their_order() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let milk = a_product(&pool, "Milk, Carton").await;

    let off = store
        .record_leave_out(&at_the_tick(milk, Happened::TickOff, 10))
        .await
        .expect("the tick off");
    let why = store
        .record_leave_out(&at_the_tick(
            milk,
            Happened::Reason(LeaveOutReason::StillHaveIt),
            10,
        ))
        .await
        .expect("the reason");

    let events = store
        .open_leave_outs(Grocer::FIRST)
        .await
        .expect("the events");
    assert_eq!(events.len(), 2);
    assert_eq!((events[0].id, events[0].happened), (off, Happened::TickOff));
    assert_eq!(
        (events[1].id, events[1].happened),
        (why, Happened::Reason(LeaveOutReason::StillHaveIt))
    );
    assert!(events.iter().all(|e| e.standing == Standing::Stands));
    assert_eq!(
        standing_answer(&events, milk),
        Some(Answer::Reason(LeaveOutReason::StillHaveIt))
    );
}

#[tokio::test]
async fn the_days_away_are_stored_and_found_for_a_day_that_they_hold() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let days = DaysAway::new(
        jiff::civil::date(2026, 12, 20),
        Some(jiff::civil::date(2027, 1, 2)),
    )
    .expect("days");

    let id = store.record_days_away(&days).await.expect("stored");

    let found = store
        .days_away_on(jiff::civil::date(2026, 12, 25))
        .await
        .expect("read")
        .expect("the household is away");
    assert_eq!((found.id, found.days), (id, days));
    assert_eq!(
        store
            .days_away_on(jiff::civil::date(2027, 1, 3))
            .await
            .expect("read"),
        None
    );
}

#[tokio::test]
async fn a_tick_that_is_put_back_keeps_each_event_and_marks_the_earlier_ones_of_that_product() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let milk = a_product(&pool, "Milk, Carton").await;
    let eggs = a_product(&pool, "Eggs, Large").await;

    for happened in [
        Happened::TickOff,
        Happened::Reason(LeaveOutReason::StillHaveIt),
        Happened::Reason(LeaveOutReason::NotThisTime),
    ] {
        store
            .record_leave_out(&at_the_tick(milk, happened, 10))
            .await
            .expect("an event of milk");
    }
    store
        .record_leave_out(&at_the_tick(
            eggs,
            Happened::Reason(LeaveOutReason::Away),
            10,
        ))
        .await
        .expect("an event of eggs");
    store
        .record_leave_out(&at_the_tick(milk, Happened::TickBack, 10))
        .await
        .expect("the tick back");

    // No event is deleted (R6): the four of milk and the one of eggs.
    let events = store
        .open_leave_outs(Grocer::FIRST)
        .await
        .expect("the events");
    assert_eq!(events.len(), 5);
    let of_milk: Vec<_> = events.iter().filter(|e| e.product == milk).collect();
    assert_eq!(
        of_milk.iter().map(|e| e.standing).collect::<Vec<_>>(),
        [
            Standing::TakenBack,
            Standing::TakenBack,
            Standing::TakenBack,
            Standing::Stands
        ]
    );
    assert_eq!(of_milk[3].happened, Happened::TickBack);
    // The answer of milk is gone, and the one of eggs stands (R7).
    assert_eq!(standing_answer(&events, milk), None);
    assert_eq!(
        standing_answer(&events, eggs),
        Some(Answer::Reason(LeaveOutReason::Away))
    );
    // Each event has the time of its call.
    let without_time = count(
        &pool,
        "select count(*) from leave_out_events where happened_at = '' or happened_at is null",
    )
    .await;
    assert_eq!(without_time, 0);

    // A tick that is taken off again with no reason is "no reason given" (R5).
    store
        .record_leave_out(&at_the_tick(milk, Happened::TickOff, 11))
        .await
        .expect("the second tick off");
    let events = store
        .open_leave_outs(Grocer::FIRST)
        .await
        .expect("the events");
    assert_eq!(standing_answer(&events, milk), Some(Answer::NoReasonGiven));
}

#[tokio::test]
async fn an_event_of_before_the_latest_order_is_kept_and_is_no_event_of_the_next_order() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mails = Mails(vec![receipt_mail(
        "12345678901",
        "Tuesday, March 3, 2026",
        "r1",
    )]);
    let imported = ImportMail::new(mails.clone(), reader(), store.clone())
        .run()
        .await
        .expect("import");
    ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    let milk = a_product(&pool, "Milk, Carton").await;
    let on = |day| NewLeaveOutEvent {
        product: milk,
        happened: Happened::Reason(LeaveOutReason::StillHaveIt),
        on: jiff::civil::date(2026, 3, day),
    };

    // Answered before the order of March 3 was delivered: that order closed the answer.
    store
        .record_leave_out(&on(1))
        .await
        .expect("the old answer");
    let new = store
        .record_leave_out(&on(7))
        .await
        .expect("the new answer");

    let open = store
        .open_leave_outs(Grocer::FIRST)
        .await
        .expect("the events");
    assert_eq!(open.iter().map(|e| e.id).collect::<Vec<_>>(), [new]);

    // A tick that is put back takes back the answer of the next order and not the old one.
    store
        .record_leave_out(&NewLeaveOutEvent {
            happened: Happened::TickBack,
            ..on(8)
        })
        .await
        .expect("the tick back");
    let taken_back = count(
        &pool,
        "select count(*) from leave_out_events where taken_back_at is not null",
    )
    .await;
    assert_eq!(taken_back, 1);
    assert_eq!(
        count(&pool, "select count(*) from leave_out_events").await,
        3
    );
}

#[tokio::test]
async fn an_event_of_a_product_that_the_store_does_not_hold_is_refused() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let nothing = ProductId::new(77).expect("a positive id");

    let refused = store
        .record_leave_out(&at_the_tick(nothing, Happened::TickOff, 10))
        .await;

    assert!(
        matches!(refused, Err(StoreError::Database { .. })),
        "{refused:?}"
    );
    assert_eq!(
        count(&pool, "select count(*) from leave_out_events").await,
        0
    );
}

#[tokio::test]
async fn days_away_with_no_last_day_hold_until_the_person_is_back() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let day = |d| jiff::civil::date(2026, 12, d);
    let open = DaysAway::new(day(20), None).expect("days");
    let id = store.record_days_away(&open).await.expect("stored");
    assert_eq!(
        store
            .days_away_on(day(30))
            .await
            .expect("read")
            .map(|d| d.days),
        Some(open)
    );
    assert_eq!(store.days_away_on(day(19)).await.expect("read"), None);

    // "I'm back": the same row gets its last day, and no row is added.
    let closed = DaysAway::new(day(20), Some(day(27))).expect("days");
    assert!(store.change_days_away(id, &closed).await.expect("changed"));
    assert_eq!(
        store
            .days_away_on(day(27))
            .await
            .expect("read")
            .map(|d| (d.id, d.days)),
        Some((id, closed))
    );
    assert_eq!(store.days_away_on(day(28)).await.expect("read"), None);
    assert_eq!(count(&pool, "select count(*) from days_away").await, 1);

    // No row has the next number.
    let missing = qrtrmastr::domain::ids::DaysAwayId::new(id.get() + 1).expect("an id");
    assert!(
        !store
            .change_days_away(missing, &closed)
            .await
            .expect("no row")
    );

    // Of two trips that hold one day, the one that was stored last is found.
    let later = DaysAway::new(day(25), Some(day(26))).expect("days");
    let second = store.record_days_away(&later).await.expect("stored");
    assert_eq!(
        store
            .days_away_on(day(25))
            .await
            .expect("read")
            .map(|d| d.id),
        Some(second)
    );
}

#[tokio::test]
async fn the_next_days_away_are_the_ones_that_hold_the_day_or_start_first_after_it() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let day = |d| jiff::civil::date(2026, 12, d);
    assert_eq!(store.next_days_away(day(1)).await.expect("read"), None);

    let later = DaysAway::new(day(20), Some(day(27))).expect("days");
    let sooner = DaysAway::new(day(10), Some(day(12))).expect("days");
    let second = store.record_days_away(&later).await.expect("stored");
    let first = store.record_days_away(&sooner).await.expect("stored");

    let next = |d| {
        let store = store.clone();
        async move {
            store
                .next_days_away(day(d))
                .await
                .expect("read")
                .map(|s| s.id)
        }
    };
    // Before both: the one that starts first. On a day of one: that one. Between: the next.
    assert_eq!(next(1).await, Some(first));
    assert_eq!(next(11).await, Some(first));
    assert_eq!(next(13).await, Some(second));
    assert_eq!(next(27).await, Some(second));
    // After both, each trip is over.
    assert_eq!(next(28).await, None);
}

// ---------------------------------------------------------------------------------------------
// The order list and the use of the window (ADR 0039).
// ---------------------------------------------------------------------------------------------

use qrtrmastr::application::ports::{OrderLists, Usage};
use qrtrmastr::domain::order_list::{NewOrderList, OrderLine};
use qrtrmastr::domain::states::{Grocer, ListOrigin, OrderListState, SyncKind};

fn a_list(day: i8, lines: Vec<OrderLine>) -> NewOrderList {
    NewOrderList::new(Grocer::FIRST, jiff::civil::date(2026, 12, day), lines)
        .expect("a list with a line")
}

#[tokio::test]
async fn an_order_list_is_stored_with_its_lines_and_waits_for_its_receipt() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let milk = a_product(&pool, "Milk, Carton").await;
    let lines = vec![
        OrderLine::new(
            "Milk, Carton (1/2 gallon)",
            "3",
            Some(milk),
            ListOrigin::Essentials,
        )
        .expect("a line"),
        OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line"),
    ];

    let id = store
        .add_order_list(&a_list(10, lines.clone()))
        .await
        .expect("stored");

    let stored = store.order_list(id).await.expect("read").expect("the list");
    assert_eq!(stored.id, id);
    assert_eq!(stored.saved_on, jiff::civil::date(2026, 12, 10));
    assert_eq!(stored.state, OrderListState::Waiting);
    assert_eq!(stored.lines, lines);
    assert_eq!(
        store
            .waiting_order_lists(Grocer::FIRST)
            .await
            .expect("the lists"),
        [stored]
    );
}

#[tokio::test]
async fn an_order_list_leaves_the_state_waiting_one_time_and_no_list_is_deleted() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let line = || vec![OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line")];
    // Stored in another order than their days: the list of the earlier day is first.
    let later = store
        .add_order_list(&a_list(12, line()))
        .await
        .expect("stored");
    let sooner = store
        .add_order_list(&a_list(10, line()))
        .await
        .expect("stored");
    let waiting = |store: SqliteStore| async move {
        let lists = store
            .waiting_order_lists(Grocer::FIRST)
            .await
            .expect("the lists");
        lists.iter().map(|list| list.id).collect::<Vec<_>>()
    };
    assert_eq!(waiting(store.clone()).await, [sooner, later]);

    let received = OrderListState::Waiting
        .receive()
        .expect("a list that waits");
    assert!(
        store
            .move_order_list(sooner, received)
            .await
            .expect("moved")
    );
    // The list does not wait now: a second change is refused and changes nothing.
    let not_ordered = OrderListState::Waiting
        .not_ordered()
        .expect("a list that waits");
    assert!(
        !store
            .move_order_list(sooner, not_ordered)
            .await
            .expect("refused")
    );
    let state = store
        .order_list(sooner)
        .await
        .expect("read")
        .expect("the list")
        .state;
    assert_eq!(state, OrderListState::Received);
    assert_eq!(waiting(store.clone()).await, [later]);

    // No list has the next number.
    let missing = qrtrmastr::domain::ids::OrderListId::new(later.get() + 50).expect("an id");
    assert!(
        !store
            .move_order_list(missing, received)
            .await
            .expect("no row")
    );
    assert_eq!(store.order_list(missing).await.expect("read"), None);
    assert_eq!(count(&pool, "select count(*) from order_lists").await, 2);
    assert_eq!(
        count(&pool, "select count(*) from order_list_lines").await,
        2
    );
}

#[tokio::test]
async fn a_list_with_a_line_that_cannot_be_stored_leaves_nothing_of_the_list() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let nothing = ProductId::new(77).expect("a positive id");
    let lines = vec![
        OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line"),
        OrderLine::new("Milk", "1", Some(nothing), ListOrigin::Essentials).expect("a line"),
    ];

    let refused = store.add_order_list(&a_list(10, lines)).await;

    assert!(
        matches!(refused, Err(StoreError::Database { .. })),
        "{refused:?}"
    );
    assert_eq!(count(&pool, "select count(*) from order_lists").await, 0);
    assert_eq!(
        count(&pool, "select count(*) from order_list_lines").await,
        0
    );
}

#[tokio::test]
async fn the_store_knows_the_opening_before_this_one_and_the_end_of_the_last_sync() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let at = |text: &str| text.parse::<jiff::Timestamp>().expect("a time");
    let now = at("2026-12-10T09:00:00Z");
    assert_eq!(store.last_opening_before(now).await.expect("read"), None);
    assert_eq!(store.last_sync().await.expect("read"), None);

    // Stored in another order than their times.
    store
        .record_opening(at("2026-12-05T08:30:00Z"))
        .await
        .expect("stored");
    store
        .record_opening(at("2026-12-01T20:00:00Z"))
        .await
        .expect("stored");
    store.record_opening(now).await.expect("stored");
    // The opening of now is not the one before now.
    assert_eq!(
        store.last_opening_before(now).await.expect("read"),
        Some(at("2026-12-05T08:30:00Z"))
    );

    store
        .record_sync(SyncKind::Gmail, at("2026-12-05T08:31:00Z"))
        .await
        .expect("stored");
    store
        .record_sync(SyncKind::Takeout, at("2026-11-20T10:00:00Z"))
        .await
        .expect("stored");
    assert_eq!(
        store.last_sync().await.expect("read"),
        Some(at("2026-12-05T08:31:00Z"))
    );
    assert_eq!(
        count(&pool, "select count(*) from window_openings").await,
        3
    );
    assert_eq!(count(&pool, "select count(*) from syncs").await, 2);
}

#[tokio::test]
async fn a_list_that_waits_is_set_aside_one_time_and_keeps_waiting() {
    use qrtrmastr::domain::states::SetAside;
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let line = || vec![OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line")];
    let id = store
        .add_order_list(&a_list(10, line()))
        .await
        .expect("stored");
    let read = |store: SqliteStore| async move {
        store.order_list(id).await.expect("read").expect("the list")
    };
    assert!(read(store.clone()).await.holds_the_screen());

    assert!(
        store
            .set_order_list_aside(id, SetAside::Another)
            .await
            .expect("set aside")
    );
    let list = read(store.clone()).await;
    assert_eq!(
        (list.state, list.set_aside),
        (OrderListState::Waiting, Some(SetAside::Another))
    );
    assert!(!list.holds_the_screen());
    // It still waits for its receipt.
    assert_eq!(
        store
            .waiting_order_lists(Grocer::FIRST)
            .await
            .expect("the lists")
            .len(),
        1
    );

    // A list that is set aside is not set aside again, and a list that does not wait is not.
    assert!(
        !store
            .set_order_list_aside(id, SetAside::Changing)
            .await
            .expect("refused")
    );
    assert_eq!(read(store.clone()).await.set_aside, Some(SetAside::Another));
    let other = store
        .add_order_list(&a_list(11, line()))
        .await
        .expect("stored");
    let received = OrderListState::Waiting
        .receive()
        .expect("a list that waits");
    assert!(store.move_order_list(other, received).await.expect("moved"));
    assert!(
        !store
            .set_order_list_aside(other, SetAside::Changing)
            .await
            .expect("refused")
    );
}

// ---------------------------------------------------------------------------------------------
// The receipt of an order list (ADR 0039): pairing and comparison.
// ---------------------------------------------------------------------------------------------

use qrtrmastr::application::comparison::{PairReceipts, PairingReport};

/// Imports and parses one receipt of the synthetic fixture with its own order number and day.
async fn an_order(store: &SqliteStore, number: &str, date: &str, message: &str) {
    let mails = Mails(vec![receipt_mail(number, date, message)]);
    let imported = ImportMail::new(mails.clone(), reader(), store.clone())
        .run()
        .await
        .expect("import");
    ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
}

async fn product_named(pool: &SqlitePool, start: &str) -> ProductId {
    let (id,): (i64,) = sqlx::query_as("select id from products where display_name like ?1 || '%'")
        .bind(start)
        .fetch_one(pool)
        .await
        .expect("a product of the receipt");
    ProductId::new(id).expect("a positive id")
}

#[tokio::test]
async fn a_receipt_gets_the_list_that_waits_and_each_line_is_compared_with_it() {
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    an_order(&store, "12345678901", "Tuesday, March 3, 2026", "r1").await;
    let milk = product_named(&pool, "Lactaid").await;
    let oat = a_product(&pool, "Oat Milk").await;
    let lines = vec![
        OrderLine::new("Lactaid Milk", "3", Some(milk), ListOrigin::Essentials).expect("a line"),
        OrderLine::new("Oat Milk", "1", Some(oat), ListOrigin::Remember).expect("a line"),
        OrderLine::new("seltzer", "1", None, ListOrigin::Additions).expect("a line"),
        OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line"),
    ];
    let list = store
        .add_order_list(
            &NewOrderList::new(Grocer::FIRST, jiff::civil::date(2026, 3, 5), lines)
                .expect("a list"),
        )
        .await
        .expect("stored");
    an_order(&store, "12345678902", "Tuesday, March 10, 2026", "r2").await;

    let report = PairReceipts::new(store.clone())
        .run()
        .await
        .expect("the pairing");

    // The order of March 3 was delivered before the list was stored: it has no list (R14).
    // The order of March 10 has the list (R13).
    assert_eq!(
        report,
        PairingReport {
            compared: 1,
            without_list: 1
        }
    );
    let pairings: Vec<(String, Option<i64>)> =
        sqlx::query_as("select order_number, list_id from receipt_pairings order by order_number")
            .fetch_all(&pool)
            .await
            .expect("the pairings");
    assert_eq!(
        pairings,
        [
            ("12345678901".to_owned(), None),
            ("12345678902".to_owned(), Some(list.get())),
        ]
    );
    // The list has its receipt and waits no more (R15).
    let stored = store
        .order_list(list)
        .await
        .expect("read")
        .expect("the list");
    assert_eq!(stored.state, OrderListState::Received);
    assert!(
        store
            .waiting_order_lists(Grocer::FIRST)
            .await
            .expect("the lists")
            .is_empty()
    );
    // Each line: bought by its product, not bought, bought by its words, not bought.
    let bought: Vec<(Option<String>,)> = sqlx::query_as(
        "select bought_by from order_list_lines where list_id = ?1 order by line_no",
    )
    .bind(list.get())
    .fetch_all(&pool)
    .await
    .expect("the lines");
    let bought: Vec<Option<&str>> = bought.iter().map(|(by,)| by.as_deref()).collect();
    assert_eq!(bought, [Some("product"), None, Some("words"), None]);
    // The six products of the receipt less the milk and the seltzer were on no line (R22).
    assert_eq!(
        count(
            &pool,
            "select count(*) from unlisted_purchases where order_number = '12345678902'"
        )
        .await,
        4
    );
    assert_eq!(
        count(&pool, "select count(*) from unlisted_purchases").await,
        4
    );

    // A second run finds no order without a pairing and changes nothing.
    let again = PairReceipts::new(store.clone())
        .run()
        .await
        .expect("the pairing");
    assert_eq!(again, PairingReport::default());
    assert_eq!(
        count(&pool, "select count(*) from receipt_pairings").await,
        2
    );
}

#[tokio::test]
async fn two_receipts_of_one_import_get_the_two_lists_in_the_order_of_their_days() {
    use qrtrmastr::domain::states::SetAside;
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let line = || vec![OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line")];
    let on = |day| {
        NewOrderList::new(Grocer::FIRST, jiff::civil::date(2026, 3, day), line()).expect("a list")
    };
    let first = store.add_order_list(&on(5)).await.expect("stored");
    assert!(
        store
            .set_order_list_aside(first, SetAside::Another)
            .await
            .expect("set aside")
    );
    let second = store.add_order_list(&on(6)).await.expect("stored");
    // A list that the person changes: its order is not placed, and no receipt gets it.
    let changing = store.add_order_list(&on(4)).await.expect("stored");
    assert!(
        store
            .set_order_list_aside(changing, SetAside::Changing)
            .await
            .expect("set aside")
    );
    // The later order is stored first: the pairing takes the orders by their delivery.
    an_order(&store, "12345678903", "Thursday, March 12, 2026", "r3").await;
    an_order(&store, "12345678902", "Tuesday, March 10, 2026", "r2").await;

    let report = PairReceipts::new(store.clone())
        .run()
        .await
        .expect("the pairing");

    assert_eq!(
        report,
        PairingReport {
            compared: 2,
            without_list: 0
        }
    );
    let pairings: Vec<(String, Option<i64>)> =
        sqlx::query_as("select order_number, list_id from receipt_pairings order by order_number")
            .fetch_all(&pool)
            .await
            .expect("the pairings");
    assert_eq!(
        pairings,
        [
            ("12345678902".to_owned(), Some(first.get())),
            ("12345678903".to_owned(), Some(second.get())),
        ]
    );
    let state = |id| {
        let store = store.clone();
        async move {
            store
                .order_list(id)
                .await
                .expect("read")
                .expect("the list")
                .state
        }
    };
    assert_eq!(state(first).await, OrderListState::Received);
    assert_eq!(state(second).await, OrderListState::Received);
    assert_eq!(state(changing).await, OrderListState::Waiting);
}

#[tokio::test]
async fn the_lines_that_were_not_bought_are_shown_with_their_latest_answer_until_put_away() {
    use qrtrmastr::application::ports::Comparisons;
    use qrtrmastr::domain::states::NotBoughtAnswer;
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    an_order(&store, "12345678901", "Tuesday, March 3, 2026", "r1").await;
    let milk = product_named(&pool, "Lactaid").await;
    let oat = a_product(&pool, "Oat Milk").await;
    let lines = vec![
        OrderLine::new("Lactaid Milk", "3", Some(milk), ListOrigin::Essentials).expect("a line"),
        OrderLine::new("Oat Milk", "1", Some(oat), ListOrigin::Remember).expect("a line"),
        OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line"),
    ];
    let list = store
        .add_order_list(
            &NewOrderList::new(Grocer::FIRST, jiff::civil::date(2026, 3, 5), lines)
                .expect("a list"),
        )
        .await
        .expect("stored");
    // Before the receipt is read, nothing is shown and no line takes an answer.
    assert!(
        store
            .open_differences(Grocer::FIRST)
            .await
            .expect("read")
            .is_empty()
    );
    assert!(
        !store
            .answer_not_bought(list, 2, NotBoughtAnswer::Forgot)
            .await
            .expect("refused")
    );
    an_order(&store, "12345678902", "Tuesday, March 10, 2026", "r2").await;
    PairReceipts::new(store.clone())
        .run()
        .await
        .expect("the pairing");

    let open = store.open_differences(Grocer::FIRST).await.expect("read");
    assert_eq!(open.len(), 1);
    assert_eq!(
        (open[0].list, open[0].saved_on),
        (list, jiff::civil::date(2026, 3, 5))
    );
    let shown: Vec<_> = open[0]
        .lines
        .iter()
        .map(|l| (l.line_no, l.text.as_str(), l.product, l.answer))
        .collect();
    assert_eq!(
        shown,
        [(2, "Oat Milk", Some(oat), None), (3, "miso", None, None)]
    );

    // An answer, and a second one for the same line: the latest counts, and both are kept.
    assert!(
        store
            .answer_not_bought(list, 2, NotBoughtAnswer::Forgot)
            .await
            .expect("stored")
    );
    assert!(
        store
            .answer_not_bought(list, 2, NotBoughtAnswer::ShopDidNotHaveIt)
            .await
            .expect("stored")
    );
    // A line that was bought, and a line that the list does not have, take no answer.
    assert!(
        !store
            .answer_not_bought(list, 1, NotBoughtAnswer::Forgot)
            .await
            .expect("refused")
    );
    assert!(
        !store
            .answer_not_bought(list, 9, NotBoughtAnswer::Forgot)
            .await
            .expect("refused")
    );
    let open = store.open_differences(Grocer::FIRST).await.expect("read");
    assert_eq!(
        open[0].lines[0].answer,
        Some(NotBoughtAnswer::ShopDidNotHaveIt)
    );
    assert_eq!(open[0].lines[1].answer, None);
    assert_eq!(
        count(&pool, "select count(*) from order_list_answers").await,
        2
    );

    // Put away: the screen has them no more, one time, and the answers are kept.
    assert!(store.finish_differences(list).await.expect("put away"));
    assert!(
        !store
            .finish_differences(list)
            .await
            .expect("put away already")
    );
    // A line that was put away takes no answer.
    assert!(
        !store
            .answer_not_bought(list, 3, NotBoughtAnswer::Forgot)
            .await
            .expect("refused")
    );
    assert!(
        store
            .open_differences(Grocer::FIRST)
            .await
            .expect("read")
            .is_empty()
    );
    assert_eq!(
        count(&pool, "select count(*) from order_list_answers").await,
        2
    );
}

/// A compared order list with three lines: milk, which the receipt has; oat milk, which it
/// does not have; and a typed line with no product. With it: the product of the oat milk,
/// and two purchases of the receipt that were on no line.
async fn a_compared_list(
    pool: &SqlitePool,
    store: &SqliteStore,
) -> (
    qrtrmastr::domain::ids::OrderListId,
    ProductId,
    ProductId,
    ProductId,
) {
    an_order(store, "12345678901", "Tuesday, March 3, 2026", "r1").await;
    let milk = product_named(pool, "Lactaid").await;
    let oat = a_product(pool, "Oat Milk").await;
    let lines = vec![
        OrderLine::new("Lactaid Milk", "3", Some(milk), ListOrigin::Essentials).expect("a line"),
        OrderLine::new("Oat Milk", "1", Some(oat), ListOrigin::Remember).expect("a line"),
        OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line"),
    ];
    let list = store
        .add_order_list(
            &NewOrderList::new(Grocer::FIRST, jiff::civil::date(2026, 3, 5), lines)
                .expect("a list"),
        )
        .await
        .expect("stored");
    an_order(store, "12345678902", "Tuesday, March 10, 2026", "r2").await;
    PairReceipts::new(store.clone())
        .run()
        .await
        .expect("the pairing");
    let unlisted: Vec<(i64,)> =
        sqlx::query_as("select product_id from unlisted_purchases order by product_id")
            .fetch_all(pool)
            .await
            .expect("the purchases on no line");
    assert!(unlisted.len() >= 2, "the receipt has purchases on no line");
    let id = |n: usize| ProductId::new(unlisted[n].0).expect("a positive id");
    (list, oat, id(0), id(1))
}

fn a_pair_answer(
    list: qrtrmastr::domain::ids::OrderListId,
    line_no: i64,
    bought: ProductId,
    answer: qrtrmastr::domain::states::PairAnswer,
) -> qrtrmastr::application::ports::NewPairAnswer {
    use qrtrmastr::domain::close::WordWeights;
    qrtrmastr::application::ports::NewPairAnswer {
        list,
        line_no,
        bought,
        answer,
        closeness: WordWeights::of_names(["Oat Milk", "Soy Milk"])
            .closeness("Oat Milk", "Soy Milk"),
        source: qrtrmastr::domain::states::PairSource::Question,
    }
}

#[tokio::test]
async fn a_yes_is_stored_for_the_pair_and_the_line_and_a_no_after_it_is_the_answer_of_the_pair() {
    use qrtrmastr::application::ports::{Comparisons, PairVerdict};
    use qrtrmastr::domain::states::{NotBoughtAnswer, PairAnswer};
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let (list, oat, soy, _) = a_compared_list(&pool, &store).await;
    let bought_by = || async {
        let (id,): (Option<i64>,) = sqlx::query_as(
            "select bought_product_id from order_list_lines where list_id = ?1 and line_no = 2",
        )
        .bind(list.get())
        .fetch_one(&pool)
        .await
        .expect("the line");
        id
    };
    let shown = || async {
        let open = store.open_differences(Grocer::FIRST).await.expect("read");
        open[0]
            .lines
            .iter()
            .map(|l| (l.line_no, l.bought_instead))
            .collect::<Vec<_>>()
    };
    assert_eq!(shown().await, [(2, None), (3, None)]);

    // Yes: the pair has the answer, the line has its purchase and is not a line that was
    // not bought any more, so it takes no reason.
    assert!(
        store
            .answer_pair(&a_pair_answer(list, 2, soy, PairAnswer::Yes))
            .await
            .expect("stored")
    );
    let verdict = |answer| PairVerdict {
        one: oat,
        other: soy,
        answer,
    };
    assert_eq!(
        store.pair_answers(Grocer::FIRST).await.expect("read"),
        [verdict(PairAnswer::Yes)]
    );
    assert_eq!(bought_by().await, Some(soy.get()));
    // The line stays with the lines of the comparison, with its purchase, for "change".
    assert_eq!(shown().await, [(2, Some(soy)), (3, None)]);
    assert!(
        !store
            .answer_not_bought(list, 2, NotBoughtAnswer::Forgot)
            .await
            .expect("refused")
    );
    let (score, source): (i64, String) =
        sqlx::query_as("select score_thousandths, source from product_pair_answers")
            .fetch_one(&pool)
            .await
            .expect("the answer");
    assert!(score > 0 && score < 1000, "the score of the names: {score}");
    assert_eq!(source, "question");

    // No, after "change": the latest answer counts, the first one is kept, and the line is
    // a line that was not bought again.
    assert!(
        store
            .answer_pair(&a_pair_answer(list, 2, soy, PairAnswer::No))
            .await
            .expect("stored")
    );
    assert_eq!(
        store.pair_answers(Grocer::FIRST).await.expect("read"),
        [verdict(PairAnswer::No)]
    );
    assert_eq!(bought_by().await, None);
    assert_eq!(shown().await, [(2, None), (3, None)]);
    assert_eq!(
        count(&pool, "select count(*) from product_pair_answers").await,
        2
    );
    // The answers of a grocer are of that grocer only.
    assert!(
        store
            .pair_answers(Grocer::Weee)
            .await
            .expect("read")
            .is_empty()
    );
}

#[tokio::test]
async fn an_answer_about_a_pair_is_refused_for_each_line_and_purchase_that_takes_none() {
    use qrtrmastr::application::ports::{Comparisons, PairVerdict};
    use qrtrmastr::domain::states::PairAnswer;
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let (list, oat, soy, other) = a_compared_list(&pool, &store).await;
    let milk = product_named(&pool, "Lactaid").await;
    let refused = [
        // A line that the program matched, a line with no product, a line that is not there.
        a_pair_answer(list, 1, soy, PairAnswer::Yes),
        a_pair_answer(list, 3, soy, PairAnswer::Yes),
        a_pair_answer(list, 9, soy, PairAnswer::Yes),
        // Two products that are not purchases on no line: one of the receipt that a line
        // names, and the product of the line itself, which the receipt does not have.
        a_pair_answer(list, 2, milk, PairAnswer::Yes),
        a_pair_answer(list, 2, oat, PairAnswer::Yes),
    ];
    for answer in &refused {
        assert!(
            !store.answer_pair(answer).await.expect("refused"),
            "{answer:?}"
        );
    }
    assert_eq!(
        count(&pool, "select count(*) from product_pair_answers").await,
        0
    );

    // A "No" for a purchase that the line does not have leaves the purchase of the line.
    assert!(
        store
            .answer_pair(&a_pair_answer(list, 2, soy, PairAnswer::Yes))
            .await
            .expect("stored")
    );
    assert!(
        store
            .answer_pair(&a_pair_answer(list, 2, other, PairAnswer::No))
            .await
            .expect("stored")
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from order_list_lines where bought_product_id is not null"
        )
        .await,
        1
    );
    // A purchase is for one line: another line of the list does not get it.
    let rice = a_product(&pool, "Rice Milk").await;
    sqlx::query(
        "insert into order_list_lines (list_id, line_no, line_text, quantity_text, product_id, origin) \
         values (?1, 4, 'Rice Milk', '1', ?2, 'extras')",
    )
    .bind(list.get())
    .bind(rice.get())
    .execute(&pool)
    .await
    .expect("a fourth line that was not bought");
    assert!(
        !store
            .answer_pair(&a_pair_answer(list, 4, soy, PairAnswer::Yes))
            .await
            .expect("refused")
    );
    assert!(
        store
            .answer_pair(&a_pair_answer(list, 4, other, PairAnswer::Yes))
            .await
            .expect("stored")
    );
    assert!(
        store
            .answer_pair(&a_pair_answer(list, 4, other, PairAnswer::No))
            .await
            .expect("stored")
    );

    // A pair has no direction: a later answer with the two products the other way round is
    // the answer of the pair.
    sqlx::query(
        "insert into product_pair_answers \
           (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) \
         values ('freshdirect', ?1, ?2, 'no', 0, 'picked', 't')",
    )
    .bind(soy.get())
    .bind(oat.get())
    .execute(&pool)
    .await
    .expect("an answer the other way round");
    assert_eq!(
        store.pair_answers(Grocer::FIRST).await.expect("read"),
        [
            PairVerdict {
                one: oat,
                other,
                answer: PairAnswer::No
            },
            PairVerdict {
                one: rice,
                other,
                answer: PairAnswer::No
            },
            PairVerdict {
                one: soy,
                other: oat,
                answer: PairAnswer::No
            },
        ]
    );

    // When the second write fails, the first one is not stored (REAS-DATA-002).
    sqlx::query(
        "create trigger no_purchase before update of bought_product_id on order_list_lines \
         begin select raise(abort, 'refused by the test'); end",
    )
    .execute(&pool)
    .await
    .expect("a trigger");
    let before = count(&pool, "select count(*) from product_pair_answers").await;
    let failed = store
        .answer_pair(&a_pair_answer(list, 2, other, PairAnswer::Yes))
        .await;
    assert!(
        matches!(failed, Err(StoreError::Database { .. })),
        "{failed:?}"
    );
    assert_eq!(
        count(&pool, "select count(*) from product_pair_answers").await,
        before
    );
    sqlx::query("drop trigger no_purchase")
        .execute(&pool)
        .await
        .expect("the trigger goes");

    // Lines that were put away take no answer.
    assert!(store.finish_differences(list).await.expect("put away"));
    assert!(
        !store
            .answer_pair(&a_pair_answer(list, 2, other, PairAnswer::Yes))
            .await
            .expect("refused")
    );
}

#[tokio::test]
async fn a_later_receipt_counts_a_line_as_bought_by_the_purchase_of_a_pair_with_a_yes() {
    use qrtrmastr::application::ports::Comparisons;
    use qrtrmastr::domain::states::PairAnswer;
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let (list, oat, soy, other) = a_compared_list(&pool, &store).await;
    // The purchases on no line of the list, with their names, in the order of their numbers.
    let unlisted = store.unlisted_of(list).await.expect("read");
    assert!(unlisted.len() >= 2 && unlisted.iter().all(|p| !p.name.is_empty()));
    assert_eq!((unlisted[0].id, unlisted[1].id), (soy, other));
    assert!(
        store
            .answer_pair(&a_pair_answer(list, 2, soy, PairAnswer::Yes))
            .await
            .expect("stored")
    );

    // A second list with the same line, and a receipt with the same purchase on no line.
    let rice = a_product(&pool, "Rice Milk").await;
    let lines = vec![
        OrderLine::new("Oat Milk", "1", Some(oat), ListOrigin::Remember).expect("a line"),
        OrderLine::new("Rice Milk", "1", Some(rice), ListOrigin::Extras).expect("a line"),
    ];
    let second = store
        .add_order_list(
            &NewOrderList::new(Grocer::FIRST, jiff::civil::date(2026, 3, 12), lines)
                .expect("a list"),
        )
        .await
        .expect("stored");
    an_order(&store, "12345678903", "Tuesday, March 17, 2026", "r3").await;
    PairReceipts::new(store.clone())
        .run()
        .await
        .expect("the pairing");
    let open = store.open_differences(Grocer::FIRST).await.expect("read");
    let of_second: Vec<_> = open
        .iter()
        .filter(|differences| differences.list == second)
        .flat_map(|differences| &differences.lines)
        .map(|line| (line.line_no, line.bought_instead))
        .collect();
    // The oat milk counts as bought by the purchase of its pair (R8); the rice milk, with
    // no answer for a pair, does not.
    assert_eq!(of_second, [(1, Some(soy)), (2, None)]);
    // The row of the second product of a pair, for the next order (R14): a product with
    // purchases has what the habit rule counted for it alone, in the order asked for, and a
    // product with no purchase has no row.
    let rows = qrtrmastr::application::recommend::Due::new(
        store.clone(),
        qrtrmastr::domain::recommend::Thresholds::default(),
    )
    .for_grocer(Grocer::FIRST)
    .habit_rows_of(&[other, oat, soy], jiff::civil::date(2026, 3, 18))
    .await
    .expect("the rows");
    assert_eq!(
        rows.iter().map(|row| row.product.id).collect::<Vec<_>>(),
        [other, soy]
    );
    // The purchase is still stored as a purchase on no line (R22 of ADR 0039).
    assert!(
        store
            .unlisted_of(second)
            .await
            .expect("read")
            .iter()
            .any(|p| p.id == soy)
    );
}

#[tokio::test]
async fn still_coming_is_stored_for_a_list_that_waits_and_for_no_other() {
    use qrtrmastr::application::ports::Comparisons;
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let line = || vec![OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line")];
    let id = store
        .add_order_list(&a_list(10, line()))
        .await
        .expect("stored");
    let at = "2026-12-13T09:00:00Z"
        .parse::<jiff::Timestamp>()
        .expect("a time");

    assert!(store.say_still_coming(id, at).await.expect("stored"));
    let list = store.order_list(id).await.expect("read").expect("the list");
    assert_eq!(list.still_coming_at, Some(at));

    let not_ordered = OrderListState::Waiting
        .not_ordered()
        .expect("a list that waits");
    assert!(store.move_order_list(id, not_ordered).await.expect("moved"));
    assert!(!store.say_still_coming(id, at).await.expect("refused"));
}

// ---------------------------------------------------------------------------------------------
// The grocer of each thing (ADR 0041): nothing of one grocer is read for another.
// ---------------------------------------------------------------------------------------------

/// An order of Weee with one product, written as the parser of Weee will write it: the
/// order, its product and its alias are of the grocer `weee`.
async fn a_weee_order(pool: &SqlitePool, number: &str, delivered: &str) -> ProductId {
    let (product,): (i64,) = sqlx::query_as(
        "insert into products (display_name, size_text, sold_by, created_at, grocer) \
         values ('Scallions', '1 bunch', 'each', 't', 'weee') returning id",
    )
    .fetch_one(pool)
    .await
    .expect("a product of Weee");
    let (alias,): (i64,) = sqlx::query_as(
        "insert into product_aliases \
           (name_norm, size_norm, product_id, home_product_id, source, first_seen_raw_name, grocer) \
         values ('scallions ' || ?2, '1 bunch', ?1, ?1, 'auto', 'Scallions (1 bunch)', 'weee') \
         returning id",
    )
    .bind(product)
    .bind(number)
    .fetch_one(pool)
    .await
    .expect("an alias of Weee");
    sqlx::query(
        "insert into grocery_orders \
           (order_number, delivery_date, receipt_raw_message_id, parser_name, parser_version, \
            subtotal_cents, total_cents, reconciled, parsed_at, grocer) \
         values (?1, ?2, (select min(id) from raw_messages), 'weee', 1, 199, 199, 1, 't', 'weee')",
    )
    .bind(number)
    .bind(delivered)
    .execute(pool)
    .await
    .expect("an order of Weee");
    sqlx::query(
        "insert into grocery_order_lines \
           (order_number, line_no, raw_name, alias_id, final_price_cents, billed_qty_thousandths) \
         values (?1, 1, 'Scallions (1 bunch)', ?2, 199, 1000)",
    )
    .bind(number)
    .bind(alias)
    .execute(pool)
    .await
    .expect("a line of the order of Weee");
    ProductId::new(product).expect("a positive id")
}

#[tokio::test]
async fn an_order_of_weee_changes_nothing_that_freshdirect_reads() {
    use qrtrmastr::application::leave_out::AskWhy;
    use qrtrmastr::application::list::ManageList;
    use qrtrmastr::application::ports::Catalog;
    use qrtrmastr::application::recommend::HabitOptions;
    use qrtrmastr::domain::list::ItemText;
    use qrtrmastr::domain::states::AddReason;
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    an_order(&store, "12345678901", "Tuesday, March 3, 2026", "r1").await;
    let milk = product_named(&pool, "Lactaid").await;
    let day = |d| jiff::civil::date(2026, 3, d);
    let options = HabitOptions {
        extras: 10,
        remember: 5,
        seed: 1,
    };
    // An addition and an answer of FreshDirect, after its delivery of March 3.
    ManageList::new(store.clone())
        .add(
            ItemText::parse("miso").expect("text"),
            AddReason::Recipe,
            day(10),
        )
        .await
        .expect("an addition");
    AskWhy::new(store.clone())
        .tick_off(milk, day(10))
        .await
        .expect("a tick off");
    let fresh_direct = Due::new(store.clone(), Thresholds::default());
    let before = fresh_direct
        .run_habit(options, day(25))
        .await
        .expect("habit");
    let events_before = store
        .open_leave_outs(Grocer::FIRST)
        .await
        .expect("the events");
    assert_eq!(before.additions.len(), 1);
    assert_eq!(events_before.len(), 1);

    // An order of Weee that is delivered later than each order of FreshDirect.
    let scallions = a_weee_order(&pool, "987654321", "2026-03-20").await;
    ManageList::new(store.clone())
        .for_grocer(Grocer::Weee)
        .add(
            ItemText::parse("tofu").expect("text"),
            AddReason::Recipe,
            day(21),
        )
        .await
        .expect("an addition of Weee");
    AskWhy::new(store.clone())
        .for_grocer(Grocer::Weee)
        .tick_off(scallions, day(21))
        .await
        .expect("a tick off of Weee");

    // The next order of FreshDirect is the one of before (R4, R6): the delivery of Weee
    // closes no addition and no answer of FreshDirect, and adds no product and no order.
    let after = fresh_direct
        .run_habit(options, day(25))
        .await
        .expect("habit");
    assert_eq!(after, before);
    assert_eq!(
        store
            .open_leave_outs(Grocer::FIRST)
            .await
            .expect("the events"),
        events_before
    );
    assert_eq!(
        store.delivery_dates(Grocer::FIRST).await.expect("days"),
        [day(3)]
    );
    let labels = store.product_labels(Grocer::FIRST).await.expect("labels");
    assert!(labels.iter().all(|label| label.id != scallions));

    // The next order of Weee has the things of Weee and none of FreshDirect.
    let weee = Due::new(store.clone(), Thresholds::default())
        .for_grocer(Grocer::Weee)
        .run_habit(options, day(25))
        .await
        .expect("habit");
    assert_eq!(weee.orders, 1);
    let named: Vec<_> = weee.essentials.iter().map(|row| row.product.id).collect();
    assert_eq!(named, [scallions]);
    let added: Vec<_> = weee
        .additions
        .iter()
        .map(|a| a.item.as_str().to_owned())
        .collect();
    assert_eq!(added, ["tofu"]);
    let events = store
        .open_leave_outs(Grocer::Weee)
        .await
        .expect("the events");
    assert_eq!(
        events.iter().map(|e| e.product).collect::<Vec<_>>(),
        [scallions]
    );
    assert_eq!(
        store.delivery_dates(Grocer::Weee).await.expect("days"),
        [day(20)]
    );
}

#[tokio::test]
async fn a_receipt_gets_only_an_order_list_of_its_own_grocer() {
    use qrtrmastr::application::order_list::ReadyToOrder;
    let pool = fresh().await;
    let store = SqliteStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    an_order(&store, "12345678901", "Tuesday, March 3, 2026", "r1").await;
    let line = || vec![OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line")];
    let day = |d| jiff::civil::date(2026, 3, d);
    // A list of FreshDirect that is older than the list of Weee: the oldest list that waits.
    let of_fresh_direct = store
        .add_order_list(&NewOrderList::new(Grocer::Freshdirect, day(5), line()).expect("a list"))
        .await
        .expect("stored");
    let of_weee = store
        .add_order_list(&NewOrderList::new(Grocer::Weee, day(6), line()).expect("a list"))
        .await
        .expect("stored");
    // Each list holds the screen of its own grocer only.
    let holding = |grocer| {
        let store = store.clone();
        async move {
            let lists = ReadyToOrder::new(store).for_grocer(grocer);
            lists.holding().await.expect("read").map(|list| list.id)
        }
    };
    assert_eq!(holding(Grocer::Freshdirect).await, Some(of_fresh_direct));
    assert_eq!(holding(Grocer::Weee).await, Some(of_weee));

    a_weee_order(&pool, "987654321", "2026-03-20").await;
    let report = PairReceipts::new(store.clone())
        .run()
        .await
        .expect("the pairing");

    // The receipt of Weee gets the list of Weee, not the older list of FreshDirect (R5).
    assert_eq!(
        report,
        PairingReport {
            compared: 1,
            without_list: 1
        }
    );
    let pairings: Vec<(String, Option<i64>)> =
        sqlx::query_as("select order_number, list_id from receipt_pairings order by order_number")
            .fetch_all(&pool)
            .await
            .expect("the pairings");
    assert_eq!(
        pairings,
        [
            ("12345678901".to_owned(), None),
            ("987654321".to_owned(), Some(of_weee.get())),
        ]
    );
    // The list of FreshDirect still waits and still holds its screen; the one of Weee is done.
    assert_eq!(holding(Grocer::Freshdirect).await, Some(of_fresh_direct));
    assert_eq!(holding(Grocer::Weee).await, None);
    let waiting = store
        .waiting_order_lists(Grocer::Freshdirect)
        .await
        .expect("the lists");
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].grocer, Grocer::Freshdirect);
}

/// ADR 0041, R3: a name and a size at another grocer are another alias and another product.
#[tokio::test]
async fn the_same_name_at_two_grocers_is_two_aliases_with_a_product_of_each_grocer() {
    use qrtrmastr::application::ports::{AliasRequest, Catalog};
    use qrtrmastr::domain::identity::normalize;
    use qrtrmastr::domain::states::SoldBy;
    let store = SqliteStore::in_memory().await.expect("open");
    Migrate::new(store.clone()).run().await.expect("migrations");
    let normalized = normalize("Jasmine Rice - (2 lb)");
    let alias_at = |grocer: Grocer| {
        let store = store.clone();
        let normalized = normalized.clone();
        async move {
            store
                .resolve_alias(&AliasRequest {
                    grocer,
                    normalized: &normalized,
                    raw_name: "Jasmine Rice - (2 lb)",
                    sold_by: SoldBy::Each,
                    department: None,
                    product_url_path: None,
                })
                .await
                .expect("alias")
        }
    };
    let first = alias_at(Grocer::Freshdirect).await;
    let other = alias_at(Grocer::Weee).await;
    assert_ne!(first, other);
    assert_eq!(alias_at(Grocer::Freshdirect).await, first);
    assert_eq!(alias_at(Grocer::Weee).await, other);
    let rows: Vec<(String, String)> = sqlx::query_as(
        "select a.grocer, p.grocer from product_aliases a join products p on p.id = a.product_id \
         order by a.id",
    )
    .fetch_all(store.pool())
    .await
    .expect("the rows");
    assert_eq!(
        rows,
        [
            ("freshdirect".to_owned(), "freshdirect".to_owned()),
            ("weee".to_owned(), "weee".to_owned())
        ]
    );
    assert_eq!(
        store
            .product_labels(Grocer::Weee)
            .await
            .expect("labels")
            .len(),
        1
    );
}

/// ADR 0041: the page of the merges lists the aliases of FreshDirect only, and an alias does
/// not move to a product of the other grocer.
#[tokio::test]
async fn a_merge_is_of_the_products_of_one_grocer() {
    use qrtrmastr::application::ports::{AliasRequest, Catalog, StoreError};
    use qrtrmastr::domain::identity::normalize_for;
    use qrtrmastr::domain::merge::Move;
    use qrtrmastr::domain::states::SoldBy;
    let store = SqliteStore::in_memory().await.expect("open");
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mut aliases = Vec::new();
    for (grocer, raw_name) in [
        (Grocer::Freshdirect, "Jasmine Rice - (5 lb)"),
        (Grocer::Freshdirect, "Rice, Jasmine - (5 lb)"),
        (Grocer::Weee, "Jasmine Rice 5lb"),
    ] {
        let alias = store
            .resolve_alias(&AliasRequest {
                grocer,
                normalized: &normalize_for(grocer, raw_name),
                raw_name,
                sold_by: SoldBy::Each,
                department: None,
                product_url_path: None,
            })
            .await
            .expect("alias");
        aliases.push(alias);
    }
    let overview = store.alias_overviews(Grocer::FIRST).await.expect("aliases");
    assert_eq!(overview.len(), 2);
    assert!(overview.iter().all(|row| row.facts.alias != aliases[2]));
    // The names of Weee are a list of their own.
    let of_weee = store.alias_overviews(Grocer::Weee).await.expect("aliases");
    assert_eq!(of_weee.len(), 1);
    assert_eq!(of_weee[0].facts.alias, aliases[2]);
    let product_of = |alias: i64| {
        let pool = store.pool().clone();
        async move {
            let (product,): (i64,) =
                sqlx::query_as("select product_id from product_aliases where id = ?1")
                    .bind(alias)
                    .fetch_one(&pool)
                    .await
                    .expect("the alias");
            product
        }
    };
    let of_weee = ProductId::new(product_of(aliases[2].get()).await).expect("id");
    let of_freshdirect = ProductId::new(product_of(aliases[0].get()).await).expect("id");
    // To a product of the other grocer: refused, and nothing changes.
    let refused = store
        .move_aliases(&[Move {
            alias: aliases[1],
            to: of_weee,
        }])
        .await;
    assert!(
        matches!(refused, Err(StoreError::InvalidRow { .. })),
        "{refused:?}"
    );
    assert_ne!(product_of(aliases[1].get()).await, of_weee.get());
    // To a product of its own grocer: done.
    store
        .move_aliases(&[Move {
            alias: aliases[1],
            to: of_freshdirect,
        }])
        .await
        .expect("the move");
    assert_eq!(product_of(aliases[1].get()).await, of_freshdirect.get());
}

/// Two names of Weee of one size become one product with the merge of Weee, and the merge
/// of FreshDirect does not know them.
#[tokio::test]
async fn two_names_of_weee_of_one_size_are_merged_by_the_merge_of_weee() {
    use qrtrmastr::application::merge::{ApplyError, MergeProducts};
    use qrtrmastr::application::ports::{AliasRequest, Catalog};
    use qrtrmastr::domain::identity::normalize_for;
    use qrtrmastr::domain::merge::{MergeError, Wanted};
    use qrtrmastr::domain::states::SoldBy;
    let store = SqliteStore::in_memory().await.expect("open");
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mut aliases = Vec::new();
    for raw_name in [
        "Brown Rice 15lb",
        "Whole Grain Brown Rice 15lb",
        "Brown Rice 5lb",
    ] {
        let alias = store
            .resolve_alias(&AliasRequest {
                grocer: Grocer::Weee,
                normalized: &normalize_for(Grocer::Weee, raw_name),
                raw_name,
                sold_by: SoldBy::Each,
                department: None,
                product_url_path: None,
            })
            .await
            .expect("alias");
        aliases.push(alias);
    }
    let of_weee = MergeProducts::new(store.clone()).for_grocer(Grocer::Weee);
    assert_eq!(of_weee.overview().await.expect("overview").aliases.len(), 3);
    let one_item = Wanted {
        items: vec![vec![aliases[0], aliases[1]]],
        apart: Vec::new(),
    };
    // The merge of FreshDirect has no such names: nothing changes.
    let refused = MergeProducts::new(store.clone()).apply(&one_item).await;
    assert!(
        matches!(
            refused,
            Err(ApplyError::Refused(MergeError::UnknownAlias(_)))
        ),
        "{refused:?}"
    );
    let products = || async {
        let rows: Vec<(i64,)> =
            sqlx::query_as("select product_id from product_aliases order by id")
                .fetch_all(store.pool())
                .await
                .expect("the aliases");
        rows.into_iter().map(|(id,)| id).collect::<Vec<_>>()
    };
    let before = products().await;
    assert_ne!(before[0], before[1]);
    // The merge of Weee makes the two names one product, and the other size stays apart.
    let applied = of_weee.apply(&one_item).await.expect("the merge");
    assert_eq!(applied.moved, 1);
    let after = products().await;
    assert_eq!(after[0], after[1]);
    assert_ne!(after[0], after[2]);
    // Two sizes are never one item, for Weee as for FreshDirect.
    let two_sizes = Wanted {
        items: vec![vec![aliases[0], aliases[2]]],
        apart: Vec::new(),
    };
    assert!(matches!(
        of_weee.apply(&two_sizes).await,
        Err(ApplyError::Refused(MergeError::DifferentSizes(_, _)))
    ));
}

// ---------------------------------------------------------------------------------------------
// The run of the rule of the close products over a store of a person (ADR 0042, the Runs).
// ---------------------------------------------------------------------------------------------

/// The run that fills the Runs table of ADR 0042, over a copy of the store of a person,
/// outside the repository. For each of the latest 200 orders of the first grocer, the order
/// list is the essentials of the habit rule that are not in stock on the day of the
/// delivery, from the orders before it (each product of the habit rule when
/// `QM_CLOSE_TRIAL_ALL_HABITS` is set); a line is not bought when the order has no product of that name, and a purchase is
/// on no line when the list has no product of its name. The run prints counts and no name,
/// unless `QM_CLOSE_TRIAL_NAMES` is set. The file is copied first, and the copy is read.
/// Run: `QM_CLOSE_TRIAL_DATABASE=... cargo test --test sqlite_store close_rule_over -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "needs QM_CLOSE_TRIAL_DATABASE, a copy of the database file of a person"]
async fn the_close_rule_over_a_local_store() {
    use qrtrmastr::application::ports::Comparisons;
    use qrtrmastr::domain::close::{WordWeights, questions};
    use qrtrmastr::domain::ids::ProductId;
    use qrtrmastr::domain::order_list::NamedProduct;
    use qrtrmastr::domain::recommend::habit;
    use qrtrmastr::domain::states::Grocer;
    use std::collections::{BTreeMap, BTreeSet};

    let given = std::env::var("QM_CLOSE_TRIAL_DATABASE").expect("QM_CLOSE_TRIAL_DATABASE is set");
    let folder = tempfile::tempdir().expect("a folder");
    let copy = folder.path().join("trial.sqlite");
    std::fs::copy(given, &copy).expect("the file is copied");
    let store = SqliteStore::open(&copy).await.expect("the copy opens");

    let purchases = store.purchases(Grocer::FIRST).await.expect("purchases");
    let ids: Vec<ProductId> = purchases
        .iter()
        .map(|purchase| purchase.product)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let named: BTreeMap<ProductId, NamedProduct> = store
        .named_products(&ids)
        .await
        .expect("names")
        .into_iter()
        .map(|product| (product.id, product))
        .collect();
    let weights = WordWeights::of_names(
        named
            .values()
            .map(|product| product.name.as_str())
            .collect::<BTreeSet<_>>(),
    );
    let orders: Vec<_> = purchases
        .iter()
        .map(|purchase| (purchase.delivery_date, purchase.order_number.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let all_habits = std::env::var("QM_CLOSE_TRIAL_ALL_HABITS").is_ok();
    let (mut lines, mut asked, mut orders_asked) = (0_usize, 0_usize, 0_usize);
    let mut by_score: BTreeMap<u16, usize> = BTreeMap::new();
    let mut shown: Vec<(u16, String, String)> = Vec::new();
    let latest = orders.iter().rev().take(200).rev();
    let mut run = 0_usize;
    for (day, number) in latest {
        let before: Vec<_> = purchases
            .iter()
            .filter(|purchase| purchase.delivery_date < *day)
            .cloned()
            .collect();
        let bought: BTreeSet<ProductId> = purchases
            .iter()
            .filter(|purchase| &purchase.order_number == number)
            .map(|purchase| purchase.product)
            .collect();
        // The essentials that are not in stock: the rows that the screen ticks for the person.
        let listed: BTreeSet<ProductId> = habit(&before, *day)
            .into_iter()
            .filter(|suggested| {
                all_habits
                    || (suggested.is_essential()
                        && suggested.stocked_until.is_none_or(|until| until <= *day))
            })
            .map(|suggested| suggested.product)
            .collect();
        let name_of = |id: &ProductId| named.get(id).map(|product| product.name.to_lowercase());
        let bought_names: BTreeSet<_> = bought.iter().filter_map(name_of).collect();
        let listed_names: BTreeSet<_> = listed.iter().filter_map(name_of).collect();
        // A product of the same name in another size is bought by R20 of ADR 0039.
        let not_bought: Vec<NamedProduct> = listed
            .iter()
            .filter_map(|id| named.get(id))
            .filter(|product| !bought_names.contains(&product.name.to_lowercase()))
            .cloned()
            .collect();
        let unlisted: Vec<NamedProduct> = bought
            .iter()
            .filter_map(|id| named.get(id))
            .filter(|product| !listed_names.contains(&product.name.to_lowercase()))
            .cloned()
            .collect();
        let found = questions(&not_bought, &unlisted, &weights, &[]);
        run += 1;
        lines += not_bought.len();
        let of_order = found.iter().flatten().count();
        asked += of_order;
        orders_asked += usize::from(of_order > 0);
        for (wanted, question) in not_bought.iter().zip(&found) {
            let Some(question) = question else { continue };
            let score = question.closeness.thousandths();
            *by_score.entry(score / 100).or_default() += 1;
            if let Some(got) = named.get(&question.bought) {
                shown.push((score, wanted.name.clone(), got.name.clone()));
            }
        }
    }
    println!(
        "orders {run}, lines that were not bought {lines}, questions {asked}, orders with a question {orders_asked}"
    );
    for (tenth, count) in &by_score {
        println!("score from 0.{tenth}: {count}");
    }
    if std::env::var("QM_CLOSE_TRIAL_NAMES").is_ok() {
        shown.sort();
        for (score, wanted, got) in shown {
            println!("{score}\t{wanted}\t{got}");
        }
    }
}
