//! `qm eaten`: the dishes that the household orders most, each with the options that it
//! usually has (ADR 0027). The rules are in `domain::eaten`.

use super::ports::{MealStore, StoreError};
use crate::domain::eaten::{Eaten, most_eaten};

/// What the report shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EatenOptions {
    /// How many dishes to list.
    pub top: usize,
    /// Whether the drinks are listed too.
    pub drinks: bool,
}

/// The report of `qm eaten`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EatenReport {
    /// The dishes that are listed, the one on the most orders first.
    pub dishes: Vec<Eaten>,
    /// How many dishes the store has in all, drinks too.
    pub all_dishes: usize,
    /// How many of them are drinks that the report left out.
    pub drinks_left_out: usize,
    /// How many of them are on five orders or more.
    pub on_five_orders_or_more: usize,
}

/// Counts the dishes of the restaurant orders.
pub struct WhatWeEat<S: MealStore> {
    store: S,
}

impl<S: MealStore> WhatWeEat<S> {
    /// Builds the use case over the store of the restaurant orders.
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// The dishes that were ordered most.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored line is not a value that the domain accepts.
    pub async fn report(&self, options: EatenOptions) -> Result<EatenReport, StoreError> {
        let lines = self.store.dish_lines().await?;
        let all = most_eaten(&lines);
        let all_dishes = all.len();
        let on_five_orders_or_more = all.iter().filter(|dish| dish.orders >= 5).count();
        let drinks_left_out = if options.drinks {
            0
        } else {
            all.iter().filter(|dish| dish.drink).count()
        };
        let dishes = all
            .into_iter()
            .filter(|dish| options.drinks || !dish.drink)
            .take(options.top)
            .collect();
        Ok(EatenReport {
            dishes,
            all_dishes,
            drinks_left_out,
            on_five_orders_or_more,
        })
    }
}
