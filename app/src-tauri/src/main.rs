//! The desktop window of Quartermaster (ADR 0033). This file is the whole shell: it opens
//! the database file in the data folder of the user, and gives each command of a screen to
//! one method of `qrtrmastr::adapters::app::App`. It has no rule and no statement of its
//! own; the tests of `tests/app.rs` of the library test what a screen gets.
// No console window beside the program on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use qrtrmastr::adapters::app::{App, EatenView};
use tauri::Manager;

/// The program behind the window, or the text of why it did not open. A screen shows the
/// text; the window still opens, so that a person sees what is wrong.
struct Opened(Result<App, String>);

impl Opened {
    fn app(&self) -> Result<&App, String> {
        self.0.as_ref().map_err(Clone::clone)
    }
}

/// The screen "What we eat".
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

fn main() {
    let run = tauri::Builder::default()
        .setup(|app| {
            let opened = match app.path().app_data_dir() {
                Ok(folder) => tauri::async_runtime::block_on(App::open(&folder.join("qm.sqlite")))
                    .map_err(|error| error.to_string()),
                Err(error) => Err(format!("no data folder for the program: {error}")),
            };
            app.manage(Opened(opened));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![eaten])
        .run(tauri::generate_context!());
    if let Err(error) = run {
        eprintln!("error: the window did not start: {error}");
        std::process::exit(1);
    }
}
