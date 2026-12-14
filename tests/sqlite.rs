//! Tests of the store in SQLite (ADR 0032). They need no database server: each test opens a
//! database in memory or in a file of a temporary folder.
use qrtrmastr::adapters::sqlite::SqliteStore;
use qrtrmastr::application::migrate::Migrate;
use qrtrmastr::domain::states::{
    AddReason, BoughtBy, Grocer, KeyKind, LeaveOutEventKind, LeaveOutReason, ListOrigin,
    MessageKind, NotBoughtAnswer, OrderListState, PairAnswer, PairSource, ParseState, Platform,
    SetAside, SoldBy, SyncKind,
};

async fn migrated() -> SqliteStore {
    let store = SqliteStore::in_memory().await.expect("open");
    Migrate::new(store.clone()).run().await.expect("migrations");
    store
}

#[tokio::test]
async fn migrating_twice_applies_everything_once() {
    let store = SqliteStore::in_memory().await.expect("open");
    let first = Migrate::new(store.clone()).run().await.expect("first run");
    assert_eq!(
        first.applied,
        [
            "1 schema",
            "2 kept recipes",
            "3 leave out events",
            "4 order lists",
            "5 order list set aside",
            "6 order list still coming",
            "7 grocers",
            "8 weee platform",
            "9 order discount",
            "10 close answers"
        ],
        "{:?}",
        first.applied
    );
    assert_eq!(first.already_applied, 0);
    let second = Migrate::new(store).run().await.expect("second run");
    assert!(second.applied.is_empty());
    assert_eq!(second.already_applied, 10);
}

#[tokio::test]
async fn the_schema_has_the_tables_and_the_view_of_the_postgresql_store() {
    let store = migrated().await;
    let tables: Vec<(String,)> = sqlx::query_as(
        "select name from sqlite_master where type = 'table' and name not like 'sqlite_%' \
         order by name",
    )
    .fetch_all(store.pool())
    .await
    .expect("list tables");
    let names: Vec<&str> = tables.iter().map(|(name,)| name.as_str()).collect();
    // The same list as `the_schema_has_the_tables_the_mvp_reads` of `tests/database.rs`.
    assert_eq!(
        names,
        [
            "_sqlx_migrations",
            "days_away",
            "grocery_order_lines",
            "grocery_orders",
            "home_swaps",
            "kept_recipe_lines",
            "kept_recipes",
            "leave_out_events",
            "list_additions",
            "order_line_anomalies",
            "order_list_answers",
            "order_list_lines",
            "order_lists",
            "parse_attempts",
            "product_aliases",
            "product_pair_answers",
            "product_preferences",
            "products",
            "raw_messages",
            "receipt_pairings",
            "restaurant_order_lines",
            "restaurant_orders",
            "shop_choices",
            "syncs",
            "unlisted_purchases",
            "window_openings",
        ]
    );
    let views: Vec<(String,)> =
        sqlx::query_as("select name from sqlite_master where type = 'view'")
            .fetch_all(store.pool())
            .await
            .expect("list views");
    assert_eq!(views, [("purchases".to_owned(),)]);
}

/// Inserts a message with the given labels and says whether the store took it.
async fn message_is_taken(
    store: &SqliteStore,
    key: &str,
    platform: &str,
    key_kind: &str,
    kind: &str,
    state: &str,
) -> bool {
    sqlx::query(
        "insert into raw_messages (platform, message_key, key_kind, received_at, kind, \
         dkim_pass, source_sha256, parse_state, imported_at) \
         values (?, ?, ?, '2026-03-03T11:15:00Z', ?, 1, ?, ?, '2026-03-04T00:00:00Z')",
    )
    .bind(platform)
    .bind(key)
    .bind(key_kind)
    .bind(kind)
    .bind(key.as_bytes())
    .bind(state)
    .execute(store.pool())
    .await
    .is_ok()
}

