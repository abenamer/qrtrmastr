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
    fn shared<T: Send + Sync>() {}
    shared::<App>();
}
