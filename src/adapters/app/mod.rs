//! The inbound adapter of the desktop window (ADR 0033). The window is a thin shell: each
//! thing that it shows or does is one method of [`App`], which calls a use case and gives
//! back a view. A view is a wire type: the JSON that a screen reads, under the names and in
//! the order of its fields. The shell package adds no rule and no statement of its own, so
//! each behaviour of the window is tested here, without a window.
//!
//! The fetch from Gmail (ADR 0034) is the one thing of the window that opens a connection
//! and holds a secret. The page gives the client secret one time and never gets it back,
//! and no method takes a host or a path from the page.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;
use thiserror::Error;

use crate::adapters::config::ImportConfig;
use crate::adapters::mail::PlatformMail;
use crate::adapters::mail::gmail::{
    self, ClientFile, Credentials, Endpoints, GmailApi, GmailError, TokenFile,
};
use crate::adapters::mail::takeout::TakeoutExport;
use crate::adapters::receipts::registry::Registry;
use crate::adapters::receipts::seamless::MealParsers;
use crate::adapters::recipes::{self, RecipesError};
use crate::adapters::sqlite::SqliteStore;
use crate::application::eaten::{EatenOptions, WhatWeEat};
use crate::application::import::{ImportError, ImportMail};
use crate::application::meals::ParseMeals;
use crate::application::migrate::Migrate;
use crate::application::parse::ParsePending;
use crate::application::ports::{MailSource, MailStream, RawMessageStore, ShopChoices, StoreError};
use crate::domain::eaten::{Eaten, OptionCount};
use crate::domain::meal::MealName;
use crate::domain::recipe::RecipeBook;
use crate::domain::states::Platform;