#[tokio::test]
async fn each_label_of_the_domain_is_taken_and_another_text_is_refused() {
    let store = migrated().await;
    let mut n = 0;
    let mut key = || {
        n += 1;
        format!("k{n}")
    };
    for platform in Platform::ALL {
        assert!(
            message_is_taken(
                &store,
                &key(),
                platform.as_str(),
                "sha256",
                "receipt",
                "fetched"
            )
            .await,
            "{platform}"
        );
    }
    for key_kind in KeyKind::ALL {
        assert!(
            message_is_taken(
                &store,
                &key(),
                "toast",
                key_kind.as_str(),
                "receipt",
                "fetched"
            )
            .await
        );
    }
    for kind in MessageKind::ALL {
        assert!(
            message_is_taken(&store, &key(), "toast", "sha256", kind.as_str(), "fetched").await
        );
    }
    for state in ParseState::ALL {
        assert!(
            message_is_taken(&store, &key(), "toast", "sha256", "receipt", state.as_str()).await
        );
    }
    // The control: one other text in each place is refused.
    assert!(!message_is_taken(&store, &key(), "shop", "sha256", "receipt", "fetched").await);
    assert!(!message_is_taken(&store, &key(), "toast", "md5", "receipt", "fetched").await);
    assert!(!message_is_taken(&store, &key(), "toast", "sha256", "letter", "fetched").await);
    assert!(!message_is_taken(&store, &key(), "toast", "sha256", "receipt", "lost").await);

    for sold_by in SoldBy::ALL {
        sqlx::query(
            "insert into products (display_name, sold_by, created_at) values ('x', ?, 't')",
        )
        .bind(sold_by.as_str())
        .execute(store.pool())
        .await
        .expect("a way of selling of the domain");
    }
    for reason in AddReason::ALL {
        sqlx::query(
            "insert into list_additions (item_text, reason, added_on, created_at) \
             values ('milk', ?, '2026-03-03', 't')",
        )
        .bind(reason.as_str())
        .execute(store.pool())
        .await
        .expect("a reason of the domain");
    }
    let refused = sqlx::query(
        "insert into list_additions (item_text, reason, added_on, created_at) \
         values ('milk', 'whim', '2026-03-03', 't')",
    )
    .execute(store.pool())
    .await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn a_value_of_another_type_and_a_line_without_its_order_are_refused() {
    let store = migrated().await;
    // A strict table: a text is no number of cents.
    let text_for_cents = sqlx::query(
        "insert into restaurant_order_lines (order_id, line_no, dish_name, quantity_thousandths, \
         price_cents) values (1, 1, 'Soup', 1000, '3.50')",
    )
    .execute(store.pool())
    .await;
    assert!(text_for_cents.is_err());
    // The foreign keys are checked: no order has the number 1.
    let no_order = sqlx::query(
        "insert into restaurant_order_lines (order_id, line_no, dish_name, quantity_thousandths, \
         price_cents) values (1, 1, 'Soup', 1000, 350)",
    )
    .execute(store.pool())
    .await;
    let error = no_order.expect_err("no order").to_string();
    assert!(error.to_lowercase().contains("foreign key"), "{error}");
    // A truth value is 0 or 1.
    let two = sqlx::query(
        "insert into home_swaps (recipe_says, at_home, dietary, created_at) \
         values ('rice', 'brown rice', 2, 't')",
    )
    .execute(store.pool())
    .await;
    assert!(two.is_err());
    // The control: the same swap with 1 is taken.
    sqlx::query(
        "insert into home_swaps (recipe_says, at_home, dietary, created_at) \
         values ('rice', 'brown rice', 1, 't')",
    )
    .execute(store.pool())
    .await
    .expect("a swap");
}

#[tokio::test]
async fn a_file_is_made_and_keeps_its_rows_when_it_is_opened_again() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    {
        let store = SqliteStore::open(&path).await.expect("open");
        Migrate::new(store.clone()).run().await.expect("migrations");
        sqlx::query(
            "insert into home_swaps (recipe_says, at_home, created_at) \
             values ('rice', 'brown rice', 't')",
        )
        .execute(store.pool())
        .await
        .expect("a swap");
        store.pool().close().await;
    }
    let again = SqliteStore::open(&path).await.expect("open again");
    let report = Migrate::new(again.clone()).run().await.expect("migrations");
    assert_eq!((report.applied.len(), report.already_applied), (0, 10));
    let (swaps,): (i64,) = sqlx::query_as("select count(*) from home_swaps")
        .fetch_one(again.pool())
        .await
        .expect("count");
    assert_eq!(swaps, 1);

    // A file that is no database is an error of `open` or of the first statement, not a
    // new empty store.
    let other = folder.path().join("notes.txt");
    std::fs::write(&other, "this is no database, it is a note of some length").expect("write");
    let opened = SqliteStore::open(&other).await;
    let refused = match opened {
        Err(_) => true,
        Ok(store) => Migrate::new(store).run().await.is_err(),
    };
    assert!(refused);
}

#[tokio::test]
async fn a_shop_is_one_shop_in_any_capitals_also_with_letters_outside_ascii() {
    use qrtrmastr::application::ports::{ShopChoice, ShopChoices};
    use qrtrmastr::domain::meal::MealName;

    let store = migrated().await;
    let name = |text: &str| MealName::parse(text).expect("a name");
    let platform = Platform::Square;
    // SQLite makes small letters of ASCII only; the store compares the names itself.
    assert_eq!(
        store
            .choice_of(platform, &name("CAFÉ ÉCLAIR"))
            .await
            .expect("seen"),
        ShopChoice::Waiting
    );
    let changed = store
        .choose(platform, &name("café éclair"), true)
        .await
        .expect("chosen");
    assert!(changed.was_known);
    assert_eq!(
        store
            .choice_of(platform, &name("Café Éclair"))
            .await
            .expect("read"),
        ShopChoice::Food
    );
    let known = store.known_shops(platform).await.expect("shops");
    assert_eq!(
        (known.food.len(), known.waiting.len(), known.no_food),
        (1, 0, 0)
    );
    // The control: another name is another shop.
    assert_eq!(
        store
            .choice_of(platform, &name("Cafe Eclair"))
            .await
            .expect("seen"),
        ShopChoice::Waiting
    );
    // A shop without food keeps no name and no time.
    store
        .choose(platform, &name("CAFÉ éclair"), false)
        .await
        .expect("chosen");
    let rows: Vec<(Option<String>, String)> =
        sqlx::query_as("select name, first_seen from shop_choices where food = 0")
            .fetch_all(store.pool())
            .await
            .expect("rows");
    assert_eq!(rows, [(None, "1970-01-01T00:00:00.000000Z".to_owned())]);
}

