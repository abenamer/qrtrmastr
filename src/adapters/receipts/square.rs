//! The receipt of a shop that uses Square (ADR 0025). The parser reads the lines of the page
//! (`page_lines`): the shop, the day, and each item with its price.
//!
//! The form was read from masked outlines of the mail of 2023 to 2026 and not from a mail:
//!
//! ```text
//! (two words) $23.45 (a word) Example Bakery (a word) Mar 14 2026 (a word) 9:05 AM.
//! Latte | $5.50
//! Oat milk                          an option of the item before it
//! Croissant × 2 | $9.00
//! Sales Tax (8.875%) | $1.29
//! Tip | $3.00
//! Total | $18.79
//! ```
//!
//! The receipt prints no subtotal, and an item, the tax and the tip are rows of one kind. A
//! row is an item unless its label holds a word of [`NOT_AN_ITEM`]. The subtotal of the items
//! is the total less the rows that are no item, so the check of the items against it is a
//! check against the total that the receipt prints.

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
pub const NAME: &str = "square_receipt";
/// The version of the rules of this parser.
pub const VERSION: i32 = 1;

const TAG: ParserTag = ParserTag {
    name: NAME,
    version: VERSION,
};

/// Words, in small letters, that say that a row with an amount is no item. A label that
/// holds one of them is a part of the total and not a thing that was bought.
pub const NOT_AN_ITEM: &[&str] = &[
    "tax",
    "tip",
    "gratuity",
    "fee",
    "charge",
    "discount",
    "subtotal",
    "total",
    "delivery",
    "donation",
    "credit",
    "refund",
    "rounding",
    "coupon",
    "promo",
    "reward",
    "loyalty",
    "gift card",
];

/// A cell that is one amount and nothing else.
static AMOUNT_CELL: LazyLock<Regex> = LazyLock::new(|| fixed(r"^\(?-?\$\s*[\d,]+\.\d{2}\)?$"));
/// The first sentence of the receipt: an amount, a word, the name of the shop, a word, the
/// day, a word, the time. The words between them are not named: the outline does not show
/// them.
static HEAD: LazyLock<Regex> = LazyLock::new(|| {
    fixed(r"\$\s*[\d,]+\.\d{2} \S+ (\S.*?) \S+ ([A-Z][a-z]{2} \d{1,2},? \d{4}) \S+ \d{1,2}:\d{2}")
});
/// A count after the name of an item: `Croissant × 2` or `Croissant x 2`.
static COUNT_AFTER: LazyLock<Regex> = LazyLock::new(|| fixed(r"^(\S.*) [x\u{d7}] ?(\d{1,3})$"));

fn amount(cell: &str) -> Option<Money> {
    AMOUNT_CELL
        .is_match(cell)
        .then(|| Money::parse(cell).ok())
        .flatten()
}

fn day(text: &str) -> Option<Date> {
    let text = text.replace(',', "");
    Date::strptime("%b %d %Y", &text).ok()
}

fn is_no_item(label: &str) -> bool {
    let label = label.to_lowercase();
    NOT_AN_ITEM.iter().any(|word| label.contains(word))
}

/// The longest option of an item, in bytes. A shop can print a description of the item
/// below it, which is longer.
const OPTION_MAX_BYTES: usize = 120;

/// Whether a line below an item has the form of an option of the item. A receipt can print
/// other lines there. A line with a colon, an at sign or four digits one after another, or a
/// longer line, is not stored.
fn is_an_option(line: &str) -> bool {
    let four_digits = line
        .split(|c: char| !c.is_numeric())
        .any(|run| run.chars().count() >= 4);
    line.len() <= OPTION_MAX_BYTES && !line.contains([':', '@', '$']) && !four_digits
}

/// A line of capital letters between the items is a mark of the shop and no option.
fn is_a_mark(line: &str) -> bool {
    line.chars().any(char::is_alphabetic) && !line.chars().any(char::is_lowercase)
}

/// An item while its lines are read: the options go to the item before them.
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