/// Why the window cannot open its data or answer a screen. The text of each variant is
/// what the window shows; it holds no value of a receipt.
#[derive(Debug, Error)]
pub enum AppError {
    /// The folder of the database file cannot be made.
    #[error("cannot make the folder of the database: {0}")]
    Folder(#[source] std::io::Error),
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The recipes of the program are not a book. It is a fault of the program.
    #[error(transparent)]
    Recipes(#[from] RecipesError),
    /// The export could not be read: no file, no mail in it, or a broken archive.
    #[error(transparent)]
    Import(#[from] ImportError),
    /// An import or a fetch runs already. One runs at a time.
    #[error("an import or a fetch runs already; wait until it ends")]
    Busy,
    /// A text is no name of a shop: it is empty or too long.
    #[error("that is no name of a shop")]
    NoShopName,
    /// The person did not mark the box that says that they use the fetch from Gmail at
    /// their own risk. The program takes no OAuth client without it.
    #[error("mark the box first: you use the fetch from Gmail at your own risk")]
    NotUnderstood,
    /// No OAuth client is stored, or the stored one does not say that the person uses the
    /// option at their own risk.
    #[error("no OAuth client is stored; give the client ID and the client secret first")]
    NoClient,
    /// No sign-in to Google is in the data folder of the program.
    #[error("no sign-in to Google is stored in the data folder of the program")]
    NoSignIn,
    /// The OAuth client has not the form of one, a file of the option cannot be used, or
    /// Google did not answer a call as the program needs. The text holds no secret.
    #[error(transparent)]
    Gmail(#[from] GmailError),
}

/// The warning of the fetch from Gmail, in the words of the maintainer (ADR 0034). The page
/// shows it before anything else of the option; a test fails when the page does not hold it
/// word for word.
pub const GMAIL_WARNING: &str = "DO NOT USE THIS OPTION IF YOU HAVE NEVER USED GOOGLE CLOUD TO ACCESS YOUR GMAIL BEFORE. THIS IS FOR EXPERIENCED DEVELOPERS ONLY.";

/// The statement of the risk of the fetch from Gmail (ADR 0034). The page shows it below the
/// warning; a test fails when the page does not hold it word for word. When a change makes
/// the program store or send more, the same change corrects this text.
pub const GMAIL_RISK: &str = "This gives the program permission to read your Gmail. You make and control that permission in your own Google account. The program asks Gmail for the mail of the senders of receipts and stores only the items that it finds, but the permission is for all your mail. The client secret and the sign-in are kept in plain files on this computer. They are not encrypted. Each program that you run can read them, and so can each person who can open your files or a copy of them, such as a backup. A person or a program that has these files can read all your Gmail, until you end the permission in your Google account. No person reviews this setup for you or helps you with it. You use it at your own risk. If you are not sure, use the export.";

/// The most messages that one fetch reads, as `qm fetch` without `--max`.
const FETCH_MAX: usize = 500;

/// What the window works on: the database file and the recipes of the program.
pub struct App {
    store: SqliteStore,
    book: RecipeBook,
    /// How many messages the import that runs has read. The window asks for it while it
    /// waits.
    read: Arc<AtomicUsize>,
    /// Whether an import or a fetch runs.
    importing: AtomicBool,
    /// The data folder: the folder of the database file. The files of the fetch from Gmail
    /// are in it.
    folder: PathBuf,
    /// From which moment the last fetch of this run of the program asked Gmail for mail:
    /// `None` before the first fetch, `Some(None)` for a fetch of all the mail. A fetch
    /// after an answer about a shop reads from the same moment (see [`App::gmail_fetch_again`]).
    fetched_from: Mutex<Option<Option<jiff::Timestamp>>>,
    /// The addresses of Google. No method changes them for the page.
    google: Endpoints,
    /// Whether a call to Google must be HTTPS. False in a test only.
    https_only: bool,
}

/// What the screen knows of the fetch from Gmail. It never holds the client secret or the
/// sign-in.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct GmailView {
    /// Whether an OAuth client is stored that the person gave at their own risk.
    pub client_stored: bool,
    /// The client ID of the stored client. It is no secret: it is a part of the address
    /// that a person opens to sign in.
    pub client_id: Option<String>,
    /// Whether a sign-in to Google is in the data folder.
    pub signed_in: bool,
}

/// What an import did, for the screen "Get your receipts".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ImportView {
    /// How many messages the export has, of every sender.
    pub read: usize,
    /// How many of them are new mail of a shop that the program knows.
    pub new_messages: usize,
    /// How many mails of such a shop the program had already.
    pub already_known: usize,
    /// How many grocery receipts became an order in this run.
    pub grocery_orders: usize,
    /// How many grocery receipts the program could not read.
    pub grocery_unread: usize,
    /// How many restaurant receipts became an order in this run.
    pub restaurant_orders: usize,
    /// How many restaurant receipts the program could not read.
    pub restaurant_unread: usize,
    /// How many receipts of Square are of a shop that waits for the answer whether it
    /// sells food.
    pub waiting_for_a_shop: usize,
    /// Whether a fetch read as many messages as one fetch reads at most. Gmail gives the
    /// newest mail first, so older mail of the senders was then possibly not read, and a
    /// later fetch does not go back to it. Always false for an import of an export.
    pub limit_reached: bool,
}

/// The shops of Square, for the question which of them sell food.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ShopsView {
    /// The shops that wait for an answer, by name.
    pub waiting: Vec<String>,
    /// The shops that sell food, by name.
    pub food: Vec<String>,
    /// How many shops sell no food. The program does not keep their names.
    pub no_food: u64,
}

/// The platforms whose shops are of many kinds: the user says which sell food (ADR 0026).
const SHOPS_OF: Platform = Platform::Square;

/// A source that counts each message that it hands on.
struct Counted<S> {
    inner: S,
    read: Arc<AtomicUsize>,
}

impl<S: MailSource> MailSource for Counted<S> {
    fn messages(&self) -> MailStream {
        let mut inner = self.inner.messages();
        let read = Arc::clone(&self.read);
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        tokio::spawn(async move {
            while let Some(message) = inner.recv().await {
                read.fetch_add(1, Ordering::Relaxed);
                if tx.send(message).await.is_err() {
                    // The import stopped; nobody reads on.
                    break;
                }
            }
        });
        rx
    }
}

/// Says that no import runs when the import ends, also when it ends with an error.
struct Importing<'a>(&'a AtomicBool);

impl Drop for Importing<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// The screen "What we eat".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct EatenView {
    /// How many dishes the orders have in all, drinks too.
    pub all_dishes: usize,
    /// How many of them are on five orders or more.
    pub on_five_orders_or_more: usize,
    /// How many drinks the list leaves out.
    pub drinks_left_out: usize,
    /// The dishes, the one on the most orders first.
    pub dishes: Vec<DishView>,
}

/// One dish of the screen "What we eat".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct DishView {
    /// The name of the dish.
    pub name: String,
    /// On how many orders it is.
    pub orders: usize,
    /// At how many restaurants.
    pub places: usize,
    /// The day of the latest order, `2026-10-03`.
    pub last: String,
    /// The median price of one, `$30.97`; `null` when no line has a price that divides.
    pub price: Option<String>,
    /// The options that it has on a half of its orders or more.
    pub usually: Vec<String>,
    /// The options that it has on a fifth of its orders or more.
    pub sometimes: Vec<String>,
    /// The name of the recipe for the dish; `null` when the program has none.
    pub recipe: Option<String>,
}