#[tokio::test]
async fn a_stored_time_has_the_one_form_that_sorts() {
    use qrtrmastr::application::ports::{HomeSwaps, RawMessageStore};
    use qrtrmastr::domain::swap::Swap;

    let store = migrated().await;
    assert_eq!(store.newest_received_at().await.expect("none"), None);
    store
        .put_swap(&Swap::new("rice", "brown rice", false).expect("swap"))
        .await
        .expect("put");
    let (created,): (String,) = sqlx::query_as("select created_at from home_swaps")
        .fetch_one(store.pool())
        .await
        .expect("the time");
    // 2026-03-03T11:15:00.000000Z: 27 characters, six places of the second, and Z.
    assert_eq!(created.len(), 27, "{created}");
    assert!(
        created.ends_with('Z') && created.as_bytes().get(19) == Some(&b'.'),
        "{created}"
    );
    assert!(created.parse::<jiff::Timestamp>().is_ok());
}

#[tokio::test]
async fn a_copy_of_the_file_is_a_backup_that_opens_with_each_row() {
    use qrtrmastr::application::ports::HomeSwaps;
    use qrtrmastr::domain::swap::Swap;

    // REAS-DATA-003: the backup of the store is a copy of its file, and this is the restore.
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    let store = SqliteStore::open(&path).await.expect("open");
    Migrate::new(store.clone()).run().await.expect("migrations");
    let rice = Swap::new("rice", "brown rice", false).expect("swap");
    store.put_swap(&rice).await.expect("put");
    // The copy is made while the store is open and no statement runs, as between two
    // commands: the file is whole, and no second file holds a part of it.
    let names: Vec<String> = std::fs::read_dir(folder.path())
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names, ["qm.sqlite"]);
    let backup = folder.path().join("backup.sqlite");
    std::fs::copy(&path, &backup).expect("the copy");

    // A row after the backup is in the store and not in the backup.
    let oil = Swap::new("coconut oil", "canola oil", true).expect("swap");
    store.put_swap(&oil).await.expect("put");
    let restored = SqliteStore::open(&backup).await.expect("open the backup");
    assert_eq!(
        restored.swaps().await.expect("swaps"),
        std::slice::from_ref(&rice)
    );
    assert_eq!(store.swaps().await.expect("swaps"), [rice, oil]);
    // The backup has its schema: a migration run on it applies nothing.
    let report = Migrate::new(restored).run().await.expect("migrations");
    assert_eq!((report.applied.len(), report.already_applied), (0, 10));
}

#[tokio::test]
async fn the_lists_of_the_question_why_are_the_values_of_the_domain() {
    let store = migrated().await;
    sqlx::query(
        "insert into products (id, display_name, sold_by, created_at) values (1, 'Milk', 'each', 't')",
    )
    .execute(store.pool())
    .await
    .expect("a product");
    let insert = "insert into leave_out_events (product_id, kind, reason, happened_on, happened_at) \
                  values (1, ?1, ?2, '2026-12-10', 't')";
    for reason in LeaveOutReason::ALL {
        sqlx::query(insert)
            .bind(LeaveOutEventKind::Reason.as_str())
            .bind(reason.as_str())
            .execute(store.pool())
            .await
            .expect("a reason of the domain");
    }
    for kind in [LeaveOutEventKind::TickOff, LeaveOutEventKind::TickBack] {
        sqlx::query(insert)
            .bind(kind.as_str())
            .bind(None::<&str>)
            .execute(store.pool())
            .await
            .expect("a kind of the domain");
    }
    assert_eq!(LeaveOutEventKind::ALL.len(), 3);
    // A text of no list, a reason with a kind that has none, and a kind `reason` with none.
    for (kind, reason) in [
        ("reason", Some("whim")),
        ("shrug", None),
        ("tick-off", Some("away")),
        ("reason", None),
    ] {
        let refused = sqlx::query(insert)
            .bind(kind)
            .bind(reason)
            .execute(store.pool())
            .await;
        assert!(refused.is_err(), "{kind} with {reason:?}");
    }
    // An event needs its product.
    let no_product = sqlx::query(
        "insert into leave_out_events (product_id, kind, happened_on, happened_at) \
         values (2, 'tick-off', '2026-12-10', 't')",
    )
    .execute(store.pool())
    .await;
    assert!(no_product.is_err());
    // The last day away is not before the first.
    let backwards = sqlx::query(
        "insert into days_away (first_day, last_day, recorded_at) values ('2026-12-20', '2026-12-19', 't')",
    )
    .execute(store.pool())
    .await;
    assert!(backwards.is_err());
}

