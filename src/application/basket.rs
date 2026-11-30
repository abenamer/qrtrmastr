//! `qm basket`: what to buy to cook the chosen dishes at home (ADR 0030). The rules are in
//! `domain::basket`.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;

use super::ports::{Catalog, GroceryStore, HomeSwaps, StoreError};
use crate::domain::basket::{Bought, DishBasket, baskets};
use crate::domain::ids::{OrderNumber, ProductId};
use crate::domain::recipe::{Recipe, RecipeBook};

/// Makes the baskets from the recipes, the home swaps and the grocery orders.
pub struct FillBasket<S: GroceryStore + Catalog + HomeSwaps> {
    store: S,
}

impl<S: GroceryStore + Catalog + HomeSwaps> FillBasket<S> {
    /// Builds the use case over the store of the orders, the products and the swaps.
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// The baskets of the chosen recipes, in their order.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails.
    /// - [`StoreError::InvalidRow`] when a stored swap, product or order line is not a value
    ///   that the domain accepts.
    pub async fn baskets(
        &self,
        chosen: &[&Recipe],
        book: &RecipeBook,
    ) -> Result<Vec<DishBasket>, StoreError> {
        let swaps = self.store.swaps().await?;
        let mut facts: BTreeMap<ProductId, (Date, BTreeSet<OrderNumber>)> = BTreeMap::new();
        for purchase in self.store.purchases().await? {
            let (last, orders) = facts
                .entry(purchase.product)
                .or_insert_with(|| (purchase.delivery_date, BTreeSet::new()));
            *last = (*last).max(purchase.delivery_date);
            orders.insert(purchase.order_number);
        }
        // A product that no order line points at was never bought and is no match.
        let bought: Vec<Bought> = self
            .store
            .product_labels()
            .await?
            .into_iter()
            .filter_map(|label| {
                let (last, orders) = facts.get(&label.id)?;
                Some(Bought {
                    name: label.display_name,
                    shown: label.latest_raw_name,
                    last: *last,
                    orders: orders.len(),
                })
            })
            .collect();
        Ok(baskets(chosen, book, &swaps, &bought))
    }
}
