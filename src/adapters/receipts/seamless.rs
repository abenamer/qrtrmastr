//! The receipt of a Seamless order, and of a Grubhub order, which has the same form (ADR
//! 0024). The parser reads the lines of the page (`page_lines`): the restaurant, the day,
//! each dish with its price, and the subtotal of the dishes.
//!
//! The form was read from masked outlines of the mail of 2021 to 2026 and not from a mail, so
//! a rule names the place and the shape of a line, and names a label only where the label is
//! a word that the outline keeps:
//!
//! ```text
//! (the name of the restaurant)
//! Total: $41.47
//! (a label): Mar 3, 2026 6:15:00pm
//! Order (a word): #12345678-1234567 ...
//! 1 | Pad Thai | $14.50
//! 2 | Spring Rolls • Peanut sauce | $13.00
//! Items subtotal | $27.50
//! ```

use std::sync::LazyLock;

use jiff::civil::Date;
use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};

use super::outline::page_lines;
use crate::application::ports::{MealAttempt, MealParsing, ParserTag};
use crate::domain::meal::{Dish, MealName, MealReceipt};
use crate::domain::money::{Money, Quantity};
use crate::domain::pattern::fixed;
use crate::domain::states::Platform;

/// The name of this parser, as `parse_attempts.parser_name` and
/// `restaurant_orders.parser_name` store it.
pub const NAME: &str = "seamless_receipt";
/// The version of the rules of this parser.
pub const VERSION: i32 = 2;

const TAG: ParserTag = ParserTag {
    name: NAME,
    version: VERSION,
};

/// An amount in dollars.
static AMOUNT: LazyLock<Regex> = LazyLock::new(|| fixed(r"\$\s*([\d,]+\.\d{2})"));
/// The count of a dish: the first cell of a dish row.
static COUNT: LazyLock<Regex> = LazyLock::new(|| fixed(r"^\d{1,3}$"));
/// A day as the receipt prints it: `Mar 3, 2026`.
static DAY: LazyLock<Regex> = LazyLock::new(|| fixed(r"\b([A-Z][a-z]{2}) (\d{1,2}), (\d{4})\b"));
/// The number of the order: two groups of digits after a number sign.
static ORDER_REF: LazyLock<Regex> = LazyLock::new(|| fixed(r"#\s*(\d{4,12}-\d{4,12})\b"));

/// The first amount of a text.
fn first_amount(text: &str) -> Option<Money> {
    let found = AMOUNT.find(text)?;
    Money::parse(found.as_str()).ok()
}

fn day(text: &str) -> Option<Date> {
    let found = DAY.find(text)?;
    Date::strptime("%b %d, %Y", found.as_str()).ok()
}

fn starts_with_word(text: &str, word: &str) -> bool {
    text.get(..word.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(word))
}

/// The words before the name of the restaurant in the mail that confirms an order: `Your
/// delivery order from <b>Thai Place</b> is being prepared.`
const BEFORE_THE_NAME: &str = "order from";

/// The restaurant of a confirmation mail: the text of the first bold element that stands
/// directly after the words `order from`. The name is found by the markup and not by the
/// words after it, which differ between a delivery and a pickup.
fn named_after_order_from(html: &str) -> Option<MealName> {
    #[expect(
        clippy::expect_used,
        reason = "the selector is a constant of the source; an invalid one is a bug, found by the first test that uses it"
    )]
    let bold = Selector::parse("b, strong").expect("a selector written in the source is valid");
    let document = Html::parse_document(html);
    document.select(&bold).find_map(|element: ElementRef<'_>| {
        let Node::Text(before) = element.prev_sibling()?.value() else {
            return None;
        };
        let before = before.trim_end();
        let start = before.len().checked_sub(BEFORE_THE_NAME.len())?;
        if !before.get(start..)?.eq_ignore_ascii_case(BEFORE_THE_NAME) {
            return None;
        }
        // The words stand alone: `reorder from` is not `order from`.
        if before
            .get(..start)?
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
        {
            return None;
        }
        let name: String = element.text().collect::<Vec<_>>().join(" ");
        // A line with an amount or a day is no name, as for the line before the total.
        if AMOUNT.is_match(&name) || DAY.is_match(&name) {
            return None;
        }
        MealName::parse(&name).ok()
    })
}