#[tokio::test]
async fn the_lists_of_an_order_list_are_the_values_of_the_domain() {
    let store = migrated().await;
    let pool = store.pool();
    sqlx::query(
        "insert into products (id, display_name, sold_by, created_at) values (1, 'Milk', 'each', 't')",
    )
    .execute(pool)
    .await
    .expect("a product");
    for (id, state) in (1_i64..).zip(OrderListState::ALL) {
        sqlx::query("insert into order_lists (id, saved_on, saved_at, state) values (?, '2026-12-10', 't', ?)")
            .bind(id)
            .bind(state.as_str())
            .execute(pool)
            .await
            .expect("a state of the domain");
    }
    let line = "insert into order_list_lines (list_id, line_no, line_text, quantity_text, product_id, origin, bought_by) \
                values (1, ?1, 'Milk', '1', 1, ?2, ?3)";
    let mut line_no = 0_i64;
    for origin in ListOrigin::ALL {
        line_no += 1;
        sqlx::query(line)
            .bind(line_no)
            .bind(origin.as_str())
            .bind(None::<&str>)
            .execute(pool)
            .await
            .expect("an origin of the domain");
    }
    for bought in BoughtBy::ALL {
        line_no += 1;
        sqlx::query(line)
            .bind(line_no)
            .bind("essentials")
            .bind(bought.as_str())
            .execute(pool)
            .await
            .expect("a way to be bought of the domain");
    }
    for why in SetAside::ALL {
        sqlx::query("update order_lists set set_aside = ? where id = 1")
            .bind(why.as_str())
            .execute(pool)
            .await
            .expect("a way to set a list aside of the domain");
    }
    let lost = sqlx::query("update order_lists set set_aside = 'lost' where id = 1")
        .execute(pool)
        .await;
    assert!(lost.is_err());
    for answer in NotBoughtAnswer::ALL {
        sqlx::query("insert into order_list_answers (list_id, line_no, answer, answered_at) values (1, 1, ?, 't')")
            .bind(answer.as_str())
            .execute(pool)
            .await
            .expect("an answer of the domain");
    }
    sqlx::query(
        "insert into products (id, display_name, sold_by, created_at) values (2, 'Oat Milk', 'each', 't')",
    )
    .execute(pool)
    .await
    .expect("a second product");
    let pair = "insert into product_pair_answers \
                  (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) \
                values (?1, 1, 2, ?2, 500, ?3, 't')";
    for grocer in Grocer::ALL {
        for answer in PairAnswer::ALL {
            for source in PairSource::ALL {
                sqlx::query(pair)
                    .bind(grocer.as_str())
                    .bind(answer.as_str())
                    .bind(source.as_str())
                    .execute(pool)
                    .await
                    .expect("an answer about a pair of the domain");
            }
        }
    }
    for kind in SyncKind::ALL {
        sqlx::query("insert into syncs (kind, ended_at) values (?, 't')")
            .bind(kind.as_str())
            .execute(pool)
            .await
            .expect("a kind of sync of the domain");
    }
    // A text of no list is refused, and so are a line without its list, an answer without
    // its line, and a text that its column does not hold.
    let refused = [
        "insert into order_lists (saved_on, saved_at, state) values ('2026-12-10', 't', 'lost')",
        "insert into order_list_lines (list_id, line_no, line_text, quantity_text, origin) values (1, 90, 'Milk', '1', 'pantry')",
        "insert into order_list_lines (list_id, line_no, line_text, quantity_text, origin, bought_by) values (1, 91, 'Milk', '1', 'extras', 'gift')",
        "insert into order_list_lines (list_id, line_no, line_text, quantity_text, origin) values (99, 1, 'Milk', '1', 'extras')",
        "insert into order_list_lines (list_id, line_no, line_text, quantity_text, origin) values (1, 92, '', '1', 'extras')",
        "insert into order_list_answers (list_id, line_no, answer, answered_at) values (1, 1, 'changed my mind', 't')",
        "insert into order_list_answers (list_id, line_no, answer, answered_at) values (1, 77, 'forgot', 't')",
        "insert into product_pair_answers (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) values ('corner', 1, 2, 'yes', 500, 'question', 't')",
        "insert into product_pair_answers (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) values ('freshdirect', 1, 2, 'maybe', 500, 'question', 't')",
        "insert into product_pair_answers (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) values ('freshdirect', 1, 2, 'yes', 500, 'guess', 't')",
        "insert into product_pair_answers (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) values ('freshdirect', 1, 2, 'yes', 1001, 'question', 't')",
        "insert into product_pair_answers (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) values ('freshdirect', 1, 1, 'yes', 500, 'question', 't')",
        "insert into product_pair_answers (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) values ('freshdirect', 1, 77, 'yes', 500, 'question', 't')",
        "update order_list_lines set bought_product_id = 77 where list_id = 1 and line_no = 1",
        "insert into syncs (kind, ended_at) values ('imap', 't')",
        "insert into receipt_pairings (order_number, list_id, paired_at) values ('12345678901', 1, 't')",
    ];
    for statement in refused {
        let result = sqlx::query(statement).execute(pool).await;
        assert!(result.is_err(), "{statement}");
    }
    let long = "x".repeat(401);
    let too_long = sqlx::query(
        "insert into order_list_lines (list_id, line_no, line_text, quantity_text, origin) \
         values (1, 93, ?, '1', 'extras')",
    )
    .bind(long)
    .execute(pool)
    .await;
    assert!(too_long.is_err());
}

