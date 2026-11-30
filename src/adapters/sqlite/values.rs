//! How a value of the domain is a value of a SQLite column, and back (ADR 0032). SQLite has
//! no exact decimal, no date and no time type, so the adapter converts at the row, with a
//! check in each direction (REAS-DATA-001, REAS-RUST-008).

use jiff::Timestamp;
use jiff::civil::Date;
use rust_decimal::Decimal;
use sha2::{Digest, Sha256};

use crate::application::ports::StoreError;
use crate::domain::money::{Money, Quantity};

pub(super) fn invalid_row(
    table: &'static str,
    id: i64,
    reason: &dyn std::fmt::Display,
) -> StoreError {
    StoreError::InvalidRow {
        table,
        id,
        reason: reason.to_string(),
    }
}

/// A decimal as a whole number of its units of `scale` decimal places: 17.37 at scale 2 is
/// 1737. `None` when the number has more decimal places than `scale`, or no `i64` holds the
/// result.
fn scaled(value: Decimal, scale: u32) -> Option<i64> {
    if value.scale() > scale {
        return None;
    }
    let mut value = value;
    // The scale is at most `scale` here, so this adds zeros and removes no digit.
    value.rescale(scale);
    i64::try_from(value.mantissa()).ok()
}

/// An amount as whole cents. An amount has two decimal places and is below 100,000,000, so
/// the error is for a value that the domain does not make.
pub(super) fn cents(amount: Money) -> Result<i64, StoreError> {
    scaled(amount.as_decimal(), 2)
        .ok_or_else(|| invalid_row("an amount to store", 0, &"it is no whole number of cents"))
}

/// A quantity as whole thousandths. A quantity has at most three decimal places and is
/// below 10,000,000, so the error is for a value that the domain does not make.
pub(super) fn thousandths(quantity: Quantity) -> Result<i64, StoreError> {
    scaled(quantity.as_decimal(), 3).ok_or_else(|| {
        invalid_row(
            "a quantity to store",
            0,
            &"it is no whole number of thousandths",
        )
    })
}

/// The amount of a stored number of cents, in US dollars.
pub(super) fn money(table: &'static str, id: i64, cents: i64) -> Result<Money, StoreError> {
    Money::from_decimal(Decimal::new(cents, 2)).map_err(|e| invalid_row(table, id, &e))
}

/// The number of a stored count of thousandths, without trailing zeros.
pub(super) fn decimal_of_thousandths(thousandths: i64) -> Decimal {
    Decimal::new(thousandths, 3).normalize()
}

/// The quantity of a stored number of thousandths.
pub(super) fn quantity(
    table: &'static str,
    id: i64,
    thousandths: i64,
) -> Result<Quantity, StoreError> {
    Quantity::new(decimal_of_thousandths(thousandths)).map_err(|e| invalid_row(table, id, &e))
}

/// A date as its stored text, `2026-03-03`.
pub(super) fn date_text(date: Date) -> String {
    date.to_string()
}

/// The date of a stored text.
pub(super) fn date(table: &'static str, id: i64, text: &str) -> Result<Date, StoreError> {
    text.parse::<Date>()
        .map_err(|_| invalid_row(table, id, &"a stored date is no date"))
}

/// A time as its stored text: RFC 3339 in UTC with six decimal places of the second, always,
/// `2026-03-03T11:15:00.000000Z`. Each text has the same form, so the order of the texts is
/// the order of the times.
pub(super) fn time_text(time: Timestamp) -> String {
    let micros = time.as_microsecond();
    let second = micros.div_euclid(1_000_000);
    let fraction = micros.rem_euclid(1_000_000);
    // A second that a timestamp has is a second that a timestamp can be made of.
    let whole = Timestamp::from_second(second).unwrap_or(Timestamp::UNIX_EPOCH);
    let text = whole.to_string();
    format!("{}.{fraction:06}Z", text.trim_end_matches('Z'))
}

/// The time of a stored text.
pub(super) fn time(table: &'static str, id: i64, text: &str) -> Result<Timestamp, StoreError> {
    text.parse::<Timestamp>()
        .map_err(|_| invalid_row(table, id, &"a stored time is no time"))
}

