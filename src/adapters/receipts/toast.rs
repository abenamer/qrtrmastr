//! The receipt of a restaurant that uses Toast (ADR 0025). The parser reads the lines of the
//! page (`page_lines`): the restaurant, the day, each dish with its price, and the subtotal.
//!
//! The form was read from masked outlines of the mail of 2019 to 2026 and not from a mail:
//!
//! ```text
//! (the restaurant and its address, in one line that ends with a state and a ZIP code)
//! (a label): | 3/14/26 7:05 PM
//! 2 Chicken Sandwich | $28.00
//! Extra cheese | $1.50              a priced option of the dish before it
//! No onions                         an option without a price
//! Subtotal | $29.50
//! ```

use std::sync::LazyLock;

use jiff::civil::Date;
use regex::Regex;

use super::outline::page_lines;
use crate::application::ports::{MealAttempt, ParserTag};
use crate::domain::meal::{Dish, MealName, MealReceipt};
use crate::domain::money::{Money, Quantity};
use crate::domain::pattern::fixed;

/// The name of this parser, as `parse_attempts.parser_name` and
/// `restaurant_orders.parser_name` store it.
pub const NAME: &str = "toast_receipt";
/// The version of the rules of this parser.
pub const VERSION: i32 = 1;

const TAG: ParserTag = ParserTag {
    name: NAME,
    version: VERSION,
};

/// The longest name of a restaurant that the head of a receipt gives, in bytes. A longer text
/// before the address is a sentence and no name.
const RESTAURANT_MAX_BYTES: usize = 100;

/// The longest name or option of the menu that a row gives, in bytes.
const PLAIN_MAX_BYTES: usize = 80;

/// A cell that is one amount and nothing else.
static AMOUNT_CELL: LazyLock<Regex> = LazyLock::new(|| fixed(r"^\(?-?\$\s*[\d,]+\.\d{2}\)?$"));
/// The first cell of a dish row: a count, a space, and the name.
static DISH: LazyLock<Regex> = LazyLock::new(|| fixed(r"^(\d{1,3}) (\S.*)$"));
/// The day and the time of the order: `3/14/26 7:05 PM`.
static WHEN: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^(\d{1,2})/(\d{1,2})/(\d{2}|\d{4}) \d{1,2}:\d{2} ?[AP]M$"));
/// An address in the United States: a state and a ZIP code. A phone number and a web
/// address can follow it in the line.
static STATE_AND_ZIP: LazyLock<Regex> = LazyLock::new(|| fixed(r", [A-Z]{2} \d{5}\b"));
/// Where the street address starts in the line of the restaurant: the first number.
static FIRST_NUMBER: LazyLock<Regex> = LazyLock::new(|| fixed(r"\s\d"));

fn amount(cell: &str) -> Option<Money> {
    AMOUNT_CELL
        .is_match(cell)
        .then(|| Money::parse(cell).ok())
        .flatten()
}

/// The day of a cell `3/14/26 7:05 PM`. A year of two digits is of this century.
fn day(cell: &str) -> Option<Date> {
    let caps = WHEN.captures(cell)?;
    let month: i8 = caps.get(1)?.as_str().parse().ok()?;
    let day: i8 = caps.get(2)?.as_str().parse().ok()?;
    let year: i16 = caps.get(3)?.as_str().parse().ok()?;
    let year = if year < 100 {
        year.checked_add(2000)?
    } else {
        year
    };
    Date::new(year, month, day).ok()
}

/// Whether a text below or beside a dish has the form of a name or an option of the menu. A
/// receipt can print other lines there: who served, who the order is for, a note, an
/// address. A text with a colon, an at sign, four digits one after another or a state and a
/// ZIP code, or a text longer than [`PLAIN_MAX_BYTES`], is none of the menu. It is not
/// stored, and the receipt counts it as a row that was not read.
fn is_plain(text: &str) -> bool {
    let four_digits = text
        .split(|c: char| !c.is_numeric())
        .any(|run| run.chars().count() >= 4);
    text.len() <= PLAIN_MAX_BYTES
        && !text.contains(':')
        && !text.contains('@')
        && !four_digits
        && !STATE_AND_ZIP.is_match(text)
}