#[tokio::test]
async fn each_thing_takes_each_grocer_of_the_domain_and_no_other_text() {
    let store = migrated().await;
    let pool = store.pool();
    for (id, grocer) in (1_i64..).zip(Grocer::ALL) {
        sqlx::query(
            "insert into products (id, display_name, sold_by, created_at, grocer) \
             values (?1, 'Milk', 'each', 't', ?2)",
        )
        .bind(id)
        .bind(grocer.as_str())
        .execute(pool)
        .await
        .expect("a product of a grocer of the domain");
        sqlx::query(
            "insert into list_additions (item_text, reason, added_on, created_at, grocer) \
             values ('milk', 'recipe', '2026-03-03', 't', ?1)",
        )
        .bind(grocer.as_str())
        .execute(pool)
        .await
        .expect("an addition of a grocer of the domain");
        sqlx::query(
            "insert into order_lists (saved_on, saved_at, state, grocer) \
             values ('2026-03-03', 't', 'waiting', ?1)",
        )
        .bind(grocer.as_str())
        .execute(pool)
        .await
        .expect("an order list of a grocer of the domain");
    }
    for statement in [
        "insert into products (display_name, sold_by, created_at, grocer) values ('Milk', 'each', 't', 'corner')",
        "insert into list_additions (item_text, reason, added_on, created_at, grocer) values ('milk', 'recipe', '2026-03-03', 't', 'corner')",
        "insert into order_lists (saved_on, saved_at, state, grocer) values ('2026-03-03', 't', 'waiting', 'corner')",
        "update product_aliases set grocer = 'corner'",
        "update grocery_orders set grocer = 'corner'",
    ] {
        // The two updates change no row in an empty table and so pass; the inserts fail.
        let result = sqlx::query(statement).execute(pool).await;
        assert_eq!(
            result.is_err(),
            statement.starts_with("insert"),
            "{statement}"
        );
    }
}

#[tokio::test]
async fn the_rows_of_before_the_grocers_are_of_freshdirect_and_keep_each_other_value() {
    // The schema as it was before the migration of the grocers, with one row in each table
    // that the migration changes.
    let store = SqliteStore::in_memory().await.expect("open");
    let pool = store.pool();
    for text in [
        include_str!("../migrations-sqlite/0001_schema.sql"),
        include_str!("../migrations-sqlite/0002_kept_recipes.sql"),
        include_str!("../migrations-sqlite/0003_leave_out_events.sql"),
        include_str!("../migrations-sqlite/0004_order_lists.sql"),
        include_str!("../migrations-sqlite/0005_order_list_set_aside.sql"),
        include_str!("../migrations-sqlite/0006_order_list_still_coming.sql"),
    ] {
        sqlx::raw_sql(text)
            .execute(pool)
            .await
            .expect("a migration of before");
    }
    for statement in [
        "insert into raw_messages (id, platform, message_key, key_kind, received_at, kind, dkim_pass, source_sha256, parse_state, imported_at) \
         values (1, 'freshdirect', 'k', 'message_id', 't', 'receipt', 1, x'00', 'parsed', 't')",
        "insert into products (id, display_name, size_text, sold_by, created_at) values (1, 'Milk', '1 qt', 'each', 't')",
        "insert into product_aliases (id, name_norm, size_norm, product_id, home_product_id, source, first_seen_raw_name) \
         values (1, 'milk', '1 qt', 1, 1, 'auto', 'Milk (1 qt)')",
        "insert into grocery_orders (order_number, delivery_date, receipt_raw_message_id, parser_name, parser_version, \
         subtotal_cents, total_cents, reconciled, parsed_at) values ('12345678901', '2026-03-03', 1, 'p', 1, 399, 399, 1, 't')",
        "insert into list_additions (id, item_text, reason, added_on, created_at) values (1, 'miso', 'recipe', '2026-03-04', 't')",
        "insert into order_lists (id, saved_on, saved_at, state) values (1, '2026-03-05', 't', 'waiting')",
    ] {
        sqlx::query(statement).execute(pool).await.expect(statement);
    }

    sqlx::raw_sql(include_str!("../migrations-sqlite/0007_grocers.sql"))
        .execute(pool)
        .await
        .expect("the migration of the grocers");

    for (table, rest) in [
        ("products", "display_name || '/' || size_text"),
        ("product_aliases", "name_norm || '/' || first_seen_raw_name"),
        (
            "grocery_orders",
            "order_number || '/' || delivery_date || '/' || total_cents",
        ),
        ("list_additions", "item_text || '/' || added_on"),
        ("order_lists", "saved_on || '/' || state"),
    ] {
        let rows: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "select grocer, {rest} from {table}"
        )))
        .fetch_all(pool)
        .await
        .expect("the rows");
        assert_eq!(rows.len(), 1, "{table}");
        assert_eq!(rows[0].0, "freshdirect", "{table}");
        assert!(!rows[0].1.is_empty(), "{table}");
    }
    let (kept,): (String,) =
        sqlx::query_as("select display_name || '/' || size_text from products")
            .fetch_one(pool)
            .await
            .expect("the product");
    assert_eq!(kept, "Milk/1 qt");
}

