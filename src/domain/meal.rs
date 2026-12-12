//! A restaurant order as its receipt states it: the restaurant, the day, and each dish with
//! its price (ADR 0024). The purpose is to see which dishes are ordered again and again, and
//! what they cost, so the fees, the tax and the tip of an order are not read.

use jiff::civil::Date;
use thiserror::Error;

use super::money::{Money, MoneyError, Quantity};
use super::states::Platform;

/// The longest name of a dish or of a restaurant, in bytes. A longer text in that place of a
/// receipt is no name.
pub const NAME_MAX_BYTES: usize = 300;

/// Why a text is no name of a dish or of a restaurant.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum NameError {
    /// The text is empty after its spaces are cut.
    #[error("the name is empty")]
    Empty,
    /// The text is longer than [`NAME_MAX_BYTES`].
    #[error("the name is longer than {NAME_MAX_BYTES} bytes")]
    TooLong,
    /// The text has a control character, which no column and no terminal line wants.
    #[error("the name has a control character")]
    Control,
}

/// The name of a dish or of a restaurant: one line of text, not empty, at most
/// [`NAME_MAX_BYTES`] bytes, with no control character.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MealName(String);

impl MealName {
    /// Makes a name from the text of a receipt. Runs of white space become one space.
    ///
    /// # Errors
    ///
    /// - [`NameError::Empty`] when nothing is left after the spaces are cut.
    /// - [`NameError::TooLong`] when the text is longer than the limit.
    /// - [`NameError::Control`] when the text has a control character.
    pub fn parse(raw: &str) -> Result<Self, NameError> {
        let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return Err(NameError::Empty);
        }
        if text.len() > NAME_MAX_BYTES {
            return Err(NameError::TooLong);
        }
        if text.chars().any(char::is_control) {
            return Err(NameError::Control);
        }
        Ok(Self(text))
    }

    /// The name as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether the shops of a platform are of many kinds, so that the user says for each shop
/// whether it sells food before a receipt of it is stored (ADR 0026). Square is a payment
/// system of any shop: a café, a book shop, the office of a doctor.
pub fn asks_which_shops_sell_food(platform: Platform) -> bool {
    match platform {
        Platform::Square => true,
        Platform::Freshdirect
        | Platform::Seamless
        | Platform::Grubhub
        | Platform::Toast
        | Platform::Clover
        | Platform::Doordash
        | Platform::Weee => false,
    }
}

/// One dish of an order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dish {
    /// The place of the dish on the receipt, from 1.
    pub line_no: u32,
    /// The name of the dish, without its options.
    pub name: MealName,
    /// What the receipt prints after the name: the options that were chosen. `None` when the
    /// dish has none.
    pub detail: Option<String>,
    /// How many were ordered.
    pub quantity: Quantity,
    /// What the receipt charges for the line: the dish with its options, for the quantity.
    pub price: Money,
}

/// What a parser read from the receipt of a restaurant order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MealReceipt {
    /// The number that the platform gives the order; `None` when the receipt prints none
    /// that the parser knows.
    pub order_ref: Option<String>,
    /// The restaurant.
    pub restaurant: MealName,
    /// The day of the order as the receipt prints it; `None` when the receipt prints no day
    /// that the parser knows. The day of the mail is used then.
    pub ordered_on: Option<Date>,
    /// The dishes, in the order of the receipt. Never empty.
    pub dishes: Vec<Dish>,
    /// The sum of the dishes as the receipt prints it.
    pub subtotal: Money,
    /// The amount that was paid; `None` when the parser found none.
    pub total: Option<Money>,
    /// How many rows had the form of a dish and could not be read.
    pub unread_rows: usize,
}

impl MealReceipt {
    /// Whether the prices of the dishes sum to the subtotal of the receipt. When they do,
    /// each dish of the receipt was read with its price.
    ///
    /// # Errors
    ///
    /// - [`MoneyError::Overflow`] when the sum is outside the range of an amount.
    /// - [`MoneyError::CurrencyMismatch`] when a price is not in the currency of the subtotal.
    pub fn dishes_sum_to_subtotal(&self) -> Result<bool, MoneyError> {
        let zero = Money::zero(self.subtotal.currency());
        let sum = self
            .dishes
            .iter()
            .try_fold(zero, |sum, dish| sum.checked_add(dish.price))?;
        Ok(sum.checked_cmp(self.subtotal)? == std::cmp::Ordering::Equal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_line_of_text_within_the_limit() {
        assert_eq!(
            MealName::parse("  Pad   Thai\n(spicy) ").unwrap().as_str(),
            "Pad Thai (spicy)"
        );
        assert_eq!(MealName::parse(" \t "), Err(NameError::Empty));
        assert_eq!(
            MealName::parse("Pad\u{1b}[2J Thai"),
            Err(NameError::Control)
        );
        let at_the_limit = "a".repeat(NAME_MAX_BYTES);
        assert!(MealName::parse(&at_the_limit).is_ok());
        assert!(MealName::parse(&"a".repeat(NAME_MAX_BYTES - 1)).is_ok());
        assert_eq!(
            MealName::parse(&"a".repeat(NAME_MAX_BYTES + 1)),
            Err(NameError::TooLong)
        );
    }

    fn receipt(prices: &[&str], subtotal: &str) -> MealReceipt {
        MealReceipt {
            order_ref: None,
            restaurant: MealName::parse("Thai Place").unwrap(),
            ordered_on: None,
            dishes: (1..)
                .zip(prices)
                .map(|(line_no, price)| Dish {
                    line_no,
                    name: MealName::parse("Pad Thai").unwrap(),
                    detail: None,
                    quantity: Quantity::parse("1").unwrap(),
                    price: Money::parse(price).unwrap(),
                })
                .collect(),
            subtotal: Money::parse(subtotal).unwrap(),
            total: None,
            unread_rows: 0,
        }
    }

    #[test]
    fn only_the_shops_of_square_need_a_choice() {
        for platform in Platform::ALL {
            assert_eq!(
                asks_which_shops_sell_food(*platform),
                *platform == Platform::Square,
                "{platform}"
            );
        }
    }

    #[test]
    fn the_dishes_sum_to_the_subtotal_to_the_cent() {
        assert_eq!(
            receipt(&["12.50", "9.00"], "21.50").dishes_sum_to_subtotal(),
            Ok(true)
        );
        assert_eq!(
            receipt(&["12.50", "9.00"], "21.51").dishes_sum_to_subtotal(),
            Ok(false)
        );
        assert_eq!(
            receipt(&["12.50", "9.00"], "21.49").dishes_sum_to_subtotal(),
            Ok(false)
        );
        assert_eq!(
            receipt(&["99999999.99", "0.01"], "1.00").dishes_sum_to_subtotal(),
            Err(MoneyError::Overflow)
        );
    }
}