/// The restaurant: the text before the street address in the head of the receipt. The head
/// is the lines of one text before the first row of two cells; the line is the first of
/// them that holds a state and a ZIP code.
///
/// The rule refuses what it cannot tell from a name: a line that starts with a number (an
/// address with no name), a line with no street number before the state, and a text with an
/// amount, a colon, an exclamation mark or a row of dashes, or longer than
/// [`RESTAURANT_MAX_BYTES`]. A line of a person, `Pat Example 12 Main St ...`, has the form
/// of a restaurant, and the rule cannot tell the two apart: it reads the head only, where
/// the restaurant stands.
fn restaurant(lines: &[Vec<String>]) -> Option<MealName> {
    let line = lines
        .iter()
        .take_while(|cells| cells.len() == 1)
        .flatten()
        .find(|only| STATE_AND_ZIP.is_match(only))?;
    // A line that starts with a number is an address with no name before it.
    if line.starts_with(|c: char| c.is_numeric()) {
        return None;
    }
    let street = FIRST_NUMBER.find(line)?.start();
    // The first number is the street number, before the state: `Sampletown, NY 10001` has
    // no street, and its first number is the ZIP code.
    if street >= STATE_AND_ZIP.find(line)?.start() {
        return None;
    }
    let name = line.get(..street)?;
    let refused = name.len() > RESTAURANT_MAX_BYTES
        || name.contains("--")
        || name.contains(['$', ':', '!', '@']);
    if refused {
        return None;
    }
    MealName::parse(name).ok()
}

/// A dish while its rows are read: the options and their prices go to the dish before them.
struct Open {
    name: MealName,
    quantity: Quantity,
    price: Money,
    options: Vec<String>,
}

fn close(open: Open, dishes: &mut Vec<Dish>) {
    let line_no = u32::try_from(dishes.len())
        .unwrap_or(u32::MAX)
        .saturating_add(1);
    let detail = (!open.options.is_empty())
        .then(|| MealName::parse(&open.options.join("; ")).ok())
        .flatten()
        .map(|text| text.as_str().to_owned());
    dishes.push(Dish {
        line_no,
        name: open.name,
        detail,
        quantity: open.quantity,
        price: open.price,
    });
}

