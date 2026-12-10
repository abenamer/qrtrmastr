//! The question "Why?" for a suggested product that a person leaves out of the next order
//! (ADR 0038). An event is one thing that the person did at the tick of a product; the events
//! are kept, and the answer of a product is read from the ones that still stand.

use jiff::civil::Date;
use thiserror::Error;

use super::ids::{DaysAwayId, LeaveOutEventId, ProductId};
use super::states::{LeaveOutEventKind, LeaveOutReason};

/// What the person did at the tick of a product.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happened {
    /// The tick was taken off. With no reason after it, the answer is "no reason given".
    TickOff,
    /// A reason was chosen for the tick that was taken off.
    Reason(LeaveOutReason),
    /// The tick was put back.
    TickBack,
}

/// A stored kind and a stored reason that do not make one event.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum EventError {
    /// The kind is `reason`, and no reason is stored with it.
    #[error("an event of the kind reason has no reason")]
    ReasonMissing,
    /// A reason is stored with a kind that has none. Holds that kind.
    #[error("an event of the kind {0} has a reason")]
    ReasonNotExpected(LeaveOutEventKind),
}

impl Happened {
    /// The kind of the event, as `leave_out_events.kind` stores it.
    pub fn kind(self) -> LeaveOutEventKind {
        match self {
            Happened::TickOff => LeaveOutEventKind::TickOff,
            Happened::Reason(_) => LeaveOutEventKind::Reason,
            Happened::TickBack => LeaveOutEventKind::TickBack,
        }
    }

    /// The reason of the event; only the kind `reason` has one.
    pub fn reason(self) -> Option<LeaveOutReason> {
        match self {
            Happened::Reason(reason) => Some(reason),
            Happened::TickOff | Happened::TickBack => None,
        }
    }

    /// The event of a stored kind and a stored reason.
    ///
    /// # Errors
    ///
    /// - [`EventError::ReasonMissing`] when the kind is `reason` and `reason` is `None`.
    /// - [`EventError::ReasonNotExpected`] when another kind has a reason.
    pub fn from_parts(
        kind: LeaveOutEventKind,
        reason: Option<LeaveOutReason>,
    ) -> Result<Self, EventError> {
        match (kind, reason) {
            (LeaveOutEventKind::TickOff, None) => Ok(Happened::TickOff),
            (LeaveOutEventKind::TickBack, None) => Ok(Happened::TickBack),
            (LeaveOutEventKind::Reason, Some(reason)) => Ok(Happened::Reason(reason)),
            (LeaveOutEventKind::Reason, None) => Err(EventError::ReasonMissing),
            (LeaveOutEventKind::TickOff | LeaveOutEventKind::TickBack, Some(_)) => {
                Err(EventError::ReasonNotExpected(kind))
            }
        }
    }
}

/// Whether an event still counts. An event that was taken back stays in the store for a
/// later analysis; no list and no lifetime reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The event counts.
    Stands,
    /// The person put the tick back after the event, or asked for the product again.
    TakenBack,
}

/// One event as it is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaveOutEvent {
    /// The number of the event. A later event has a larger number.
    pub id: LeaveOutEventId,
    /// The product whose tick the event is about.
    pub product: ProductId,
    /// What the person did.
    pub happened: Happened,
    /// The day of the event, as the caller supplied it.
    pub on: Date,
    /// Whether the event still counts.
    pub standing: Standing,
}

/// What a person answered for a product that they left out of the next order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The tick was taken off and no reason was chosen. The program learns nothing from it.
    NoReasonGiven,
    /// The reason that was chosen last.
    Reason(LeaveOutReason),
}

/// The answer of `product` that stands, from the events of the next order, oldest first:
/// the latest reason, or "no reason given" for a tick that is off with no reason. `None`
/// when the tick is on: no event, or each event taken back.
pub fn standing_answer(events: &[LeaveOutEvent], product: ProductId) -> Option<Answer> {
    let mut answer = None;
    for event in events {
        if event.product != product || event.standing == Standing::TakenBack {
            continue;
        }
        answer = match event.happened {
            Happened::TickOff => Some(Answer::NoReasonGiven),
            Happened::Reason(reason) => Some(Answer::Reason(reason)),
            Happened::TickBack => None,
        };
    }
    answer
}

