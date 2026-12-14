//! The desktop window of Quartermaster (ADR 0033). This file is the whole shell: it opens
//! the database file in the data folder of the user, and gives each command of a screen to
//! one method of `qrtrmastr::adapters::app::App`. It has no rule and no statement of its
//! own; the tests of `tests/app.rs` of the library test what a screen gets.
// No console window beside the program on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Mutex;

use qrtrmastr::adapters::app::{
    App, EatenView, GmailView, GroceriesView, ImportView, KeptView, NextOrderView, ReadView,
    RecipesView, ShopsView, TickedRow,
};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

/// The program behind the window, or the text of why it did not open. A screen shows the
/// text; the window still opens, so that a person sees what is wrong.
struct Opened(Result<App, String>);

/// The export that the person chose in the file chooser. The import reads this path and no
/// other: the page names no file, so a fault of the page cannot make the program read one.
struct Chosen(Mutex<Option<PathBuf>>);

impl Opened {
    fn app(&self) -> Result<&App, String> {
        self.0.as_ref().map_err(Clone::clone)
    }
}

/// The screen "Next order", as of today.
#[tauri::command]
async fn next_order(opened: tauri::State<'_, Opened>) -> Result<NextOrderView, String> {
    opened
        .app()?
        .next_order(App::today())
        .await
        .map_err(|error| error.to_string())
}

/// Opens the tab of a grocer on the screens "Next order" and "What we eat at home": the
/// two screens are of that grocer from now on.
#[tauri::command]
async fn show_grocer(opened: tauri::State<'_, Opened>, grocer: String) -> Result<(), String> {
    opened
        .app()?
        .show_grocer(&grocer)
        .map_err(|error| error.to_string())
}