/// A dish row: a count, a name, and a cell with one amount or more.
fn dish(cells: &[String], line_no: u32) -> Option<Result<Dish, ()>> {
    let [count, name, price] = cells else {
        return None;
    };
    if !COUNT.is_match(count.trim()) || !AMOUNT.is_match(price) {
        return None;
    }
    let read = || {
        // The options of a dish follow its name after a bullet.
        let (name, detail) = match name.split_once('\u{2022}') {
            Some((name, detail)) => (name, Some(detail)),
            None => (name.as_str(), None),
        };
        Some(Dish {
            line_no,
            name: MealName::parse(name).ok()?,
            detail: detail
                .and_then(|text| MealName::parse(text).ok())
                .map(|text| text.as_str().to_owned()),
            quantity: Quantity::parse(count).ok()?,
            // The price cell of a dish with options prints the price of the line, which holds
            // the options, and then the price of each option again. The first amount is the
            // price of the line: on the receipts of 2021 to 2026 the first amounts sum to the
            // subtotal, and the sums of all amounts do not (ADR 0024).
            price: first_amount(price)?,
        })
    };
    Some(read().ok_or(()))
}

/// Reads the page of a Seamless receipt.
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
    let labelled = |label: &str| {
        lines.iter().find_map(|cells| match cells.as_slice() {
            [first, amount] if first.eq_ignore_ascii_case(label) => first_amount(amount),
            _ => None,
        })
    };
    // The line of the subtotal of the dishes says that the page is a receipt of this form.
    let Some(subtotal) = labelled("Items subtotal") else {
        return MealAttempt::Unsupported;
    };
    let failed = |error: &str| MealAttempt::Failed {
        parser: TAG,
        error: error.to_owned(),
    };

    let mut dishes = Vec::new();
    let mut unread_rows = 0_usize;
    for cells in &lines {
        let line_no = u32::try_from(dishes.len())
            .unwrap_or(u32::MAX)
            .saturating_add(1);
        match dish(cells, line_no) {
            Some(Ok(dish)) => dishes.push(dish),
            Some(Err(())) => unread_rows = unread_rows.saturating_add(1),
            None => {}
        }
    }
    if dishes.is_empty() {
        return failed("no dish row");
    }

    // The restaurant is the line before the first line of the total, at the top of the page.
    let total_line = lines
        .iter()
        .position(|cells| matches!(cells.as_slice(), [only] if starts_with_word(only, "Total:")));
    let restaurant = total_line
        .and_then(|at| at.checked_sub(1))
        .and_then(|before| lines.get(before))
        .and_then(|cells| match cells.as_slice() {
            // A line with an amount or a day is a line of the order and no name: the rule
            // refuses it, so a receipt of another form fails and stores no such line.
            [only] if !AMOUNT.is_match(only) && !DAY.is_match(only) => MealName::parse(only).ok(),
            _ => None,
        });
    // The mail that confirms an order has no such line: it names the restaurant in bold
    // after the words `order from`.
    let Some(restaurant) = restaurant.or_else(|| named_after_order_from(html)) else {
        return failed("no restaurant name");
    };
    let total = total_line
        .and_then(|at| lines.get(at))
        .and_then(|cells| cells.first())
        .and_then(|cell| first_amount(cell));

    let texts = || lines.iter().flatten();
    MealAttempt::Parsed {
        parser: TAG,
        receipt: Box::new(MealReceipt {
            order_ref: texts().find_map(|text| {
                ORDER_REF
                    .captures(text)
                    .and_then(|caps| caps.get(1))
                    .map(|found| found.as_str().to_owned())
            }),
            restaurant,
            ordered_on: texts().find_map(|text| day(text)),
            dishes,
            subtotal,
            total,
            unread_rows,
        }),
    }
}

/// The parsers of restaurant receipts, behind the [`MealParsing`] port: one for Seamless and
/// Grubhub, one for Toast and one for Square. Clover and DoorDash have none.
#[derive(Debug, Default, Clone, Copy)]
pub struct MealParsers;