/// The reason that covers each tick of the next order, from its events, oldest first: "away"
/// while the household is away on the day, else "plenty to eat" when that reason stands for
/// a product. Both are about the household and not about one product, so the program gives
/// the reason to a tick that is taken off and asks nothing.
pub fn covering_reason(events: &[LeaveOutEvent], away_today: bool) -> Option<LeaveOutReason> {
    if away_today {
        return Some(LeaveOutReason::Away);
    }
    let mut products: Vec<ProductId> = events.iter().map(|event| event.product).collect();
    products.sort_unstable();
    products.dedup();
    products
        .into_iter()
        .any(|product| {
            standing_answer(events, product) == Some(Answer::Reason(LeaveOutReason::PlentyToEat))
        })
        .then_some(LeaveOutReason::PlentyToEat)
}

/// Why two days are not the days away of a household.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DaysAwayError {
    /// The last day is before the first day. Holds both.
    #[error("the last day away, {last}, is before the first, {first}")]
    LastBeforeFirst {
        /// The first day that was given.
        first: Date,
        /// The last day that was given.
        last: Date,
    },
}

/// The days on which the household is not at home, as the person gave them. No day of them
/// counts for the lifetime of a product.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DaysAway {
    first: Date,
    last: Option<Date>,
}

impl DaysAway {
    /// The days from `first` to `last`, both counted. `last` is `None` while the person has
    /// not said that they are back.
    ///
    /// # Errors
    ///
    /// [`DaysAwayError::LastBeforeFirst`] when `last` is before `first`.
    pub fn new(first: Date, last: Option<Date>) -> Result<Self, DaysAwayError> {
        match last {
            Some(last) if last < first => Err(DaysAwayError::LastBeforeFirst { first, last }),
            _ => Ok(Self { first, last }),
        }
    }

    /// The first day away.
    pub fn first(self) -> Date {
        self.first
    }

    /// The last day away; `None` while the person has not said that they are back.
    pub fn last(self) -> Option<Date> {
        self.last
    }

    /// Whether `day` is one of the days away.
    pub fn holds(self, day: Date) -> bool {
        self.first <= day && self.last.is_none_or(|last| day <= last)
    }
}

