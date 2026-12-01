//! Tests of the inbound adapter of the desktop window (ADR 0033): what a screen gets, as
//! the JSON that it reads. No window is needed.
use qrtrmastr::adapters::app::App;
use qrtrmastr::adapters::sqlite::SqliteStore;

/// A dish of a test order: its name, its options and its price in cents.
type Dish<'a> = (&'a str, Option<&'a str>, i64);
/// A test order: the restaurant, the day and the dishes.
type Order<'a> = (&'a str, &'a str, &'a [Dish<'a>]);

/// Puts restaurant orders into the database file, past the import: one row for a message
/// and one for its order, then its dishes.
async fn orders(path: &std::path::Path, orders: &[Order<'_>]) {
    let store = SqliteStore::open(path).await.expect("open");
    for (n, (restaurant, day, dishes)) in (1_i64..).zip(orders) {
        sqlx::query(
            "insert into raw_messages (id, platform, message_key, key_kind, received_at, kind, \
             dkim_pass, source_sha256, parse_state, imported_at) \
             values (?1, 'seamless', 'k' || ?1, 'sha256', 't', 'receipt', 1, cast('h' || ?1 as blob), 'parsed', 't')",
        )
        .bind(n)
        .execute(store.pool())
        .await
        .expect("a message");
        sqlx::query(
            "insert into restaurant_orders (id, receipt_raw_message_id, platform, \
             restaurant_name, ordered_on, subtotal_cents, reconciled, parser_name, \
             parser_version, parsed_at) values (?1, ?1, 'seamless', ?2, ?3, 0, 1, 'test', 1, 't')",
        )
        .bind(n)
        .bind(restaurant)
        .bind(day)
        .execute(store.pool())
        .await
        .expect("an order");
        for (line, (dish, detail, cents)) in (1_i64..).zip(dishes.iter()) {
            sqlx::query(
                "insert into restaurant_order_lines (order_id, line_no, dish_name, detail, \
                 quantity_thousandths, price_cents) values (?1, ?2, ?3, ?4, 1000, ?5)",
            )
            .bind(n)
            .bind(line)
            .bind(dish)
            .bind(detail)
            .bind(cents)
            .execute(store.pool())
            .await
            .expect("a dish");
        }
    }
    store.pool().close().await;
}

#[tokio::test]
async fn the_first_start_makes_the_database_and_the_screen_of_dishes_is_empty() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("deeper/still/qm.sqlite");
    let app = App::open(&path).await.expect("the first start");
    assert!(path.is_file());
    let view = app.eaten(25, false).await.expect("the screen");
    assert_eq!(
        serde_json::to_value(&view).expect("json"),
        serde_json::json!({
            "all_dishes": 0,
            "on_five_orders_or_more": 0,
            "drinks_left_out": 0,
            "dishes": [],
        })
    );
    // A second start opens the same file.
    drop(app);
    assert!(App::open(&path).await.is_ok());
}

#[tokio::test]
async fn the_screen_of_dishes_has_each_dish_with_its_options_its_price_and_its_recipe() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    drop(App::open(&path).await.expect("the schema"));
    orders(
        &path,
        &[
            (
                "Example Pizza",
                "2026-09-01",
                &[
                    ("Margherita Pizza", Some("Large; Pepperoni"), 3097),
                    ("Cola", None, 250),
                ],
            ),
            (
                "Example Pizza",
                "2026-10-03",
                &[("12. Margherita Pizza", Some("Large; Pepperoni"), 3097)],
            ),
            ("Other Place", "2026-08-15", &[("Lentil Soup", None, 650)]),
        ],
    )
    .await;

    let app = App::open(&path).await.expect("open");
    let view = app.eaten(25, false).await.expect("the screen");
    let json = serde_json::to_value(&view).expect("json");
    // The pizza is on two orders, with the number of the menu taken off, and the program
    // has a recipe for the dish. The soup has no option and no recipe. The drink is left
    // out and counted.
    assert_eq!(
        json,
        serde_json::json!({
            "all_dishes": 3,
            "on_five_orders_or_more": 0,
            "drinks_left_out": 1,
            "dishes": [
                {
                    "name": "Margherita Pizza",
                    "orders": 2,
                    "places": 1,
                    "last": "2026-10-03",
                    "price": "$30.97",
                    "usually": ["Large", "Pepperoni"],
                    "sometimes": [],
                    "recipe": "Large pepperoni pizza",
                },
                {
                    "name": "Lentil Soup",
                    "orders": 1,
                    "places": 1,
                    "last": "2026-08-15",
                    "price": "$6.50",
                    "usually": [],
                    "sometimes": [],
                    "recipe": null,
                },
            ],
        })
    );
    // With the drinks, and one dish only.
    let with_drinks = app.eaten(25, true).await.expect("the screen");
    assert_eq!(
        (with_drinks.dishes.len(), with_drinks.drinks_left_out),
        (3, 0)
    );
    let one = app.eaten(1, false).await.expect("the screen");
    assert_eq!(one.dishes.len(), 1);
    assert_eq!(one.all_dishes, 3);
}