/// The time of now as a stored text. The store stamps a row with it where PostgreSQL had a
/// default of `now()`.
pub(super) fn now_text() -> String {
    time_text(Timestamp::now())
}

/// The key of a shop: the SHA-256 of its name in small letters. The store keeps the key and
/// not the name of a shop that sells no food.
pub(super) fn shop_key(name: &str) -> Vec<u8> {
    Sha256::digest(name.to_lowercase().as_bytes()).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_is_its_cents_and_a_quantity_its_thousandths_and_back() {
        for text in ["17.37", "0.00", "-2.00", "99999999.99", "-99999999.99"] {
            let amount = Money::parse(text).unwrap();
            let stored = cents(amount).unwrap();
            assert_eq!(money("t", 1, stored).unwrap(), amount, "{text}");
        }
        assert_eq!(cents(Money::parse("17.37").unwrap()).unwrap(), 1737);
        assert_eq!(cents(Money::parse("-2.00").unwrap()).unwrap(), -200);
        for (text, stored) in [
            ("3", 3000),
            ("1.56", 1560),
            ("0.001", 1),
            ("9999999.999", 9_999_999_999),
        ] {
            let q = Quantity::parse(text).unwrap();
            assert_eq!(thousandths(q).unwrap(), stored, "{text}");
            assert_eq!(quantity("t", 1, stored).unwrap(), q, "{text}");
        }
        // A stored number that the domain refuses is an invalid row: no quantity is zero,
        // and no amount is above the range.
        assert!(matches!(
            quantity("lines", 7, 0),
            Err(StoreError::InvalidRow {
                table: "lines",
                id: 7,
                ..
            })
        ));
        assert!(matches!(
            money("orders", 8, 10_000_000_000),
            Err(StoreError::InvalidRow {
                table: "orders",
                id: 8,
                ..
            })
        ));
        // A number with more places than the column has is not rounded.
        assert_eq!(scaled(Decimal::new(12345, 3), 2), None);
        assert_eq!(scaled(Decimal::new(1234, 2), 2), Some(1234));
    }

    #[test]
    fn a_time_is_a_text_of_one_form_and_the_texts_sort_as_the_times() {
        let times = [
            "2026-03-03T11:15:00Z",
            "2026-03-03T11:15:00.5Z",
            "2026-03-03T11:15:01Z",
            "1969-12-31T23:59:59.25Z",
        ];
        let mut parsed: Vec<Timestamp> = times.iter().map(|t| t.parse().unwrap()).collect();
        let texts: Vec<String> = parsed.iter().map(|t| time_text(*t)).collect();
        assert_eq!(
            texts,
            [
                "2026-03-03T11:15:00.000000Z",
                "2026-03-03T11:15:00.500000Z",
                "2026-03-03T11:15:01.000000Z",
                "1969-12-31T23:59:59.250000Z",
            ]
        );
        for (text, time_of_it) in texts.iter().zip(&parsed) {
            assert_eq!(time("t", 1, text).unwrap(), *time_of_it);
        }
        let mut sorted_texts = texts;
        sorted_texts.sort();
        parsed.sort();
        let of_sorted_times: Vec<String> = parsed.iter().map(|t| time_text(*t)).collect();
        assert_eq!(sorted_texts, of_sorted_times);
        assert!(matches!(
            time("raw_messages", 3, "yesterday"),
            Err(StoreError::InvalidRow {
                table: "raw_messages",
                id: 3,
                ..
            })
        ));
    }

    #[test]
    fn a_date_is_its_text_and_a_shop_key_does_not_depend_on_capitals() {
        let day = jiff::civil::date(2026, 3, 3);
        assert_eq!(date_text(day), "2026-03-03");
        assert_eq!(date("t", 1, "2026-03-03").unwrap(), day);
        assert!(date("t", 1, "03/03/2026").is_err());
        assert_eq!(shop_key("Example Bakery"), shop_key("EXAMPLE bakery"));
        assert_ne!(shop_key("Example Bakery"), shop_key("Example Bakers"));
        assert_eq!(shop_key("x").len(), 32);
    }
}