/// Reads the page of a Toast receipt.
pub fn parse_page(html: &str) -> MealAttempt {
    let lines: Vec<Vec<String>> = page_lines(html)
        .into_iter()
        .map(|cells| {
            cells
                .iter()
                .map(|cell| cell.split_whitespace().collect::<Vec<_>>().join(" "))
                .collect()
        })
        .collect();
    let row_of = |label: &str| {
        lines.iter().position(|cells| {
            matches!(cells.as_slice(), [first, second]
                if first.eq_ignore_ascii_case(label) && amount(second).is_some())
        })
    };
    let amount_of = |row: Option<usize>| {
        row.and_then(|at| lines.get(at))
            .and_then(|cells| cells.get(1))
            .and_then(|cell| amount(cell))
    };
    // The row of the subtotal says that the page is a receipt of this form.
    let subtotal_row = row_of("Subtotal");
    let Some(subtotal) = amount_of(subtotal_row) else {
        return MealAttempt::Unsupported;
    };
    let failed = |error: &str| MealAttempt::Failed {
        parser: TAG,
        error: error.to_owned(),
    };

    let mut dishes = Vec::new();
    let mut unread_rows = 0_usize;
    let mut open: Option<Open> = None;
    let before_the_subtotal = || lines.iter().take(subtotal_row.unwrap_or(0));
    // A restaurant prints a count before each dish, or before none. With counts, a priced
    // row without a count is an option of the dish before it. Without counts, each priced
    // row is one dish.
    let counted = before_the_subtotal().any(|cells| {
        matches!(cells.as_slice(), [first, second]
            if DISH.is_match(first) && amount(second).is_some())
    });
    for cells in before_the_subtotal() {
        match cells.as_slice() {
            [first, second] => {
                let Some(price) = amount(second) else {
                    continue;
                };
                let dish_row = if counted {
                    DISH.captures(first).and_then(|caps| {
                        caps.get(1)
                            .zip(caps.get(2))
                            .map(|(count, name)| (count.as_str(), name.as_str()))
                    })
                } else {
                    Some(("1", first.as_str()))
                };
                if let Some((count, name)) = dish_row {
                    if let Some(done) = open.take() {
                        close(done, &mut dishes);
                    }
                    // A dish has a price of zero or more and a name of the menu.
                    let read = Some((count, name))
                        .filter(|(_, name)| is_plain(name) && !price.is_negative())
                        .and_then(|(count, name)| {
                            Some(Open {
                                name: MealName::parse(name).ok()?,
                                quantity: Quantity::parse(count).ok()?,
                                price,
                                options: Vec::new(),
                            })
                        });
                    match read {
                        Some(dish) => open = Some(dish),
                        None => unread_rows = unread_rows.saturating_add(1),
                    }
                } else if let Some(dish) = open.as_mut() {
                    // A priced option: its price is a part of the price of the dish.
                    match dish.price.checked_add(price) {
                        Ok(sum) if is_plain(first) && !price.is_negative() => {
                            dish.price = sum;
                            dish.options.push(first.clone());
                        }
                        Ok(_) | Err(_) => unread_rows = unread_rows.saturating_add(1),
                    }
                }
            }
            [only] => {
                if let Some(dish) = open.as_mut() {
                    if is_plain(only) {
                        dish.options.push(only.clone());
                    } else {
                        unread_rows = unread_rows.saturating_add(1);
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(done) = open.take() {
        close(done, &mut dishes);
    }
    if dishes.is_empty() {
        return failed("no dish row");
    }
    let Some(restaurant) = restaurant(&lines) else {
        return failed("no restaurant name");
    };
    // Without counts nothing but the sum says that each priced row is a dish: a receipt
    // whose rows do not sum to its subtotal is not read.
    if !counted {
        let zero = Money::zero(subtotal.currency());
        let sum = dishes
            .iter()
            .try_fold(zero, |sum, dish: &Dish| sum.checked_add(dish.price));
        if sum.ok() != Some(subtotal) {
            return failed("the rows do not sum to the subtotal");
        }
    }

    MealAttempt::Parsed {
        parser: TAG,
        receipt: Box::new(MealReceipt {
            // A receipt of a counter has a check number, which is not one of a kind.
            order_ref: None,
            restaurant,
            ordered_on: lines.iter().find_map(|cells| match cells.as_slice() {
                [_, when] => day(when),
                _ => None,
            }),
            dishes,
            subtotal,
            total: amount_of(row_of("Total")),
            unread_rows,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up receipt in the form of the outlines.
    fn page(head: &str, rows: &str) -> String {
        format!(
            "<html><body><div>Thank you for your order. Here is a receipt for your records.</div>\
             <div>{head}</div><div>Server: Sam E</div>\
             <table><tr><td>Check #12</td><td>Table 4</td></tr>\
             <tr><td>Ordered:</td><td>3/14/26 7:05 PM</td></tr></table>\
             <table>{rows}<tr><td>Subtotal</td><td>$29.50</td></tr>\
             <tr><td>Tax</td><td>$2.62</td></tr><tr><td>Tip</td><td>$6.00</td></tr>\
             <tr><td>Total</td><td>$38.12</td></tr></table>\
             <table><tr><td>Input Type</td><td>C (EMV Chip Read)</td></tr></table></body></html>"
        )
    }

    const HEAD: &str = "Example Chicken Shack 12 Sample Ave Sampletown, NY 10001";
    const ROWS: &str = "<tr><td>2 Chicken Sandwich</td><td>$28.00</td></tr>\
        <tr><td>Extra cheese</td><td>$1.50</td></tr><tr><td>No onions</td></tr>";

    fn parsed(html: &str) -> MealReceipt {
        match parse_page(html) {
            MealAttempt::Parsed { parser, receipt } => {
                assert_eq!(parser, TAG);
                *receipt
            }
            MealAttempt::Failed { error, .. } => panic!("failed: {error}"),
            MealAttempt::Unsupported => panic!("unsupported"),
        }
    }

    #[test]
    fn a_receipt_gives_the_restaurant_the_day_and_each_dish_with_its_options() {
        let receipt = parsed(&page(HEAD, ROWS));
        assert_eq!(receipt.restaurant.as_str(), "Example Chicken Shack");
        assert_eq!(receipt.ordered_on, Some(jiff::civil::date(2026, 3, 14)));
        assert_eq!(receipt.order_ref, None);
        assert_eq!(receipt.subtotal, Money::parse("29.50").unwrap());
        assert_eq!(receipt.total, Some(Money::parse("38.12").unwrap()));
        assert_eq!(receipt.dishes.len(), 1);
        let dish = &receipt.dishes[0];
        assert_eq!(dish.name.as_str(), "Chicken Sandwich");
        assert_eq!(dish.quantity, Quantity::parse("2").unwrap());
        // The priced option is in the price of the dish, and both options are its detail.
        assert_eq!(dish.price, Money::parse("29.50").unwrap());
        assert_eq!(dish.detail.as_deref(), Some("Extra cheese; No onions"));
        assert_eq!(receipt.dishes_sum_to_subtotal(), Ok(true));
        assert_eq!(receipt.unread_rows, 0);
        // The server of the restaurant is a person: the name is in no field. Here the line
        // is in the head; the next test has it below a dish.
        let all = format!("{receipt:?}");
        assert!(!all.contains("Sam E"), "{all}");
    }

    #[test]
    fn two_dishes_are_numbered_and_a_row_before_the_first_dish_is_no_option() {
        let rows = "<tr><td>Service</td><td>$1.00</td></tr>\
            <tr><td>1 Soup</td><td>$9.50</td></tr><tr><td>1 Bread Basket</td><td>$20.00</td></tr>";
        let receipt = parsed(&page(HEAD, rows));
        let dishes: Vec<_> = receipt
            .dishes
            .iter()
            .map(|d| (d.line_no, d.name.as_str(), d.price.as_decimal().to_string()))
            .collect();
        assert_eq!(
            dishes,
            [
                (1, "Soup", "9.50".to_owned()),
                (2, "Bread Basket", "20.00".to_owned())
            ]
        );
        assert_eq!(receipt.dishes_sum_to_subtotal(), Ok(true));
    }

    #[test]
    fn the_restaurant_is_the_text_before_the_street_address() {
        let name = |head: &str| parsed(&page(head, ROWS)).restaurant.as_str().to_owned();
        assert_eq!(
            name("Deli - Park Slope NY 345 Fifth Ave Brooklyn, NY 11215"),
            "Deli - Park Slope NY"
        );
        assert_eq!(name("Cafe 9 Main St Sampletown, NY 10001-1234"), "Cafe");
        // A phone number and a web address after the ZIP code.
        assert_eq!(
            name("Cafe 9 Main St Sampletown, NY 10001 open daily www.cafe.example"),
            "Cafe"
        );
        let error = |head: &str| match parse_page(&page(head, ROWS)) {
            MealAttempt::Failed { error, .. } => error,
            other @ (MealAttempt::Unsupported | MealAttempt::Parsed { .. }) => panic!("{other:?}"),
        };
        // A sentence, a row of dashes or an amount before the address is no name.
        assert_eq!(
            error(
                "Tell us how we are doing for a chance to win a gift card! ---------- 12 Sample Ave Sampletown, NY 10001"
            ),
            "no restaurant name"
        );
        assert_eq!(
            error("Win $100 12 Sample Ave Sampletown, NY 10001"),
            "no restaurant name"
        );
        let long = format!(
            "{} 12 Sample Ave Sampletown, NY 10001",
            "a".repeat(RESTAURANT_MAX_BYTES + 1)
        );
        assert_eq!(error(&long), "no restaurant name");
        let at_the_limit = format!(
            "{} 12 Sample Ave Sampletown, NY 10001",
            "a".repeat(RESTAURANT_MAX_BYTES)
        );
        assert_eq!(name(&at_the_limit).len(), RESTAURANT_MAX_BYTES);
        // A greeting, a label and a person with an at sign are no name; a town with its ZIP
        // code and no street has no name before a street.
        assert_eq!(
            error("Thanks Pat! Cafe 9 Main St Sampletown, NY 10001"),
            "no restaurant name"
        );
        assert_eq!(
            error("Deliver to: Pat 9 Main St Sampletown, NY 10001"),
            "no restaurant name"
        );
        assert_eq!(error("Sampletown, NY 10001"), "no restaurant name");
        // The line of an address below the first row of two cells is not the head.
        let below = page("Example Chicken Shack", ROWS).replace(
            "<table><tr><td>Input Type</td>",
            "<div>Pat Example 12 Main St Sampletown, NY 10001</div><table><tr><td>Input Type</td>",
        );
        assert_eq!(
            parse_page(&below),
            MealAttempt::Failed {
                parser: TAG,
                error: "no restaurant name".to_owned()
            }
        );
        // No line with a state and a ZIP code, and a name that starts with a number.
        assert_eq!(error("Example Chicken Shack"), "no restaurant name");
        assert_eq!(
            error("12 Sample Ave Sampletown, NY 10001"),
            "no restaurant name"
        );
    }

    #[test]
    fn a_receipt_without_counts_has_one_dish_for_each_priced_row() {
        let rows = "<tr><td>B. Dumplings 6P</td><td>$9.50</td></tr>\
            <tr><td>Noodles (EXTRA SPICY)</td><td>$20.00</td></tr><tr><td>No peanuts</td></tr>";
        let receipt = parsed(&page(HEAD, rows));
        let dishes: Vec<_> = receipt
            .dishes
            .iter()
            .map(|d| {
                (
                    d.name.as_str(),
                    d.quantity.as_decimal().to_string(),
                    d.detail.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            dishes,
            [
                ("B. Dumplings 6P", "1".to_owned(), None),
                ("Noodles (EXTRA SPICY)", "1".to_owned(), Some("No peanuts")),
            ]
        );
        assert_eq!(receipt.dishes_sum_to_subtotal(), Ok(true));
    }

    #[test]
    fn a_line_that_is_not_of_the_menu_is_not_stored_and_is_counted() {
        // Below a dish: who served, who the order is for, a note with a number, an address.
        let rows = format!(
            "{ROWS}<tr><td>Server: Sam E</td></tr><tr><td>Guest: Pat Example</td></tr>\
             <tr><td>call 5550100 at the door</td></tr>\
             <tr><td>12 Sample Ave Sampletown, NY 10001</td></tr>\
             <tr><td>pat@mail.example</td></tr>\
             <tr><td>Gift card 12345</td><td>$0.00</td></tr>\
             <tr><td>Promo</td><td>-$1.00</td></tr>"
        );
        let receipt = parsed(&page(HEAD, &rows));
        assert_eq!(receipt.dishes.len(), 1);
        // The control: the two options of the menu are there.
        assert_eq!(
            receipt.dishes[0].detail.as_deref(),
            Some("Extra cheese; No onions")
        );
        assert_eq!(receipt.dishes[0].price, Money::parse("29.50").unwrap());
        assert_eq!(receipt.unread_rows, 7);
        let all = format!("{receipt:?}");
        for text in [
            "Sam",
            "Pat",
            "5550100",
            "Sample Ave",
            "mail.example",
            "12345",
            "Promo",
        ] {
            assert!(!all.contains(text), "{text}: {all}");
        }
        // The limit of the length, at and above it.
        assert!(is_plain(&"a".repeat(PLAIN_MAX_BYTES)));
        assert!(!is_plain(&"a".repeat(PLAIN_MAX_BYTES + 1)));
        assert!(is_plain("Sauce 123") && !is_plain("Sauce 1234"));
    }

    #[test]
    fn a_receipt_without_counts_whose_rows_do_not_sum_to_the_subtotal_is_not_read() {
        // One row is no dish: a card line with an amount. Nothing says which, so the receipt
        // fails and stores nothing.
        let rows = "<tr><td>Dumplings</td><td>$9.50</td></tr>\
            <tr><td>Noodles</td><td>$20.00</td></tr>\
            <tr><td>Example Card</td><td>$38.12</td></tr>";
        assert_eq!(
            parse_page(&page(HEAD, rows)),
            MealAttempt::Failed {
                parser: TAG,
                error: "the rows do not sum to the subtotal".to_owned()
            }
        );
    }

    #[test]
    fn a_page_without_a_subtotal_is_not_of_this_form_and_one_without_a_dish_fails() {
        assert_eq!(
            parse_page("<p>Your table is ready</p>"),
            MealAttempt::Unsupported
        );
        let no_subtotal = page(HEAD, ROWS).replace("Subtotal", "Sum");
        assert_eq!(parse_page(&no_subtotal), MealAttempt::Unsupported);
        assert_eq!(
            parse_page(&page(HEAD, "")),
            MealAttempt::Failed {
                parser: TAG,
                error: "no dish row".to_owned()
            }
        );
    }

    #[test]
    fn a_day_is_read_with_a_year_of_two_or_four_digits_and_a_wrong_day_is_none() {
        assert_eq!(day("3/14/26 7:05 PM"), Some(jiff::civil::date(2026, 3, 14)));
        assert_eq!(
            day("12/1/2019 11:59AM"),
            Some(jiff::civil::date(2019, 12, 1))
        );
        assert_eq!(day("2/30/26 7:05 PM"), None);
        assert_eq!(day("13/1/26 7:05 PM"), None);
        assert_eq!(day("3/14/26"), None);
        let no_day = page(HEAD, ROWS).replace("3/14/26 7:05 PM", "tonight");
        assert_eq!(parsed(&no_day).ordered_on, None);
    }

    #[test]
    fn a_dish_row_that_cannot_be_read_is_counted() {
        let rows = format!("{ROWS}<tr><td>0 Tea</td><td>$3.00</td></tr>");
        let receipt = parsed(&page(HEAD, &rows));
        assert_eq!((receipt.dishes.len(), receipt.unread_rows), (1, 1));
    }

    #[test]
    fn every_group_that_the_code_reads_takes_part_in_every_match() {
        for pattern in [&*DISH, &*WHEN] {
            assert_eq!(pattern.static_captures_len(), Some(pattern.captures_len()));
        }
    }
}