/// Adds an item to the next order by hand, with its reason.
#[tauri::command]
async fn add_to_next_order(
    opened: tauri::State<'_, Opened>,
    item: String,
    reason: String,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .add_to_next_order(&item, &reason, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// Takes an addition off the next order.
#[tauri::command]
async fn drop_from_next_order(
    opened: tauri::State<'_, Opened>,
    id: i64,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .drop_from_next_order(id, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// "I'm ready to order": the ticked rows are stored as an order list.
#[tauri::command]
async fn ready_to_order(
    opened: tauri::State<'_, Opened>,
    ticked: Vec<TickedRow>,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .ready_to_order(&ticked, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// "Change what I ordered": the order is not placed yet.
#[tauri::command]
async fn change_what_i_ordered(
    opened: tauri::State<'_, Opened>,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .change_what_i_ordered(App::today())
        .await
        .map_err(|error| error.to_string())
}

/// "Start another order": the order list keeps waiting for its receipt.
#[tauri::command]
async fn start_another_order(opened: tauri::State<'_, Opened>) -> Result<NextOrderView, String> {
    opened
        .app()?
        .start_another_order(App::today())
        .await
        .map_err(|error| error.to_string())
}

/// "Yes, it's still coming": the order of a list with no receipt was placed.
#[tauri::command]
async fn order_is_still_coming(
    opened: tauri::State<'_, Opened>,
    list: i64,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .order_is_still_coming(list, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// "No, I didn't order": the list gets no receipt.
#[tauri::command]
async fn order_was_not_placed(
    opened: tauri::State<'_, Opened>,
    list: i64,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .order_was_not_placed(list, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The answer for a line that was on an order list and not on its receipt.
#[tauri::command]
async fn answer_not_bought(
    opened: tauri::State<'_, Opened>,
    list: i64,
    line: i64,
    answer: String,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .answer_not_bought(list, line, &answer, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The answer to "Did you buy A instead?" for a line that was not on the receipt.
#[tauri::command]
async fn answer_bought_instead(
    opened: tauri::State<'_, Opened>,
    list: i64,
    line: i64,
    product: i64,
    answer: String,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .answer_bought_instead(list, line, product, &answer, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// A purchase of the list of "I bought something else" for a line that was not on the receipt.
#[tauri::command]
async fn pick_bought_instead(
    opened: tauri::State<'_, Opened>,
    list: i64,
    line: i64,
    product: i64,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .pick_bought_instead(list, line, product, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// "Add to next order" for a line that was not bought.
#[tauri::command]
async fn add_not_bought_to_next_order(
    opened: tauri::State<'_, Opened>,
    list: i64,
    line: i64,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .add_not_bought_to_next_order(list, line, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// "Done with this order": the lines that were not bought are put away.
#[tauri::command]
async fn done_with_order(
    opened: tauri::State<'_, Opened>,
    list: i64,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .done_with_order(list, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The person took the tick off a suggested product of the next order.
#[tauri::command]
async fn leave_out_of_next_order(
    opened: tauri::State<'_, Opened>,
    product: i64,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .leave_out_of_next_order(product, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The person chose a reason for a product that they left out.
#[tauri::command]
async fn say_why_left_out(
    opened: tauri::State<'_, Opened>,
    product: i64,
    reason: String,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .say_why_left_out(product, &reason, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The person put the tick back on a product.
#[tauri::command]
async fn put_back_on_next_order(
    opened: tauri::State<'_, Opened>,
    product: i64,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .put_back_on_next_order(product, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The person gave the days on which the household is away; no `last` means "until I say
/// that I am back".
#[tauri::command]
async fn set_days_away(
    opened: tauri::State<'_, Opened>,
    first: String,
    last: Option<String>,
) -> Result<NextOrderView, String> {
    opened
        .app()?
        .set_days_away(&first, last.as_deref(), App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The person said that they are back.
#[tauri::command]
async fn back_from_away(opened: tauri::State<'_, Opened>) -> Result<NextOrderView, String> {
    opened
        .app()?
        .back_from_away(App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The screen "Recipes": the dishes that are ordered most, each with its kept recipe.
#[tauri::command]
async fn recipes(opened: tauri::State<'_, Opened>, top: usize) -> Result<RecipesView, String> {
    opened
        .app()?
        .recipes(top, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// Reads the recipe of the page at an address that the person pasted for a dish. The
/// program checks the address; it reads a page of the open web over HTTPS only.
#[tauri::command]
async fn read_recipe(
    opened: tauri::State<'_, Opened>,
    dish: String,
    address: String,
) -> Result<ReadView, String> {
    opened
        .app()?
        .read_recipe(&dish, &address)
        .await
        .map_err(|error| error.to_string())
}

/// Keeps the recipe that was read last for this dish. The page gives the name of the dish
/// and no recipe: the program holds what it read.
#[tauri::command]
async fn keep_recipe(opened: tauri::State<'_, Opened>, dish: String) -> Result<KeptView, String> {
    opened
        .app()?
        .keep_recipe(&dish, App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The screen "What we eat at home": each product of the grocery orders.
#[tauri::command]
async fn groceries(opened: tauri::State<'_, Opened>) -> Result<GroceriesView, String> {
    opened
        .app()?
        .groceries(App::today())
        .await
        .map_err(|error| error.to_string())
}

/// The screen "What we eat out".
#[tauri::command]
async fn eaten(
    opened: tauri::State<'_, Opened>,
    top: usize,
    drinks: bool,
) -> Result<EatenView, String> {
    opened
        .app()?
        .eaten(top, drinks)
        .await
        .map_err(|error| error.to_string())
}

/// Opens the file chooser of the operating system for a Takeout export: one file when
/// `folder` is false, a folder when it is true. Gives the path that the person chose, or
/// nothing when the person closed the chooser. The page cannot open a file by itself.
#[tauri::command]
async fn choose_export(
    app: tauri::AppHandle,
    chosen_export: tauri::State<'_, Chosen>,
    folder: bool,
) -> Result<Option<String>, String> {
    let chooser = app
        .dialog()
        .file()
        .set_title("Choose your Google Takeout export");
    let chosen = if folder {
        chooser.blocking_pick_folder()
    } else {
        chooser
            .add_filter("Takeout export", &["zip", "mbox"])
            .add_filter("All files", &["*"])
            .blocking_pick_file()
    };
    let Some(path) = chosen else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|error| error.to_string())?;
    let shown = path.to_string_lossy().into_owned();
    *chosen_export
        .0
        .lock()
        .map_err(|_| "the program lost its place; start it again".to_owned())? = Some(path);
    Ok(Some(shown))
}

/// Reads the mail of the export that the person chose last, and the receipts in it.
#[tauri::command]
async fn import_takeout(
    opened: tauri::State<'_, Opened>,
    chosen_export: tauri::State<'_, Chosen>,
) -> Result<ImportView, String> {
    let path = chosen_export
        .0
        .lock()
        .map_err(|_| "the program lost its place; start it again".to_owned())?
        .clone()
        .ok_or_else(|| "choose an export first".to_owned())?;
    opened
        .app()?
        .import_takeout(&path)
        .await
        .map_err(|error| error.to_string())
}

/// How many messages the import that runs has read.
#[tauri::command]
fn import_progress(opened: tauri::State<'_, Opened>) -> Result<usize, String> {
    Ok(opened.app()?.import_progress())
}

/// The shops of Square and whether each sells food.
#[tauri::command]
async fn shops(opened: tauri::State<'_, Opened>) -> Result<ShopsView, String> {
    opened
        .app()?
        .shops()
        .await
        .map_err(|error| error.to_string())
}

/// Stores the answer whether a shop sells food.
#[tauri::command]
async fn choose_shop(
    opened: tauri::State<'_, Opened>,
    name: String,
    food: bool,
) -> Result<ShopsView, String> {
    opened
        .app()?
        .choose_shop(&name, food)
        .await
        .map_err(|error| error.to_string())
}

/// What the screen shows of the fetch from Gmail (ADR 0034): whether an OAuth client and a
/// sign-in are stored. Never the client secret or the sign-in.
#[tauri::command]
fn gmail(opened: tauri::State<'_, Opened>) -> Result<GmailView, String> {
    opened.app()?.gmail().map_err(|error| error.to_string())
}

/// Stores the OAuth client of the form. The program refuses it when the box is not marked.
/// The client secret comes from the page one time and does not go back to it.
#[tauri::command]
fn gmail_save_client(
    opened: tauri::State<'_, Opened>,
    client_id: String,
    client_secret: String,
    understood: bool,
) -> Result<GmailView, String> {
    opened
        .app()?
        .gmail_save_client(&client_id, &client_secret, understood)
        .map_err(|error| error.to_string())
}

/// Reads the new receipts from Gmail. The page gives no host, no address and no path.
#[tauri::command]
async fn gmail_fetch(opened: tauri::State<'_, Opened>) -> Result<ImportView, String> {
    opened
        .app()?
        .gmail_fetch()
        .await
        .map_err(|error| error.to_string())
}

/// Reads from Gmail again from where the last fetch read, for the receipts of a shop that
/// got the answer "food" after it. The program keeps that moment; the page gives nothing.
#[tauri::command]
async fn gmail_fetch_again(opened: tauri::State<'_, Opened>) -> Result<ImportView, String> {
    opened
        .app()?
        .gmail_fetch_again()
        .await
        .map_err(|error| error.to_string())
}

fn main() {
    let run = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let opened = match app.path().app_data_dir() {
                Ok(folder) => tauri::async_runtime::block_on(async {
                    let app = App::open(&folder.join("qm.sqlite"))
                        .await
                        .map_err(|error| error.to_string())?;
                    // The program stores when the window is opened: the screen "Next
                    // order" says how long ago the receipts were read (ADR 0039). A time
                    // that cannot be stored does not stop the window: the screen then
                    // counts from an older opening.
                    app.window_opened(App::now()).await.ok();
                    Ok::<App, String>(app)
                }),
                Err(error) => Err(format!("no data folder for the program: {error}")),
            };
            app.manage(Opened(opened));
            app.manage(Chosen(Mutex::new(None)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            next_order,
            show_grocer,
            add_to_next_order,
            drop_from_next_order,
            ready_to_order,
            change_what_i_ordered,
            start_another_order,
            order_is_still_coming,
            order_was_not_placed,
            answer_not_bought,
            answer_bought_instead,
            pick_bought_instead,
            add_not_bought_to_next_order,
            done_with_order,
            leave_out_of_next_order,
            say_why_left_out,
            put_back_on_next_order,
            set_days_away,
            back_from_away,
            recipes,
            read_recipe,
            keep_recipe,
            eaten,
            groceries,
            choose_export,
            import_takeout,
            import_progress,
            shops,
            choose_shop,
            gmail,
            gmail_save_client,
            gmail_fetch,
            gmail_fetch_again
        ])
        .run(tauri::generate_context!());
    if let Err(error) = run {
        eprintln!("error: the window did not start: {error}");
        std::process::exit(1);
    }
}
