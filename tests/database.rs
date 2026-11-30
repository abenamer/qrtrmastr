//! Integration tests against a real PostgreSQL (REAS-TEST-001). `#[sqlx::test]` creates a fresh
//! database per test from `DATABASE_URL`; CI sets it, and `docs/runbooks/develop.md` says how to
//! set it locally. Migrations are applied through the store, not by the harness, so the store's
//! own path is what is tested.
use qrtrmastr::adapters::postgres::PostgresStore;
use qrtrmastr::application::migrate::Migrate;
use sqlx::PgPool;

#[sqlx::test(migrations = false)]
async fn migrating_twice_applies_everything_once(pool: PgPool) {
    let migrate = Migrate::new(PostgresStore::from_pool(pool));

    let first = migrate.run().await.expect("first migration run");
    assert_eq!(first.already_applied, 0);
    assert_eq!(first.applied.len(), 11, "{:?}", first.applied);
    assert!(
        first.applied[0].ends_with("raw mail"),
        "{:?}",
        first.applied
    );

    let second = migrate.run().await.expect("second migration run");
    assert!(second.applied.is_empty(), "{:?}", second.applied);
    assert_eq!(second.already_applied, 11);
}

#[sqlx::test(migrations = false)]
async fn the_schema_has_the_tables_the_mvp_reads(pool: PgPool) {
    Migrate::new(PostgresStore::from_pool(pool.clone()))
        .run()
        .await
        .expect("migrations");

    let tables: Vec<(String,)> = sqlx::query_as(
        "select table_name::text from information_schema.tables \
         where table_schema = 'public' and table_type = 'BASE TABLE' order by table_name",
    )
    .fetch_all(&pool)
    .await
    .expect("list tables");
    let names: Vec<&str> = tables.iter().map(|(name,)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "_sqlx_migrations",
            "grocery_order_lines",
            "grocery_orders",
            "home_swaps",
            "list_additions",
            "order_line_anomalies",
            "parse_attempts",
            "product_aliases",
            "product_preferences",
            "products",
            "raw_messages",
            "restaurant_order_lines",
            "restaurant_orders",
            "shop_choices",
        ]
    );

    let (views,): (i64,) = sqlx::query_as(
        "select count(*) from information_schema.views where table_name = 'purchases'",
    )
    .fetch_one(&pool)
    .await
    .expect("count views");
    assert_eq!(views, 1);
}

