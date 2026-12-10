//! The use of the window (ADR 0039): how long ago it was opened and how long ago the
//! receipts were read. The program has no connection to the shop, so it says when its
//! lists can be out of date and asks the person to read the receipts.

use jiff::civil::Date;

use super::recommend::days_between;

/// What the screen "Next order" says when the receipts were not read today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncLine {
    /// How many days ago the window was opened before this time; `None` for the first time.
    pub opened_days_ago: Option<i64>,
    /// How many days ago a sync ended; `None` when no sync ended yet.
    pub read_days_ago: Option<i64>,
}

impl SyncLine {
    /// The line for `today`, from the day of the opening before this one and the day on which
    /// the last sync ended. `None` when a sync ended today: the receipts are current, and the
    /// screen says nothing. A day after `today`, which a clock that was set back gives,
    /// counts as today.
    pub fn of(
        last_opened_on: Option<Date>,
        last_read_on: Option<Date>,
        today: Date,
    ) -> Option<Self> {
        let ago = |day: Date| days_between(day, today).max(0);
        let read_days_ago = last_read_on.map(ago);
        if read_days_ago == Some(0) {
            return None;
        }
        Some(Self {
            opened_days_ago: last_opened_on.map(ago),
            read_days_ago,
        })
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn the_line_counts_the_days_since_the_opening_and_since_the_sync() {
        let today = date(2026, 12, 10);
        assert_eq!(
            SyncLine::of(Some(date(2026, 12, 5)), Some(date(2026, 12, 3)), today),
            Some(SyncLine {
                opened_days_ago: Some(5),
                read_days_ago: Some(7),
            })
        );
    }

    #[test]
    fn a_sync_of_today_gives_no_line_and_a_sync_of_the_day_before_gives_one() {
        let today = date(2026, 12, 10);
        assert_eq!(
            SyncLine::of(Some(date(2026, 12, 9)), Some(today), today),
            None
        );
        assert_eq!(
            SyncLine::of(Some(today), Some(date(2026, 12, 9)), today),
            Some(SyncLine {
                opened_days_ago: Some(0),
                read_days_ago: Some(1),
            })
        );
    }

    #[test]
    fn with_no_sync_and_no_earlier_opening_the_line_has_no_days() {
        assert_eq!(
            SyncLine::of(None, None, date(2026, 12, 10)),
            Some(SyncLine {
                opened_days_ago: None,
                read_days_ago: None,
            })
        );
    }

    #[test]
    fn a_day_after_today_counts_as_today() {
        // The clock of the computer was set back after a sync.
        let today = date(2026, 12, 10);
        assert_eq!(SyncLine::of(None, Some(date(2026, 12, 12)), today), None);
        assert_eq!(
            SyncLine::of(Some(date(2026, 12, 12)), Some(date(2026, 12, 1)), today),
            Some(SyncLine {
                opened_days_ago: Some(0),
                read_days_ago: Some(9),
            })
        );
    }
}