/// Reads the page of a Square receipt.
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
    // The first sentence and the row of the total say that the page is a receipt of this form.
    let head = lines
        .iter()
        .enumerate()
        .find_map(|(at, cells)| match cells.as_slice() {
            [only] => HEAD.captures(only).map(|caps| (at, caps)),
            _ => None,
        });
    let total_row = lines.iter().position(|cells| {
        matches!(cells.as_slice(), [first, second]
            if first.eq_ignore_ascii_case("Total") && amount(second).is_some())
    });
    let (Some((head_row, head)), Some(total_row)) = (head, total_row) else {
        return MealAttempt::Unsupported;
    };
    let failed = |error: &str| MealAttempt::Failed {
        parser: TAG,
        error: error.to_owned(),
    };
    let Some(total) = lines
        .get(total_row)
        .and_then(|cells| cells.get(1))
        .and_then(|cell| amount(cell))
    else {
        return MealAttempt::Unsupported;
    };

    let mut dishes = Vec::new();
    let mut unread_rows = 0_usize;
    let mut open: Option<Open> = None;
    // The sum of the rows that are no item: the tax, the tip, a discount.
    let mut others = Money::zero(total.currency());
    let mut printed_subtotal: Option<Money> = None;
    let between = lines
        .iter()
        .take(total_row)
        .skip(head_row.saturating_add(1));
    for cells in between {
        match cells.as_slice() {
            [label, price] => {
                let Some(price) = amount(price) else {
                    continue;
                };
                if is_no_item(label) || price.is_negative() {
                    if let Some(done) = open.take() {
                        close(done, &mut dishes);
                    }
                    // The subtotal that the receipt prints is what the items sum to.
                    if label.to_lowercase().contains("subtotal") {
                        printed_subtotal = Some(price);
                        continue;
                    }
                    match others.checked_add(price) {
                        Ok(sum) => others = sum,
                        Err(_) => return failed("the amounts of the receipt cannot be added"),
                    }
                    continue;
                }
                if let Some(done) = open.take() {
                    close(done, &mut dishes);
                }
                let (name, count) = match COUNT_AFTER.captures(label) {
                    Some(caps) => (
                        caps.get(1).map_or(label.as_str(), |m| m.as_str()),
                        caps.get(2).map_or("1", |m| m.as_str()),
                    ),
                    None => (label.as_str(), "1"),
                };
                let read = MealName::parse(name)
                    .ok()
                    .zip(Quantity::parse(count).ok())
                    .map(|(name, quantity)| Open {
                        name,
                        quantity,
                        price,
                        options: Vec::new(),
                    });
                match read {
                    Some(item) => open = Some(item),
                    None => unread_rows = unread_rows.saturating_add(1),
                }
            }
            // A line with an amount in it is a note about the total and no option.
            [only] if is_an_option(only) && !is_a_mark(only) => {
                if let Some(item) = open.as_mut() {
                    item.options.push(only.clone());
                }
            }
            _ => {}
        }
    }
    if let Some(done) = open.take() {
        close(done, &mut dishes);
    }
    if dishes.is_empty() {
        return failed("no item row");
    }
    // Without a printed subtotal, the items sum to the total less the rows that are no item.
    let subtotal = match printed_subtotal {
        Some(subtotal) => subtotal,
        None => match total.checked_sub(others) {
            Ok(subtotal) => subtotal,
            Err(_) => return failed("the amounts of the receipt cannot be added"),
        },
    };
    // A name with an amount in it is more of the sentence than the name.
    let Some(restaurant) = head
        .get(1)
        .filter(|name| !name.as_str().contains('$'))
        .and_then(|name| MealName::parse(name.as_str()).ok())
    else {
        return failed("no name of the shop");
    };

    MealAttempt::Parsed {
        parser: TAG,
        receipt: Box::new(MealReceipt {
            order_ref: None,
            restaurant,
            ordered_on: head.get(2).and_then(|found| day(found.as_str())),
            dishes,
            subtotal,
            total: Some(total),
            unread_rows,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up receipt in the form of the outlines.
    fn page(rows: &str, total: &str) -> String {
        format!(
            "<html><body>\
             <div>Receipt for {total} at Example Bakery on Mar 14 2026 at 9:05 AM.</div>\
             <div>Square automatically sends receipts to the email address you used.</div>\
             <div>Example Bakery</div><div>$ 18 . 79</div>\
             <table>{rows}<tr><td>Tip</td><td>$3.00</td></tr>\
             <tr><td>Total</td><td>{total}</td></tr></table>\
             <div>Example Bakery 12 Sample Ave Sampletown, NY 10001</div>\
             <table><tr><td>Example Card 4242 (Contactless)</td><td>Mar 14 2026 at 9:05 AM #AbCd</td></tr></table>\
             </body></html>"
        )
    }

    const ROWS: &str = "<tr><td>Latte</td><td>$5.50</td></tr><tr><td colspan=2>Oat milk</td></tr>\
        <tr><td colspan=2>FOR HERE</td></tr>\
        <tr><td>Croissant \u{d7} 2</td><td>$9.00</td></tr>\
        <tr><td>Sales Tax (8.875%)</td><td>$1.29</td></tr>";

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
    fn a_receipt_gives_the_shop_the_day_and_each_item_and_no_tax_or_tip_as_an_item() {
        let receipt = parsed(&page(ROWS, "$18.79"));
        assert_eq!(receipt.restaurant.as_str(), "Example Bakery");
        assert_eq!(receipt.ordered_on, Some(jiff::civil::date(2026, 3, 14)));
        assert_eq!(receipt.total, Some(Money::parse("18.79").unwrap()));
        // The subtotal is the total less the tax and the tip.
        assert_eq!(receipt.subtotal, Money::parse("14.50").unwrap());
        let items: Vec<_> = receipt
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
            items,
            [
                (
                    1,
                    "Latte",
                    Some("Oat milk"),
                    "1".to_owned(),
                    "5.50".to_owned()
                ),
                (2, "Croissant", None, "2".to_owned(), "9.00".to_owned()),
            ]
        );
        assert_eq!(receipt.dishes_sum_to_subtotal(), Ok(true));
    }

    #[test]
    fn a_receipt_whose_rows_do_not_sum_to_its_total_does_not_add_up() {
        // The total is one dollar more than the rows: an item is absent.
        let receipt = parsed(&page(ROWS, "$19.79"));
        assert_eq!(receipt.dishes_sum_to_subtotal(), Ok(false));
    }

    #[test]
    fn a_line_below_an_item_that_has_not_the_form_of_an_option_is_not_stored() {
        let rows = "<tr><td>Latte</td><td>$5.50</td></tr><tr><td colspan=2>Oat milk</td></tr>\
            <tr><td colspan=2>Name: Pat Example</td></tr>\
            <tr><td colspan=2>call 5550100</td></tr>\
            <tr><td colspan=2>pat@mail.example</td></tr>\
            <tr><td colspan=2>Rewards balance $2.00</td></tr>\
            <tr><td>Croissant \u{d7} 2</td><td>$9.00</td></tr>\
            <tr><td>Sales Tax (8.875%)</td><td>$1.29</td></tr>";
        let receipt = parsed(&page(rows, "$18.79"));
        // The control: the option of the menu is there.
        assert_eq!(receipt.dishes[0].detail.as_deref(), Some("Oat milk"));
        let all = format!("{receipt:?}");
        for text in ["Pat", "5550100", "mail.example", "Rewards"] {
            assert!(!all.contains(text), "{text}: {all}");
        }
        assert!(is_an_option(&"a".repeat(OPTION_MAX_BYTES)));
        assert!(!is_an_option(&"a".repeat(OPTION_MAX_BYTES + 1)));
        assert!(is_an_option("Size 12oz") && !is_an_option("Code 1234"));
    }

    #[test]
    fn a_printed_subtotal_is_what_the_items_sum_to() {
        let rows = "<tr><td>Latte</td><td>$5.50</td></tr>\
            <tr><td>Purchase Subtotal</td><td>$5.50</td></tr>\
            <tr><td>Sales Tax</td><td>$0.49</td></tr>";
        let receipt = parsed(&page(rows, "$8.99"));
        assert_eq!(receipt.dishes.len(), 1);
        assert_eq!(receipt.subtotal, Money::parse("5.50").unwrap());
        assert_eq!(receipt.dishes_sum_to_subtotal(), Ok(true));
        // The control: the printed subtotal is the measure, not the total.
        let short = rows.replace(
            "<td>$5.50</td></tr><tr><td>Purchase",
            "<td>$5.00</td></tr><tr><td>Purchase",
        );
        assert_eq!(
            parsed(&page(&short, "$8.99")).dishes_sum_to_subtotal(),
            Ok(false)
        );
    }

    #[test]
    fn a_discount_is_no_item_and_lowers_what_the_items_sum_to() {
        let rows = "<tr><td>Latte</td><td>$5.50</td></tr>\
            <tr><td>Morning special</td><td>-$1.00</td></tr>\
            <tr><td>Loyalty Discount</td><td>($0.50)</td></tr>";
        // 5.50 - 1.00 - 0.50 + 3.00 of the tip.
        let receipt = parsed(&page(rows, "$7.00"));
        assert_eq!(receipt.dishes.len(), 1);
        assert_eq!(receipt.subtotal, Money::parse("5.50").unwrap());
        assert_eq!(receipt.dishes_sum_to_subtotal(), Ok(true));
    }

    #[test]
    fn a_label_with_a_word_that_is_no_item_is_no_item() {
        for label in [
            "Service Charge",
            "NYS Sales Tax",
            "Bag Fee",
            "Auto Gratuity (18%)",
        ] {
            assert!(is_no_item(label), "{label}");
        }
        for label in ["Latte", "Taxi Roll", "Chocolate Chip Cookie"] {
            // The control. `Taxi` holds the letters of `tax`: such an item is taken for no
            // item, and the receipt then does not add up, which the report shows.
            assert_eq!(is_no_item(label), label == "Taxi Roll", "{label}");
        }
    }

    #[test]
    fn a_page_without_the_first_sentence_or_the_total_is_not_of_this_form() {
        assert_eq!(
            parse_page("<p>Thanks for visiting</p>"),
            MealAttempt::Unsupported
        );
        let no_head = page(ROWS, "$18.79").replace("Mar 14 2026 at 9:05 AM.", "today.");
        assert_eq!(parse_page(&no_head), MealAttempt::Unsupported);
        let no_total = page(ROWS, "$18.79").replace("<td>Total</td>", "<td>Sum</td>");
        assert_eq!(parse_page(&no_total), MealAttempt::Unsupported);
        // The form with no item: only the tip.
        assert_eq!(
            parse_page(&page("", "$3.00")),
            MealAttempt::Failed {
                parser: TAG,
                error: "no item row".to_owned()
            }
        );
    }

    #[test]
    fn the_name_of_the_shop_ends_at_the_first_day_of_the_sentence() {
        let twice = page(ROWS, "$18.79").replace(
            "on Mar 14 2026 at 9:05 AM.",
            "on Mar 14 2026 at 9:05 AM. Card 42 charged on Mar 14 2026 at 9:06 AM.",
        );
        assert_eq!(parsed(&twice).restaurant.as_str(), "Example Bakery");
        let amount =
            page(ROWS, "$18.79").replace("at Example Bakery on", "at Example Bakery for $5.00 on");
        assert_eq!(
            parse_page(&amount),
            MealAttempt::Failed {
                parser: TAG,
                error: "no name of the shop".to_owned()
            }
        );
    }

    #[test]
    fn the_day_of_the_first_sentence_is_read_with_or_without_a_comma() {
        assert_eq!(day("Mar 14 2026"), Some(jiff::civil::date(2026, 3, 14)));
        assert_eq!(day("Mar 4, 2026"), Some(jiff::civil::date(2026, 3, 4)));
        assert_eq!(day("Feb 30 2026"), None);
    }

    #[test]
    fn every_group_that_the_code_reads_takes_part_in_every_match() {
        for pattern in [&*HEAD, &*COUNT_AFTER] {
            assert_eq!(pattern.static_captures_len(), Some(pattern.captures_len()));
        }
    }
}
