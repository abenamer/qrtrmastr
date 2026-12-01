//! The inbound adapter of the desktop window (ADR 0033). The window is a thin shell: each
//! thing that it shows or does is one method of [`App`], which calls a use case and gives
//! back a view. A view is a wire type: the JSON that a screen reads, under the names and in
//! the order of its fields. The shell package adds no rule and no statement of its own, so
//! each behaviour of the window is tested here, without a window.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde::Serialize;
use thiserror::Error;

use crate::adapters::config::ImportConfig;
use crate::adapters::mail::PlatformMail;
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
use crate::application::ports::{MailSource, MailStream, ShopChoices, StoreError};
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
    /// An import runs already. One import runs at a time.
    #[error("an import runs already; wait until it ends")]
    Busy,
    /// A text is no name of a shop: it is empty or too long.
    #[error("that is no name of a shop")]
    NoShopName,
}

/// What the window works on: the database file and the recipes of the program.
pub struct App {
    store: SqliteStore,
    book: RecipeBook,
    /// How many messages the import that runs has read. The window asks for it while it
    /// waits.
    read: Arc<AtomicUsize>,
    /// Whether an import runs.
    importing: AtomicBool,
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
        })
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
        if self.importing.swap(true, Ordering::AcqRel) {
            return Err(AppError::Busy);
        }
        let _importing = Importing(&self.importing);
        self.read.store(0, Ordering::Relaxed);
        let source = Counted {
            inner: TakeoutExport::new(path),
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

    /// How many messages the import that runs has read so far, or the last import read.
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
