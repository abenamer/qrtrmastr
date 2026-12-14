//! The receipt of an order list (ADR 0039): when new grocery orders are stored, each one gets
//! the oldest order list that waits, and the two are compared.

use super::ports::{Comparisons, NewPairing, OrderLists, StoreError};
use crate::domain::ids::ProductId;
use crate::domain::order_list::{ComparedLine, StoredOrderList, compare};
use crate::domain::states::{PairAnswer, SetAside};

/// What one run of the pairing did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PairingReport {
    /// How many orders were compared with an order list.
    pub compared: usize,
    /// How many orders have no list: they were placed without "I'm ready to order".
    pub without_list: usize,
}

/// Gives each grocery order that has no pairing yet its order list, and compares them.
#[derive(Debug, Clone)]
pub struct PairReceipts<S> {
    store: S,
}

impl<S: Comparisons + OrderLists> PairReceipts<S> {
    /// Builds the use case over the store that holds the orders and the order lists.
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// Takes the orders with no pairing in the order of their delivery dates. Each one gets
    /// the oldest order list that waits and that was stored on or before the delivery date
    /// (R13); an order with no such list is marked as an order with no list (R14). A list
    /// that the person changes is not taken: its order is not placed.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails or holds a row that the domain refuses. The
    /// comparisons of the orders before the failure are stored.
    pub async fn run(&self) -> Result<PairingReport, StoreError> {
        let mut report = PairingReport::default();
        // The orders with no list are stored together: on the first run they are each
        // order of the store, and one transaction for each would be slow.
        let mut without_list = Vec::new();
        for order in self.store.unpaired_orders().await? {
            // Only an order list of the grocer of the order is compared with it (ADR 0041).
            let waiting = self.store.waiting_order_lists(order.grocer).await?;
            let list: Option<&StoredOrderList> = waiting.iter().find(|list| {
                list.set_aside != Some(SetAside::Changing) && list.saved_on <= order.delivered_on
            });
            let Some(list) = list else {
                without_list.push(order.order_number);
                continue;
            };
            let receipt = self.store.products_of_order(&order.order_number).await?;
            let wanted: Vec<_> = list
                .lines
                .iter()
                .filter_map(|line| line.product())
                .collect();
            let names = self.store.named_products(&wanted).await?;
            let lines: Vec<ComparedLine<'_>> = list
                .lines
                .iter()
                .map(|line| ComparedLine {
                    text: line.text(),
                    product: line
                        .product()
                        .and_then(|id| names.iter().find(|named| named.id == id)),
                })
                .collect();
            let found = compare(&lines, &receipt);
            // A line that the receipt does not have counts as bought by a purchase on no
            // line when the person said "Yes" for that pair before (ADR 0042, R8). Each
            // purchase is for one line.
            let said_yes: Vec<(ProductId, ProductId)> = self
                .store
                .pair_answers(order.grocer)
                .await?
                .into_iter()
                .filter(|verdict| verdict.answer == PairAnswer::Yes)
                .map(|verdict| (verdict.one, verdict.other))
                .collect();
            let mut instead: Vec<(i64, ProductId)> = Vec::new();
            for ((line_no, line), bought) in (1_i64..).zip(&list.lines).zip(&found.bought) {
                let (None, Some(wanted)) = (bought, line.product()) else {
                    continue;
                };
                let purchase = found.unlisted.iter().copied().find(|purchase| {
                    !instead.iter().any(|(_, taken)| taken == purchase)
                        && said_yes.iter().any(|pair| {
                            *pair == (wanted, *purchase) || *pair == (*purchase, wanted)
                        })
                });
                if let Some(purchase) = purchase {
                    instead.push((line_no, purchase));
                }
            }
            let stored = self
                .store
                .record_pairing(&NewPairing {
                    order_number: &order.order_number,
                    list: Some((list.id, &found.bought)),
                    unlisted: &found.unlisted,
                    instead: &instead,
                })
                .await?;
            if stored {
                report.compared = report.compared.saturating_add(1);
            }
        }
        self.store.record_without_list(&without_list).await?;
        report.without_list = without_list.len();
        Ok(report)
    }
}