fn texts(options: &[OptionCount]) -> Vec<String> {
    options.iter().map(|option| option.text.clone()).collect()
}

impl DishView {
    fn of(dish: &Eaten, book: &RecipeBook) -> Self {
        Self {
            name: dish.name.clone(),
            orders: dish.orders,
            places: dish.places,
            last: dish.last.to_string(),
            price: dish.price_of_one.map(|price| price.to_string()),
            usually: texts(&dish.usually),
            sometimes: texts(&dish.sometimes),
            recipe: book.for_dish(&dish.name).map(|recipe| recipe.name.clone()),
        }
    }
}

impl App {
    /// Opens the database file at `database` for the window. The file and its folder are
    /// made when they are not there, and the pending migrations are applied: a person who
    /// starts the program for the first time gets an empty database and no question.
    ///
    /// # Errors
    ///
    /// - [`AppError::Folder`] when the folder of the file cannot be made.
    /// - [`AppError::Store`] when the file cannot be opened or made, is no database, or a
    ///   migration cannot be applied.
    /// - [`AppError::Recipes`] when the recipes of the program are not a book.
    pub async fn open(database: &Path) -> Result<Self, AppError> {
        if let Some(folder) = database.parent() {
            std::fs::create_dir_all(folder).map_err(AppError::Folder)?;
        }
        let store = SqliteStore::open(database).await?;
        Migrate::new(store.clone()).run().await?;
        Ok(Self {
            store,
            book: recipes::built_in()?,
            read: Arc::new(AtomicUsize::new(0)),
            importing: AtomicBool::new(false),
            folder: database
                .parent()
                .map_or_else(|| PathBuf::from("."), Path::to_path_buf),
            fetched_from: Mutex::new(None),
            google: Endpoints::default(),
            https_only: true,
        })
    }

    /// For a test: the same program with a local server in the place of Google, over plain
    /// HTTP. The shell does not call it, so the window talks to the hosts of Google only.
    #[must_use]
    pub fn with_google_at(mut self, endpoints: Endpoints) -> Self {
        self.google = endpoints;
        self.https_only = false;
        self
    }