impl MealParsing for MealParsers {
    fn parse(&self, platform: Platform, html: &str) -> MealAttempt {
        match platform {
            Platform::Seamless | Platform::Grubhub => parse_page(html),
            Platform::Toast => super::toast::parse_page(html),
            // Many shops that use Square sell no food: the parse step asks the choice of
            // the user for the shop before it stores a receipt (ADR 0026).
            Platform::Square => super::square::parse_page(html),
            // A Clover receipt names the shop and the total and no item (ADR 0025).
            Platform::Freshdirect | Platform::Clover | Platform::Doordash | Platform::Weee => {
                MealAttempt::Unsupported
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up receipt in the form of the outlines.
    fn page(dishes: &str) -> String {
        format!(
            "<html><head><title>Receipt</title></head><body>\
             <div>ASAP 6:15 PM - 6:45 PM to 12 Example St, Sampletown, NY</div>\
             <div>Thanks for your order</div>\
             <div>Thai Example Kitchen</div>\
             <div>Total: $41.47</div>\
             <div>Ordered: Mar 3, 2026 6:15:00pm</div>\
             <div>Order number: #12345678-1234567</div>\
             <table>{dishes}</table>\
             <table><tr><td>Items subtotal</td><td>$27.50</td></tr>\
             <tr><td>Delivery fee</td><td>$3.99</td></tr>\
             <tr><td>Sales tax</td><td>$2.44</td></tr>\
             <tr><td>Tip</td><td>$7.54</td></tr>\
             <tr><td>Total charged</td><td>$41.47</td></tr></table>\
             <div>Payment Method Example Card - 4242</div></body></html>"
        )
    }

    const TWO_DISHES: &str = "<tr><td>1</td><td>Pad Thai</td><td>$14.50</td></tr>\
        <tr><td>2</td><td>Spring Rolls \u{2022} Peanut sauce</td><td>$13.00</td></tr>";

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
    fn a_receipt_gives_the_restaurant_the_day_and_each_dish_with_its_price() {
        let receipt = parsed(&page(TWO_DISHES));
        assert_eq!(receipt.restaurant.as_str(), "Thai Example Kitchen");
        assert_eq!(receipt.ordered_on, Some(jiff::civil::date(2026, 3, 3)));
        assert_eq!(receipt.order_ref.as_deref(), Some("12345678-1234567"));
        assert_eq!(receipt.subtotal, Money::parse("27.50").unwrap());
        assert_eq!(receipt.total, Some(Money::parse("41.47").unwrap()));
        assert_eq!(receipt.unread_rows, 0);
        let dishes: Vec<_> = receipt
            .dishes
            .iter()
            .map(|d| {
                (
                    d.line_no,
                    d.name.as_str(),
                    d.detail.as_deref(),
                    d.quantity.as_decimal().to_string(),
                    d.price.as_decimal().to_string(),
                )
            })
            .collect();
        assert_eq!(
            dishes,
            [
                (1, "Pad Thai", None, "1".to_owned(), "14.50".to_owned()),
                (
                    2,
                    "Spring Rolls",
                    Some("Peanut sauce"),
                    "2".to_owned(),
                    "13.00".to_owned()
                ),
            ]
        );
        assert_eq!(receipt.dishes_sum_to_subtotal(), Ok(true));
    }

    #[test]
    fn the_price_of_a_dish_with_options_is_the_first_amount_of_its_price_cell() {
        let row = "<tr><td>1</td><td>Burger \u{2022} Cheese $1.50 \u{2022} Bacon $2.00</td>\
                   <td>$15.50 $1.50 $2.00</td></tr>";
        let receipt = parsed(&page(row));
        let dish = &receipt.dishes[0];
        assert_eq!(dish.name.as_str(), "Burger");
        assert_eq!(
            dish.detail.as_deref(),
            Some("Cheese $1.50 \u{2022} Bacon $2.00")
        );
        assert_eq!(dish.price, Money::parse("15.50").unwrap());
    }

    #[test]
    fn a_row_in_the_form_of_a_dish_that_cannot_be_read_is_counted() {
        // A count of zero is no quantity. The other dish is read, and the sum shows the gap.
        let rows = format!("{TWO_DISHES}<tr><td>0</td><td>Tea</td><td>$3.00</td></tr>");
        let receipt = parsed(&page(&rows));
        assert_eq!(receipt.dishes.len(), 2);
        assert_eq!(receipt.unread_rows, 1);
        // The control: a row that has not the form of a dish is not counted.
        let rows = format!("{TWO_DISHES}<tr><td>Note</td><td>No onions</td><td>please</td></tr>");
        assert_eq!(parsed(&page(&rows)).unread_rows, 0);
    }

    #[test]
    fn a_page_without_the_subtotal_of_the_dishes_is_not_of_this_form() {
        assert_eq!(
            parse_page("<p>Your order is on its way</p>"),
            MealAttempt::Unsupported
        );
        assert_eq!(parse_page(""), MealAttempt::Unsupported);
        let no_label = page(TWO_DISHES).replace("Items subtotal", "Dishes");
        assert_eq!(parse_page(&no_label), MealAttempt::Unsupported);
    }

    #[test]
    fn a_receipt_without_a_dish_or_without_a_restaurant_fails_with_the_reason() {
        let error = |html: &str| match parse_page(html) {
            MealAttempt::Failed { parser, error } => {
                assert_eq!(parser, TAG);
                error
            }
            other @ (MealAttempt::Unsupported | MealAttempt::Parsed { .. }) => panic!("{other:?}"),
        };
        assert_eq!(error(&page("")), "no dish row");
        let no_total_line = page(TWO_DISHES).replace("<div>Total: $41.47</div>", "");
        assert_eq!(error(&no_total_line), "no restaurant name");
        // The line before the total is a line of the order, with a day or with an amount.
        let a_day = page(TWO_DISHES).replace(
            "<div>Thai Example Kitchen</div>",
            "<div>Delivered Mar 3, 2026</div>",
        );
        assert_eq!(error(&a_day), "no restaurant name");
        let an_amount =
            page(TWO_DISHES).replace("<div>Thai Example Kitchen</div>", "<div>Credit $5.00</div>");
        assert_eq!(error(&an_amount), "no restaurant name");
        // The total line is the first line of the page: no line is before it.
        let total_first = "<div>Total: $5.00</div><table><tr><td>1</td><td>Tea</td><td>$5.00</td></tr>\
            <tr><td>Items subtotal</td><td>$5.00</td></tr></table>";
        assert_eq!(error(total_first), "no restaurant name");
    }

    /// A made-up mail that confirms an order, in the form of the outlines of 2016 to 2021.
    fn confirmation(sentence: &str) -> String {
        format!(
            "<html><body><table><tr><td><span><b>Hello Pat,</b></span><div>&nbsp;</div>\
             <span>{sentence}</span></td></tr></table>\
             <div>Order details</div>\
             <table><tr><td>Example Card - 4242</td><td>$20.00</td></tr></table>\
             <div>Order placed Mar 3, 2020 6:15:00pm #12345678-1234567</div>\
             <table><tr><td>1</td><td>Pad Thai</td><td>$14.50</td></tr>\
             <tr><td>Items subtotal</td><td>$14.50</td></tr>\
             <tr><td>Tip</td><td>$3.00</td></tr></table></body></html>"
        )
    }

    #[test]
    fn a_confirmation_names_the_restaurant_in_bold_after_the_words_order_from() {
        let delivery = "Your delivery order from <b>Thai Example Kitchen</b> is being prepared. \
                        Your food should arrive between <b>6:45pm \u{2013} 6:55pm.</b>";
        let receipt = parsed(&confirmation(delivery));
        assert_eq!(receipt.restaurant.as_str(), "Thai Example Kitchen");
        assert_eq!(receipt.ordered_on, Some(jiff::civil::date(2020, 3, 3)));
        assert_eq!(receipt.order_ref.as_deref(), Some("12345678-1234567"));
        assert_eq!(receipt.dishes.len(), 1);
        assert_eq!(receipt.dishes_sum_to_subtotal(), Ok(true));
        // A pickup, with other words after the name and more spaces before it.
        let pickup = "Your    pickup   order from <b>Example Wings &amp; Grub</b>  is ready soon.";
        assert_eq!(
            parsed(&confirmation(pickup)).restaurant.as_str(),
            "Example Wings & Grub"
        );
        // The controls: a bold text that is not after the words is no name, and so is a
        // bold amount or day after them.
        for sentence in [
            "Your order is being prepared by <b>Thai Example Kitchen</b>.",
            "Your order from the kitchen <b>Thai Example Kitchen</b> is here.",
            "Your reorder from <b>Thai Example Kitchen</b> is here.",
            "Your order from <b>$14.50</b> is here.",
            "Your order from <b>Mar 3, 2020</b> is here.",
            "Your order from Thai Example Kitchen is being prepared.",
        ] {
            assert_eq!(
                parse_page(&confirmation(sentence)),
                MealAttempt::Failed {
                    parser: TAG,
                    error: "no restaurant name".to_owned()
                },
                "{sentence}"
            );
        }
    }

    #[test]
    fn a_receipt_without_a_day_or_a_number_has_none() {
        let html = page(TWO_DISHES)
            .replace("Mar 3, 2026", "soon")
            .replace("#12345678-1234567", "pending");
        let receipt = parsed(&html);
        assert_eq!(receipt.ordered_on, None);
        assert_eq!(receipt.order_ref, None);
        // A day that the calendar does not have is no day.
        let html = page(TWO_DISHES).replace("Mar 3, 2026", "Feb 30, 2026");
        assert_eq!(parsed(&html).ordered_on, None);
    }

    #[test]
    fn a_seamless_page_is_read_by_the_parser_of_seamless_and_grubhub_only() {
        let html = page(TWO_DISHES);
        for platform in [Platform::Seamless, Platform::Grubhub] {
            assert!(matches!(
                MealParsers.parse(platform, &html),
                MealAttempt::Parsed { .. }
            ));
        }
        for platform in Platform::ALL
            .iter()
            .copied()
            .filter(|p| !matches!(p, Platform::Seamless | Platform::Grubhub))
        {
            assert_eq!(MealParsers.parse(platform, &html), MealAttempt::Unsupported);
        }
    }

    #[test]
    fn every_group_that_the_code_reads_takes_part_in_every_match() {
        assert_eq!(
            ORDER_REF.static_captures_len(),
            Some(ORDER_REF.captures_len())
        );
    }
}
