//! `qm basket`: what to buy to cook the chosen dishes at home (ADR 0030). The rules are in
//! `domain::basket`.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;

use super::ports::{Catalog, GroceryStore, HomeSwaps, MealStore, StoreError};
use crate::domain::basket::{Bought, DishBasket, baskets, most_bought_first, price_last_paid};
use crate::domain::eaten::most_eaten;
use crate::domain::ids::{OrderNumber, ProductId};
use crate::domain::money::{Money, Quantity};
use crate::domain::recipe::{Recipe, RecipeBook};
use crate::domain::states::Grocer;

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
        let (bought, _orders) = bought_products(&self.store, Grocer::FIRST).await?;
        let eaten = most_eaten(&self.store.dish_lines().await?);
        Ok(baskets(chosen, book, &swaps, &bought, &eaten))
    }
}

/// The products that the household bought, each with the facts of its purchases, and the
/// number of grocery orders that they are from. A product that no order line points at
/// was never bought and is not among them. In no promised order.
async fn bought_products<S: GroceryStore + Catalog>(
    store: &S,
    grocer: Grocer,
) -> Result<(Vec<Bought>, usize), StoreError> {
    let mut facts: BTreeMap<ProductId, (Date, Money, Quantity, BTreeSet<OrderNumber>)> =
        BTreeMap::new();
    let mut all_orders = BTreeSet::new();
    for purchase in store.purchases(grocer).await? {
        let (last, price, quantity, orders) = facts.entry(purchase.product).or_insert_with(|| {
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
        all_orders.insert(purchase.order_number.clone());
        orders.insert(purchase.order_number);
    }
    let bought = store
        .product_labels(grocer)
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
    Ok((bought, all_orders.len()))
}

/// What the household buys for its home: each product of its grocery orders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Groceries {
    /// How many grocery orders are stored with a line.
    pub orders: usize,
    /// Each product, the one on the most orders first; of two on as many orders, the one
    /// that was bought later, and then by name.
    pub products: Vec<Bought>,
}

/// Lists the products of the grocery orders, each with on how many orders it is, when it
/// was bought last and the price last paid.
pub struct WhatWeBuy<S: GroceryStore + Catalog> {
    store: S,
    /// The grocer whose products are listed.
    grocer: Grocer,
}

impl<S: GroceryStore + Catalog> WhatWeBuy<S> {
    /// Builds the use case over the store of the orders and the products.
    pub fn new(store: S) -> Self {
        Self {
            store,
            grocer: Grocer::FIRST,
        }
    }

    /// The same use case for the products of another grocer (ADR 0041, R14).
    #[must_use]
    pub fn for_grocer(mut self, grocer: Grocer) -> Self {
        self.grocer = grocer;
        self
    }

    /// The products, the one on the most orders first. Products that the person merged
    /// are one product, as in the next order.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or a statement fails.
    /// - [`StoreError::InvalidRow`] when a stored product or order line is not a value that
    ///   the domain accepts.
    pub async fn list(&self) -> Result<Groceries, StoreError> {
        let (products, orders) = bought_products(&self.store, self.grocer).await?;
        Ok(Groceries {
            orders,
            products: most_bought_first(products),
        })
    }
}