    /// Says that an import or a fetch runs now, until the value that it gives is dropped.
    fn begin(&self) -> Result<Importing<'_>, AppError> {
        if self.importing.swap(true, Ordering::AcqRel) {
            return Err(AppError::Busy);
        }
        self.read.store(0, Ordering::Relaxed);
        Ok(Importing(&self.importing))
    }

    /// Reads the mail of a Google Takeout export at `path`, a mailbox file, an archive or a
    /// folder of them, and reads the receipts in it: what `qm import` does, with the
    /// senders that the program knows. A mail that the store has is skipped, so a second
    /// import of the same export adds nothing, and an import after an answer about a shop
    /// reads the receipts of that shop.
    ///
    /// # Errors
    ///
    /// - [`AppError::Busy`] when an import runs already.
    /// - [`AppError::Import`] when the export cannot be read. The messages read before the
    ///   error stay stored.
    /// - [`AppError::Store`] when the store fails.
    pub async fn import_takeout(&self, path: &Path) -> Result<ImportView, AppError> {
        let _importing = self.begin()?;
        self.import_from(TakeoutExport::new(path)).await
    }

    /// Stores the new mail of a source and reads the receipts in it: what an import and a
    /// fetch share. The caller holds the value of [`App::begin`].
    async fn import_from(&self, source: impl MailSource) -> Result<ImportView, AppError> {
        let source = Counted {
            inner: source,
            read: Arc::clone(&self.read),
        };
        let reader = PlatformMail::new(ImportConfig::default().sender_platforms());
        // The pages of the receipts stay in memory from the import to the parse run and
        // are not stored (ADR 0021).
        let import = ImportMail::new(source, reader, self.store.clone())
            .keeping_pages_of(&[
                Platform::Freshdirect,
                Platform::Seamless,
                Platform::Grubhub,
                Platform::Toast,
                Platform::Square,
            ])
            .keeping_unsorted_pages_of(&[Platform::Seamless, Platform::Grubhub])
            .run()
            .await?;
        let groceries = ParsePending::new(self.store.clone(), Registry::default())
            .run(Platform::Freshdirect, &import.pages)
            .await?;
        let mut view = ImportView {
            read: import.read,
            new_messages: import.inserted,
            already_known: import.already_known,
            grocery_orders: groceries.parsed.saturating_add(groceries.partial),
            grocery_unread: groceries.failed.saturating_add(groceries.unsupported),
            restaurant_orders: 0,
            restaurant_unread: 0,
            waiting_for_a_shop: 0,
            limit_reached: false,
        };
        let meals = ParseMeals::new(self.store.clone(), MealParsers);
        for platform in [
            Platform::Seamless,
            Platform::Grubhub,
            Platform::Toast,
            Platform::Square,
        ] {
            let report = meals.run(platform, &import.pages).await?;
            view.restaurant_orders = view
                .restaurant_orders
                .saturating_add(report.parsed)
                .saturating_add(report.partial);
            view.restaurant_unread = view
                .restaurant_unread
                .saturating_add(report.failed)
                .saturating_add(report.unsupported);
            view.waiting_for_a_shop = view
                .waiting_for_a_shop
                .saturating_add(report.waiting_for_a_choice);
        }
        Ok(view)
    }

    /// The sign-in of the data folder; `None` when no file is there or the file holds an
    /// empty token, which is no sign-in.
    fn sign_in(&self) -> Result<Option<SecretString>, AppError> {
        match TokenFile::in_dir(&self.folder).load() {
            Ok(refresh) if refresh.expose_secret().is_empty() => Ok(None),
            Ok(refresh) => Ok(Some(refresh)),
            Err(GmailError::NoToken(_)) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// What the screen shows of the fetch from Gmail: whether an OAuth client and a sign-in
    /// are stored. It opens no connection.
    ///
    /// # Errors
    ///
    /// [`AppError::Gmail`] when the file of the OAuth client or of the sign-in is there and
    /// cannot be used.
    pub fn gmail(&self) -> Result<GmailView, AppError> {
        let client = ClientFile::in_dir(&self.folder).load()?;
        let signed_in = self.sign_in()?.is_some();
        Ok(GmailView {
            client_stored: client.is_some(),
            client_id: client.map(|client| client.client_id),
            signed_in,
        })
    }

    /// Stores the OAuth client that a person gave in the form, and gives the view again.
    /// `understood` is the box of the form: the program, and not only the page, refuses a
    /// client until the person marked it. The client secret is stored and never given back.
    ///
    /// # Errors
    ///
    /// - [`AppError::NotUnderstood`] when `understood` is false. Nothing is stored.
    /// - [`AppError::Gmail`] when one of the two texts has not the form of an OAuth client
    ///   of Google, and nothing is stored; or when the file cannot be written.
    pub fn gmail_save_client(
        &self,
        client_id: &str,
        client_secret: &str,
        understood: bool,
    ) -> Result<GmailView, AppError> {
        if !understood {
            return Err(AppError::NotUnderstood);
        }
        let client = Credentials::parse(client_id, client_secret)?;
        ClientFile::in_dir(&self.folder).save(&client)?;
        self.gmail()
    }

    /// Reads the new receipts from Gmail: what `qm fetch` does, with the senders that the
    /// program knows, for the mail received since a week before the newest stored message,
    /// at most 500 messages. It asks Google for nothing before an OAuth client that the
    /// person gave at their own risk and a sign-in are both found.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoClient`] when no such OAuth client is stored.
    /// - [`AppError::NoSignIn`] when no sign-in is in the data folder.
    /// - [`AppError::Busy`] when an import or a fetch runs already.
    /// - [`AppError::Gmail`] when a file of the option cannot be used, the sign-in is no
    ///   longer valid, or Google does not answer the token refresh as needed.
    /// - [`AppError::Import`] when Gmail cannot be read. The messages read before the error
    ///   stay stored.
    /// - [`AppError::Store`] when the store fails.
    pub async fn gmail_fetch(&self) -> Result<ImportView, AppError> {
        self.fetch(false).await
    }

    /// Reads from Gmail again, from the moment from which the last fetch of this run of the
    /// program read: for the receipts of a shop that got the answer "food" after that
    /// fetch. A plain fetch would start a week before the newest stored message, which the
    /// last fetch moved, and would not get to them. Before a first fetch it is a plain
    /// fetch.
    ///
    /// # Errors
    ///
    /// As [`App::gmail_fetch`].
    pub async fn gmail_fetch_again(&self) -> Result<ImportView, AppError> {
        self.fetch(true).await
    }

    async fn fetch(&self, again: bool) -> Result<ImportView, AppError> {
        let client = ClientFile::in_dir(&self.folder)
            .load()?
            .ok_or(AppError::NoClient)?;
        let refresh = self.sign_in()?.ok_or(AppError::NoSignIn)?;
        let _importing = self.begin()?;
        let last = *self
            .fetched_from
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let after = match last {
            Some(after) if again => after,
            // A week of overlap costs a few known messages and covers a late delivery.
            // The time of a message is the Date header that its sender wrote: one in the
            // future must not move the search past today.
            Some(_) | None => self
                .store
                .newest_received_at()
                .await?
                .map(|newest| {
                    newest
                        .min(jiff::Timestamp::now())
                        .saturating_sub(jiff::SignedDuration::from_hours(7 * 24))
                })
                .transpose()
                .map_err(|_| GmailError::Answer {
                    what: "the message list",
                    reason: "the day of the newest stored message is out of range",
                })?,
        };
        let senders: Vec<String> = ImportConfig::default()
            .sender_platforms()
            .into_iter()
            .map(|(sender, _)| sender)
            .collect();
        let agent = gmail::agent(self.https_only);
        // The HTTP client blocks; keep it off the executor (REAS-RUST-007).
        let access = {
            let (agent, google) = (agent.clone(), self.google.clone());
            tokio::task::spawn_blocking(move || {
                gmail::access_token(&agent, &google, &client, &refresh)
            })
            .await
            .map_err(|_| GmailError::Transport {
                what: "the token refresh",
                reason: "the call was stopped",
            })??
        };
        let source = GmailApi::new(
            agent,
            &self.google,
            access,
            gmail::search_query(&senders, after),
            FETCH_MAX,
        );
        let mut view = self.import_from(source).await?;
        view.limit_reached = view.read >= FETCH_MAX;
        // Only a fetch that read is one to read again from: a fetch that failed moves
        // nothing.
        *self
            .fetched_from
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(after);
        Ok(view)
    }

    /// How many messages the import or the fetch that runs has read so far, or the last
    /// one read.
    pub fn import_progress(&self) -> usize {
        self.read.load(Ordering::Relaxed)
    }

    /// The shops of Square that the receipts name: those that wait for an answer, those
    /// that sell food, and how many sell none.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails or holds a name that the domain refuses.
    pub async fn shops(&self) -> Result<ShopsView, AppError> {
        let known = self.store.known_shops(SHOPS_OF).await?;
        let names = |shops: &[MealName]| shops.iter().map(|s| s.as_str().to_owned()).collect();
        Ok(ShopsView {
            waiting: names(&known.waiting),
            food: names(&known.food),
            no_food: known.no_food,
        })
    }

    /// Stores the answer whether the shop `name` sells food, and gives the shops again. An
    /// answer of "no food" removes the name and the orders of the shop from the store.
    ///
    /// # Errors
    ///
    /// - [`AppError::NoShopName`] when `name` is empty or too long for a name.
    /// - [`AppError::Store`] when the store fails.
    pub async fn choose_shop(&self, name: &str, food: bool) -> Result<ShopsView, AppError> {
        let shop = MealName::parse(name).map_err(|_| AppError::NoShopName)?;
        self.store.choose(SHOPS_OF, &shop, food).await?;
        self.shops().await
    }

    /// The screen "What we eat": the `top` dishes that are ordered most, without the drinks
    /// unless `drinks` is set.
    ///
    /// # Errors
    ///
    /// [`AppError::Store`] when the store fails or holds a line that the domain refuses.
    pub async fn eaten(&self, top: usize, drinks: bool) -> Result<EatenView, AppError> {
        let report = WhatWeEat::new(self.store.clone())
            .report(EatenOptions { top, drinks })
            .await?;
        Ok(EatenView {
            all_dishes: report.all_dishes,
            on_five_orders_or_more: report.on_five_orders_or_more,
            drinks_left_out: report.drinks_left_out,
            dishes: report
                .dishes
                .iter()
                .map(|dish| DishView::of(dish, &self.book))
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_window_talks_to_the_hosts_of_google_over_https_unless_a_test_says_another() {
        let folder = tempfile::tempdir().expect("a folder");
        let app = App::open(&folder.path().join("qm.sqlite"))
            .await
            .expect("open");
        assert!(app.https_only);
        assert_eq!(app.google, Endpoints::default());
        assert_eq!(app.google.token, "https://oauth2.googleapis.com/token");
        assert_eq!(app.google.api, "https://gmail.googleapis.com");
        assert_eq!(app.folder, folder.path());

        let local = Endpoints {
            authorize: "http://127.0.0.1:1/authorize".to_owned(),
            token: "http://127.0.0.1:1/token".to_owned(),
            api: "http://127.0.0.1:1".to_owned(),
        };
        let app = app.with_google_at(local.clone());
        assert!(!app.https_only);
        assert_eq!(app.google, local);
    }
}