/// Each column of a message, in the order of the table.
type MessageRow = (
    i64,
    String,
    String,
    String,
    String,
    String,
    i64,
    String,
    Vec<u8>,
    String,
    i64,
    String,
);

/// The schema as it was before migration 0008, with rows that refer to the two tables that
/// the migration makes again.
async fn before_the_tables_are_made_again() -> SqliteStore {
    let store = SqliteStore::in_memory().await.expect("open");
    let pool = store.pool();
    for text in [
        include_str!("../migrations-sqlite/0001_schema.sql"),
        include_str!("../migrations-sqlite/0002_kept_recipes.sql"),
        include_str!("../migrations-sqlite/0003_leave_out_events.sql"),
        include_str!("../migrations-sqlite/0004_order_lists.sql"),
        include_str!("../migrations-sqlite/0005_order_list_set_aside.sql"),
        include_str!("../migrations-sqlite/0006_order_list_still_coming.sql"),
        include_str!("../migrations-sqlite/0007_grocers.sql"),
    ] {
        sqlx::raw_sql(text)
            .execute(pool)
            .await
            .expect("a migration of before");
    }
    for statement in [
        "insert into raw_messages (id, platform, message_key, key_kind, received_at, kind, dkim_pass, order_number, source_sha256, parse_state, version, imported_at) \
         values (7, 'freshdirect', 'k', 'message_id', 't1', 'receipt', 1, '12345678901', x'0a', 'parsed', 3, 't2')",
        "insert into products (id, display_name, size_text, sold_by, created_at) values (4, 'Milk', '1 qt', 'each', 't')",
        "insert into products (id, display_name, size_text, sold_by, created_at) values (5, 'Whole Milk', '1 qt', 'each', 't')",
        "insert into product_aliases (id, name_norm, size_norm, product_url_path, product_id, home_product_id, source, first_seen_raw_name) \
         values (9, 'milk', '1 qt', '/pdp/milk', 5, 4, 'manual', 'Milk (1 qt)')",
        "insert into grocery_orders (order_number, delivery_date, receipt_raw_message_id, parser_name, parser_version, \
         subtotal_cents, total_cents, reconciled, parsed_at) values ('12345678901', '2026-03-03', 7, 'p', 1, 399, 399, 1, 't')",
        "insert into grocery_order_lines (order_number, line_no, raw_name, alias_id, final_price_cents, billed_qty_thousandths) \
         values ('12345678901', 1, 'Milk (1 qt)', 9, 399, 1000)",
    ] {
        sqlx::query(statement).execute(pool).await.expect(statement);
    }
    store
}

