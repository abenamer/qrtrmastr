//! `qm basket`: what to buy to cook the chosen dishes at home (ADR 0030). The rules are in
//! `domain::basket`.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;

use super::ports::{Catalog, GroceryStore, HomeSwaps, MealStore, StoreError};
use crate::domain::basket::{Bought, DishBasket, baskets, price_last_paid};
use crate::domain::eaten::most_eaten;
use crate::domain::ids::{OrderNumber, ProductId};
use crate::domain::money::{Money, Quantity};
use crate::domain::recipe::{Recipe, RecipeBook};

/// Makes the baskets from the recipes, the home swaps, the grocery orders and, for the price
/// of a dish that is ordered, the restaurant orders.
pub struct FillBasket<S: GroceryStore + Catalog + HomeSwaps + MealStore> {
    store: S,
}

impl<S: GroceryStore + Catalog + HomeSwaps + MealStore> FillBasket<S> {
    /// Builds the use case over the store of the orders, the products and the swaps.
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// The baskets of the chosen recipes, in their order.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails.
    /// - [`StoreError::InvalidRow`] when a stored swap, product, order line or dish is not a value
    ///   that the domain accepts.
    pub async fn baskets(
        &self,
        chosen: &[&Recipe],
        book: &RecipeBook,
    ) -> Result<Vec<DishBasket>, StoreError> {
        let swaps = self.store.swaps().await?;
        let mut facts: BTreeMap<ProductId, (Date, Money, Quantity, BTreeSet<OrderNumber>)> =
            BTreeMap::new();
        for purchase in self.store.purchases().await? {
            let (last, price, quantity, orders) =
                facts.entry(purchase.product).or_insert_with(|| {
                    (
                        purchase.delivery_date,
                        purchase.price,
                        purchase.quantity,
                        BTreeSet::new(),
                    )
                });
            // The price last paid is the one of the line of the latest delivery.
            if purchase.delivery_date >= *last {
                *last = purchase.delivery_date;
                *price = purchase.price;
                *quantity = purchase.quantity;
            }
            orders.insert(purchase.order_number);
        }
        // A product that no order line points at was never bought and is no match.
        let bought: Vec<Bought> = self
            .store
            .product_labels()
            .await?
            .into_iter()
            .filter_map(|label| {
                let (last, price, quantity, orders) = facts.get(&label.id)?;
                Some(Bought {
                    name: label.display_name,
                    shown: label.latest_raw_name,
                    last: *last,
                    orders: orders.len(),
                    price: price_last_paid(*price, *quantity, label.sold_by),
                })
            })
            .collect();
        let eaten = most_eaten(&self.store.dish_lines().await?);
        Ok(baskets(chosen, book, &swaps, &bought, &eaten))
    }
}