#[tokio::test]
async fn a_file_that_is_no_database_is_an_error_with_a_text_for_the_window() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("notes.txt");
    std::fs::write(&path, "this is no database, it is a note of some length").expect("write");
    let error = App::open(&path).await.err().expect("no database");
    let text = error.to_string();
    assert!(
        !text.is_empty() && !text.contains("this is no database"),
        "{text}"
    );
    // A folder that cannot be: its place is a file.
    let below = path.join("qm.sqlite");
    let error = App::open(&below).await.err().expect("no folder");
    assert!(
        error.to_string().starts_with("cannot make the folder"),
        "{error}"
    );
}

/// The window runs each command on a pool of threads, so the work of a screen must be able
/// to move between threads. This does not compile when a screen holds a value that cannot.
#[tokio::test]
async fn the_work_of_a_screen_can_move_between_threads() {
    fn can_move<T: Send>(value: T) -> T {
        value
    }
    let folder = tempfile::tempdir().expect("a folder");
    let app = can_move(
        App::open(&folder.path().join("qm.sqlite"))
            .await
            .expect("open"),
    );
    let view = can_move(app.eaten(5, false)).await.expect("the screen");
    assert!(view.dishes.is_empty());
    // Each thing that a screen does, also the import with its parsers.
    let no_export = folder.path().join("no-such-export.zip");
    assert!(can_move(app.import_takeout(&no_export)).await.is_err());
    assert!(
        can_move(app.shops())
            .await
            .expect("shops")
            .waiting
            .is_empty()
    );
    assert!(can_move(app.choose_shop("", true)).await.is_err());
    fn shared<T: Send + Sync>() {}
    shared::<App>();
}

const RECEIPT: &str = include_str!("fixtures/synthetic/input/freshdirect/2026/receipt-basic.html");

/// A mailbox file, as a Takeout export holds it, with a grocery receipt, two receipts of
/// shops of Square and a mail of another sender. Each value is made up.
fn write_export(path: &std::path::Path) {
    let square = |id: &str, shop: &str, item: &str| {
        format!(
            "From: {shop} via Square <messenger@messaging.squareup.com>\n\
             Subject: Receipt from {shop}\n\
             Date: Sat, 14 Mar 2026 09:06:00 -0400\nMessage-ID: <{id}@mail.example>\n\
             Content-Type: text/html; charset=utf-8\n\n\
             <html><body><div>Receipt for $8.50 at {shop} on Mar 14 2026 at 9:05 AM.</div>\
             <table><tr><td>{item}</td><td>$5.50</td></tr>\
             <tr><td>Tip</td><td>$3.00</td></tr><tr><td>Total</td><td>$8.50</td></tr></table>\
             </body></html>\n"
        )
    };
    let grocery = format!(
        "From: FreshDirect <service@freshdirect.com>\nTo: pat.example@example.com\n\
         Subject: Your FreshDirect order is in the works! Here's your receipt\n\
         Date: Tue, 3 Mar 2026 06:15:00 -0500\nMessage-ID: <r1@mail.example>\n\
         Authentication-Results: mx.google.com; dkim=pass header.i=@freshdirect.com\n\
         Content-Type: text/html; charset=utf-8\n\n{RECEIPT}\n"
    );
    let other = "From: Someone <someone@example.org>\nSubject: hello\n\
                 Date: Tue, 3 Mar 2026 06:15:00 -0500\nMessage-ID: <o1@mail.example>\n\nhi\n";
    let mut text = String::new();
    for mail in [
        grocery,
        square("q1", "Example Bakery", "Latte"),
        square("q2", "Example Family Clinic", "Co Payment"),
        other.to_owned(),
    ] {
        text.push_str("From sender@mail.example Tue Mar  3 06:15:00 2026\n");
        text.push_str(&mail);
        text.push('\n');
    }
    std::fs::write(path, text).expect("the export");
}