#[tokio::test]
async fn the_two_tables_are_made_again_with_each_row_and_each_reference() {
    let store = before_the_tables_are_made_again().await;
    let pool = store.pool();
    // As the program runs a migration: the references are not enforced, and are checked
    // after it.
    let mut connection = pool.acquire().await.expect("a connection");
    for statement in ["pragma foreign_keys = off", "begin"] {
        sqlx::query(statement)
            .execute(&mut *connection)
            .await
            .expect(statement);
    }
    sqlx::raw_sql(include_str!("../migrations-sqlite/0008_weee_platform.sql"))
        .execute(&mut *connection)
        .await
        .expect("the migration");
    sqlx::query("commit")
        .execute(&mut *connection)
        .await
        .expect("commit");
    let broken = sqlx::query("pragma foreign_key_check")
        .fetch_all(&mut *connection)
        .await
        .expect("the check");
    assert!(broken.is_empty());
    sqlx::query("pragma foreign_keys = on")
        .execute(&mut *connection)
        .await
        .expect("on");
    drop(connection);

    let message: MessageRow =
        sqlx::query_as("select id, platform, message_key, key_kind, received_at, kind, dkim_pass, order_number, source_sha256, parse_state, version, imported_at from raw_messages")
            .fetch_one(pool)
            .await
            .expect("the message");
    assert_eq!(
        message,
        (
            7,
            "freshdirect".to_owned(),
            "k".to_owned(),
            "message_id".to_owned(),
            "t1".to_owned(),
            "receipt".to_owned(),
            1,
            "12345678901".to_owned(),
            vec![0x0a],
            "parsed".to_owned(),
            3,
            "t2".to_owned()
        )
    );
    let alias: (i64, String, String, String, i64, i64, String, String, String) = sqlx::query_as(
        "select id, name_norm, size_norm, product_url_path, product_id, home_product_id, source, first_seen_raw_name, grocer from product_aliases",
    )
    .fetch_one(pool)
    .await
    .expect("the alias");
    assert_eq!(
        alias,
        (
            9,
            "milk".to_owned(),
            "1 qt".to_owned(),
            "/pdp/milk".to_owned(),
            5,
            4,
            "manual".to_owned(),
            "Milk (1 qt)".to_owned(),
            "freshdirect".to_owned()
        )
    );
    // The view reads the new tables.
    let bought: (i64, String) = sqlx::query_as("select product_id, raw_name from purchases")
        .fetch_one(pool)
        .await
        .expect("the view");
    assert_eq!(bought, (5, "Milk (1 qt)".to_owned()));
    // The indexes are there again.
    let (indexes,): (i64,) = sqlx::query_as(
        "select count(*) from sqlite_master where type = 'index' and name in \
         ('raw_messages_state_received_idx', 'raw_messages_order_number_idx', 'product_aliases_product_idx')",
    )
    .fetch_one(pool)
    .await
    .expect("the indexes");
    assert_eq!(indexes, 3);

    // The references are enforced against the new tables.
    let line_without_alias = sqlx::query(
        "insert into grocery_order_lines (order_number, line_no, raw_name, alias_id, final_price_cents, billed_qty_thousandths) \
         values ('12345678901', 2, 'x', 999, 1, 1000)",
    )
    .execute(pool)
    .await;
    assert!(line_without_alias.is_err());
    let alias_in_use = sqlx::query("delete from product_aliases where id = 9")
        .execute(pool)
        .await;
    assert!(alias_in_use.is_err());
    let message_in_use = sqlx::query("delete from raw_messages where id = 7")
        .execute(pool)
        .await;
    assert!(message_in_use.is_err());

    // What the migration is for: a message of Weee, and the same name at the other grocer.
    sqlx::query(
        "insert into raw_messages (platform, message_key, key_kind, received_at, kind, dkim_pass, source_sha256, imported_at) \
         values ('weee', 'w', 'message_id', 't', 'receipt', 1, x'0b', 't')",
    )
    .execute(pool)
    .await
    .expect("a message of Weee");
    let other_platform = sqlx::query(
        "insert into raw_messages (platform, message_key, key_kind, received_at, kind, dkim_pass, source_sha256, imported_at) \
         values ('other', 'o', 'message_id', 't', 'receipt', 1, x'0c', 't')",
    )
    .execute(pool)
    .await;
    assert!(other_platform.is_err());
    let alias_of = |grocer: &'static str| {
        sqlx::query(
            "insert into product_aliases (name_norm, size_norm, product_id, home_product_id, source, first_seen_raw_name, grocer) \
             values ('milk', '1 qt', 4, 4, 'auto', 'Milk', ?1)",
        )
        .bind(grocer)
        .execute(pool)
    };
    alias_of("weee")
        .await
        .expect("the name at the other grocer");
    assert!(alias_of("weee").await.is_err());
    assert!(alias_of("freshdirect").await.is_err());
}

#[tokio::test]
async fn the_tables_cannot_be_made_again_while_the_references_are_enforced() {
    // The control of the test above: without the switch, SQLite refuses the migration.
    let store = before_the_tables_are_made_again().await;
    let result = sqlx::raw_sql(concat!(
        "begin;",
        include_str!("../migrations-sqlite/0008_weee_platform.sql"),
        "commit;"
    ))
    .execute(store.pool())
    .await;
    let error = result.expect_err("refused").to_string();
    assert!(error.contains("FOREIGN KEY constraint failed"), "{error}");
}