/// The days away as they are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredDaysAway {
    /// The number of the row, which a change of the days takes.
    pub id: DaysAwayId,
    /// The days.
    pub days: DaysAway,
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn event(id: i64, product: i64, happened: Happened, standing: Standing) -> LeaveOutEvent {
        LeaveOutEvent {
            id: LeaveOutEventId::new(id).expect("id"),
            product: ProductId::new(product).expect("product"),
            happened,
            on: date(2026, 12, 10),
            standing,
        }
    }

    #[test]
    fn the_latest_reason_that_stands_is_the_answer_of_a_product() {
        let milk = ProductId::new(1).expect("product");
        let events = [
            event(1, 1, Happened::TickOff, Standing::Stands),
            event(
                2,
                1,
                Happened::Reason(LeaveOutReason::StillHaveIt),
                Standing::Stands,
            ),
            event(3, 2, Happened::TickOff, Standing::Stands),
            event(
                4,
                1,
                Happened::Reason(LeaveOutReason::NotThisTime),
                Standing::Stands,
            ),
        ];
        assert_eq!(
            standing_answer(&events, milk),
            Some(Answer::Reason(LeaveOutReason::NotThisTime))
        );
        assert_eq!(
            standing_answer(&events, ProductId::new(2).expect("product")),
            Some(Answer::NoReasonGiven)
        );
    }

    #[test]
    fn a_tick_that_is_put_back_leaves_no_answer_and_a_new_tick_off_starts_again() {
        let milk = ProductId::new(1).expect("product");
        let mut events = vec![
            event(1, 1, Happened::TickOff, Standing::TakenBack),
            event(
                2,
                1,
                Happened::Reason(LeaveOutReason::StillHaveIt),
                Standing::TakenBack,
            ),
            event(3, 1, Happened::TickBack, Standing::Stands),
        ];
        assert_eq!(standing_answer(&events, milk), None);
        // An event that was taken back does not count, also with no tick-back after it:
        // "Suggest again" marks the answer and puts no tick back.
        assert_eq!(standing_answer(&events[..2], milk), None);

        events.push(event(4, 1, Happened::TickOff, Standing::Stands));
        assert_eq!(standing_answer(&events, milk), Some(Answer::NoReasonGiven));
        assert_eq!(standing_answer(&[], milk), None);
    }

    #[test]
    fn a_reason_about_the_household_covers_the_order_while_it_stands() {
        let plenty = Happened::Reason(LeaveOutReason::PlentyToEat);
        let mut events = vec![
            event(1, 1, Happened::TickOff, Standing::Stands),
            event(2, 1, plenty, Standing::Stands),
            event(
                3,
                2,
                Happened::Reason(LeaveOutReason::StillHaveIt),
                Standing::Stands,
            ),
        ];
        assert_eq!(
            covering_reason(&events, false),
            Some(LeaveOutReason::PlentyToEat)
        );
        // The days away come first: the household is not at home.
        assert_eq!(covering_reason(&events, true), Some(LeaveOutReason::Away));
        assert_eq!(covering_reason(&[], true), Some(LeaveOutReason::Away));
        // A later reason for the same product takes the place of "plenty to eat".
        events.push(event(
            4,
            1,
            Happened::Reason(LeaveOutReason::NotThisTime),
            Standing::Stands,
        ));
        assert_eq!(covering_reason(&events, false), None);
        // An answer that was taken back covers nothing, and no event covers nothing.
        let taken_back = [event(1, 1, plenty, Standing::TakenBack)];
        assert_eq!(covering_reason(&taken_back, false), None);
        assert_eq!(covering_reason(&[], false), None);
    }

    #[test]
    fn an_event_is_made_from_each_kind_with_its_reason_and_from_no_other_pair() {
        for &reason in LeaveOutReason::ALL {
            let happened = Happened::Reason(reason);
            assert_eq!(
                Happened::from_parts(happened.kind(), happened.reason()),
                Ok(happened)
            );
        }
        for happened in [Happened::TickOff, Happened::TickBack] {
            assert_eq!(Happened::from_parts(happened.kind(), None), Ok(happened));
            assert_eq!(
                Happened::from_parts(happened.kind(), Some(LeaveOutReason::Away)),
                Err(EventError::ReasonNotExpected(happened.kind()))
            );
        }
        assert_eq!(
            Happened::from_parts(LeaveOutEventKind::Reason, None),
            Err(EventError::ReasonMissing)
        );
    }

    #[test]
    fn each_reason_has_words_of_its_own_for_the_screen() {
        let mut phrases: Vec<&str> = LeaveOutReason::ALL.iter().map(|r| r.phrase()).collect();
        assert_eq!(phrases.len(), 9);
        phrases.sort_unstable();
        phrases.dedup();
        assert_eq!(phrases.len(), 9);
    }

    #[test]
    fn days_away_with_no_last_day_hold_each_day_from_the_first() {
        let days = DaysAway::new(date(2026, 12, 20), None).expect("days");
        assert!(!days.holds(date(2026, 12, 19)));
        assert!(days.holds(date(2026, 12, 20)));
        assert!(days.holds(date(2030, 1, 1)));
        assert_eq!((days.first(), days.last()), (date(2026, 12, 20), None));
    }

    #[test]
    fn a_last_day_before_the_first_day_is_refused_and_one_day_away_is_accepted() {
        assert_eq!(
            DaysAway::new(date(2026, 12, 20), Some(date(2026, 12, 19))),
            Err(DaysAwayError::LastBeforeFirst {
                first: date(2026, 12, 20),
                last: date(2026, 12, 19),
            })
        );
        assert!(DaysAway::new(date(2026, 12, 20), Some(date(2026, 12, 20))).is_ok());
    }

    #[test]
    fn days_away_hold_their_first_and_last_day_and_no_day_outside() {
        let days = DaysAway::new(date(2026, 12, 20), Some(date(2027, 1, 2))).expect("days");
        assert!(days.holds(date(2026, 12, 20)));
        assert!(days.holds(date(2027, 1, 2)));
        assert!(!days.holds(date(2026, 12, 19)));
        assert!(!days.holds(date(2027, 1, 3)));
    }
}