#[tokio::test]
async fn an_import_fills_the_store_and_a_shop_is_read_after_the_answer_about_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let export = folder.path().join("All mail");
    write_export(&export);
    let app = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");

    let first = app.import_takeout(&export).await.expect("the import");
    assert_eq!(
        serde_json::to_value(&first).expect("json"),
        serde_json::json!({
            "read": 4,
            "new_messages": 3,
            "already_known": 0,
            "grocery_orders": 1,
            "grocery_unread": 0,
            "restaurant_orders": 0,
            "restaurant_unread": 0,
            "waiting_for_a_shop": 2,
        })
    );
    assert_eq!(app.import_progress(), 4);

    // The two shops wait. The bakery sells food and the clinic sells none.
    let shops = app.shops().await.expect("shops");
    assert_eq!(
        serde_json::to_value(&shops).expect("json"),
        serde_json::json!({
            "waiting": ["Example Bakery", "Example Family Clinic"],
            "food": [],
            "no_food": 0,
        })
    );
    app.choose_shop("Example Bakery", true).await.expect("food");
    let shops = app
        .choose_shop("Example Family Clinic", false)
        .await
        .expect("no food");
    assert_eq!(
        (shops.waiting.len(), shops.food.as_slice(), shops.no_food),
        (0, ["Example Bakery".to_owned()].as_slice(), 1)
    );

    // The same export again: no new mail, and the receipt of the bakery is an order now.
    let second = app
        .import_takeout(&export)
        .await
        .expect("the second import");
    assert_eq!(
        (second.read, second.new_messages, second.already_known),
        (4, 0, 3)
    );
    assert_eq!(
        (
            second.grocery_orders,
            second.restaurant_orders,
            second.waiting_for_a_shop
        ),
        (0, 1, 0)
    );
    let eaten = app.eaten(25, true).await.expect("the screen");
    let names: Vec<&str> = eaten.dishes.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Latte"]);
    // A third time changes nothing.
    let third = app.import_takeout(&export).await.expect("the third import");
    assert_eq!(
        (
            third.new_messages,
            third.grocery_orders,
            third.restaurant_orders
        ),
        (0, 0, 0)
    );
}

#[tokio::test]
async fn an_export_that_is_not_there_and_a_name_that_is_none_are_errors_with_a_text() {
    let folder = tempfile::tempdir().expect("a folder");
    let app = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let error = app
        .import_takeout(&folder.path().join("no-such-export.zip"))
        .await
        .expect_err("no export");
    assert!(
        error.to_string().starts_with("cannot read the mail source"),
        "{error}"
    );
    // After an error the next import starts: the first one is not left as running.
    let export = folder.path().join("mail");
    write_export(&export);
    assert!(app.import_takeout(&export).await.is_ok());

    let error = app.choose_shop("   ", true).await.expect_err("no name");
    assert_eq!(error.to_string(), "that is no name of a shop");
}

#[tokio::test]
async fn one_import_runs_at_a_time() {
    let folder = tempfile::tempdir().expect("a folder");
    let export = folder.path().join("mail");
    write_export(&export);
    let app = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let (first, second) = tokio::join!(app.import_takeout(&export), app.import_takeout(&export));
    assert!(first.is_ok(), "{first:?}");
    assert_eq!(
        second.expect_err("the second waits its turn").to_string(),
        "an import runs already; wait until it ends"
    );
    // When the first has ended, an import runs again.
    assert!(app.import_takeout(&export).await.is_ok());
}