/// A database file at version 7 with its table of migrations, as an installed version of
/// before left it: the first seven migrations, applied by a migrator of their own.
async fn a_file_at_version_seven(folder: &std::path::Path) -> SqliteStore {
    let seven = folder.join("seven");
    std::fs::create_dir(&seven).expect("a folder");
    for entry in std::fs::read_dir("migrations-sqlite").expect("the migrations") {
        let entry = entry.expect("an entry");
        let name = entry.file_name();
        if name.to_string_lossy().as_ref() < "0008" {
            std::fs::copy(entry.path(), seven.join(&name)).expect("a copy");
        }
    }
    let store = SqliteStore::open(&folder.join("qm.sqlite"))
        .await
        .expect("open");
    let migrator = sqlx::migrate::Migrator::new(seven.as_path())
        .await
        .expect("the seven migrations");
    migrator.run(store.pool()).await.expect("version seven");
    for statement in [
        "insert into raw_messages (id, platform, message_key, key_kind, received_at, kind, dkim_pass, source_sha256, parse_state, imported_at) \
         values (7, 'freshdirect', 'k', 'message_id', 't', 'receipt', 1, x'0a', 'parsed', 't')",
        "insert into products (id, display_name, size_text, sold_by, created_at) values (4, 'Milk', '1 qt', 'each', 't')",
        "insert into product_aliases (id, name_norm, size_norm, product_id, home_product_id, source, first_seen_raw_name) \
         values (9, 'milk', '1 qt', 4, 4, 'auto', 'Milk (1 qt)')",
        "insert into grocery_orders (order_number, delivery_date, receipt_raw_message_id, parser_name, parser_version, \
         subtotal_cents, total_cents, reconciled, parsed_at) values ('12345678901', '2026-03-03', 7, 'p', 1, 399, 399, 1, 't')",
        "insert into grocery_order_lines (order_number, line_no, raw_name, alias_id, final_price_cents, billed_qty_thousandths) \
         values ('12345678901', 1, 'Milk (1 qt)', 9, 399, 1000)",
    ] {
        sqlx::query(statement)
            .execute(store.pool())
            .await
            .expect(statement);
    }
    store
}

#[tokio::test]
async fn the_program_brings_a_file_of_version_seven_with_rows_to_the_newest_version() {
    let folder = tempfile::tempdir().expect("a folder");
    let store = a_file_at_version_seven(folder.path()).await;
    let report = Migrate::new(store.clone()).run().await.expect("the run");
    assert_eq!(
        (report.applied.as_slice(), report.already_applied),
        (
            [
                "8 weee platform".to_owned(),
                "9 order discount".to_owned(),
                "10 close answers".to_owned()
            ]
            .as_slice(),
            7
        )
    );
    let pool = store.pool();
    let bought: Vec<(i64, String)> = sqlx::query_as("select product_id, raw_name from purchases")
        .fetch_all(pool)
        .await
        .expect("the view");
    assert_eq!(bought, [(4, "Milk (1 qt)".to_owned())]);
    let (messages,): (i64,) = sqlx::query_as("select count(*) from raw_messages where id = 7")
        .fetch_one(pool)
        .await
        .expect("the message");
    assert_eq!(messages, 1);
    // Each connection of the pool enforces the references, also the one that ran the
    // migrations: the statement runs more times than the pool has connections.
    for _ in 0..8 {
        let (enforced,): (i64,) = sqlx::query_as("pragma foreign_keys")
            .fetch_one(pool)
            .await
            .expect("the switch");
        assert_eq!(enforced, 1);
        let in_use = sqlx::query("delete from product_aliases where id = 9")
            .execute(pool)
            .await;
        assert!(in_use.is_err());
    }
    let again = Migrate::new(store).run().await.expect("the second run");
    assert_eq!((again.applied.len(), again.already_applied), (0, 10));
}

#[tokio::test]
async fn a_reference_that_was_broken_before_does_not_stop_the_program() {
    // A row that refers to no message, made while nothing enforced the references. The
    // migrations did not make it, so they are applied and each later start works.
    let folder = tempfile::tempdir().expect("a folder");
    let store = a_file_at_version_seven(folder.path()).await;
    let mut connection = store.pool().acquire().await.expect("a connection");
    for statement in [
        "pragma foreign_keys = off",
        "insert into parse_attempts (raw_message_id, parser_name, parser_version, outcome, attempted_at) \
         values (999, 'p', 1, 'failed', 't')",
        "pragma foreign_keys = on",
    ] {
        sqlx::query(statement)
            .execute(&mut *connection)
            .await
            .expect(statement);
    }
    drop(connection);
    let report = Migrate::new(store.clone()).run().await.expect("the run");
    assert_eq!(
        report.applied,
        ["8 weee platform", "9 order discount", "10 close answers"]
    );
    let again = Migrate::new(store).run().await.expect("the second run");
    assert_eq!(again.already_applied, 10);
}

#[tokio::test]
async fn the_references_are_enforced_after_the_migrations() {
    let store = migrated().await;
    let (enforced,): (i64,) = sqlx::query_as("pragma foreign_keys")
        .fetch_one(store.pool())
        .await
        .expect("the switch");
    assert_eq!(enforced, 1);
    let line_without_order = sqlx::query(
        "insert into grocery_order_lines (order_number, line_no, raw_name, alias_id, final_price_cents, billed_qty_thousandths) \
         values ('none', 1, 'x', 1, 1, 1000)",
    )
    .execute(store.pool())
    .await;
    assert!(line_without_order.is_err());
}
