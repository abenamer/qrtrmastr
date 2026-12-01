//! The inbound adapter of the desktop window (ADR 0033). The window is a thin shell: each
//! thing that it shows or does is one method of [`App`], which calls a use case and gives
//! back a view. A view is a wire type: the JSON that a screen reads, under the names and in
//! the order of its fields. The shell package adds no rule and no statement of its own, so
//! each behaviour of the window is tested here, without a window.

use std::path::Path;

use serde::Serialize;
use thiserror::Error;

use crate::adapters::recipes::{self, RecipesError};
use crate::adapters::sqlite::SqliteStore;
use crate::application::eaten::{EatenOptions, WhatWeEat};
use crate::application::migrate::Migrate;
use crate::application::ports::StoreError;
use crate::domain::eaten::{Eaten, OptionCount};
use crate::domain::recipe::RecipeBook;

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
}

/// What the window works on: the database file and the recipes of the program.
pub struct App {
    store: SqliteStore,
    book: RecipeBook,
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
        })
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