#[sqlx::test(migrations = false)]
async fn a_message_with_an_unknown_kind_is_refused_by_the_check_constraint(pool: PgPool) {
    Migrate::new(PostgresStore::from_pool(pool.clone()))
        .run()
        .await
        .expect("migrations");

    let result = sqlx::query(
        "insert into raw_messages \
           (message_key, key_kind, received_at, subject, kind, dkim_pass, source_sha256, redaction_version) \
         values ('k1', 'message_id', now(), 'subject', 'bogus', true, '\\x00', 1)",
    )
    .execute(&pool)
    .await;

    let message = result.expect_err("the insert must fail").to_string();
    assert!(message.contains("raw_messages_kind_check"), "{message}");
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
async fn insert_raw_row(pool: &PgPool, kind: &str, text: &str, hash: &[u8]) -> i64 {
    let (id,): (i64,) = sqlx::query_as(
        "insert into raw_messages \
           (message_key, key_kind, received_at, subject, kind, dkim_pass, body_html, \
            source_sha256, redaction_version) \
         values ($1, $2, now(), 'subject', 'receipt', true, '<p>stored</p>', $3, 1) \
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

#[sqlx::test(migrations = false)]
async fn a_stored_message_is_found_by_its_key_and_only_under_its_kind(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_receipt_whose_amounts_cannot_be_added_is_a_failed_attempt_and_no_order(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_price_that_no_column_holds_does_not_stop_the_messages_after_it(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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
            "select count(*) from grocery_order_lines where final_price >= 99999999.99"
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

#[sqlx::test(migrations = false)]
async fn a_product_name_that_no_index_holds_does_not_stop_the_messages_after_it(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_name_too_long_for_an_alias_from_any_parser_is_a_failed_attempt(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_message_id_that_no_index_holds_is_stored_under_the_hash(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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
             where key_kind = 'sha256' and message_key = encode(source_sha256, 'hex')"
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

#[sqlx::test(migrations = false)]
async fn a_mail_with_a_nul_character_in_its_body_does_not_stop_the_import(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_row_of_before_with_a_stored_page_is_parsed_from_it_once(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // A row as the program stored it until 2026-11-24: never parsed, with its redacted
    // page. No import of this run read its mail.
    insert_raw_row(&pool, "message_id", "old@mail.example", b"an older row").await;
    let none = ReceivedPages::default();
    let first = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &none)
        .await
        .expect("parse");
    // The stored page is read: `<p>stored</p>` is a layout that no parser knows.
    assert_eq!(
        (first.pending, first.unsupported, first.not_in_this_run),
        (1, 1, 0)
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 1);
    // After that attempt the row waits for its mail, as a row of today does: the stored
    // page is not read on each run.
    let second = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &none)
        .await
        .expect("parse");
    assert_eq!(
        (second.pending, second.unsupported, second.not_in_this_run),
        (1, 0, 1)
    );
    assert_eq!(count(&pool, "select count(*) from parse_attempts").await, 1);
}

#[sqlx::test(migrations = false)]
async fn the_stored_text_of_older_rows_is_emptied_and_the_orders_stay(pool: PgPool) {
    use qrtrmastr::adapters::postgres::StoredMailText;
    let store = PostgresStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    // An import of today: a receipt with its order, and no text of the mail.
    let imported = ImportMail::new(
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
    ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    let nothing = StoredMailText {
        messages: 0,
        anomalies: 0,
        never_parsed: 0,
    };
    assert_eq!(store.stored_mail_text().await.expect("count"), nothing);

    // Two rows as a version of before stored them, with a subject and a body, and each
    // anomaly of the order with its cells.
    insert_raw_row(&pool, "message_id", "old-1@mail.example", b"old one").await;
    insert_raw_row(&pool, "message_id", "old-2@mail.example", b"old two").await;
    let anomalies = sqlx::query("update order_line_anomalies set raw_cells = '[\"Credit Card\"]'")
        .execute(&pool)
        .await
        .expect("the cells")
        .rows_affected();
    assert!(anomalies > 0, "the fixture has a row that no rule reads");
    // The two rows of before are receipts in state `fetched` with a page: no parser has
    // read them. A third row holds a text part and no page.
    sqlx::query(
        "insert into raw_messages \
           (message_key, key_kind, received_at, subject, kind, dkim_pass, body_text, \
            source_sha256, redaction_version) \
         values ('old-3@mail.example', 'message_id', now(), '', 'placed', true, 'text', \
                 '\\x0303', 1)",
    )
    .execute(&pool)
    .await
    .expect("the row with a text part only");
    let held = StoredMailText {
        messages: 3,
        anomalies,
        never_parsed: 2,
    };
    assert_eq!(store.stored_mail_text().await.expect("count"), held);
    // What the command must not change, as one text for each table: the state columns of
    // the messages, the lines, the orders and the attempts.
    let unchanged = [
        "select coalesce(string_agg(concat_ws('|', message_key, key_kind, kind, parse_state, \
           version, order_number, encode(source_sha256, 'hex')), ';' order by id), '') \
         from raw_messages",
        "select coalesce(string_agg(l::text, ';' order by order_number, line_no), '') \
         from grocery_order_lines l",
        "select coalesce(string_agg(o::text, ';' order by order_number), '') from grocery_orders o",
        "select coalesce(string_agg(a::text, ';' order by id), '') from parse_attempts a",
    ];
    let mut before = Vec::new();
    for sql in unchanged {
        let (text,): (String,) = sqlx::query_as(sql).fetch_one(&pool).await.expect("a text");
        assert!(!text.is_empty(), "{sql}");
        before.push(text);
    }
    let orders = count(&pool, "select count(*) from grocery_orders").await;
    let lines = count(&pool, "select count(*) from grocery_order_lines").await;
    assert!(orders == 1 && lines > 0);

    // The command: it says what it changed, and a second run changes nothing.
    assert_eq!(store.erase_stored_mail_text().await.expect("erase"), held);
    assert_eq!(store.stored_mail_text().await.expect("count"), nothing);
    assert_eq!(
        store.erase_stored_mail_text().await.expect("erase"),
        nothing
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages \
             where subject <> '' or body_html is not null or body_text is not null \
                or redaction_version <> 0"
        )
        .await,
        0
    );
    // What stays, to the letter: the state columns of each message, each line, each order and
    // each attempt.
    for (sql, was) in unchanged.into_iter().zip(&before) {
        let (text,): (String,) = sqlx::query_as(sql).fetch_one(&pool).await.expect("a text");
        assert_eq!(&text, was, "{sql}");
    }
    assert_eq!(count(&pool, "select count(*) from raw_messages").await, 4);
    // A receipt whose page is emptied before a parser read it waits for its mail: a parse
    // run writes no attempt for it and leaves its state.
    let attempts = count(&pool, "select count(*) from parse_attempts").await;
    let waiting = ParsePending::new(store.clone(), Registry::default())
        .run(Platform::Freshdirect, &ReceivedPages::default())
        .await
        .expect("parse");
    assert_eq!(
        (waiting.not_in_this_run, waiting.failed),
        (2, 0),
        "{waiting:?}"
    );
    // No parser has read the two, so the report names them: their mail must be read.
    assert_eq!(waiting.never_read, 2);
    assert_eq!(
        count(&pool, "select count(*) from parse_attempts").await,
        attempts
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where message_key like 'old-%@mail.example'"
        )
        .await,
        3
    );
    assert_eq!(
        count(&pool, "select count(*) from grocery_orders").await,
        orders
    );
    assert_eq!(
        count(&pool, "select count(*) from grocery_order_lines").await,
        lines
    );
    assert_eq!(
        count(&pool, "select count(*) from order_line_anomalies").await,
        i64::try_from(anomalies).expect("a count")
    );
}

#[sqlx::test(migrations = false)]
async fn a_stored_key_that_does_not_fit_its_kind_is_an_invalid_row(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_long_key_that_an_older_version_stored_does_not_stop_a_run(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    let (n,): (i64,) = sqlx::query_as(sql).fetch_one(pool).await.expect(sql);
    n
}

#[sqlx::test(migrations = false)]
async fn importing_the_same_export_twice_stores_everything_once(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

    // Nothing that a mail says reached the table of the messages: no row has a subject or
    // a body, and each row says so with the redaction version 0. The receipts of the
    // fixture hold the name, the address, the phone number and the card of a made-up person.
    assert!(count(&pool, "select count(*) from raw_messages").await > 0);
    let with_text = count(
        &pool,
        "select count(*) from raw_messages \
         where subject <> '' or body_html is not null or body_text is not null \
            or redaction_version <> 0",
    )
    .await;
    assert_eq!(with_text, 0);
    // And what the parser extracted holds none of it: the lines are products.
    let personal = count(
        &pool,
        "select count(*) from grocery_order_lines \
         where raw_name ilike '%Imaginary Street%' or raw_name ilike '%555-0199%' \
            or raw_name ilike '%pat.example@%' or raw_name ilike '%Pat Example%'",
    )
    .await;
    assert_eq!(personal, 0);
    // A row of a receipt that no rule of the parser read is text of the mail as it came. Its
    // place and the reason are stored, and no cell of it. The fixture has such rows.
    assert!(count(&pool, "select count(*) from order_line_anomalies").await > 0);
    assert_eq!(
        count(
            &pool,
            "select count(*) from order_line_anomalies where raw_cells <> '[]'::jsonb"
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

#[sqlx::test(migrations = false)]
async fn the_gap_rule_reads_the_stored_purchases(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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
    let simple = Due::new(PostgresStore::from_pool(pool), Thresholds::default())
        .run_simple()
        .await
        .expect("simple");
    assert!(simple.rows.is_empty());
}

#[sqlx::test(migrations = false)]
async fn the_simple_rule_names_the_product_that_the_last_order_lacks(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_muted_product_is_in_no_report_and_each_row_has_the_label_of_its_product(pool: PgPool) {
    use qrtrmastr::application::recommend::HabitOptions;

    let store = PostgresStore::from_pool(pool.clone());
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
        "insert into product_preferences (product_id, muted) \
         select id, display_name not like 'Plum%' from products \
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

#[sqlx::test(migrations = false)]
async fn a_muted_product_is_not_among_the_reminders(pool: PgPool) {
    use qrtrmastr::application::recommend::HabitOptions;

    let store = PostgresStore::from_pool(pool.clone());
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
        "insert into product_preferences (product_id, muted) \
         select id, true from products where display_name = 'Plum Tomatoes'",
    )
    .execute(&pool)
    .await
    .expect("the preference");
    assert!(reminders().await.is_empty());
}

#[sqlx::test(migrations = false)]
async fn a_stale_version_changes_no_row(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn of_two_writers_that_read_one_message_exactly_one_changes_it(pool: PgPool) {
    // REAS-STATE-003: the expected version is a fencing token. Two writers read the same row
    // and write at the same time, each on its own connection; one changes the row and the
    // other gets a conflict and leaves nothing.
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_write_that_fails_late_in_the_transaction_leaves_nothing_of_it(pool: PgPool) {
    // REAS-DATA-002: the attempt, the order, its lines and the state of the message are one
    // transaction. Here the version is right and the order is written; the first line then
    // names an alias that does not exist, which the database refuses.
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_restaurant_receipt_is_stored_under_its_platform_and_waits_for_a_parser(pool: PgPool) {
    let store = PostgresStore::from_pool(pool.clone());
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
           (platform, message_key, key_kind, received_at, subject, kind, dkim_pass, source_sha256, redaction_version) \
         values ('ubereats', 'k9', 'message_id', now(), 'subject', 'receipt', true, '\\x09', 1)",
    )
    .execute(&pool)
    .await;
    let message = unknown.expect_err("the insert must fail").to_string();
    assert!(message.contains("raw_messages_platform_check"), "{message}");
}

#[sqlx::test(migrations = false)]
async fn a_receipt_without_a_dkim_pass_is_parsed_and_its_order_is_tagged_non_verified(
    pool: PgPool,
) {
    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn an_addition_keeps_its_reason_and_is_listed_until_a_later_order(pool: PgPool) {
    use qrtrmastr::application::list::ManageList;
    use qrtrmastr::application::recommend::HabitOptions;
    use qrtrmastr::domain::list::ItemText;
    use qrtrmastr::domain::states::AddReason;

    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_text_with_the_characters_of_sql_is_stored_and_read_back_as_that_text(pool: PgPool) {
    use qrtrmastr::application::list::ManageList;
    use qrtrmastr::application::ports::ShoppingList;
    use qrtrmastr::domain::list::ItemText;
    use qrtrmastr::domain::states::AddReason;

    let store = PostgresStore::from_pool(pool.clone());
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

    let open = store.open_additions().await.expect("open additions");
    let read_back: Vec<&str> = open.iter().map(|a| a.item.as_str()).collect();
    assert_eq!(read_back, [hostile, plain]);
}

#[sqlx::test(migrations = false)]
async fn a_merge_makes_two_names_one_product_and_can_be_taken_apart(pool: PgPool) {
    use qrtrmastr::application::merge::{ApplyError, MergeProducts};
    use qrtrmastr::application::ports::{AliasRequest, Catalog};
    use qrtrmastr::domain::identity::normalize;
    use qrtrmastr::domain::merge::{MergeError, Wanted};
    use qrtrmastr::domain::states::SoldBy;

    let store = PostgresStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mut made = Vec::new();
    for raw_name in [
        "Homestyle Waffles - (24 ct)",
        "Waffles, Homestyle - (24 ct)",
        "Homestyle Waffles - (10 ct)",
    ] {
        let alias = store
            .resolve_alias(&AliasRequest {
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
    let products = |pool: PgPool| async move {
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

#[sqlx::test(migrations = false)]
async fn a_move_to_a_product_that_is_not_there_changes_nothing(pool: PgPool) {
    use qrtrmastr::application::ports::{AliasRequest, Catalog, StoreError};
    use qrtrmastr::domain::identity::normalize;
    use qrtrmastr::domain::ids::ProductId;
    use qrtrmastr::domain::merge::Move;
    use qrtrmastr::domain::states::SoldBy;

    let store = PostgresStore::from_pool(pool.clone());
    Migrate::new(store.clone()).run().await.expect("migrations");
    let mut made = Vec::new();
    for raw_name in ["Oat Milk - (1 qt)", "Milk, Oat - (1 qt)"] {
        let normalized = normalize(raw_name);
        let request = AliasRequest {
            normalized: &normalized,
            raw_name,
            sold_by: SoldBy::Each,
            department: None,
            product_url_path: None,
        };
        made.push(store.resolve_alias(&request).await.expect("alias"));
    }
    let overview = store.alias_overviews().await.expect("aliases");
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
    assert_eq!(store.alias_overviews().await.expect("aliases"), overview);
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

#[sqlx::test(migrations = false)]
async fn a_seamless_receipt_becomes_an_order_with_its_dishes_and_is_parsed_again_when_partial(
    pool: PgPool,
) {
    use qrtrmastr::adapters::receipts::seamless::MealParsers;
    use qrtrmastr::application::meals::ParseMeals;

    let store = PostgresStore::from_pool(pool.clone());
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

    let orders: Vec<(
        String,
        String,
        jiff_sqlx::Date,
        bool,
        Option<String>,
        String,
    )> = sqlx::query_as(
        "select platform, restaurant_name, ordered_on, reconciled, order_ref, parser_name \
         from restaurant_orders order by restaurant_name",
    )
    .fetch_all(&pool)
    .await
    .expect("orders");
    let orders: Vec<_> = orders
        .into_iter()
        .map(|(platform, name, day, reconciled, order_ref, parser)| {
            (
                platform,
                name,
                day.to_jiff().to_string(),
                reconciled,
                order_ref,
                parser,
            )
        })
        .collect();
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
    let dishes: Vec<(i32, String, Option<String>, String, String)> = sqlx::query_as(
        "select l.line_no, l.dish_name, l.detail, l.quantity::text, l.price::text \
         from restaurant_order_lines l join restaurant_orders o on o.id = l.order_id \
         where o.restaurant_name = 'Example Noodle Bar' order by l.line_no",
    )
    .fetch_all(&pool)
    .await
    .expect("dishes");
    assert_eq!(
        dishes,
        [
            (
                1,
                "Dan Dan Noodles".to_owned(),
                None,
                "1.000".to_owned(),
                "14.50".to_owned()
            ),
            (
                2,
                "Dumplings".to_owned(),
                Some("Chili oil".to_owned()),
                "2.000".to_owned(),
                "13.00".to_owned()
            ),
        ]
    );
    // No text of the mail is stored beside what the parser read.
    assert_eq!(
        count(
            &pool,
            "select count(*) from raw_messages where subject <> '' or body_html is not null"
        )
        .await,
        0
    );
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

#[sqlx::test(migrations = false)]
async fn an_unsorted_mail_with_an_order_is_read_and_a_second_mail_of_an_order_writes_no_second_order(
    pool: PgPool,
) {
    use qrtrmastr::adapters::receipts::seamless::MealParsers;
    use qrtrmastr::application::meals::ParseMeals;

    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_square_receipt_is_stored_only_for_a_shop_that_the_user_named_as_food(pool: PgPool) {
    use qrtrmastr::adapters::receipts::seamless::MealParsers;
    use qrtrmastr::application::meals::ParseMeals;
    use qrtrmastr::application::ports::ShopChoices;
    use qrtrmastr::domain::meal::MealName;

    let store = PostgresStore::from_pool(pool.clone());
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
            "select count(*) from shop_choices where name ilike '%clinic%'"
        )
        .await,
        0
    );
    // The positive control of that count: the bakery is there by name.
    assert_eq!(
        count(
            &pool,
            "select count(*) from shop_choices where name ilike '%bakery%'"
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
            "select count(*) from restaurant_order_lines where dish_name ilike '%payment%'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from parse_attempts where error ilike '%clinic%'"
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
            "select count(*) from shop_choices where food is false and first_seen <> to_timestamp(0)"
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

#[sqlx::test(migrations = false)]
async fn the_dishes_of_the_stored_orders_are_counted_with_their_options(pool: PgPool) {
    use qrtrmastr::adapters::receipts::seamless::MealParsers;
    use qrtrmastr::application::eaten::{EatenOptions, WhatWeEat};
    use qrtrmastr::application::meals::ParseMeals;

    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_home_swap_is_stored_changed_and_removed_by_its_words(pool: PgPool) {
    use qrtrmastr::application::ports::HomeSwaps;
    use qrtrmastr::domain::swap::Swap;

    let store = PostgresStore::from_pool(pool.clone());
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

#[sqlx::test(migrations = false)]
async fn a_basket_names_the_product_that_the_stored_orders_have_and_the_swap_of_the_store(
    pool: PgPool,
) {
    use qrtrmastr::adapters::recipes;
    use qrtrmastr::application::basket::FillBasket;
    use qrtrmastr::application::ports::HomeSwaps;
    use qrtrmastr::domain::swap::Swap;

    let store = PostgresStore::from_pool(pool.clone());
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

    let book = recipes::built_in().expect("the recipes of the source");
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

#[sqlx::test(migrations = false)]
async fn the_copy_into_sqlite_gives_each_port_the_answers_of_the_postgresql_store(pool: PgPool) {
    use qrtrmastr::adapters::receipts::seamless::MealParsers;
    use qrtrmastr::adapters::sqlite::SqliteStore;
    use qrtrmastr::application::list::ManageList;
    use qrtrmastr::application::meals::ParseMeals;
    use qrtrmastr::application::ports::{
        Catalog, HomeSwaps, MealStore, ShopChoice, ShopChoices, ShoppingList, StoreError,
    };
    use qrtrmastr::domain::list::ItemText;
    use qrtrmastr::domain::meal::MealName;
    use qrtrmastr::domain::states::AddReason;
    use qrtrmastr::domain::swap::Swap;

    // A PostgreSQL store with a row in each table that a command writes.
    let old = PostgresStore::from_pool(pool.clone());
    Migrate::new(old.clone()).run().await.expect("migrations");
    let bakery = MealName::parse("Example Bakery").expect("name");
    let clinic = MealName::parse("Example Family Clinic").expect("name");
    let mails = Mails(vec![
        receipt_mail("12345678901", "Tuesday, March 3, 2026", "r1"),
        receipt_mail("12345678902", "Tuesday, March 10, 2026", "r2"),
        square_mail("q1", "Example Bakery", "Latte"),
        square_mail("q2", "Example Family Clinic", "Co Payment"),
    ]);
    let imported = ImportMail::new(mails, reader(), old.clone())
        .run()
        .await
        .expect("import");
    ParsePending::new(old.clone(), Registry::default())
        .run(Platform::Freshdirect, &imported.pages)
        .await
        .expect("parse");
    let meals = ParseMeals::new(old.clone(), MealParsers);
    meals
        .run(Platform::Square, &imported.pages)
        .await
        .expect("the shops wait");
    old.choose(Platform::Square, &bakery, true)
        .await
        .expect("food");
    old.choose(Platform::Square, &clinic, false)
        .await
        .expect("no food");
    meals
        .run(Platform::Square, &imported.pages)
        .await
        .expect("the bakery is read");
    old.put_swap(&Swap::new("rice", "brown rice", true).expect("swap"))
        .await
        .expect("put");
    ManageList::new(old.clone())
        .add(
            ItemText::parse("oat milk").expect("text"),
            AddReason::NewFood,
            jiff::civil::date(2026, 3, 11),
        )
        .await
        .expect("an addition");
    sqlx::query(
        "insert into product_preferences (product_id, muted) \
         select id, true from products where display_name like 'Lactaid%'",
    )
    .execute(&pool)
    .await
    .expect("a muted product");

    let new = SqliteStore::in_memory().await.expect("open");
    Migrate::new(new.clone()).run().await.expect("migrations");
    let copied = new.copy_from_postgres(&pool).await.expect("the copy");
    // Each table has the number of rows of PostgreSQL.
    for (table, rows) in &copied.0 {
        let in_old: (i64,) =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("select count(*) from {table}")))
                .fetch_one(&pool)
                .await
                .expect("count");
        assert_eq!(i64::try_from(*rows).expect("a count"), in_old.0, "{table}");
    }
    let rows_of = |table: &str| {
        copied
            .0
            .iter()
            .find(|(name, _)| *name == table)
            .map(|(_, rows)| *rows)
    };
    assert_eq!(rows_of("raw_messages"), Some(4));
    assert_eq!(rows_of("grocery_orders"), Some(2));
    assert_eq!(rows_of("grocery_order_lines"), Some(12));
    assert_eq!(rows_of("restaurant_orders"), Some(1));
    assert_eq!(rows_of("shop_choices"), Some(2));
    assert_eq!(rows_of("home_swaps"), Some(1));
    assert_eq!(rows_of("list_additions"), Some(1));
    assert_eq!(rows_of("product_preferences"), Some(1));

    // Each port gives the same answer over the two stores.
    let sorted = |mut purchases: Vec<qrtrmastr::domain::recommend::Purchase>| {
        purchases.sort_by(|a, b| {
            (a.order_number.as_str(), a.product.get())
                .cmp(&(b.order_number.as_str(), b.product.get()))
        });
        purchases
    };
    let purchases = sorted(new.purchases().await.expect("purchases"));
    assert_eq!(purchases, sorted(old.purchases().await.expect("purchases")));
    assert_eq!(purchases.len(), 12);
    assert_eq!(
        new.delivery_dates().await.expect("dates"),
        old.delivery_dates().await.expect("dates")
    );
    assert_eq!(
        new.muted_products().await.expect("muted"),
        old.muted_products().await.expect("muted")
    );
    assert_eq!(new.muted_products().await.expect("muted").len(), 1);
    assert_eq!(
        new.product_labels().await.expect("labels"),
        old.product_labels().await.expect("labels")
    );
    assert_eq!(
        new.alias_overviews().await.expect("aliases"),
        old.alias_overviews().await.expect("aliases")
    );
    assert_eq!(
        new.swaps().await.expect("swaps"),
        old.swaps().await.expect("swaps")
    );
    assert_eq!(
        new.open_additions().await.expect("additions"),
        old.open_additions().await.expect("additions")
    );
    let dishes = new.dish_lines().await.expect("dishes");
    assert_eq!(dishes, old.dish_lines().await.expect("dishes"));
    assert_eq!(dishes.len(), 1);
    assert_eq!(
        new.known_shops(Platform::Square).await.expect("shops"),
        old.known_shops(Platform::Square).await.expect("shops")
    );
    assert_eq!(
        new.known_keys().await.expect("keys"),
        old.known_keys().await.expect("keys")
    );
    assert_eq!(
        new.newest_received_at().await.expect("newest"),
        old.newest_received_at().await.expect("newest")
    );
    for platform in [Platform::Freshdirect, Platform::Square] {
        assert_eq!(
            new.pending(platform).await.expect("pending"),
            old.pending(platform).await.expect("pending"),
            "{platform}"
        );
    }
    // The key of a shop that PostgreSQL made is the key that the new store makes: the two
    // shops are known by their names, the one without food too, whose name no store has.
    assert_eq!(
        new.choice_of(Platform::Square, &bakery)
            .await
            .expect("read"),
        ShopChoice::Food
    );
    assert_eq!(
        new.choice_of(Platform::Square, &clinic)
            .await
            .expect("read"),
        ShopChoice::NoFood
    );
    assert_eq!(
        count_sqlite(&new, "select count(*) from shop_choices").await,
        2
    );
    // No text of a mail came over: the anomalies have no cell.
    assert_eq!(
        count_sqlite(
            &new,
            "select count(*) from order_line_anomalies where raw_cells <> '[]'"
        )
        .await,
        0
    );

    // A second copy is refused, and the store is as it was.
    let again = new.copy_from_postgres(&pool).await;
    assert!(
        matches!(
            again,
            Err(StoreError::InvalidRow {
                table: "raw_messages",
                ..
            })
        ),
        "{again:?}"
    );
    assert_eq!(
        count_sqlite(&new, "select count(*) from raw_messages").await,
        4
    );
    // A new row after the copy gets a new number: the next swap is not the first again.
    assert!(
        new.put_swap(&Swap::new("coconut oil", "canola oil", true).expect("swap"))
            .await
            .expect("put")
    );
    assert_eq!(new.swaps().await.expect("swaps").len(), 2);
}

async fn count_sqlite(store: &qrtrmastr::adapters::sqlite::SqliteStore, sql: &'static str) -> i64 {
    let (n,): (i64,) = sqlx::query_as(sql)
        .fetch_one(store.pool())
        .await
        .expect(sql);
    n
}
