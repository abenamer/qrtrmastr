//! Tests of the inbound adapter of the desktop window (ADR 0033): what a screen gets, as
//! the JSON that it reads. No window is needed.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use qrtrmastr::adapters::app::{App, AppError, GMAIL_RISK, GMAIL_WARNING, NextOrderView};
use qrtrmastr::adapters::mail::gmail::{Endpoints, GmailError};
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
    // The pizza is on two orders, with the number of the menu taken off. No dish has a
    // recipe: the program comes with none, and none is kept. The soup has no option. The
    // drink is left out and counted.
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
                    "recipe": null,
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
    // The fetch from Gmail, which the shell runs on its pool too. No client is stored.
    assert!(can_move(app.gmail_fetch()).await.is_err());
    assert!(can_move(app.gmail_fetch_again()).await.is_err());
    // The recipes: the screen, a page that is read, and a recipe that is kept.
    assert!(
        can_move(app.recipes(5, jiff::civil::date(2026, 12, 3)))
            .await
            .is_ok()
    );
    assert!(can_move(app.read_recipe("", "")).await.is_err());
    assert!(
        can_move(app.keep_recipe("Soup", App::today()))
            .await
            .is_err()
    );
    // The next order, an addition and its removal.
    let day = App::today();
    assert!(can_move(app.next_order(day)).await.is_ok());
    assert!(
        can_move(app.add_to_next_order("", "recipe", day))
            .await
            .is_err()
    );
    assert!(can_move(app.drop_from_next_order(0, day)).await.is_err());
    fn shared<T: Send + Sync>() {}
    shared::<App>();
}

const RECEIPT: &str = include_str!("fixtures/synthetic/input/freshdirect/2026/receipt-basic.html");

/// A mail with a grocery receipt. Each value is made up.
fn grocery_mail() -> String {
    format!(
        "From: FreshDirect <service@freshdirect.com>\nTo: pat.example@example.com\n\
         Subject: Your FreshDirect order is in the works! Here's your receipt\n\
         Date: Tue, 3 Mar 2026 06:15:00 -0500\nMessage-ID: <r1@mail.example>\n\
         Authentication-Results: mx.google.com; dkim=pass header.i=@freshdirect.com\n\
         Content-Type: text/html; charset=utf-8\n\n{RECEIPT}\n"
    )
}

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
    let grocery = grocery_mail();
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
            "limit_reached": false,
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
        "an import or a fetch runs already; wait until it ends"
    );
    // When the first has ended, an import runs again.
    assert!(app.import_takeout(&export).await.is_ok());
}

// ---- The fetch from Gmail (ADR 0034).

const PAGE: &str = include_str!("../app/ui/index.html");
const SCRIPT: &str = include_str!("../app/ui/app.js");
/// The decision record of the option, which holds the two texts as the maintainer decided them.
const RECORD: &str = include_str!(
    "../docs/decisions/0034-the-window-fetches-from-gmail-for-a-person-with-an-oauth-client.md"
);

/// A client ID and a client secret of the form that Google gives. Both are made up.
const CLIENT_ID: &str = "123456789012-abcdefghijklmnop.apps.googleusercontent.com";
const CLIENT_SECRET: &str = "GOCSPX-made_up-Secret0123456789";
/// A made-up sign-in.
const REFRESH: &str = "1//made-up-refresh-token";

/// One request as the stand-in for Google saw it.
#[derive(Debug, Clone)]
struct Seen {
    target: String,
    authorization: Option<String>,
    body: String,
}

/// A local server in the place of Google: it answers each request with what `answer` gives
/// for it (status, JSON), and keeps what it saw.
fn google(
    answer: impl Fn(&Seen) -> (u16, String) + Send + 'static,
) -> (Endpoints, Arc<Mutex<Vec<Seen>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                continue;
            }
            let target = request_line
                .split_whitespace()
                .nth(1)
                .unwrap_or_default()
                .to_owned();
            let (mut authorization, mut length) = (None, 0usize);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    match name.to_ascii_lowercase().as_str() {
                        "authorization" => authorization = Some(value.trim().to_owned()),
                        "content-length" => length = value.trim().parse().unwrap_or(0),
                        _ => {}
                    }
                }
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).expect("body");
            let request = Seen {
                target,
                authorization,
                body: String::from_utf8_lossy(&body).into_owned(),
            };
            let (status, json) = answer(&request);
            log.lock().expect("log").push(request);
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                json.len()
            );
        }
    });
    let endpoints = Endpoints {
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        api: base,
    };
    (endpoints, seen)
}

