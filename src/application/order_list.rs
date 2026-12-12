//! "I'm ready to order" (ADR 0039): the person stores the ticked rows as an order list, which
//! then holds the screen "Next order" until its receipt is read, or until the person sets it
//! aside.

use super::ports::{OrderLists, StoreError};
use crate::domain::ids::OrderListId;
use crate::domain::order_list::{NewOrderList, StoredOrderList};
use crate::domain::states::{Grocer, SetAside};

/// Stores an order list and sets one aside.
#[derive(Debug, Clone)]
pub struct ReadyToOrder<S> {
    store: S,
    grocer: Grocer,
}

impl<S: OrderLists> ReadyToOrder<S> {
    /// Builds the use case over the store that holds the order lists.
    pub fn new(store: S) -> Self {
        Self {
            store,
            grocer: Grocer::FIRST,
        }
    }

    /// The same use case for the order lists of `grocer`. Without it the lists are the ones
    /// of [`Grocer::FIRST`]. A list of one grocer does not hold the screen of another.
    #[must_use]
    pub fn for_grocer(mut self, grocer: Grocer) -> Self {
        self.grocer = grocer;
        self
    }

    /// The grocer whose order lists the use case reads.
    pub fn grocer(&self) -> Grocer {
        self.grocer
    }

    /// The order list that holds the screen: the latest one that waits and that the person
    /// did not set aside. `None` when the person can change the ticks.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails or holds a row that the domain refuses.
    pub async fn holding(&self) -> Result<Option<StoredOrderList>, StoreError> {
        let waiting = self.store.waiting_order_lists(self.grocer).await?;
        Ok(waiting
            .into_iter()
            .filter(StoredOrderList::holds_the_screen)
            .max_by_key(|list| list.id))
    }

    /// The order lists that wait for a receipt of an order that the person placed, the
    /// oldest first: the one that holds the screen, and each one that was set aside with
    /// "Start another order". A list that the person changes is not one: its order is not
    /// placed.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails or holds a row that the domain refuses.
    pub async fn waiting(&self) -> Result<Vec<StoredOrderList>, StoreError> {
        let mut waiting = self.store.waiting_order_lists(self.grocer).await?;
        waiting.retain(|list| list.set_aside != Some(SetAside::Changing));
        Ok(waiting)
    }

    /// Stores `list`. A list that the person set aside with "Change what I ordered" is
    /// marked as replaced: the new list has its place. `None` when a list holds the screen
    /// already: nothing is stored then.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails or holds a row that the domain refuses.
    pub async fn save(&self, list: &NewOrderList) -> Result<Option<OrderListId>, StoreError> {
        // The lists of the grocer of the new list, whatever grocer the use case reads: a
        // list is held back only by a list of its own grocer.
        let waiting = self.store.waiting_order_lists(list.grocer()).await?;
        if waiting.iter().any(StoredOrderList::holds_the_screen) {
            return Ok(None);
        }
        for old in &waiting {
            if old.set_aside == Some(SetAside::Changing)
                && let Ok(replaced) = old.state.replace()
            {
                self.store.move_order_list(old.id, replaced).await?;
            }
        }
        self.store.add_order_list(list).await.map(Some)
    }

    /// Sets the list that holds the screen aside. `false` when no list holds the screen.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails or holds a row that the domain refuses.
    pub async fn set_aside(&self, why: SetAside) -> Result<bool, StoreError> {
        match self.holding().await? {
            Some(list) => self.store.set_order_list_aside(list.id, why).await,
            None => Ok(false),
        }
    }
}
