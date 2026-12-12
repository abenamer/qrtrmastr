//! The question "Why?" of the screen "Next order" (ADR 0038): what a person did at the tick
//! of a suggested product, and the days on which the household is away. Each event is stored
//! at the time of the call; none waits for the person to copy the list.

use jiff::civil::Date;

use super::ports::{LeaveOuts, NewLeaveOutEvent, StoreError};
use crate::domain::ids::ProductId;
use crate::domain::leave_out::{
    Answer, DaysAway, Happened, LeaveOutEvent, StoredDaysAway, standing_answer,
};
use crate::domain::states::{Grocer, LeaveOutReason};

/// What the store holds for the question as of a day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhyState {
    /// The events of the next order, oldest first, also the ones that were taken back.
    pub events: Vec<LeaveOutEvent>,
    /// The days away that hold the day, or the next ones after it. `None` when the person
    /// gave none that are not over.
    pub away: Option<StoredDaysAway>,
    /// The day that the state is of.
    pub as_of: Date,
}

impl WhyState {
    /// The state of a store with no event and no days away.
    pub fn empty(as_of: Date) -> Self {
        Self {
            events: Vec::new(),
            away: None,
            as_of,
        }
    }

    /// The answer of `product` that stands; `None` while its tick is on.
    pub fn answer(&self, product: ProductId) -> Option<Answer> {
        standing_answer(&self.events, product)
    }

    /// The reason that the program gives a tick that is taken off, with no question: "away"
    /// while the days away hold the day. The person can choose another reason for the
    /// product. No other reason is given by the program: each product has its own answer.
    pub fn covering(&self) -> Option<LeaveOutReason> {
        self.away
            .is_some_and(|stored| stored.days.holds(self.as_of))
            .then_some(LeaveOutReason::Away)
    }
}

/// Stores the events of the question and the days away.
#[derive(Debug, Clone)]
pub struct AskWhy<S> {
    store: S,
    grocer: Grocer,
}

impl<S: LeaveOuts> AskWhy<S> {
    /// Builds the use case over the store that holds the events.
    pub fn new(store: S) -> Self {
        Self {
            store,
            grocer: Grocer::FIRST,
        }
    }

    /// The same use case for the next order of `grocer`. Without it the events are the ones
    /// of the products of [`Grocer::FIRST`]. The days away are of the household, and so of
    /// each grocer.
    #[must_use]
    pub fn for_grocer(mut self, grocer: Grocer) -> Self {
        self.grocer = grocer;
        self
    }

    /// The events of the next order and the days away, as of `today`.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails or holds a row that the domain refuses.
    pub async fn state(&self, today: Date) -> Result<WhyState, StoreError> {
        Ok(WhyState {
            events: self.store.open_leave_outs(self.grocer).await?,
            away: self.store.next_days_away(today).await?,
            as_of: today,
        })
    }

    async fn record(
        &self,
        product: ProductId,
        happened: Happened,
        today: Date,
    ) -> Result<(), StoreError> {
        self.store
            .record_leave_out(&NewLeaveOutEvent {
                product,
                happened,
                on: today,
            })
            .await
            .map(|_| ())
    }

    /// The person took the tick off `product`. While the household is away, the program
    /// gives the reason "away" at once; the person can choose another one.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails, such as for a product that it does not hold.
    pub async fn tick_off(&self, product: ProductId, today: Date) -> Result<(), StoreError> {
        let covering = self.state(today).await?.covering();
        self.record(product, Happened::TickOff, today).await?;
        if let Some(reason) = covering {
            self.record(product, Happened::Reason(reason), today)
                .await?;
        }
        Ok(())
    }

    /// The person chose `reason` for `product`. A reason for a product whose tick is on
    /// takes the tick off first, so that each reason has its tick.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails, such as for a product that it does not hold.
    pub async fn say_why(
        &self,
        product: ProductId,
        reason: LeaveOutReason,
        today: Date,
    ) -> Result<(), StoreError> {
        if self.state(today).await?.answer(product).is_none() {
            self.record(product, Happened::TickOff, today).await?;
        }
        self.record(product, Happened::Reason(reason), today).await
    }

    /// The person put the tick back on `product`: its answers for the next order are marked
    /// as taken back, and none is deleted.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails, such as for a product that it does not hold.
    pub async fn tick_back(&self, product: ProductId, today: Date) -> Result<(), StoreError> {
        self.record(product, Happened::TickBack, today).await
    }

    /// The person gave the days away. Days that are not over yet are changed; else the days
    /// are a new row.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails or holds a row that the domain refuses.
    pub async fn go_away(&self, days: DaysAway, today: Date) -> Result<(), StoreError> {
        match self.store.next_days_away(today).await? {
            Some(stored) => self
                .store
                .change_days_away(stored.id, &days)
                .await
                .map(|_| ()),
            None => self.store.record_days_away(&days).await.map(|_| ()),
        }
    }

    /// The person said that they are back: the days away that hold `today` end on the day
    /// before. When `today` is their first day, the household was away on no day, and the
    /// days are removed. `false` when no days hold `today`.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the store fails or holds a row that the domain refuses.
    pub async fn come_back(&self, today: Date) -> Result<bool, StoreError> {
        let Some(stored) = self.store.days_away_on(today).await? else {
            return Ok(false);
        };
        let first = stored.days.first();
        let ended = today
            .yesterday()
            .ok()
            .and_then(|before| DaysAway::new(first, Some(before)).ok());
        match ended {
            Some(days) => self.store.change_days_away(stored.id, &days).await,
            None => self.store.drop_days_away(stored.id).await,
        }
    }
}