/// A stand-in for Google with one grocery receipt in the mailbox.
fn google_with_one_receipt() -> (Endpoints, Arc<Mutex<Vec<Seen>>>) {
    google(|request| {
        let t = &request.target;
        if t.starts_with("/token") {
            (
                200,
                r#"{"access_token":"access-1","expires_in":3599}"#.to_owned(),
            )
        } else if t.starts_with("/gmail/v1/users/me/messages?") {
            (
                200,
                r#"{"messages":[{"id":"m1","threadId":"t1"}]}"#.to_owned(),
            )
        } else {
            let raw = URL_SAFE_NO_PAD.encode(grocery_mail().replace('\n', "\r\n"));
            (200, format!(r#"{{"raw":"{raw}"}}"#))
        }
    })
}

/// Opens the program in a new folder, with `google` in the place of Google.
async fn app_with(folder: &std::path::Path, google: Endpoints) -> App {
    App::open(&folder.join("qm.sqlite"))
        .await
        .expect("open")
        .with_google_at(google)
}

fn write_sign_in(folder: &std::path::Path) {
    std::fs::write(
        folder.join("gmail-token.json"),
        format!(r#"{{"refresh_token":"{REFRESH}"}}"#),
    )
    .expect("the sign-in");
}

#[test]
fn the_page_holds_the_warning_and_the_statement_of_the_risk_word_for_word() {
    assert!(
        GMAIL_WARNING.starts_with("DO NOT USE THIS OPTION IF YOU HAVE NEVER USED GOOGLE CLOUD")
    );
    assert!(GMAIL_WARNING.ends_with("THIS IS FOR EXPERIENCED DEVELOPERS ONLY."));
    assert!(GMAIL_RISK.contains("plain files on this computer. They are not encrypted."));
    assert!(GMAIL_RISK.contains("can read all your Gmail"));
    assert!(GMAIL_RISK.contains("You use it at your own risk."));
    // The texts have no character that HTML writes in another way. Each is in the page
    // and in the decision record word for word: a softer text must change the record too.
    for text in [GMAIL_WARNING, GMAIL_RISK] {
        assert!(!text.contains(['<', '>', '&']));
        assert!(PAGE.contains(text), "the page does not hold: {text}");
        assert!(
            RECORD.contains(&format!("\"{text}\"")),
            "the record does not hold: {text}"
        );
    }
    // The warning is the first text of the part, before the statement and the form.
    let part = PAGE.find(r#"id="gmail""#).expect("the part");
    let warning = PAGE.find(GMAIL_WARNING).expect("the warning");
    let risk = PAGE.find(GMAIL_RISK).expect("the statement");
    let form = PAGE.find(r#"id="gmail-client-secret""#).expect("the form");
    assert!(part < warning && warning < risk && risk < form);
    // The field of the secret hides what is typed, and the fields wait for the box.
    assert!(PAGE.contains(r#"<input type="password" id="gmail-client-secret" autocomplete="new-password" spellcheck="false" disabled>"#));
    assert!(
        PAGE.contains(r#"id="gmail-client-id" autocomplete="off" spellcheck="false" disabled>"#)
    );
    // The page takes the secret out of its field after it gave it, also after a refusal.
    assert!(SCRIPT.contains("finally {\n    // The secret does not stay in the page, also when the program refused it.\n    secret.value = \"\";"));
}

#[tokio::test]
async fn the_view_of_gmail_says_what_is_stored_and_never_holds_the_secret() {
    let folder = tempfile::tempdir().expect("a folder");
    let (endpoints, seen) = google_with_one_receipt();
    let app = app_with(folder.path(), endpoints).await;
    assert_eq!(
        serde_json::to_value(app.gmail().expect("the view")).expect("json"),
        serde_json::json!({ "client_stored": false, "client_id": null, "signed_in": false })
    );

    let view = app
        .gmail_save_client(
            &format!("  {CLIENT_ID}\n"),
            &format!(" {CLIENT_SECRET} "),
            true,
        )
        .expect("the client");
    let json = serde_json::to_string(&view).expect("json");
    assert_eq!(
        json,
        format!(r#"{{"client_stored":true,"client_id":"{CLIENT_ID}","signed_in":false}}"#)
    );
    assert!(!json.contains(CLIENT_SECRET) && !format!("{view:?}").contains(CLIENT_SECRET));

    // The file holds the client and the mark, and on Unix only the person reads it.
    let file = folder.path().join("gmail-client.json");
    let stored: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("the file")).expect("json");
    assert_eq!(
        stored,
        serde_json::json!({ "client_id": CLIENT_ID, "client_secret": CLIENT_SECRET, "at_own_risk": true })
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    write_sign_in(folder.path());
    assert_eq!(
        serde_json::to_value(app.gmail().expect("the view")).expect("json"),
        serde_json::json!({ "client_stored": true, "client_id": CLIENT_ID, "signed_in": true })
    );
    // To look at what is stored opens no connection.
    assert!(seen.lock().expect("seen").is_empty());
}

#[tokio::test]
async fn the_program_takes_no_client_until_the_box_is_marked_and_none_of_another_form() {
    let folder = tempfile::tempdir().expect("a folder");
    let (endpoints, seen) = google_with_one_receipt();
    let app = app_with(folder.path(), endpoints).await;
    let file = folder.path().join("gmail-client.json");

    // The box: the program refuses, not only the page.
    let error = app
        .gmail_save_client(CLIENT_ID, CLIENT_SECRET, false)
        .expect_err("the box is not marked");
    assert!(matches!(error, AppError::NotUnderstood), "{error:?}");
    assert!(error.to_string().contains("at your own risk"));
    assert!(!file.exists());

    // A text that is no OAuth client: a password with a space, an address, a sentence.
    let not_a_secret = "hunter2 is my Password!";
    for (client_id, client_secret) in [
        (CLIENT_ID, not_a_secret),
        ("pat.example@example.com", CLIENT_SECRET),
        (
            "https://example.com/x.apps.googleusercontent.com",
            CLIENT_SECRET,
        ),
        (CLIENT_ID, ""),
        ("", CLIENT_SECRET),
    ] {
        let error = app
            .gmail_save_client(client_id, client_secret, true)
            .expect_err("no client");
        assert!(
            matches!(error, AppError::Gmail(GmailError::ClientForm(_))),
            "{error:?}"
        );
        // The refusal says nothing of what the person gave.
        let said = format!("{error} {error:?}");
        for given in [
            not_a_secret,
            "hunter2",
            "pat.example",
            "example.com/x",
            CLIENT_SECRET,
        ] {
            assert!(!said.contains(given), "{said}");
        }
        assert!(!file.exists());
    }
    assert!(!app.gmail().expect("the view").client_stored);
    // A positive control: the same call with a client of the right form stores it.
    assert!(
        app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
            .expect("a client")
            .client_stored
    );
    assert!(seen.lock().expect("seen").is_empty());
}

#[tokio::test]
async fn a_fetch_asks_google_for_nothing_without_a_client_given_at_own_risk_and_a_sign_in() {
    let folder = tempfile::tempdir().expect("a folder");
    let (endpoints, seen) = google_with_one_receipt();
    let app = app_with(folder.path(), endpoints).await;
    write_sign_in(folder.path());

    // No client.
    let error = app.gmail_fetch().await.expect_err("no client");
    assert!(matches!(error, AppError::NoClient), "{error:?}");

    // A client file that a person wrote by hand, without the mark of the box: not used.
    let file = folder.path().join("gmail-client.json");
    std::fs::write(
        &file,
        format!(
            r#"{{"client_id":"{CLIENT_ID}","client_secret":"{CLIENT_SECRET}","at_own_risk":false}}"#
        ),
    )
    .expect("a file");
    assert!(!app.gmail().expect("the view").client_stored);
    let error = app.gmail_fetch().await.expect_err("no mark");
    assert!(matches!(error, AppError::NoClient), "{error:?}");

    // A client given in the form, and no sign-in.
    std::fs::remove_file(folder.path().join("gmail-token.json")).expect("remove");
    app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
        .expect("the client");
    let error = app.gmail_fetch().await.expect_err("no sign-in");
    assert!(matches!(error, AppError::NoSignIn), "{error:?}");

    // A file of the option that cannot be used is an error that quotes nothing of it.
    std::fs::write(
        folder.path().join("gmail-token.json"),
        format!("not json {REFRESH}"),
    )
    .expect("a file");
    let error = app.gmail_fetch().await.expect_err("a broken sign-in");
    assert!(
        matches!(error, AppError::Gmail(GmailError::TokenFile { .. })),
        "{error:?}"
    );
    assert!(!format!("{error} {error:?}").contains(REFRESH));
    let error = app.gmail().expect_err("a broken sign-in");
    assert!(
        matches!(error, AppError::Gmail(GmailError::TokenFile { .. })),
        "{error:?}"
    );
    std::fs::write(&file, format!("not json {CLIENT_SECRET}")).expect("a file");
    let error = app.gmail_fetch().await.expect_err("a broken client");
    assert!(
        matches!(error, AppError::Gmail(GmailError::ClientFile { .. })),
        "{error:?}"
    );
    assert!(!format!("{error} {error:?}").contains(CLIENT_SECRET));

    // In each case the program asked Google for nothing, and stored nothing.
    assert!(seen.lock().expect("seen").is_empty());
    assert_eq!(app.eaten(5, true).await.expect("the screen").all_dishes, 0);
}

#[tokio::test]
async fn a_fetch_reads_the_new_receipts_and_a_second_fetch_knows_them() {
    let folder = tempfile::tempdir().expect("a folder");
    let (endpoints, seen) = google_with_one_receipt();
    let app = app_with(folder.path(), endpoints).await;
    app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
        .expect("the client");
    write_sign_in(folder.path());

    let first = app.gmail_fetch().await.expect("the fetch");
    assert_eq!(
        serde_json::to_value(&first).expect("json"),
        serde_json::json!({
            "read": 1,
            "new_messages": 1,
            "already_known": 0,
            "grocery_orders": 1,
            "grocery_unread": 0,
            "restaurant_orders": 0,
            "restaurant_unread": 0,
            "waiting_for_a_shop": 0,
            "limit_reached": false,
        })
    );
    assert_eq!(app.import_progress(), 1);
    // The view of the fetch holds no secret.
    let said = format!("{first:?}");
    assert!(!said.contains(CLIENT_SECRET) && !said.contains(REFRESH) && !said.contains("access-1"));

    {
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.len(), 3, "{seen:?}");
        // The token refresh: the client and the sign-in go to the token endpoint only.
        assert_eq!(seen[0].target, "/token");
        assert!(seen[0].body.contains("grant_type=refresh_token"));
        assert!(
            seen[0]
                .body
                .contains(&format!("client_secret={CLIENT_SECRET}"))
        );
        assert!(seen[0].authorization.is_none());
        // The list asks for the mail of the senders of receipts, with the access token.
        assert!(seen[1].target.starts_with("/gmail/v1/users/me/messages?"));
        assert!(seen[1].target.contains("freshdirect.com"));
        // The mail of the second grocer too (ADR 0041, R16).
        assert!(
            seen[1].target.contains("noreply%40sayweee.com")
                || seen[1].target.contains("noreply@sayweee.com"),
            "{}",
            seen[1].target
        );
        assert!(
            seen[2]
                .target
                .starts_with("/gmail/v1/users/me/messages/m1?")
        );
        for call in &seen[1..] {
            assert_eq!(call.authorization.as_deref(), Some("Bearer access-1"));
            assert!(!call.target.contains(CLIENT_SECRET) && !call.target.contains(REFRESH));
            assert!(call.body.is_empty());
        }
    }

    // The second fetch asks for the mail since a week before the newest stored message,
    // and the store knows the receipt.
    let second = app.gmail_fetch().await.expect("the second fetch");
    assert_eq!(
        (second.read, second.new_messages, second.already_known),
        (1, 0, 1)
    );
    let seen = seen.lock().expect("seen");
    assert!(!seen[1].target.contains("after"), "{}", seen[1].target);
    // 2026-03-03T11:15:00Z less seven days, in seconds.
    assert!(
        seen[4].target.contains("after%3A1771931700"),
        "{}",
        seen[4].target
    );
}

#[tokio::test]
async fn a_sign_in_that_google_ended_and_a_google_that_fails_are_errors_without_a_secret() {
    let folder = tempfile::tempdir().expect("a folder");
    let (endpoints, seen) = google(|request| {
        if request.target.starts_with("/token") && request.body.contains("ended") {
            (
                400,
                r#"{"error":"invalid_grant","error_description":"Token made-up was revoked"}"#
                    .to_owned(),
            )
        } else if request.target.starts_with("/token") {
            (200, r#"{"access_token":"access-1"}"#.to_owned())
        } else {
            (500, r#"{"error":{"status":"INTERNAL"}}"#.to_owned())
        }
    });
    let app = app_with(folder.path(), endpoints).await;
    app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
        .expect("the client");

    std::fs::write(
        folder.path().join("gmail-token.json"),
        r#"{"refresh_token":"1//ended"}"#,
    )
    .expect("a sign-in");
    let error = app.gmail_fetch().await.expect_err("the sign-in ended");
    assert!(
        matches!(error, AppError::Gmail(GmailError::SignInExpired)),
        "{error:?}"
    );
    let said = format!("{error} {error:?}");
    assert!(
        !said.contains(CLIENT_SECRET) && !said.contains("1//ended") && !said.contains("made-up")
    );
    assert_eq!(seen.lock().expect("seen").len(), 1);

    // The list fails: the fetch is an error of the import, and the next fetch can run.
    write_sign_in(folder.path());
    let error = app.gmail_fetch().await.expect_err("the list fails");
    assert!(matches!(error, AppError::Import(_)), "{error:?}");
    let said = format!("{error} {error:?}");
    assert!(said.contains("500"), "{said}");
    assert!(!said.contains(CLIENT_SECRET) && !said.contains(REFRESH) && !said.contains("access-1"));
    let again = app.gmail_fetch().await.expect_err("the list fails again");
    assert!(matches!(again, AppError::Import(_)), "not busy: {again:?}");
}

#[tokio::test]
async fn a_fetch_and_an_import_do_not_run_at_one_time() {
    let folder = tempfile::tempdir().expect("a folder");
    let (endpoints, _seen) = google_with_one_receipt();
    let app = app_with(folder.path(), endpoints).await;
    app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
        .expect("the client");
    write_sign_in(folder.path());
    let export = folder.path().join("All mail");
    write_export(&export);

    let (fetch, import) = tokio::join!(app.gmail_fetch(), app.import_takeout(&export));
    // One of the two ran, and the other was refused.
    match (&fetch, &import) {
        (Ok(_), Err(AppError::Busy)) | (Err(AppError::Busy), Ok(_)) => {}
        other => panic!("one runs and one is refused: {other:?}"),
    }
    // After it, each of the two can run.
    assert!(app.gmail_fetch().await.is_ok());
    assert!(app.import_takeout(&export).await.is_ok());
}

/// A mail of a made-up shop of Square on a day of 2026, with a message ID.
fn square_mail(id: &str, date: &str, on: &str) -> String {
    format!(
        "From: Example Bakery via Square <messenger@messaging.squareup.com>\r\n\
         Subject: Receipt from Example Bakery\r\nDate: {date}\r\nMessage-ID: <{id}@mail.example>\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n\
         <html><body><div>Receipt for $8.50 at Example Bakery on {on} 2026 at 9:05 AM.</div>\
         <table><tr><td>Latte</td><td>$5.50</td></tr>\
         <tr><td>Tip</td><td>$3.00</td></tr><tr><td>Total</td><td>$8.50</td></tr></table>\
         </body></html>\r\n"
    )
}

/// The number after `after:` in the search of a request for the list; `None` when the
/// search has no such bound.
fn after_of(target: &str) -> Option<i64> {
    let (_, rest) = target.split_once("after%3A")?;
    rest.split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

#[tokio::test]
async fn after_an_answer_about_a_shop_the_fetch_reads_again_from_where_the_last_fetch_read() {
    // The mailbox: a receipt of a shop of Square of 1 February, and a grocery receipt of
    // 3 March. The stand-in gives the list as Gmail does: only the mail after the bound.
    const SQUARE_AT: i64 = 1_769_954_760; // 2026-02-01T14:06:00Z
    const GROCERY_AT: i64 = 1_772_536_500; // 2026-03-03T11:15:00Z
    let folder = tempfile::tempdir().expect("a folder");
    let (endpoints, seen) = google(|request| {
        let t = &request.target;
        if t.starts_with("/token") {
            return (200, r#"{"access_token":"access-1"}"#.to_owned());
        }
        if t.starts_with("/gmail/v1/users/me/messages?") {
            let after = after_of(t).unwrap_or(0);
            let ids: Vec<String> = [("grocery", GROCERY_AT), ("square", SQUARE_AT)]
                .iter()
                .filter(|(_, at)| *at > after)
                .map(|(id, _)| format!(r#"{{"id":"{id}"}}"#))
                .collect();
            return (200, format!(r#"{{"messages":[{}]}}"#, ids.join(",")));
        }
        let mail = if t.contains("/messages/square?") {
            square_mail("old-1", "Sun, 1 Feb 2026 09:06:00 -0500", "Feb 1")
        } else {
            grocery_mail().replace('\n', "\r\n")
        };
        (
            200,
            format!(r#"{{"raw":"{}"}}"#, URL_SAFE_NO_PAD.encode(mail)),
        )
    });
    let app = app_with(folder.path(), endpoints).await;
    app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
        .expect("the client");
    write_sign_in(folder.path());

    // The first fetch reads all the mail: the store is empty. The shop waits.
    let first = app.gmail_fetch().await.expect("the fetch");
    assert_eq!(
        (first.read, first.grocery_orders, first.waiting_for_a_shop),
        (2, 1, 1)
    );
    let shops = app
        .choose_shop("Example Bakery", true)
        .await
        .expect("the answer");
    assert!(shops.waiting.is_empty());

    // A plain fetch now starts a week before the grocery receipt and does not get to the
    // receipt of the shop: this is why the program keeps where the last fetch read from.
    let plain = app.gmail_fetch().await.expect("a plain fetch");
    assert_eq!((plain.read, plain.restaurant_orders), (1, 0));
    // A plain fetch moved the moment; the fetch after it that reads again starts there too.
    let again = app
        .gmail_fetch_again()
        .await
        .expect("again, from the plain fetch");
    assert_eq!((again.read, again.restaurant_orders), (1, 0));
    drop(app);

    // A new run of the program on the same data, with a second shop receipt of 1 February
    // that waits: the fetch, the answer, then the fetch that reads again.
    let folder = tempfile::tempdir().expect("a folder");
    let (endpoints, seen_again) = google(|request| {
        let t = &request.target;
        if t.starts_with("/token") {
            return (200, r#"{"access_token":"access-1"}"#.to_owned());
        }
        if t.starts_with("/gmail/v1/users/me/messages?") {
            let after = after_of(t).unwrap_or(0);
            let ids: Vec<String> = [("grocery", GROCERY_AT), ("square", SQUARE_AT)]
                .iter()
                .filter(|(_, at)| *at > after)
                .map(|(id, _)| format!(r#"{{"id":"{id}"}}"#))
                .collect();
            return (200, format!(r#"{{"messages":[{}]}}"#, ids.join(",")));
        }
        let mail = if t.contains("/messages/square?") {
            square_mail("old-1", "Sun, 1 Feb 2026 09:06:00 -0500", "Feb 1")
        } else {
            grocery_mail().replace('\n', "\r\n")
        };
        (
            200,
            format!(r#"{{"raw":"{}"}}"#, URL_SAFE_NO_PAD.encode(mail)),
        )
    });
    let app = app_with(folder.path(), endpoints).await;
    app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
        .expect("the client");
    write_sign_in(folder.path());
    // Before a first fetch, the fetch that reads again is a plain fetch.
    let first = app.gmail_fetch_again().await.expect("the first fetch");
    assert_eq!((first.read, first.waiting_for_a_shop), (2, 1));
    app.choose_shop("Example Bakery", true)
        .await
        .expect("the answer");
    let again = app.gmail_fetch_again().await.expect("the fetch again");
    assert_eq!(
        (
            again.read,
            again.already_known,
            again.restaurant_orders,
            again.waiting_for_a_shop
        ),
        (2, 2, 1, 0)
    );
    assert_eq!(app.eaten(5, true).await.expect("the screen").all_dishes, 1);

    // What the program asked Gmail for: the first run has a bound from its second fetch on,
    // the second run has none in its two fetches.
    let lists = |seen: &Arc<Mutex<Vec<Seen>>>| -> Vec<Option<i64>> {
        seen.lock()
            .expect("seen")
            .iter()
            .filter(|call| call.target.starts_with("/gmail/v1/users/me/messages?"))
            .map(|call| after_of(&call.target))
            .collect()
    };
    let week = 7 * 24 * 3600;
    assert_eq!(
        lists(&seen),
        vec![None, Some(GROCERY_AT - week), Some(GROCERY_AT - week)]
    );
    assert_eq!(lists(&seen_again), vec![None, None]);
}

#[tokio::test]
async fn a_fetch_says_when_it_read_as_many_messages_as_one_fetch_reads() {
    // The mailbox has `count` mails of another sender. One fetch reads 500 at most.
    async fn fetch_of(count: usize) -> qrtrmastr::adapters::app::ImportView {
        let folder = tempfile::tempdir().expect("a folder");
        let (endpoints, _seen) = google(move |request| {
            let t = &request.target;
            if t.starts_with("/token") {
                return (200, r#"{"access_token":"access-1"}"#.to_owned());
            }
            if t.starts_with("/gmail/v1/users/me/messages?") {
                let ids: Vec<String> = (0..count).map(|n| format!(r#"{{"id":"m{n}"}}"#)).collect();
                return (200, format!(r#"{{"messages":[{}]}}"#, ids.join(",")));
            }
            let mail = format!(
                "From: Someone <someone@example.org>\r\nSubject: hello\r\n\
                 Message-ID: <{}@mail.example>\r\n\r\nhi\r\n",
                t.replace(['/', '?', '='], "-")
            );
            (
                200,
                format!(r#"{{"raw":"{}"}}"#, URL_SAFE_NO_PAD.encode(mail)),
            )
        });
        let app = app_with(folder.path(), endpoints).await;
        app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
            .expect("the client");
        write_sign_in(folder.path());
        app.gmail_fetch().await.expect("the fetch")
    }
    // Below the limit, at it, and with more mail than it.
    let below = fetch_of(499).await;
    assert_eq!((below.read, below.limit_reached), (499, false));
    let at = fetch_of(500).await;
    assert_eq!((at.read, at.limit_reached), (500, true));
    let above = fetch_of(503).await;
    assert_eq!((above.read, above.limit_reached), (500, true));
}

#[tokio::test]
async fn a_sign_in_file_with_an_empty_token_is_no_sign_in() {
    let folder = tempfile::tempdir().expect("a folder");
    let (endpoints, seen) = google_with_one_receipt();
    let app = app_with(folder.path(), endpoints).await;
    app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
        .expect("the client");
    std::fs::write(
        folder.path().join("gmail-token.json"),
        r#"{"refresh_token":""}"#,
    )
    .expect("a file");
    assert!(!app.gmail().expect("the view").signed_in);
    let error = app.gmail_fetch().await.expect_err("no sign-in");
    assert!(matches!(error, AppError::NoSignIn), "{error:?}");
    // The client secret went to no host.
    assert!(seen.lock().expect("seen").is_empty());
    // A positive control: with a token the same calls sign in and fetch.
    write_sign_in(folder.path());
    assert!(app.gmail().expect("the view").signed_in);
    assert_eq!(app.gmail_fetch().await.expect("the fetch").new_messages, 1);
}

#[tokio::test]
async fn a_fetch_that_fails_does_not_move_the_moment_to_read_again_from() {
    const SQUARE_AT: i64 = 1_769_954_760; // 2026-02-01T14:06:00Z
    const GROCERY_AT: i64 = 1_772_536_500; // 2026-03-03T11:15:00Z
    let folder = tempfile::tempdir().expect("a folder");
    let down = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let is_down = Arc::clone(&down);
    let (endpoints, seen) = google(move |request| {
        let t = &request.target;
        if is_down.load(std::sync::atomic::Ordering::SeqCst) {
            return (503, r#"{"error":"unavailable"}"#.to_owned());
        }
        if t.starts_with("/token") {
            return (200, r#"{"access_token":"access-1"}"#.to_owned());
        }
        if t.starts_with("/gmail/v1/users/me/messages?") {
            let after = after_of(t).unwrap_or(0);
            let ids: Vec<String> = [("grocery", GROCERY_AT), ("square", SQUARE_AT)]
                .iter()
                .filter(|(_, at)| *at > after)
                .map(|(id, _)| format!(r#"{{"id":"{id}"}}"#))
                .collect();
            return (200, format!(r#"{{"messages":[{}]}}"#, ids.join(",")));
        }
        let mail = if t.contains("/messages/square?") {
            square_mail("old-1", "Sun, 1 Feb 2026 09:06:00 -0500", "Feb 1")
        } else {
            grocery_mail().replace('\n', "\r\n")
        };
        (
            200,
            format!(r#"{{"raw":"{}"}}"#, URL_SAFE_NO_PAD.encode(mail)),
        )
    });
    let app = app_with(folder.path(), endpoints).await;
    app.gmail_save_client(CLIENT_ID, CLIENT_SECRET, true)
        .expect("the client");
    write_sign_in(folder.path());

    let first = app.gmail_fetch().await.expect("the fetch");
    assert_eq!((first.read, first.waiting_for_a_shop), (2, 1));
    // Google is down for one fetch. That fetch would have started a week before the
    // grocery receipt.
    down.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(app.gmail_fetch().await.is_err());
    down.store(false, std::sync::atomic::Ordering::SeqCst);

    app.choose_shop("Example Bakery", true)
        .await
        .expect("the answer");
    // The fetch again starts where the first fetch started, and reads the shop.
    let again = app.gmail_fetch_again().await.expect("the fetch again");
    assert_eq!((again.read, again.restaurant_orders), (2, 1));
    let lists: Vec<Option<i64>> = seen
        .lock()
        .expect("seen")
        .iter()
        .filter(|call| call.target.starts_with("/gmail/v1/users/me/messages?"))
        .map(|call| after_of(&call.target))
        .collect();
    assert_eq!(lists, vec![None, None]);
}

// ---- The next order.

#[tokio::test]
async fn the_next_order_is_empty_at_first_and_has_the_products_of_an_order_after_an_import() {
    let folder = tempfile::tempdir().expect("a folder");
    let app = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let day = jiff::civil::date(2026, 3, 10);

    let empty = serde_json::to_value(app.next_order(day).await.expect("the screen")).expect("json");
    assert_eq!(empty["orders"], 0);
    assert_eq!(empty["recent_orders"], 0);
    for list in ["essentials", "extras", "remember", "additions", "stocked"] {
        assert_eq!(empty[list], serde_json::json!([]), "{list}");
    }
    assert_eq!(empty["reasons"].as_array().expect("reasons").len(), 5);

    let export = folder.path().join("All mail");
    write_export(&export);
    app.import_takeout(&export).await.expect("the import");
    let view = serde_json::to_value(app.next_order(day).await.expect("the screen")).expect("json");
    assert_eq!(view["as_of"], "2026-03-10");
    assert_eq!(view["orders"], 1);
    assert_eq!(view["recent_orders"], 1);
    // The products of the one order, with the size apart from the name, and with "lb" for
    // a product that is sold by weight.
    assert_eq!(
        view["essentials"],
        serde_json::json!([
            { "product": 1, "name": "Lactaid 100% Lactose-Free Whole Milk, Carton", "size": "1/2 gallon",
              "in_recent": 1, "last_bought": "2026-03-03", "quantity": "3", "left_out": null, "pair_of": null, "pair_ordered": false,
              "line": "3 x Lactaid 100% Lactose-Free Whole Milk, Carton (1/2 gallon)" },
            { "product": 2, "name": "Organic Large Brown Eggs", "size": "12 Count",
              "in_recent": 1, "last_bought": "2026-03-03", "quantity": "1", "left_out": null, "pair_of": null, "pair_ordered": false,
              "line": "1 x Organic Large Brown Eggs (12 Count)" },
            { "product": 3, "name": "Beefsteak Tomatoes, Large", "size": null,
              "in_recent": 1, "last_bought": "2026-03-03", "quantity": "1.06 lb", "left_out": null, "pair_of": null, "pair_ordered": false,
              "line": "1.06 lb x Beefsteak Tomatoes, Large" },
            { "product": 4, "name": "Ark Foods Green Shishito Peppers", "size": "approx. 8oz",
              "in_recent": 1, "last_bought": "2026-03-03", "quantity": "2", "left_out": null, "pair_of": null, "pair_ordered": false,
              "line": "2 x Ark Foods Green Shishito Peppers (approx. 8oz)" },
            { "product": 5, "name": "Lime Seltzer", "size": "6 pk, 12 fl oz",
              "in_recent": 1, "last_bought": "2026-03-03", "quantity": "1", "left_out": null, "pair_of": null, "pair_ordered": false,
              "line": "1 x Lime Seltzer (6 pk, 12 fl oz)" },
            { "product": 6, "name": "Oven Roasted Turkey Breast, Sliced", "size": null,
              "in_recent": 1, "last_bought": "2026-03-03", "quantity": "0.52 lb", "left_out": null, "pair_of": null, "pair_ordered": false,
              "line": "0.52 lb x Oven Roasted Turkey Breast, Sliced" },
        ])
    );
}

#[tokio::test]
async fn an_item_is_added_with_its_reason_and_taken_off_and_what_is_no_item_is_refused() {
    let folder = tempfile::tempdir().expect("a folder");
    let app = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let export = folder.path().join("All mail");
    write_export(&export);
    app.import_takeout(&export).await.expect("the import");
    let day = jiff::civil::date(2026, 3, 10);

    // What is no item, and what is no reason: nothing is added.
    let long = "x".repeat(500);
    for item in ["", "   ", "two\nlines", "bell\u{7}", long.as_str()] {
        let error = app
            .add_to_next_order(item, "running-low", day)
            .await
            .expect_err("no item");
        assert!(matches!(error, AppError::NoItem(_)), "{item:?}: {error:?}");
        assert!(
            error.to_string().starts_with("that is no item: "),
            "{error}"
        );
    }
    for reason in ["", "because", "Running-Low", "running-low "] {
        let error = app
            .add_to_next_order("oat milk", reason, day)
            .await
            .expect_err("no reason");
        assert!(matches!(error, AppError::NoReason), "{reason:?}: {error:?}");
    }
    assert!(
        app.next_order(day)
            .await
            .expect("the screen")
            .additions
            .is_empty()
    );

    // An item, with its words joined by one space, and its reason as a person says it.
    let view = app
        .add_to_next_order("  oat   milk <b>", "running-low", day)
        .await
        .expect("the addition");
    let json = serde_json::to_value(&view).expect("json");
    let id = json["additions"][0]["id"].as_i64().expect("a number");
    assert_eq!(
        json["additions"],
        serde_json::json!([
            { "id": id, "item": "oat milk <b>", "reason": "almost running out", "added_on": "2026-03-10",
              "line": "1 x oat milk <b>" },
        ])
    );
    // The lists of the products are as before.
    assert_eq!(view.essentials.len(), 6);
    let second = app
        .add_to_next_order("limes", "recipe", day)
        .await
        .expect("a second addition");
    assert_eq!(second.additions.len(), 2);
    assert_eq!(second.additions[1].reason, "making a recipe");

    // Taken off: the other stays. A number that is on no list is refused.
    let after = app.drop_from_next_order(id, day).await.expect("taken off");
    assert_eq!(after.additions.len(), 1);
    assert_eq!(after.additions[0].item, "limes");
    for gone in [id, 0, -1, i64::MAX] {
        let error = app
            .drop_from_next_order(gone, day)
            .await
            .expect_err("no addition");
        assert!(matches!(error, AppError::NoAddition), "{gone}: {error:?}");
    }
    assert_eq!(
        app.next_order(day)
            .await
            .expect("the screen")
            .additions
            .len(),
        1
    );
}

#[test]
fn today_is_a_day_of_the_clock() {
    // The shell gives this day to the screen and to an addition.
    let today = App::today();
    assert!(today >= jiff::civil::date(2026, 12, 1), "{today}");
}

// ---- Recipes (ADR 0036).

/// In the place of the recipe pages of the web: the made-up page of the fixtures, for each
/// address.
fn fried_rice_page(
    _address: &qrtrmastr::domain::recipe_page::PageAddress,
) -> Result<qrtrmastr::domain::recipe_page::PageRecipe, qrtrmastr::application::ports::PageError> {
    qrtrmastr::adapters::recipe_page::recipe_from_page(include_bytes!(
        "fixtures/synthetic/pages/fried-rice.html"
    ))
}

#[tokio::test]
async fn a_recipe_is_read_for_a_dish_kept_and_shown_with_what_the_orders_do_not_have() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    // The first start makes the database and its schema.
    drop(App::open(&path).await.expect("the first start"));
    orders(
        &path,
        &[
            (
                "Example Wok",
                "2026-10-03",
                &[("Fried Rice", Some("Shrimp"), 921)],
            ),
            (
                "Example Wok",
                "2026-11-01",
                &[("Fried Rice", Some("Shrimp"), 921)],
            ),
        ],
    )
    .await;
    let app = App::open(&path)
        .await
        .expect("open")
        .with_recipe_pages(fried_rice_page);
    let day = jiff::civil::date(2026, 12, 3);

    let screen = serde_json::to_value(
        app.recipes(25, jiff::civil::date(2026, 12, 3))
            .await
            .expect("the screen"),
    )
    .expect("json");
    assert_eq!(
        screen["dishes"],
        serde_json::json!([{
            "name": "Fried Rice", "orders": 2, "places": 1, "price": "$9.21", "last": "2026-11-01",
            "search": ["fried rice recipe", "fried rice shrimp recipe"],
            "kept": null,
        }])
    );

    // "What we eat" marks no recipe for the dish: the program comes with none, and none is
    // kept yet.
    let eaten = app.eaten(25, true).await.expect("the screen");
    assert_eq!(eaten.dishes[0].name, "Fried Rice");
    assert_eq!(eaten.dishes[0].recipe, None);

    let read = app
        .read_recipe("Fried Rice", "https://kitchen.example.com/fried-rice")
        .await
        .expect("the page");
    assert_eq!(read.title, "Weeknight Fried Rice");
    assert_eq!(read.lines.len(), 6);
    assert!(read.doubts.is_empty(), "{:?}", read.doubts);

    let kept = app.keep_recipe("Fried Rice", day).await.expect("kept");
    // And now it marks the kept one.
    let eaten = app.eaten(25, true).await.expect("the screen");
    assert_eq!(
        eaten.dishes[0].recipe.as_deref(),
        Some("Weeknight Fried Rice")
    );
    assert_eq!(kept.address, "https://kitchen.example.com/fried-rice");
    // No grocery order is stored, so each thing that is not of the pantry is new.
    let things: Vec<(&str, &str)> = kept
        .to_buy
        .iter()
        .filter(|thing| thing.bought.is_none())
        .map(|thing| (thing.thing.as_str(), thing.add.as_deref().unwrap_or("")))
        .collect();
    // The addition is the line of the recipe: it says how much.
    assert_eq!(
        things,
        [
            ("egg", "1 egg, beaten lightly with 1 teaspoon water"),
            ("ginger", "1 teaspoon minced fresh ginger"),
            ("white rice", "2 cups cold cooked white rice"),
            ("scallions", "2 scallions, thinly sliced"),
        ]
    );
    // The screen has the kept recipe now.
    let screen = app
        .recipes(25, jiff::civil::date(2026, 12, 3))
        .await
        .expect("the screen");
    assert_eq!(
        screen.dishes[0]
            .kept
            .as_ref()
            .map(|kept| kept.title.as_str()),
        Some("Weeknight Fried Rice")
    );
}

/// In the place of the recipe pages of the web: the answer depends on a word of the
/// address, so that one test has a recipe, another recipe, and each error of a page.
fn pages_by_word(
    address: &qrtrmastr::domain::recipe_page::PageAddress,
) -> Result<qrtrmastr::domain::recipe_page::PageRecipe, qrtrmastr::application::ports::PageError> {
    use qrtrmastr::application::ports::PageError;
    use qrtrmastr::domain::recipe_page::{IngredientLine, PageRecipe};
    let text = address.as_str();
    if text.contains("cake") {
        return Ok(PageRecipe {
            title: "Flourless <b>Chocolate</b> Cake".to_owned(),
            makes: Some("1 cake".to_owned()),
            lines: vec![
                IngredientLine::of("8 ounces bittersweet chocolate".to_owned()),
                IngredientLine::of("1/2 cup".to_owned()),
            ],
        });
    }
    let lines = |texts: Vec<String>| PageRecipe {
        title: "Fried Rice".to_owned(),
        makes: None,
        lines: texts.into_iter().map(IngredientLine::of).collect(),
    };
    if text.contains("one-line") {
        return Ok(lines(vec!["2 cups rice".to_owned()]));
    }
    if text.contains("many-lines") {
        return Ok(lines((0..41).map(|n| format!("1 cup thing{n}")).collect()));
    }
    if text.contains("no-items") {
        return Ok(lines(vec![
            "1/2 cup".to_owned(),
            "2".to_owned(),
            "1 egg".to_owned(),
        ]));
    }
    if text.contains("groceries") {
        return Ok(lines(vec![
            "2 large beefsteak tomatoes".to_owned(),
            "1 teaspoon minced fresh ginger".to_owned(),
            "Salt".to_owned(),
            format!("1 cup {}", "long ".repeat(40)),
        ]));
    }
    for (word, error) in [
        ("none", PageError::NoRecipe),
        ("moved", PageError::Moved),
        ("large", PageError::TooLarge),
        ("local", PageError::NotPublic),
        ("down", PageError::Unreachable("the site took too long")),
    ] {
        if text.contains(word) {
            return Err(error);
        }
    }
    fried_rice_page(address)
}

#[tokio::test]
async fn a_recipe_that_looks_wrong_is_read_with_its_doubts_and_each_refusal_has_a_text() {
    let folder = tempfile::tempdir().expect("a folder");
    let app = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open")
        .with_recipe_pages(pages_by_word);

    let read = app
        .read_recipe("Fried Rice", "https://kitchen.example.com/cake")
        .await
        .expect("the page");
    // The title is a text of a page; the view has it as it is, for the page to show as text.
    assert_eq!(
        serde_json::to_value(&read).expect("json"),
        serde_json::json!({
            "title": "Flourless <b>Chocolate</b> Cake",
            "makes": "1 cake",
            "lines": ["8 ounces bittersweet chocolate", "1/2 cup"],
            "doubts": [
                "The recipe is \"Flourless <b>Chocolate</b> Cake\", and the meal is \"Fried Rice\".",
                "It has only 2 ingredients.",
            ],
        })
    );

    // What is no address, no dish, and each error of a page: a text for the screen, and
    // nothing to keep after it.
    for (dish, address, said) in [
        (
            "Fried Rice",
            "kitchen.example.com/rice",
            "starts with https://",
        ),
        ("Fried Rice", "https://127.0.0.1/rice", "names no site"),
        ("Fried Rice", "", "1 to 2000 characters"),
        ("", "https://kitchen.example.com/rice", "no name of a dish"),
        (
            "Fried Rice",
            "https://kitchen.example.com/none",
            "holds no recipe",
        ),
        (
            "Fried Rice",
            "https://kitchen.example.com/moved",
            "the page moved",
        ),
        (
            "Fried Rice",
            "https://kitchen.example.com/large",
            "larger than a recipe page",
        ),
        (
            "Fried Rice",
            "https://kitchen.example.com/local",
            "this computer or its network",
        ),
        (
            "Fried Rice",
            "https://kitchen.example.com/down",
            "cannot be reached: the site took too long",
        ),
    ] {
        let error = app.read_recipe(dish, address).await.expect_err("no recipe");
        assert!(matches!(error, AppError::Recipe(_)), "{address}: {error:?}");
        assert!(error.to_string().contains(said), "{address}: {error}");
    }
    // The recipe of the cake was read before the refusals, and is the one to keep still.
    let day = jiff::civil::date(2026, 12, 3);
    let kept = app.keep_recipe("Fried Rice", day).await.expect("kept");
    assert_eq!(kept.title, "Flourless <b>Chocolate</b> Cake");
    assert_eq!(kept.to_buy.len(), 1);
    assert_eq!(kept.to_buy[0].thing, "bittersweet chocolate");
    assert_eq!(
        kept.to_buy[0].add.as_deref(),
        Some("8 ounces bittersweet chocolate")
    );
}

#[tokio::test]
async fn a_recipe_is_kept_only_for_the_dish_that_it_was_read_for_and_one_time() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    let app = App::open(&path)
        .await
        .expect("open")
        .with_recipe_pages(pages_by_word);
    let day = jiff::civil::date(2026, 12, 3);
    let nothing = |result: Result<_, AppError>| {
        let error: AppError = result.expect_err("nothing to keep");
        assert!(matches!(error, AppError::NothingRead), "{error:?}");
        assert!(
            error.to_string().contains("read the recipe of a page"),
            "{error}"
        );
    };

    // Nothing was read yet.
    nothing(app.keep_recipe("Fried Rice", day).await);
    app.read_recipe("Fried Rice", "https://kitchen.example.com/rice")
        .await
        .expect("the page");
    // Another dish cannot keep it, and the recipe waits for its own dish after that.
    nothing(app.keep_recipe("Miso Soup", day).await);
    let error = app.keep_recipe(" ", day).await.expect_err("no dish");
    assert!(matches!(error, AppError::Recipe(_)), "{error:?}");
    let kept = app.keep_recipe(" Fried Rice ", day).await.expect("kept");
    assert_eq!(kept.title, "Weeknight Fried Rice");
    // Kept one time: a second keep has nothing.
    nothing(app.keep_recipe("Fried Rice", day).await);

    // A page that is read for one dish takes the place of what was read for another.
    app.read_recipe("Fried Rice", "https://kitchen.example.com/rice")
        .await
        .expect("the page");
    app.read_recipe("Miso Soup", "https://kitchen.example.com/cake")
        .await
        .expect("the page");
    nothing(app.keep_recipe("Fried Rice", day).await);
    assert_eq!(
        app.keep_recipe("Miso Soup", day).await.expect("kept").title,
        "Flourless <b>Chocolate</b> Cake"
    );

    // A new recipe for a dish takes the place of the old one, and a new start has it.
    app.read_recipe("Fried Rice", "https://kitchen.example.com/cake")
        .await
        .expect("the page");
    app.keep_recipe("Fried Rice", day)
        .await
        .expect("kept again");
    drop(app);
    let again = App::open(&path).await.expect("open again");
    let store = SqliteStore::open(&path).await.expect("the store");
    let (recipes,): (i64,) = sqlx::query_as("select count(*) from kept_recipes")
        .fetch_one(store.pool())
        .await
        .expect("count");
    assert_eq!(recipes, 2);
    // No dish is ordered, so the screen lists none; the recipes wait in the store.
    assert!(
        again
            .recipes(25, jiff::civil::date(2026, 12, 3))
            .await
            .expect("the screen")
            .dishes
            .is_empty()
    );
}

#[tokio::test]
async fn the_screen_of_recipes_has_each_dish_with_its_search_words_and_its_kept_recipe() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    drop(App::open(&path).await.expect("the first start"));
    orders(
        &path,
        &[
            (
                "Example Wok",
                "2026-10-03",
                &[
                    ("Fried Rice", None, 921),
                    ("Miso Soup", None, 320),
                    ("Cola", None, 250),
                ],
            ),
            ("Example Sushi", "2026-11-01", &[("Fried Rice", None, 950)]),
        ],
    )
    .await;
    let app = App::open(&path)
        .await
        .expect("open")
        .with_recipe_pages(pages_by_word);
    let day = jiff::civil::date(2026, 12, 3);
    app.read_recipe("Miso Soup", "https://kitchen.example.com/rice")
        .await
        .expect("the page");
    app.keep_recipe("Miso Soup", day).await.expect("kept");

    let screen = app
        .recipes(25, jiff::civil::date(2026, 12, 3))
        .await
        .expect("the screen");
    let names: Vec<&str> = screen
        .dishes
        .iter()
        .map(|dish| dish.name.as_str())
        .collect();
    // The dish on the most orders first; the drink is not a dish to cook.
    assert_eq!(names, ["Fried Rice", "Miso Soup"]);
    let rice = &screen.dishes[0];
    assert_eq!(
        (rice.orders, rice.places, rice.last.as_str()),
        (2, 2, "2026-11-01")
    );
    // A dish with no usual option has one line of search words, and no site is named.
    assert_eq!(rice.search, ["fried rice recipe"]);
    assert!(rice.kept.is_none());
    let soup = serde_json::to_value(&screen.dishes[1]).expect("json");
    assert_eq!(
        soup["kept"],
        serde_json::json!({
            "title": "Weeknight Fried Rice",
            "address": "https://kitchen.example.com/rice",
            "makes": "2 to 3 servings",
            "lines": [
                "1 tablespoon peanut oil", "Salt", "1 egg, beaten lightly with 1 teaspoon water",
                "1 teaspoon minced fresh ginger", "2 cups cold cooked white rice", "2 scallions, thinly sliced",
            ],
            "to_buy": [
                { "thing": "egg", "line": "1 egg, beaten lightly with 1 teaspoon water",
                  "recipe_says": null, "bought": null, "in_next_order": null, "addition": null, "essential": false,
                  "add": "1 egg, beaten lightly with 1 teaspoon water" },
                { "thing": "ginger", "line": "1 teaspoon minced fresh ginger",
                  "recipe_says": null, "bought": null, "in_next_order": null, "addition": null, "essential": false,
                  "add": "1 teaspoon minced fresh ginger" },
                { "thing": "white rice", "line": "2 cups cold cooked white rice",
                  "recipe_says": null, "bought": null, "in_next_order": null, "addition": null, "essential": false,
                  "add": "2 cups cold cooked white rice" },
                { "thing": "scallions", "line": "2 scallions, thinly sliced",
                  "recipe_says": null, "bought": null, "in_next_order": null, "addition": null, "essential": false,
                  "add": "2 scallions, thinly sliced" },
            ],
            // The oil and the salt are of the pantry. No grocery order is stored, so no
            // thing has a price; the soup is on one restaurant order.
            "pantry": ["peanut oil", "salt"],
            "at_home": null,
            "ordered": { "dish": "Miso Soup", "price": "$3.20", "orders": 1 },
        })
    );
    // The top of the screen is the number of dishes that it shows.
    assert_eq!(
        app.recipes(1, jiff::civil::date(2026, 12, 3))
            .await
            .expect("the screen")
            .dishes
            .len(),
        1
    );
}

#[tokio::test]
async fn each_doubt_has_its_sentence_and_one_page_is_read_at_a_time() {
    let folder = tempfile::tempdir().expect("a folder");
    let app = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open")
        .with_recipe_pages(pages_by_word);
    for (word, doubt) in [
        ("one-line", "It has only 1 ingredient."),
        ("many-lines", "It has 41 ingredients."),
        (
            "no-items",
            "In 2 of its 3 lines the program found nothing to buy.",
        ),
    ] {
        let read = app
            .read_recipe("Fried Rice", &format!("https://kitchen.example.com/{word}"))
            .await
            .expect("the page");
        assert_eq!(read.doubts, [doubt], "{word}");
    }

    // Two pages asked for at one time: one is read and the other is refused, and after
    // that a page is read again.
    let (first, second) = tokio::join!(
        app.read_recipe("Fried Rice", "https://kitchen.example.com/rice"),
        app.read_recipe("Miso Soup", "https://kitchen.example.com/cake"),
    );
    match (&first, &second) {
        (Ok(_), Err(AppError::Reading)) | (Err(AppError::Reading), Ok(_)) => {}
        other => panic!("one is read and one is refused: {other:?}"),
    }
    // A read that ends with an error leaves no read behind it.
    assert!(
        app.read_recipe("Fried Rice", "https://kitchen.example.com/none")
            .await
            .is_err()
    );
    assert!(
        app.read_recipe("Fried Rice", "https://kitchen.example.com/rice")
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_kept_recipe_has_its_whole_basket_with_the_product_bought_last_and_the_cost_at_home() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    let app = App::open(&path)
        .await
        .expect("open")
        .with_recipe_pages(pages_by_word);
    // The grocery order of the export has beefsteak tomatoes.
    let export = folder.path().join("All mail");
    write_export(&export);
    app.import_takeout(&export).await.expect("the import");
    let day = jiff::civil::date(2026, 12, 3);

    app.read_recipe("Tomato Salad", "https://kitchen.example.com/groceries")
        .await
        .expect("the page");
    let kept = app.keep_recipe("Tomato Salad", day).await.expect("kept");
    assert_eq!(kept.lines.len(), 4);
    // The tomatoes are in the orders, the salt is of the pantry, and the thing with the
    // long name is longer than an addition is: the ginger is what is left.
    // The whole basket, in the order of the recipe. The tomatoes are a product of the
    // stored order, with the price that was last paid for it.
    let tomatoes = &kept.to_buy[0];
    assert_eq!(tomatoes.thing, "beefsteak tomatoes");
    assert_eq!(tomatoes.line, "2 large beefsteak tomatoes");
    assert_eq!(
        serde_json::to_value(&tomatoes.bought).expect("json"),
        serde_json::json!({
            "product": "Beefsteak Tomatoes, Large", "last": "2026-03-03", "price": "$3.17",
        })
    );
    assert_eq!(tomatoes.add.as_deref(), Some("2 large beefsteak tomatoes"));
    // The thing with the long name is shown, and has nothing that a button can add.
    let long = &kept.to_buy[2];
    assert!(long.thing.starts_with("long long") && long.line.starts_with("1 cup long"));
    assert_eq!((long.add.as_deref(), long.bought.is_none()), (None, true));
    assert_eq!(kept.to_buy.len(), 3);
    assert_eq!(kept.pantry, ["salt"]);
    // The cost at home is the price of the one thing that has a product, of three things.
    assert_eq!(
        serde_json::to_value(&kept.at_home).expect("json"),
        serde_json::json!({ "sum": "$3.17", "priced": 1, "things": 3 })
    );
    // No restaurant order has the dish.
    assert!(kept.ordered.is_none());
    let things: Vec<&str> = kept
        .to_buy
        .iter()
        .filter(|thing| thing.bought.is_none() && thing.add.is_some())
        .map(|thing| thing.thing.as_str())
        .collect();
    assert_eq!(things, ["ginger"]);
    // What the button adds is a thing that the next order takes, with how much of it.
    let add = kept
        .to_buy
        .iter()
        .find(|thing| thing.thing == "ginger")
        .and_then(|thing| thing.add.as_deref())
        .expect("the ginger");
    assert_eq!(add, "1 teaspoon minced fresh ginger");
    let order = app
        .add_to_next_order(add, "recipe", day)
        .await
        .expect("added");
    assert_eq!(order.additions.len(), 1);
    assert_eq!(order.additions[0].item, "1 teaspoon minced fresh ginger");
    app.read_recipe("Tomato Salad", "https://kitchen.example.com/groceries")
        .await
        .expect("the page");
    let again = app.keep_recipe("Tomato Salad", day).await.expect("kept");
    // The ginger is in the next order now, as the addition; the rest is as it was.
    let in_order = |kept: &qrtrmastr::adapters::app::KeptView| -> Vec<Option<String>> {
        kept.to_buy
            .iter()
            .map(|thing| thing.in_next_order.clone())
            .collect()
    };
    assert_eq!(
        in_order(&again),
        [
            Some("Beefsteak Tomatoes, Large".to_owned()),
            Some("1 teaspoon minced fresh ginger".to_owned()),
            None
        ]
    );
    // Before the addition the next order had the tomatoes only: they are an essential of
    // the one stored order.
    assert_eq!(
        in_order(&kept),
        [Some("Beefsteak Tomatoes, Large".to_owned()), None, None]
    );
    // The ginger is an addition, with the number that takes it off the order; the
    // tomatoes are an essential, which has none.
    let number = |kept: &qrtrmastr::adapters::app::KeptView| -> Vec<Option<i64>> {
        kept.to_buy.iter().map(|thing| thing.addition).collect()
    };
    assert_eq!(number(&kept), [None, None, None]);
    let essential = |kept: &qrtrmastr::adapters::app::KeptView| -> Vec<bool> {
        kept.to_buy.iter().map(|thing| thing.essential).collect()
    };
    assert_eq!(essential(&kept), [true, false, false]);
    assert_eq!(essential(&again), [true, false, false]);
    assert_eq!(number(&again), [None, Some(order.additions[0].id), None]);
    // Taken off the order again, the ginger is not in it.
    app.drop_from_next_order(order.additions[0].id, day)
        .await
        .expect("dropped");
    app.read_recipe("Tomato Salad", "https://kitchen.example.com/groceries")
        .await
        .expect("the page");
    let after = app.keep_recipe("Tomato Salad", day).await.expect("kept");
    assert_eq!(in_order(&after), in_order(&kept));
    assert_eq!(number(&after), [None, None, None]);
    assert_eq!(order.additions[0].reason, "making a recipe");
}

#[tokio::test]
async fn a_kept_recipe_is_found_for_its_dish_in_other_capitals_and_a_failed_keep_can_be_tried_again()
 {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    drop(App::open(&path).await.expect("the first start"));
    // Three receipts print the dish in capitals, two do not: the screen shows the capitals.
    orders(
        &path,
        &[
            ("Example Wok", "2026-09-01", &[("Fried Rice", None, 921)]),
            ("Example Wok", "2026-09-08", &[("Fried Rice", None, 921)]),
            ("Example Wok", "2026-10-01", &[("FRIED RICE", None, 921)]),
            ("Example Wok", "2026-10-08", &[("FRIED RICE", None, 921)]),
            ("Example Wok", "2026-10-15", &[("FRIED RICE", None, 921)]),
        ],
    )
    .await;
    let app = App::open(&path)
        .await
        .expect("open")
        .with_recipe_pages(pages_by_word);
    let day = jiff::civil::date(2026, 12, 3);
    let store = SqliteStore::open(&path).await.expect("the store");

    app.read_recipe("Fried Rice", "https://kitchen.example.com/rice")
        .await
        .expect("the page");
    // The store refuses the recipe one time, by a trigger of the test.
    sqlx::query(
        "create trigger refuse_a_recipe before insert on kept_recipes \
         begin select raise(abort, 'refused'); end",
    )
    .execute(store.pool())
    .await
    .expect("a trigger");
    let error = app
        .keep_recipe("Fried Rice", day)
        .await
        .expect_err("the store refuses");
    assert!(matches!(error, AppError::Recipe(_)), "{error:?}");
    sqlx::query("drop trigger refuse_a_recipe")
        .execute(store.pool())
        .await
        .expect("no trigger");
    // The recipe that was read is still the one to keep.
    let kept = app
        .keep_recipe("Fried Rice", day)
        .await
        .expect("kept at the second try");
    assert_eq!(kept.title, "Weeknight Fried Rice");

    let screen = app
        .recipes(25, jiff::civil::date(2026, 12, 3))
        .await
        .expect("the screen");
    assert_eq!(screen.dishes.len(), 1);
    assert_eq!(screen.dishes[0].name, "FRIED RICE");
    assert_eq!(
        screen.dishes[0]
            .kept
            .as_ref()
            .map(|kept| kept.title.as_str()),
        Some("Weeknight Fried Rice")
    );
}

#[tokio::test]
async fn a_thing_that_a_home_swap_changed_is_added_by_its_name_and_not_by_the_line_of_the_recipe() {
    use qrtrmastr::application::ports::HomeSwaps;
    use qrtrmastr::domain::swap::Swap;

    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    let app = App::open(&path)
        .await
        .expect("open")
        .with_recipe_pages(pages_by_word);
    let store = SqliteStore::open(&path).await.expect("the store");
    store
        .put_swap(&Swap::new("white rice", "brown rice", false).expect("a swap"))
        .await
        .expect("stored");
    let day = jiff::civil::date(2026, 12, 3);
    app.read_recipe("Fried Rice", "https://kitchen.example.com/rice")
        .await
        .expect("the page");
    let kept = app.keep_recipe("Fried Rice", day).await.expect("kept");
    let rice = kept
        .to_buy
        .iter()
        .find(|new| new.thing == "brown rice")
        .expect("the thing after the swap");
    // The line of the recipe is shown; it names the white rice, so the addition is the
    // thing that the household buys.
    assert_eq!(rice.line, "2 cups cold cooked white rice");
    assert_eq!(rice.add.as_deref(), Some("brown rice"));
    assert_eq!(rice.recipe_says.as_deref(), Some("white rice"));
    // A thing without a swap is added by its line.
    let egg = kept
        .to_buy
        .iter()
        .find(|new| new.thing == "egg")
        .expect("the egg");
    assert_eq!(egg.add.as_deref(), Some(egg.line.as_str()));
    assert_eq!(egg.recipe_says, None);
}

#[tokio::test]
async fn the_screen_of_groceries_has_each_product_with_its_orders_its_day_and_its_price() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("qm.sqlite");
    let app = App::open(&path).await.expect("open");
    // A new database has no product, and the screen says so with nothing.
    let day = jiff::civil::date(2026, 12, 4);
    let none = app.groceries(day).await.expect("the screen");
    assert_eq!((none.orders, none.products.len()), (0, 0));

    let export = folder.path().join("All mail");
    write_export(&export);
    app.import_takeout(&export).await.expect("the import");
    let view = app.groceries(day).await.expect("the screen");
    assert_eq!(view.orders, 1);
    // Each product of the one order is on one order of one day: the list is by name.
    let names: Vec<&str> = view.products.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Ark Foods Green Shishito Peppers - (approx. 8oz)",
            "Beefsteak Tomatoes, Large",
            "Lactaid 100% Lactose-Free Whole Milk, Carton - (1/2 gallon)",
            "Lime Seltzer - (6 pk, 12 fl oz)",
            "Organic Large Brown Eggs - (12 Count)",
            "Oven Roasted Turkey Breast, Sliced",
        ]
    );
    // A row has the name with its size, the orders, the day and the price last paid. The
    // tomatoes are sold by weight: the price is the one of the line.
    assert_eq!(
        serde_json::to_value(&view.products[1]).expect("json"),
        serde_json::json!({
            "name": "Beefsteak Tomatoes, Large", "orders": 1, "last": "2026-03-03", "price": "$3.17",
            "addable": true, "addition": null, "reason": null,
        })
    );
    // The reasons for the question after a tick are the ones of the next order.
    let values: Vec<&str> = view.reasons.iter().map(|r| r.value.as_str()).collect();
    assert_eq!(
        values,
        [
            "out-of-stock",
            "running-low",
            "recipe",
            "new-food",
            "repeat-favorite"
        ]
    );

    // A product that the person adds by its name has the number and the reason of the
    // addition; the others have none. Spaces between the words do not count.
    let order = app
        .add_to_next_order("Beefsteak  Tomatoes,  Large", "running-low", day)
        .await
        .expect("added");
    let view = app.groceries(day).await.expect("the screen");
    assert_eq!(view.products[1].addition, Some(order.additions[0].id));
    assert_eq!(
        view.products[1].reason.as_deref(),
        Some("almost running out")
    );
    assert!(
        view.products
            .iter()
            .enumerate()
            .all(|(place, product)| place == 1 || product.addition.is_none())
    );
    // An addition of other words is no tick of the product: the tomatoes of a recipe.
    app.drop_from_next_order(order.additions[0].id, day)
        .await
        .expect("dropped");
    app.add_to_next_order("2 large beefsteak tomatoes", "recipe", day)
        .await
        .expect("added");
    let view = app.groceries(day).await.expect("the screen");
    assert!(
        view.products
            .iter()
            .all(|product| product.addition.is_none())
    );
}

// ---- The question "Why?" for a product that is left out of the next order (ADR 0038).

/// An `App` with the order of the synthetic export, and the number of its first essential.
async fn an_app_with_an_order(folder: &std::path::Path) -> (App, i64) {
    let app = App::open(&folder.join("qm.sqlite")).await.expect("open");
    let export = folder.join("All mail");
    write_export(&export);
    app.import_takeout(&export).await.expect("the import");
    let view = app
        .next_order(jiff::civil::date(2026, 3, 10))
        .await
        .expect("the screen");
    let milk = view.essentials[0].product;
    (app, milk)
}

#[tokio::test]
async fn a_tick_that_is_taken_off_asks_why_and_the_reason_is_on_the_row_until_the_tick_is_back() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);

    let off = app
        .leave_out_of_next_order(milk, day)
        .await
        .expect("the tick off");
    let row = serde_json::to_value(&off.essentials[0]).expect("json");
    assert_eq!(
        row["left_out"],
        serde_json::json!({ "value": null, "phrase": "no reason given" })
    );
    // The other rows have their tick.
    assert!(off.essentials[1..].iter().all(|row| row.left_out.is_none()));

    let why = app
        .say_why_left_out(milk, "still-have-it", day)
        .await
        .expect("the reason");
    let row = serde_json::to_value(&why.essentials[0]).expect("json");
    assert_eq!(
        row["left_out"],
        serde_json::json!({ "value": "still-have-it", "phrase": "We still have it" })
    );

    let back = app
        .put_back_on_next_order(milk, day)
        .await
        .expect("the tick back");
    assert!(back.essentials.iter().all(|row| row.left_out.is_none()));
}

/// The events of the question as the store holds them: the kind, the reason and whether the
/// event was taken back, oldest first.
async fn stored_events(folder: &std::path::Path) -> Vec<(String, Option<String>, bool)> {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let store = SqliteStore::open(&folder.join("qm.sqlite"))
        .await
        .expect("open");
    sqlx::query_as(
        "select kind, reason, taken_back_at is not null from leave_out_events order by id",
    )
    .fetch_all(store.pool())
    .await
    .expect("the events")
}

#[tokio::test]
async fn each_event_of_the_question_is_stored_when_it_happens_and_none_is_deleted() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);
    let before = app.next_order(day).await.expect("the screen");

    app.leave_out_of_next_order(milk, day)
        .await
        .expect("the tick off");
    app.say_why_left_out(milk, "still-have-it", day)
        .await
        .expect("a reason");
    app.say_why_left_out(milk, "not-this-time", day)
        .await
        .expect("a second reason");

    // The answer is in the file at once, with no copy of the ticked items (R25): another
    // `App` on the same file reads it.
    let other = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let seen = other.next_order(day).await.expect("the screen");
    assert_eq!(
        seen.essentials[0]
            .left_out
            .as_ref()
            .and_then(|l| l.value.as_deref()),
        Some("not-this-time")
    );
    // "Not this time" changes no list (R17): the rows are the ones of before, with the answer.
    let names = |view: &NextOrderView| -> Vec<String> {
        view.essentials
            .iter()
            .chain(&view.extras)
            .map(|row| row.name.clone())
            .collect()
    };
    assert_eq!(names(&seen), names(&before));
    assert_eq!(seen.remember, before.remember);

    let back = app
        .put_back_on_next_order(milk, day)
        .await
        .expect("the tick back");
    // The view is the one of before the first event (R7), and each event is kept (R6).
    assert_eq!(back, before);
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(
        stored_events(folder.path()).await,
        [
            ("tick-off".to_owned(), None, true),
            ("reason".to_owned(), some("still-have-it"), true),
            ("reason".to_owned(), some("not-this-time"), true),
            ("tick-back".to_owned(), None, false),
        ]
    );
}

#[tokio::test]
async fn each_product_has_its_own_reason_and_the_reason_of_a_row_can_be_changed() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);
    let eggs = app.next_order(day).await.expect("the screen").essentials[1].product;
    let reason_of = |view: &NextOrderView, at: usize| -> Option<Option<String>> {
        view.essentials[at]
            .left_out
            .as_ref()
            .map(|l| l.value.clone())
    };

    app.leave_out_of_next_order(milk, day)
        .await
        .expect("the tick off");
    let said = app
        .say_why_left_out(milk, "plenty-to-eat", day)
        .await
        .expect("the reason");
    // A reason is of its product only: the program gives it to no other tick.
    assert_eq!(said.covering, None);
    let next = app
        .leave_out_of_next_order(eggs, day)
        .await
        .expect("the tick off");
    assert_eq!(reason_of(&next, 0), Some(Some("plenty-to-eat".to_owned())));
    assert_eq!(reason_of(&next, 1), Some(None));

    // The person changes the reason of a row: the new one is the answer, and the reason of
    // the other row is as it was.
    app.say_why_left_out(eggs, "still-have-it", day)
        .await
        .expect("a reason");
    let changed = app
        .say_why_left_out(milk, "bought-elsewhere", day)
        .await
        .expect("another reason");
    assert_eq!(
        reason_of(&changed, 0),
        Some(Some("bought-elsewhere".to_owned()))
    );
    assert_eq!(
        reason_of(&changed, 1),
        Some(Some("still-have-it".to_owned()))
    );
}

#[tokio::test]
async fn the_days_away_are_asked_one_time_and_cover_each_tick_while_they_hold_the_day() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = |d| jiff::civil::date(2026, 3, d);
    let away = |view: &NextOrderView| serde_json::to_value(&view.away).expect("json");

    // A trip that starts later: the screen shows it, and it covers no tick yet.
    let planned = app
        .set_days_away("2026-03-15", Some("2026-03-20"), day(10))
        .await
        .expect("the days");
    assert_eq!(
        away(&planned),
        serde_json::json!({ "first": "2026-03-15", "last": "2026-03-20", "today": false })
    );
    assert_eq!(planned.covering, None);

    // The person changes the days: the same row, with no last day.
    let open = app
        .set_days_away("2026-03-08", None, day(10))
        .await
        .expect("the days");
    assert_eq!(
        away(&open),
        serde_json::json!({ "first": "2026-03-08", "last": null, "today": true })
    );
    assert_eq!(
        open.covering.as_ref().map(|r| r.value.as_str()),
        Some("away")
    );

    // A tick that is taken off gets "We're away" with no question (R12).
    let off = app
        .leave_out_of_next_order(milk, day(10))
        .await
        .expect("the tick off");
    assert_eq!(
        off.essentials[0]
            .left_out
            .as_ref()
            .map(|l| l.phrase.as_str()),
        Some("We're away")
    );
    // The person can give that row another reason while the household is away.
    let other = app
        .say_why_left_out(milk, "stopped-buying", day(10))
        .await
        .expect("another reason");
    assert_eq!(
        other.essentials[0]
            .left_out
            .as_ref()
            .map(|l| l.phrase.as_str()),
        Some("We stopped buying it")
    );

    // "I'm back" on March 12: the days end on March 11, and the screen asks again.
    let back = app.back_from_away(day(12)).await.expect("back");
    assert_eq!(back.away, None);
    assert_eq!(back.covering, None);
    // With no days that hold the day, "I'm back" changes nothing.
    assert_eq!(app.back_from_away(day(12)).await.expect("back"), back);
    // "I'm back" on the first day of a trip: the household was away on no day.
    let today = app
        .set_days_away("2026-03-14", None, day(14))
        .await
        .expect("the days");
    assert_eq!(
        today.covering.as_ref().map(|r| r.value.as_str()),
        Some("away")
    );
    let home = app.back_from_away(day(14)).await.expect("back");
    assert_eq!((home.away, home.covering), (None, None));

    use qrtrmastr::adapters::sqlite::SqliteStore;
    let store = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("select first_day, last_day from days_away order by id")
            .fetch_all(store.pool())
            .await
            .expect("the days");
    assert_eq!(
        rows,
        [("2026-03-08".to_owned(), Some("2026-03-11".to_owned()))]
    );
}

#[tokio::test]
async fn what_is_no_product_no_reason_and_no_day_is_refused_and_nothing_is_stored() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);

    for product in [0, -4] {
        let error = app
            .leave_out_of_next_order(product, day)
            .await
            .expect_err("no product");
        assert!(matches!(error, AppError::NoProduct), "{error:?}");
        let error = app
            .put_back_on_next_order(product, day)
            .await
            .expect_err("no product");
        assert!(matches!(error, AppError::NoProduct), "{error:?}");
    }
    // A number of no stored product is refused by the store.
    let error = app
        .leave_out_of_next_order(9_999, day)
        .await
        .expect_err("no row");
    assert!(matches!(error, AppError::Store(_)), "{error:?}");

    for reason in ["", "whim", "recipe", "STILL-HAVE-IT"] {
        let error = app
            .say_why_left_out(milk, reason, day)
            .await
            .expect_err("no reason");
        assert!(
            matches!(error, AppError::NoLeaveOutReason),
            "{reason:?}: {error:?}"
        );
    }
    for (first, last) in [
        ("soon", None),
        ("2026-03-10", Some("later")),
        ("2026-02-30", None),
    ] {
        let error = app
            .set_days_away(first, last, day)
            .await
            .expect_err("no day");
        assert!(
            matches!(error, AppError::NoDay),
            "{first:?} {last:?}: {error:?}"
        );
    }
    let error = app
        .set_days_away("2026-03-10", Some("2026-03-09"), day)
        .await
        .expect_err("the last day is before the first");
    assert!(matches!(error, AppError::NoDaysAway(_)), "{error:?}");

    assert!(stored_events(folder.path()).await.is_empty());
    let view = app.next_order(day).await.expect("the screen");
    assert_eq!(view.away, None);
    assert!(view.essentials.iter().all(|row| row.left_out.is_none()));
}

#[tokio::test]
async fn only_a_row_of_the_essentials_and_the_extras_has_a_product_and_an_answer() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);
    app.add_to_next_order("miso", "recipe", day)
        .await
        .expect("an addition");
    let view = app
        .leave_out_of_next_order(milk, day)
        .await
        .expect("the tick off");
    let json = serde_json::to_value(&view).expect("json");

    assert_eq!(
        json["leave_out_reasons"].as_array().expect("reasons").len(),
        9
    );
    for list in ["essentials", "extras"] {
        for row in json[list].as_array().expect("rows") {
            assert!(
                row.get("product").is_some() && row.get("left_out").is_some(),
                "{row}"
            );
        }
    }
    // A reminder and an addition are not asked (R2): their rows have no answer.
    for list in ["remember", "additions", "stocked"] {
        for row in json[list].as_array().expect("rows") {
            assert!(row.get("left_out").is_none(), "{list}: {row}");
        }
    }
}

// ---- The line of the sync (ADR 0039).

/// A time at noon of a day, in UTC: the same day in each time zone that a test machine has.
fn noon(year: i16, month: i8, day: i8) -> jiff::Timestamp {
    jiff::civil::date(year, month, day)
        .at(12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .expect("a time")
        .timestamp()
}

#[tokio::test]
async fn the_screen_says_how_long_ago_the_window_was_opened_and_the_receipts_were_read() {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    use qrtrmastr::application::ports::Usage;
    use qrtrmastr::domain::states::SyncKind;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("qm.sqlite");
    let line = |view: &NextOrderView| serde_json::to_value(&view.sync).expect("json");
    let today = jiff::civil::date(2026, 12, 10);

    // The first opening, with no sync yet: the line has no days.
    let first = App::open(&file).await.expect("open");
    first
        .window_opened(noon(2026, 12, 5))
        .await
        .expect("opened");
    let view = first
        .next_order(jiff::civil::date(2026, 12, 5))
        .await
        .expect("the screen");
    assert_eq!(
        line(&view),
        serde_json::json!({ "opened_days_ago": null, "read_days_ago": null, "can_fetch": false })
    );
    // A sync that ended on December 3.
    let store = SqliteStore::open(&file).await.expect("open");
    store
        .record_sync(SyncKind::Takeout, noon(2026, 12, 3))
        .await
        .expect("a sync");

    // The window is opened again five days after the first opening.
    let second = App::open(&file).await.expect("open");
    second
        .window_opened(noon(2026, 12, 10))
        .await
        .expect("opened");
    let view = second.next_order(today).await.expect("the screen");
    assert_eq!(
        line(&view),
        serde_json::json!({ "opened_days_ago": 5, "read_days_ago": 7, "can_fetch": false })
    );
    // The line stops nothing: the other parts of the view are there (R12).
    assert_eq!(view.leave_out_reasons.len(), 9);

    // After a sync of today the screen says nothing.
    store
        .record_sync(SyncKind::Gmail, noon(2026, 12, 10))
        .await
        .expect("a sync");
    assert_eq!(
        second.next_order(today).await.expect("the screen").sync,
        None
    );
    // On the next day the line is there again.
    let tomorrow = second
        .next_order(jiff::civil::date(2026, 12, 11))
        .await
        .expect("the screen");
    assert_eq!(
        tomorrow.sync.as_ref().and_then(|s| s.read_days_ago),
        Some(1)
    );

    // Each opening is stored, and none is deleted (R9).
    let (openings,): (i64,) = sqlx::query_as("select count(*) from window_openings")
        .fetch_one(store.pool())
        .await
        .expect("the openings");
    assert_eq!(openings, 2);
}

#[tokio::test]
async fn an_import_that_ends_is_a_sync_and_the_screen_of_that_day_has_no_line() {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("qm.sqlite");
    let app = App::open(&file).await.expect("open");
    assert!(
        app.next_order(App::today())
            .await
            .expect("the screen")
            .sync
            .is_some()
    );

    let export = folder.path().join("All mail");
    write_export(&export);
    app.import_takeout(&export).await.expect("the import");

    assert_eq!(
        app.next_order(App::today()).await.expect("the screen").sync,
        None
    );
    let store = SqliteStore::open(&file).await.expect("open");
    let kinds: Vec<(String,)> = sqlx::query_as("select kind from syncs")
        .fetch_all(store.pool())
        .await
        .expect("the syncs");
    assert_eq!(kinds, [("takeout".to_owned(),)]);
}

// ---- "I'm ready to order" (ADR 0039).

fn ticked(list: &str, key: i64) -> qrtrmastr::adapters::app::TickedRow {
    qrtrmastr::adapters::app::TickedRow {
        list: list.to_owned(),
        key,
    }
}

/// The order lists as the store holds them: the state and why a list was set aside, oldest
/// first.
async fn stored_lists(folder: &std::path::Path) -> Vec<(String, Option<String>)> {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let store = SqliteStore::open(&folder.join("qm.sqlite"))
        .await
        .expect("open");
    sqlx::query_as("select state, set_aside from order_lists order by id")
        .fetch_all(store.pool())
        .await
        .expect("the lists")
}

/// "Your order" (ADR 0043): the page shows the line of each ticked row before the person
/// uses "I'm ready to order". The line of a row is the line that the list then has.
#[tokio::test]
async fn the_line_of_each_row_is_the_line_that_the_order_list_gets() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, _) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);
    let before = app
        .add_to_next_order("  miso ", "recipe", day)
        .await
        .expect("an addition");

    let mut rows = Vec::new();
    let mut shown = Vec::new();
    for row in &before.essentials {
        rows.push(ticked("essentials", row.product));
        shown.push(row.line.clone());
    }
    for row in &before.extras {
        rows.push(ticked("extras", row.product));
        shown.push(row.line.clone());
    }
    for row in &before.remember {
        rows.push(ticked("remember", row.product));
        shown.push(row.line.clone());
    }
    for addition in &before.additions {
        rows.push(ticked("additions", addition.id));
        shown.push(addition.line.clone());
    }
    // The fixture has a row of each kind but a reminder, so the check is not of one form.
    assert!(before.essentials.len() >= 3, "{}", before.essentials.len());
    assert_eq!(before.additions.len(), 1);
    assert!(shown.contains(&"1 x miso".to_owned()), "{shown:?}");
    assert!(
        shown.contains(&"1.06 lb x Beefsteak Tomatoes, Large".to_owned()),
        "{shown:?}"
    );

    let after = app.ready_to_order(&rows, day).await.expect("the list");

    assert_eq!(after.order_list.expect("a list").lines, shown);
}

#[tokio::test]
async fn ready_to_order_stores_the_ticked_rows_and_the_list_holds_the_screen() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);
    let with_miso = app
        .add_to_next_order("miso", "recipe", day)
        .await
        .expect("an addition");
    let miso = with_miso.additions[0].id;
    let tomatoes = with_miso.essentials[2].product;

    let view = app
        .ready_to_order(
            &[
                ticked("essentials", milk),
                ticked("essentials", tomatoes),
                ticked("additions", miso),
                // A row that is named two times is one line.
                ticked("essentials", milk),
            ],
            day,
        )
        .await
        .expect("the list");

    // The lines are the texts of the program: the name with its size, and the quantity.
    assert_eq!(
        serde_json::to_value(&view.order_list).expect("json"),
        serde_json::json!({
            "saved_on": "2026-03-10",
            "lines": [
                "3 x Lactaid 100% Lactose-Free Whole Milk, Carton (1/2 gallon)",
                "1.06 lb x Beefsteak Tomatoes, Large",
                "1 x miso",
            ],
        })
    );
    // The store has the list with the product of each row of the program, and none for
    // the item that the person typed.
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let store = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let lines: Vec<(String, Option<i64>, String)> = sqlx::query_as(
        "select origin, product_id, quantity_text from order_list_lines order by line_no",
    )
    .fetch_all(store.pool())
    .await
    .expect("the lines");
    assert_eq!(
        lines,
        [
            ("essentials".to_owned(), Some(milk), "3".to_owned()),
            (
                "essentials".to_owned(),
                Some(tomatoes),
                "1.06 lb".to_owned()
            ),
            ("additions".to_owned(), None, "1".to_owned()),
        ]
    );

    // While the list holds the screen, no tick and no addition changes (R3).
    for refused in [
        app.leave_out_of_next_order(milk, day).await,
        app.put_back_on_next_order(milk, day).await,
        app.add_to_next_order("salt", "recipe", day).await,
        app.drop_from_next_order(miso, day).await,
        app.ready_to_order(&[ticked("essentials", milk)], day).await,
    ] {
        let error = refused.expect_err("the screen is held");
        assert!(matches!(error, AppError::Ordered), "{error:?}");
    }
    // Another `App` on the same file sees the same: the state is in the store.
    let other = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    assert!(
        other
            .next_order(day)
            .await
            .expect("the screen")
            .order_list
            .is_some()
    );
    assert_eq!(
        stored_lists(folder.path()).await,
        [("waiting".to_owned(), None)]
    );
}

#[tokio::test]
async fn a_changed_list_takes_the_place_of_the_first_and_another_order_keeps_both() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);
    let eggs = app.next_order(day).await.expect("the screen").essentials[1].product;
    let some = |text: &str| Some(text.to_owned());

    // With no list that holds the screen there is nothing to change.
    for refused in [
        app.change_what_i_ordered(day).await,
        app.start_another_order(day).await,
    ] {
        let error = refused.expect_err("no list");
        assert!(matches!(error, AppError::NothingOrdered), "{error:?}");
    }

    app.ready_to_order(&[ticked("essentials", milk)], day)
        .await
        .expect("the first list");
    // "Change what I ordered": the screen is free, and the first list still waits (R6).
    let free = app.change_what_i_ordered(day).await.expect("changed");
    assert_eq!(free.order_list, None);
    assert_eq!(
        stored_lists(folder.path()).await,
        [("waiting".to_owned(), some("changing"))]
    );
    app.leave_out_of_next_order(eggs, day)
        .await
        .expect("a tick can change again");

    // The second list takes the place of the first, and the first is kept.
    let second = app
        .ready_to_order(
            &[ticked("essentials", milk), ticked("essentials", eggs)],
            day,
        )
        .await
        .expect("the second list");
    assert_eq!(
        second.order_list.as_ref().map(|list| list.lines.len()),
        Some(2)
    );
    assert_eq!(
        stored_lists(folder.path()).await,
        [
            ("replaced".to_owned(), some("changing")),
            ("waiting".to_owned(), None)
        ]
    );

    // The screen has one sentence for the order that waits, and none for the list that was
    // changed: its order was not placed.
    assert_eq!(second.waiting_orders.len(), 1);
    assert!(
        second.waiting_orders[0]
            .sentence
            .starts_with("Your FreshDirect order on ")
            && second.waiting_orders[0]
                .sentence
                .ends_with(" is waiting for a receipt"),
        "{:?}",
        second.waiting_orders
    );

    // "Start another order": the second list keeps waiting, and a third is stored (R7).
    let another = app.start_another_order(day).await.expect("another");
    assert_eq!(another.order_list, None);
    // The list that was set aside still waits for its receipt, and the screen says so.
    assert_eq!(another.waiting_orders.len(), 1);
    app.ready_to_order(&[ticked("essentials", milk)], day)
        .await
        .expect("the third list");
    assert_eq!(
        stored_lists(folder.path()).await,
        [
            ("replaced".to_owned(), some("changing")),
            ("waiting".to_owned(), some("another")),
            ("waiting".to_owned(), None),
        ]
    );
    // Two orders wait now: a sentence for each one.
    assert_eq!(
        app.next_order(day)
            .await
            .expect("the screen")
            .waiting_orders
            .len(),
        2
    );
}

#[tokio::test]
async fn a_list_of_no_row_or_of_a_row_that_is_not_on_the_screen_is_refused_and_not_stored() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);

    let error = app.ready_to_order(&[], day).await.expect_err("no row");
    assert!(matches!(error, AppError::NothingTicked), "{error:?}");
    for row in [
        ticked("pantry", milk),
        ticked("essentials", 9_999),
        ticked("essentials", 0),
        // The product is an essential, and no reminder and no addition has its number.
        ticked("remember", milk),
        ticked("additions", 77),
    ] {
        let error = app
            .ready_to_order(&[ticked("essentials", milk), row.clone()], day)
            .await
            .expect_err("no such row");
        assert!(matches!(error, AppError::NoRow), "{row:?}: {error:?}");
    }
    assert!(stored_lists(folder.path()).await.is_empty());
    assert_eq!(
        app.next_order(day).await.expect("the screen").order_list,
        None
    );
}

// ---- The receipt of an order list (ADR 0039).

#[tokio::test]
async fn an_import_gives_each_new_order_its_pairing_and_an_order_with_no_list_is_marked() {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let store = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let pairings = || async {
        let rows: Vec<(String, Option<i64>)> = sqlx::query_as(
            "select order_number, list_id from receipt_pairings order by order_number",
        )
        .fetch_all(store.pool())
        .await
        .expect("the pairings");
        rows
    };
    // The order of the export was placed with no order list (R14).
    let first = pairings().await;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].1, None);

    // A list that is stored after the delivery of that order is not its list: it waits,
    // and a second import of the same export changes nothing.
    let day = jiff::civil::date(2026, 3, 10);
    app.ready_to_order(&[ticked("essentials", milk)], day)
        .await
        .expect("the list");
    app.import_takeout(&folder.path().join("All mail"))
        .await
        .expect("the import");
    assert_eq!(pairings().await, first);
    assert!(
        app.next_order(day)
            .await
            .expect("the screen")
            .order_list
            .is_some()
    );
}

#[tokio::test]
async fn a_list_with_no_receipt_is_asked_about_and_each_answer_does_what_it_says() {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    use qrtrmastr::application::ports::Usage;
    use qrtrmastr::domain::states::SyncKind;
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let store = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let day = |d| jiff::civil::date(2026, 3, d);
    app.ready_to_order(&[ticked("essentials", milk)], day(10))
        .await
        .expect("the list");

    let after = |hours: i64| App::now() + jiff::SignedDuration::from_hours(hours);
    // No sync ended after the list was stored: the screen does not ask, also days later.
    let no_sync = app
        .next_order_at(day(20), after(240))
        .await
        .expect("the screen");
    assert_eq!(no_sync.placed_question, None);
    store
        .record_sync(SyncKind::Gmail, App::now())
        .await
        .expect("a sync");
    // 23 hours after the list: not yet. 25 hours: the screen asks (R16).
    let early = app
        .next_order_at(day(11), after(23))
        .await
        .expect("the screen");
    assert_eq!(early.placed_question, None);
    let asked = app
        .next_order_at(day(11), after(25))
        .await
        .expect("the screen");
    let question = asked.placed_question.expect("the question");
    assert_eq!(question.saved_on, "2026-03-10");

    // "Yes, it's still coming": the list waits, and the screen asks again only after a
    // later sync (R17).
    let waiting = app
        .order_is_still_coming(question.list, day(11))
        .await
        .expect("yes");
    assert!(waiting.order_list.is_some());
    let quiet = app
        .next_order_at(day(11), after(26))
        .await
        .expect("the screen");
    assert_eq!(quiet.placed_question, None);
    store
        .record_sync(SyncKind::Gmail, App::now())
        .await
        .expect("a later sync");
    let again = app
        .next_order_at(day(12), after(27))
        .await
        .expect("the screen");
    assert!(again.placed_question.is_some());

    // "No, I didn't order": the list is not ordered, and the screen is free (R18).
    let free = app
        .order_was_not_placed(question.list, day(14))
        .await
        .expect("no");
    assert_eq!((free.placed_question, free.order_list), (None, None));
    assert!(free.waiting_orders.is_empty());
    assert_eq!(
        stored_lists(folder.path()).await,
        [("not-ordered".to_owned(), None)]
    );
    // The list does not wait now: a second answer is refused.
    for refused in [
        app.order_was_not_placed(question.list, day(14)).await,
        app.order_is_still_coming(question.list, day(14)).await,
        app.order_is_still_coming(0, day(14)).await,
    ] {
        let error = refused.expect_err("no list that waits");
        assert!(matches!(error, AppError::NoOrderList), "{error:?}");
    }
}

#[tokio::test]
async fn a_close_purchase_is_asked_about_and_the_answers_are_of_the_pair() {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let store = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let day = jiff::civil::date(2026, 3, 10);
    let with_miso = app
        .add_to_next_order("miso", "recipe", day)
        .await
        .expect("an addition");
    let miso = with_miso.additions[0].id;
    app.ready_to_order(
        &[ticked("essentials", milk), ticked("additions", miso)],
        day,
    )
    .await
    .expect("the list");
    // The store as it is after a receipt that has no line of the list and has one milk of
    // another kind, and a thing of another kind, on no line.
    sqlx::query("update receipt_pairings set list_id = 1")
        .execute(store.pool())
        .await
        .expect("the pairing");
    sqlx::query("update order_lists set state = 'received'")
        .execute(store.pool())
        .await
        .expect("the state");
    let mut made = Vec::new();
    for (name, size) in [
        ("Lactaid Reduced Fat Milk, Carton", "1/2 gallon"),
        ("Paper Towels", "6ct"),
    ] {
        let (id,): (i64,) = sqlx::query_as(
            "insert into products (display_name, size_text, sold_by, created_at) \
             values (?1, ?2, 'each', 't') returning id",
        )
        .bind(name)
        .bind(size)
        .fetch_one(store.pool())
        .await
        .expect("a product");
        sqlx::query(
            "insert into unlisted_purchases (order_number, product_id) \
             select order_number, ?1 from receipt_pairings",
        )
        .bind(id)
        .execute(store.pool())
        .await
        .expect("a purchase on no line");
        made.push(id);
    }
    let (other_milk, towels) = (made[0], made[1]);

    // The line of the milk has a question about the other milk, with its size (R1); the
    // typed line has none and takes no purchase. The list of R13 has the two purchases.
    let view = app.next_order(day).await.expect("the screen");
    let shown = &view.differences[0];
    let asked = serde_json::json!({ "product": other_milk, "name": "Lactaid Reduced Fat Milk, Carton (1/2 gallon)" });
    assert_eq!(
        serde_json::to_value(&shown.lines[0].question).expect("json"),
        asked
    );
    assert_eq!(
        (
            shown.lines[0].can_pick,
            &shown.lines[1].question,
            shown.lines[1].can_pick
        ),
        (true, &None, false)
    );
    assert_eq!(
        shown.unlisted.iter().map(|p| p.product).collect::<Vec<_>>(),
        [other_milk, towels]
    );

    // An answer that is none, a product that is no purchase on no line, and a line with no
    // product are refused, and nothing is stored.
    for refused in [
        app.answer_bought_instead(1, 1, other_milk, "maybe", day)
            .await,
        app.answer_bought_instead(1, 1, milk, "yes", day).await,
        app.answer_bought_instead(1, 1, 0, "yes", day).await,
        app.answer_bought_instead(1, 2, other_milk, "yes", day)
            .await,
        app.answer_bought_instead(1, 9, other_milk, "yes", day)
            .await,
        app.pick_bought_instead(1, 2, towels, day).await,
    ] {
        let error = refused.expect_err("refused");
        assert!(matches!(error, AppError::NoAnswer), "{error:?}");
    }
    let answers = || async {
        let rows: Vec<(String, String)> =
            sqlx::query_as("select answer, source from product_pair_answers order by id")
                .fetch_all(store.pool())
                .await
                .expect("the answers");
        rows
    };
    assert!(answers().await.is_empty());

    // "No": the pair is not asked about again, and no other purchase is close (R6, R9).
    let no = app
        .answer_bought_instead(1, 1, other_milk, "no", day)
        .await
        .expect("no");
    assert_eq!(no.differences[0].lines[0].question, None);
    assert_eq!(no.differences[0].lines[0].bought_instead, None);

    // "I bought something else", and the person names the towels (R13): the line has its
    // purchase, the modal marks it no more, and the list of R13 has the towels no more.
    let picked = app
        .pick_bought_instead(1, 1, towels, day)
        .await
        .expect("picked");
    let line = &picked.differences[0].lines[0];
    assert_eq!(
        serde_json::to_value(&line.bought_instead).expect("json"),
        serde_json::json!({ "product": towels, "name": "Paper Towels (6ct)" })
    );
    assert_eq!(line.question, None);
    assert!(!picked.differences[0].all_lines[0].not_on_receipt);
    assert!(picked.differences[0].all_lines[1].not_on_receipt);
    assert_eq!(
        picked.differences[0]
            .unlisted
            .iter()
            .map(|p| p.product)
            .collect::<Vec<_>>(),
        [other_milk]
    );

    // "change", and "No" for the towels (R10): the line is not bought again, and each
    // answer is kept (R11).
    let changed = app
        .answer_bought_instead(1, 1, towels, "no", day)
        .await
        .expect("changed");
    assert_eq!(changed.differences[0].lines[0].bought_instead, None);
    assert_eq!(
        answers().await,
        [
            ("no".to_owned(), "question".to_owned()),
            ("yes".to_owned(), "picked".to_owned()),
            ("no".to_owned(), "question".to_owned()),
        ]
    );

    // "Yes" (R5): the line is bought by that purchase and is not a line to add; the latest
    // answer of the pair of the two milks is the "Yes".
    let yes = app
        .answer_bought_instead(1, 1, other_milk, "yes", day)
        .await
        .expect("yes");
    assert_eq!(
        yes.differences[0].lines[0]
            .bought_instead
            .as_ref()
            .map(|purchase| purchase.product),
        Some(other_milk)
    );
    assert_eq!(answers().await.len(), 4);
    let error = app
        .add_not_bought_to_next_order(1, 1, day)
        .await
        .expect_err("a line that was bought as another item");
    assert!(matches!(error, AppError::NoOrderList), "{error:?}");
}

#[tokio::test]
async fn two_rows_of_a_pair_with_a_yes_are_marked_and_one_tick_off_asks_no_why() {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let folder = tempfile::tempdir().expect("a folder");
    let (app, _) = an_app_with_an_order(folder.path()).await;
    let store = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let day = jiff::civil::date(2026, 3, 10);
    let before = app.next_order(day).await.expect("the screen");
    let (first, second, third) = (
        before.essentials[0].product,
        before.essentials[1].product,
        before.essentials[2].product,
    );
    assert!(before.essentials.iter().all(|row| row.pair_of.is_none()));
    // The person said "Yes" for the first two rows, with the second one on the list.
    let answer = "insert into product_pair_answers \
           (grocer, listed_product_id, bought_product_id, answer, score_thousandths, source, answered_at) \
         values ('freshdirect', ?1, ?2, ?3, 400, 'question', 't')";
    sqlx::query(answer)
        .bind(second)
        .bind(first)
        .bind("yes")
        .execute(store.pool())
        .await
        .expect("an answer");

    let paired = app.next_order(day).await.expect("the screen");
    let marks = |view: &qrtrmastr::adapters::app::NextOrderView| {
        view.essentials
            .iter()
            .take(3)
            .map(|row| (row.product, row.pair_of, row.pair_ordered))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        marks(&paired),
        [
            (first, None, false),
            (second, Some(first), false),
            (third, None, false)
        ]
    );
    // The tick of the second one is off: the first one is in the order, so no "Why?".
    let off = app
        .leave_out_of_next_order(second, day)
        .await
        .expect("the tick is off");
    assert_eq!(marks(&off)[1], (second, Some(first), true));
    // The tick of a row of no pair is off: it asks as before.
    let other = app
        .leave_out_of_next_order(third, day)
        .await
        .expect("the tick is off");
    assert_eq!(marks(&other)[2], (third, None, false));
    // Each tick of the pair is off: each row asks.
    let both = app
        .leave_out_of_next_order(first, day)
        .await
        .expect("the tick is off");
    assert!(marks(&both).iter().all(|(_, _, ordered)| !ordered));
    // A "No" after it: the two are rows of no pair again.
    sqlx::query(answer)
        .bind(first)
        .bind(second)
        .bind("no")
        .execute(store.pool())
        .await
        .expect("an answer");
    let apart = app.next_order(day).await.expect("the screen");
    assert!(apart.essentials.iter().all(|row| row.pair_of.is_none()));
}

#[tokio::test]
async fn the_lines_that_the_receipt_does_not_have_take_two_answers_and_can_be_added() {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let store = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let day = jiff::civil::date(2026, 3, 10);
    let with_miso = app
        .add_to_next_order("miso", "recipe", day)
        .await
        .expect("an addition");
    let miso = with_miso.additions[0].id;
    app.ready_to_order(
        &[ticked("essentials", milk), ticked("additions", miso)],
        day,
    )
    .await
    .expect("the list");
    // The store as it is after a receipt that has no line of the list: the one order of
    // the fixture is given to the list, and no line is bought.
    sqlx::query("update receipt_pairings set list_id = 1")
        .execute(store.pool())
        .await
        .expect("the pairing");
    sqlx::query("update order_lists set state = 'received'")
        .execute(store.pool())
        .await
        .expect("the state");

    let view = app.next_order(day).await.expect("the screen");
    // The list has its receipt: the screen is free, and the lines are shown (R23).
    assert_eq!(view.order_list, None);
    assert_eq!(view.differences.len(), 1);
    let shown = &view.differences[0];
    assert_eq!((shown.list, shown.saved_on.as_str()), (1, "2026-03-10"));
    assert_eq!(
        serde_json::to_value(&shown.lines).expect("json"),
        serde_json::json!([
            { "line_no": 1, "text": "Lactaid 100% Lactose-Free Whole Milk, Carton (1/2 gallon)",
              "answer": null, "question": null, "bought_instead": null, "can_pick": true,
              "in_next_order": "essential" },
            // The addition of before the list is still an addition of the next order.
            { "line_no": 2, "text": "miso", "answer": null, "question": null,
              "bought_instead": null, "can_pick": false, "in_next_order": "added" },
        ])
    );
    // The modal "See the list" has each line of the list in its order, with a mark on a
    // line that the receipt does not have (R11, R12 of ADR 0040). Here no line was bought.
    assert!(shown.title.starts_with("Your order on "), "{}", shown.title);
    assert_eq!(
        serde_json::to_value(&shown.all_lines).expect("json"),
        serde_json::json!([
            { "text": "3 x Lactaid 100% Lactose-Free Whole Milk, Carton (1/2 gallon)",
              "not_on_receipt": true },
            { "text": "1 x miso", "not_on_receipt": true },
        ])
    );
    // A line that the receipt has is in the modal with no mark.
    sqlx::query("update order_list_lines set bought_by = 'product' where line_no = 1")
        .execute(store.pool())
        .await
        .expect("a line that was bought");
    let partly = app.next_order(day).await.expect("the screen");
    let marks: Vec<bool> = partly.differences[0]
        .all_lines
        .iter()
        .map(|l| l.not_on_receipt)
        .collect();
    assert_eq!(marks, [false, true]);
    assert_eq!(partly.differences[0].lines.len(), 1);
    sqlx::query("update order_list_lines set bought_by = null where line_no = 1")
        .execute(store.pool())
        .await
        .expect("the line as it was");

    // An answer, and another one for the same line (R24).
    app.answer_not_bought(1, 2, "forgot", day)
        .await
        .expect("an answer");
    let answered = app
        .answer_not_bought(1, 2, "shop-did-not-have-it", day)
        .await
        .expect("another answer");
    assert_eq!(
        serde_json::to_value(&answered.differences[0].lines[1].answer).expect("json"),
        serde_json::json!({ "value": "shop-did-not-have-it", "phrase": "The shop didn't have it" })
    );
    // What is no answer, no line and no list is refused, and the nine reasons are none.
    for (list, line, answer) in [
        (1, 2, "not-this-time"),
        (1, 2, ""),
        (1, 9, "forgot"),
        (7, 1, "forgot"),
    ] {
        let error = app
            .answer_not_bought(list, line, answer, day)
            .await
            .expect_err("refused");
        assert!(
            matches!(error, AppError::NoAnswer),
            "{list} {line} {answer:?}: {error:?}"
        );
    }

    // "Add to next order" for a line that is not in the order: take the addition off first.
    app.drop_from_next_order(miso, day)
        .await
        .expect("taken off");
    let free = app.next_order(day).await.expect("the screen");
    assert_eq!(free.differences[0].lines[1].in_next_order, None);
    let added = app
        .add_not_bought_to_next_order(1, 2, day)
        .await
        .expect("added");
    assert_eq!(
        added
            .additions
            .iter()
            .map(|a| a.item.as_str())
            .collect::<Vec<_>>(),
        ["miso"]
    );
    assert_eq!(
        added.differences[0].lines[1].in_next_order.as_deref(),
        Some("added")
    );
    // The program adds nothing by itself: the milk is no addition (R26).
    assert_eq!(added.additions.len(), 1);

    // "Done with this order": the lines are put away, and the answers are kept (R27).
    let done = app.done_with_order(1, day).await.expect("done");
    assert!(done.differences.is_empty());
    let error = app
        .done_with_order(1, day)
        .await
        .expect_err("put away already");
    assert!(matches!(error, AppError::NoOrderList), "{error:?}");
    let (answers,): (i64,) = sqlx::query_as("select count(*) from order_list_answers")
        .fetch_one(store.pool())
        .await
        .expect("the answers");
    assert_eq!(answers, 2);
}

// ---- The modal of an order list (ADR 0040).

#[tokio::test]
async fn a_waiting_order_has_its_lines_in_their_order_and_can_be_marked_as_never_happened() {
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 10);
    let with_miso = app
        .add_to_next_order("miso", "recipe", day)
        .await
        .expect("an addition");
    let miso = with_miso.additions[0].id;
    let tomatoes = with_miso.essentials[2].product;
    // The page names the rows in another order than the screen has them: the list keeps
    // the order in which it was stored (R4).
    let view = app
        .ready_to_order(
            &[
                ticked("additions", miso),
                ticked("essentials", tomatoes),
                ticked("essentials", milk),
            ],
            day,
        )
        .await
        .expect("the list");

    assert_eq!(view.waiting_orders.len(), 1);
    let order = &view.waiting_orders[0];
    assert!(order.title.starts_with("Your order on "), "{}", order.title);
    assert_eq!(
        order.sentence,
        format!(
            "{} is waiting for a receipt",
            order.title.replace("Your order", "Your FreshDirect order")
        )
    );
    assert_eq!(
        order.lines,
        [
            "1 x miso",
            "1.06 lb x Beefsteak Tomatoes, Large",
            "3 x Lactaid 100% Lactose-Free Whole Milk, Carton (1/2 gallon)",
        ]
    );
    // The lines of the modal are the lines of the text for the copy.
    assert_eq!(
        view.order_list.as_ref().map(|list| &list.lines),
        Some(&order.lines)
    );

    // "This order never happened": the list is not ordered at once, with no wait (R8).
    let free = app
        .order_was_not_placed(order.list, day)
        .await
        .expect("never happened");
    assert!(free.waiting_orders.is_empty());
    assert_eq!(free.order_list, None);
    // The list and its lines are kept (R8), and the stored state is as it was named (R9).
    assert_eq!(
        stored_lists(folder.path()).await,
        [("not-ordered".to_owned(), None)]
    );
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let store = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    let (lines,): (i64,) = sqlx::query_as("select count(*) from order_list_lines")
        .fetch_one(store.pool())
        .await
        .expect("the lines");
    assert_eq!(lines, 3);
    // A list that does not wait is not marked a second time, and nothing changes (R10).
    let error = app
        .order_was_not_placed(order.list, day)
        .await
        .expect_err("no list that waits");
    assert!(matches!(error, AppError::NoOrderList), "{error:?}");
    // A receipt that is read after it does not get the list.
    app.import_takeout(&folder.path().join("All mail"))
        .await
        .expect("the import");
    assert_eq!(
        stored_lists(folder.path()).await,
        [("not-ordered".to_owned(), None)]
    );
}

// ---- The grocer of each thing (ADR 0041).

#[tokio::test]
async fn an_order_of_another_grocer_leaves_each_screen_of_freshdirect_as_it_was() {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    let folder = tempfile::tempdir().expect("a folder");
    let (app, milk) = an_app_with_an_order(folder.path()).await;
    let day = jiff::civil::date(2026, 3, 25);
    app.add_to_next_order("miso", "recipe", jiff::civil::date(2026, 3, 10))
        .await
        .expect("an addition");
    app.leave_out_of_next_order(milk, jiff::civil::date(2026, 3, 10))
        .await
        .expect("a tick off");
    let next_order = app.next_order(day).await.expect("the screen");
    let groceries = app.groceries(day).await.expect("the screen");

    // An order of Weee, delivered after each order of FreshDirect, as its parser will
    // store it: the order, its product and its alias are of the grocer `weee`.
    let store = SqliteStore::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    for statement in [
        "insert into products (id, display_name, size_text, sold_by, created_at, grocer) \
         values (900, 'Scallions', '1 bunch', 'each', 't', 'weee')",
        "insert into product_aliases \
           (id, name_norm, size_norm, product_id, home_product_id, source, first_seen_raw_name, grocer) \
         values (900, 'scallions', '1 bunch', 900, 900, 'auto', 'Scallions (1 bunch)', 'weee')",
        "insert into grocery_orders \
           (order_number, delivery_date, receipt_raw_message_id, parser_name, parser_version, \
            subtotal_cents, total_cents, reconciled, parsed_at, grocer) \
         values ('98765432101', '2026-03-20', (select min(id) from raw_messages), 'weee', 1, \
                 199, 199, 1, 't', 'weee')",
        "insert into grocery_order_lines \
           (order_number, line_no, raw_name, alias_id, final_price_cents, billed_qty_thousandths) \
         values ('98765432101', 1, 'Scallions (1 bunch)', 900, 199, 1000)",
    ] {
        sqlx::query(statement)
            .execute(store.pool())
            .await
            .expect(statement);
    }

    // Each screen of FreshDirect is equal to the one of before (R4, R6): no product and no
    // order of Weee is in it, and the delivery of Weee closes no addition and no answer.
    assert_eq!(app.next_order(day).await.expect("the screen"), next_order);
    assert_eq!(app.groceries(day).await.expect("the screen"), groceries);
    // The product of another grocer is no row of the next order: the page cannot tick it.
    let error = app
        .ready_to_order(&[ticked("essentials", 900)], day)
        .await
        .expect_err("no row of FreshDirect");
    assert!(matches!(error, AppError::NoRow), "{error:?}");
}

/// ADR 0041, R3, R10, R12: the order mail of Weee is read into an order of Weee with its
/// products, a mail that comes two times is one order, and the lists of FreshDirect do not
/// change.
#[tokio::test]
async fn an_order_mail_of_weee_is_an_order_of_weee_and_not_of_freshdirect() {
    let folder = tempfile::tempdir().expect("a folder");
    let export = folder.path().join("All mail");
    let weee = ["noreply", "sayweee.com"].join("@");
    let mail = |id: &str| {
        format!(
            "From sender@mail.example Tue Mar  3 06:15:00 2026\n\
             From: Weee! <{weee}>\nSubject: Order Confirmation Notification\n\
             Date: Sun, 1 Mar 2026 10:00:00 -0500\nMessage-ID: <{id}@mail.example>\n\
             Content-Type: text/html; charset=utf-8\n\n\
             <html><body><div>Order number #123456789</div><div>Order date 2026-03-01</div>\
             <div>Delivery date 2026-03-04</div><div>Items</div>\
             <table><tr><th>Ordered items</th><th>Quantity</th><th>Price</th></tr>\
             <tr><td>Jasmine Rice 5lb</td><td>1</td><td>$8.99</td></tr>\
             <tr><td>Pork and Chive Dumplings, Frozen 1lb</td><td>2</td><td>$4.49</td></tr>\
             <tr><td>Subtotal</td><td>$17.97</td></tr><tr><td>Coupon</td><td>-$1.00</td></tr>\
             <tr><td>Tips</td><td>$3.00</td></tr><tr><td>Amount paid</td><td>$19.97</td></tr>\
             </table></body></html>\n\n"
        )
    };
    let grocery = format!(
        "From sender@mail.example Tue Mar  3 06:15:00 2026\n{}\n",
        grocery_mail()
    );
    // The same mail two times, as a Takeout export and Gmail both hold it.
    std::fs::write(&export, [grocery, mail("w1"), mail("w1")].concat()).expect("the export");
    let database = folder.path().join("qm.sqlite");
    let app = App::open(&database).await.expect("open");
    let before = app.import_takeout(&export).await.expect("the import");
    let view = serde_json::to_value(&before).expect("json");
    assert_eq!(view["grocery_orders"], 2, "{view}");
    assert_eq!(view["grocery_unread"], 0, "{view}");

    let store = SqliteStore::open(&database).await.expect("the store");
    let orders: Vec<(String, String, String, Option<i64>, i64, i64)> = sqlx::query_as(
        "select order_number, grocer, delivery_date, discount_cents, total_cents, reconciled \
         from grocery_orders where grocer = 'weee'",
    )
    .fetch_all(store.pool())
    .await
    .expect("the orders");
    assert_eq!(
        orders,
        [(
            "123456789".to_owned(),
            "weee".to_owned(),
            "2026-03-04".to_owned(),
            Some(100),
            1997,
            1
        )]
    );
    let products: Vec<(String, String, String, String)> = sqlx::query_as(
        "select p.display_name, p.size_text, p.grocer, a.grocer from grocery_order_lines l \
         join product_aliases a on a.id = l.alias_id join products p on p.id = a.product_id \
         where l.order_number = '123456789' order by l.line_no",
    )
    .fetch_all(store.pool())
    .await
    .expect("the products");
    assert_eq!(
        products,
        [
            (
                "Jasmine Rice".to_owned(),
                "5lb".to_owned(),
                "weee".to_owned(),
                "weee".to_owned()
            ),
            (
                "Pork and Chive Dumplings, Frozen".to_owned(),
                "1lb".to_owned(),
                "weee".to_owned(),
                "weee".to_owned()
            ),
        ]
    );
    // No product of Weee is of FreshDirect, and the other way.
    let (mixed,): (i64,) = sqlx::query_as(
        "select count(*) from grocery_order_lines l join grocery_orders o on o.order_number = l.order_number \
         join product_aliases a on a.id = l.alias_id join products p on p.id = a.product_id \
         where o.grocer <> p.grocer or a.grocer <> p.grocer",
    )
    .fetch_one(store.pool())
    .await
    .expect("the count");
    assert_eq!(mixed, 0);
    // The screens are of FreshDirect: no name of Weee is on them.
    let day = jiff::civil::date(2026, 3, 5);
    let next =
        serde_json::to_string(&app.next_order(day).await.expect("next order")).expect("json");
    let home = serde_json::to_string(&app.groceries(day).await.expect("home")).expect("json");
    for screen in [&next, &home] {
        assert!(!screen.contains("Jasmine"), "{screen}");
        assert!(!screen.contains("Dumplings"), "{screen}");
    }
    // The positive control: the screen of the products holds a product of FreshDirect.
    let (of_freshdirect,): (String,) = sqlx::query_as(
        "select display_name from products where grocer = 'freshdirect' order by id limit 1",
    )
    .fetch_one(store.pool())
    .await
    .expect("a product of FreshDirect");
    assert!(home.contains(&of_freshdirect), "{home}");

    // A second import reads the mail again and stores nothing new.
    let again = app
        .import_takeout(&export)
        .await
        .expect("the second import");
    assert_eq!(
        serde_json::to_value(&again).expect("json")["new_messages"],
        0
    );
    let (count,): (i64,) =
        sqlx::query_as("select count(*) from grocery_orders where grocer = 'weee'")
            .fetch_one(store.pool())
            .await
            .expect("the count");
    assert_eq!(count, 1);
}

/// An order that does not reconcile is read again by each import that has its mail. The
/// order has a pairing by then, and a row that refers to the order must not stop the import.
#[tokio::test]
async fn an_order_that_does_not_reconcile_is_read_again_by_a_later_import() {
    let folder = tempfile::tempdir().expect("a folder");
    let export = folder.path().join("All mail");
    let weee = ["noreply", "sayweee.com"].join("@");
    // The subtotal is not the sum of the lines.
    let mail = format!(
        "From sender@mail.example Tue Mar  3 06:15:00 2026\n\
         From: Weee! <{weee}>\nSubject: Order Confirmation Notification\n\
         Date: Sun, 1 Mar 2026 10:00:00 -0500\nMessage-ID: <w9@mail.example>\n\
         Content-Type: text/html; charset=utf-8\n\n\
         <html><body><div>Order number #123456789</div><div>Delivery date 2026-03-04</div>\
         <div>Items</div><div>Jasmine Rice 5lb</div><div>1 $8.99</div>\
         <div>Subtotal $20.00</div><div>Amount paid $20.00</div></body></html>\n\n"
    );
    std::fs::write(&export, mail).expect("the export");
    let database = folder.path().join("qm.sqlite");
    let app = App::open(&database).await.expect("open");
    app.import_takeout(&export).await.expect("the first import");
    let store = SqliteStore::open(&database).await.expect("the store");
    let state = || async {
        let row: (i64, i64, i64) = sqlx::query_as(
            "select (select count(*) from grocery_orders where reconciled = 0 and grocer = 'weee'), \
                    (select count(*) from receipt_pairings), \
                    (select count(*) from grocery_order_lines)",
        )
        .fetch_one(store.pool())
        .await
        .expect("the counts");
        row
    };
    // One order that does not reconcile, with its pairing and its line.
    assert_eq!(state().await, (1, 1, 1));
    for _ in 0..2 {
        app.import_takeout(&export).await.expect("a later import");
        assert_eq!(state().await, (1, 1, 1));
    }
}

/// ADR 0041, R13 and R14: each screen has a tab for each grocer, and each part of a screen
/// is of the grocer whose tab is open.
#[tokio::test]
async fn each_grocer_has_a_tab_with_its_own_lists_its_own_order_list_and_its_own_products() {
    let folder = tempfile::tempdir().expect("a folder");
    let export = folder.path().join("All mail");
    let weee = ["noreply", "sayweee.com"].join("@");
    let weee_mail = format!(
        "From sender@mail.example Tue Mar  3 06:15:00 2026\n\
         From: Weee! <{weee}>\nSubject: Order Confirmation Notification\n\
         Date: Sun, 1 Mar 2026 10:00:00 -0500\nMessage-ID: <w1@mail.example>\n\
         Content-Type: text/html; charset=utf-8\n\n\
         <html><body><div>Order details #123456789</div><div>Delivery date 2026-03-04</div>\
         <div>Items</div><div>Jasmine Rice 5lb</div><div>1 $8.99</div>\
         <div>Subtotal $8.99</div><div>Amount paid $8.99</div></body></html>\n\n"
    );
    let grocery = format!(
        "From sender@mail.example Tue Mar  3 06:15:00 2026\n{}\n",
        grocery_mail()
    );
    std::fs::write(&export, [grocery, weee_mail].concat()).expect("the export");
    let app = App::open(&folder.path().join("qm.sqlite"))
        .await
        .expect("open");
    app.import_takeout(&export).await.expect("the import");
    let day = jiff::civil::date(2026, 3, 5);
    let tabs = |view: &NextOrderView| -> Vec<(String, bool, bool)> {
        view.grocers
            .iter()
            .map(|tab| (tab.label.clone(), tab.open, tab.waiting))
            .collect()
    };

    // The window opens on the tab of FreshDirect, as before the tabs.
    let first = app.next_order(day).await.expect("the screen");
    assert_eq!(
        tabs(&first),
        [
            ("FreshDirect".to_owned(), true, false),
            ("Weee".to_owned(), false, false)
        ]
    );
    assert_eq!((first.grocer.as_str(), first.orders), ("FreshDirect", 1));
    let home = app.groceries(day).await.expect("home");
    assert!(
        home.products
            .iter()
            .all(|product| !product.name.contains("Jasmine"))
    );
    assert!(!home.products.is_empty());

    // A text that is no grocer opens no tab.
    assert!(matches!(app.show_grocer("costco"), Err(AppError::NoGrocer)));
    assert_eq!(
        app.next_order(day).await.expect("the screen").grocer,
        "FreshDirect"
    );

    // The tab of Weee: its one order, its products only, and an addition of its own.
    app.show_grocer("weee").expect("the tab");
    let of_weee = app.next_order(day).await.expect("the screen");
    assert_eq!((of_weee.grocer.as_str(), of_weee.orders), ("Weee", 1));
    assert_eq!(
        tabs(&of_weee),
        [
            ("FreshDirect".to_owned(), false, false),
            ("Weee".to_owned(), true, false)
        ]
    );
    let home = app.groceries(day).await.expect("home");
    assert_eq!(home.grocer, "Weee");
    let names: Vec<&str> = home.products.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].contains("Jasmine Rice"), "{names:?}");
    let added = app
        .add_to_next_order("Jasmine Rice", "recipe", day)
        .await
        .expect("the addition");
    assert_eq!(added.additions.len(), 1);

    // "I'm ready to order" on the tab of Weee holds that tab and not the other one.
    let rows = [ticked("additions", added.additions[0].id)];
    let held = app.ready_to_order(&rows, day).await.expect("the list");
    assert!(held.order_list.is_some());
    assert_eq!(held.waiting_orders.len(), 1);
    assert!(
        held.waiting_orders[0]
            .sentence
            .starts_with("Your Weee order on "),
        "{}",
        held.waiting_orders[0].sentence
    );
    app.show_grocer("freshdirect").expect("the tab");
    let other = app.next_order(day).await.expect("the screen");
    assert!(other.order_list.is_none());
    assert!(other.waiting_orders.is_empty());
    assert!(other.additions.is_empty());
    // The tab of Weee says from the other tab that an order waits.
    assert_eq!(
        tabs(&other),
        [
            ("FreshDirect".to_owned(), true, false),
            ("Weee".to_owned(), false, true)
        ]
    );
    // And an addition of FreshDirect is made while the list of Weee waits.
    let fresh = app
        .add_to_next_order("Miso", "recipe", day)
        .await
        .expect("an addition of FreshDirect");
    assert_eq!(fresh.additions.len(), 1);
    // The screen of the products has the same tabs.
    let home = app.groceries(day).await.expect("home");
    assert_eq!(
        home.grocers
            .iter()
            .map(|tab| (tab.label.as_str(), tab.open, tab.waiting))
            .collect::<Vec<_>>(),
        [("FreshDirect", true, false), ("Weee", false, true)]
    );

    // The tab of Weee is held: an addition there is refused, as on a held screen of before.
    app.show_grocer("weee").expect("the tab");
    assert!(matches!(
        app.add_to_next_order("Tofu", "recipe", day).await,
        Err(AppError::Ordered)
    ));
    // The recipes are of FreshDirect also while the tab of Weee is open: the lines of the
    // next order that they compare with are the ones of FreshDirect, and the held tab of
    // Weee does not stop them.
    let recipes = app.recipes(25, day).await.expect("the recipes");
    let text = serde_json::to_string(&recipes).expect("json");
    assert!(!text.contains("Jasmine"), "{text}");

    // "Change what I ordered" sets the list of Weee aside: it waits no longer, on the
    // screen and on the tab.
    let changed = app.change_what_i_ordered(day).await.expect("the change");
    assert!(changed.waiting_orders.is_empty());
    assert!(
        changed.grocers.iter().all(|tab| !tab.waiting),
        "{:?}",
        changed.grocers
    );
}
