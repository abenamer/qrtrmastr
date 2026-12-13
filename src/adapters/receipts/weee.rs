//! The parser of the order mail of Weee, the second grocer (ADR 0041).
//!
//! Weee changed the page of its mail two times between 2021 and 2026, and the three designs
//! print the same things: the number of the order, the day of the delivery, the items with a
//! quantity and the price of one piece, and the totals. The parser does not read the tags of
//! one design. It reads the page as the lines of [`page_lines`], each a row of a table or a
//! block of text, and finds each thing by its label or its shape:
//!
//! - an item is a row of three cells (name, quantity, price), which the designs of 2021 to
//!   2023 print, or a line "quantity price" below the line of the name, which the design
//!   since 2023 prints;
//! - a total is a label with an amount, in two cells or in one, below the last item.
//!
//! Nothing above the head of the items is read as an item: the design since 2023 opens with
//! offers of other products and their prices.

use std::sync::LazyLock;

use regex::Regex;

use super::ParseError;
use super::outline::page_lines;
use crate::application::ports::{ParseAttempt, ParserTag, ReceiptParsing};
use crate::domain::ids::OrderNumber;
use crate::domain::money::{Money, Quantity};
use crate::domain::pattern::fixed;
use crate::domain::receipt::{Anomaly, Flags, LineItem, PricePer, Receipt, Totals, UnitPrice};
use crate::domain::states::Grocer;

/// The name of the parser, stored with each attempt and each order.
pub const NAME: &str = "weee_receipt";
/// The version of the parser. A change of what the parser reads from a mail is a new version.
pub const VERSION: i32 = 1;

/// The line of the number of the order: a label of letters, the sign `#` and the digits,
/// and nothing else, such as "Order Number # 12345678". The label is of ASCII letters: the
/// mail of Weee is in English. The words of the label are not
/// read: the three designs do not print the same ones.
static ORDER_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^[A-Za-z][A-Za-z ]{0,40}#\s*(\d{1,20})$"));
/// A label and a day, such as "Delivery date 2026-03-03".
static LABEL_AND_DAY: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^(.*\S)\s+(\d{4})-(\d{2})-(\d{2})$"));
/// A label and an amount in one cell, such as "Subtotal $12.50" or "Coupon: -$ 2.00".
static LABEL_AND_AMOUNT: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^(.*[^\s$-])\s+(-?\s?\$\s?[\d,]+\.\d{2})$"));
/// The line below the name of an item in the design since 2023: "2 $5.49".
static QUANTITY_AND_PRICE: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^(\d{1,4})\s+(\$\s?[\d,]+\.\d{2})$"));
/// The label of the window of the delivery and the text after it.
static DELIVERY_WINDOW: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"(?i)^[a-z ]{0,30}window:?\s+(.+)$"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| fixed(r"\s+"));

/// The parser of the receipts of Weee, behind the [`ReceiptParsing`] port. It holds no state.
#[derive(Debug, Clone, Copy, Default)]
pub struct WeeeReceipts;

impl WeeeReceipts {
    /// The name and the version of the parser.
    pub fn tag() -> ParserTag {
        ParserTag {
            name: NAME,
            version: VERSION,
        }
    }
}

impl ReceiptParsing for WeeeReceipts {
    fn parse(&self, html: &str) -> ParseAttempt {
        let lines: Vec<Vec<String>> = page_lines(html)
            .into_iter()
            .map(|cells| cells.iter().map(|cell| tidy(cell)).collect())
            .collect();
        // A page with no line of a label, the sign `#` and a number is not an order mail
        // of Weee.
        let Some(number) = lines.iter().find_map(|cells| order_number(cells)) else {
            return ParseAttempt::Unsupported;
        };
        match read(&lines, &number) {
            Ok(receipt) => ParseAttempt::Parsed {
                parser: Self::tag(),
                receipt: Box::new(receipt),
            },
            Err(error) => ParseAttempt::Failed {
                parser: Self::tag(),
                error: error.to_string(),
            },
        }
    }
}

/// A cell with one space between its words and none around it.
fn tidy(cell: &str) -> String {
    SPACES.replace_all(cell.trim(), " ").into_owned()
}

fn order_number(cells: &[String]) -> Option<String> {
    let line = cells.join(" ");
    let found = ORDER_NUMBER.captures(&line)?;
    found.get(1).map(|digits| digits.as_str().to_owned())
}

/// A label without its colon, in small letters.
fn label_of(text: &str) -> String {
    text.trim().trim_end_matches(':').trim().to_lowercase()
}

/// The label and the amount of a line that is a total: two cells, or one cell with both.
fn labelled_amount(cells: &[String]) -> Option<(String, Money)> {
    match cells {
        [label, amount] => {
            let amount = Money::parse(&amount.replace(' ', "")).ok()?;
            Some((label_of(label), amount))
        }
        [one] => {
            let found = LABEL_AND_AMOUNT.captures(one)?;
            let amount = Money::parse(&found.get(2)?.as_str().replace(' ', "")).ok()?;
            Some((label_of(found.get(1)?.as_str()), amount))
        }
        _ => None,
    }
}

/// The day of the delivery: the latest day of the lines with a label and a day, without
/// the line "Order date". The mail prints two such lines, the day of the order and the day
/// of the delivery. When a design names the day of the order with other words, both lines
/// are read, and the later day is the delivery: an order is not delivered before its day.
fn delivery_date(lines: &[Vec<String>]) -> Result<jiff::civil::Date, ParseError> {
    let mut latest: Option<jiff::civil::Date> = None;
    let mut unread: Option<String> = None;
    for cells in lines {
        let line = cells.join(" ");
        let Some(found) = LABEL_AND_DAY.captures(&line) else {
            continue;
        };
        let part = |index: usize| found.get(index).map_or("", |m| m.as_str());
        if label_of(part(1)) == "order date" {
            continue;
        }
        let day = (|| {
            jiff::civil::Date::new(
                part(2).parse().ok()?,
                part(3).parse().ok()?,
                part(4).parse().ok()?,
            )
            .ok()
        })();
        match day {
            Some(day) => latest = Some(latest.map_or(day, |known| known.max(day))),
            None => unread = Some(format!("{}-{}-{}", part(2), part(3), part(4))),
        }
    }
    match (latest, unread) {
        // A day that is no day of the calendar is not passed over for another one.
        (_, Some(text)) => Err(ParseError::BadDeliveryDate(text)),
        (Some(day), None) => Ok(day),
        (None, None) => Err(ParseError::NoDeliveryDate),
    }
}

/// The window of the delivery, when a line has the label: the text after the label, without
/// a note in parentheses after the hours.
fn delivery_window(lines: &[Vec<String>]) -> Option<String> {
    lines.iter().find_map(|cells| {
        let line = cells.join(" ");
        let found = DELIVERY_WINDOW.captures(&line)?;
        let window = found.get(1)?.as_str();
        let hours = window.split(" (").next().unwrap_or(window).trim();
        (!hours.is_empty()).then(|| hours.to_owned())
    })
}

/// Where the items start: the line after the head of the table, or after the line "Items".
fn items_start(lines: &[Vec<String>]) -> Option<usize> {
    let head = lines.iter().position(|cells| match cells.as_slice() {
        [_, quantity, price] => is_table_head(quantity, price),
        [one] => label_of(one) == "items",
        _ => false,
    })?;
    head.checked_add(1)
}

/// The head of the table of the items: its second cell is the word "Quantity". The words
/// of the other two cells are not read.
fn is_table_head(quantity: &str, _price: &str) -> bool {
    label_of(quantity) == "quantity"
}

fn item(line_no: u32, name: &str, quantity: &str, price: &str) -> Option<LineItem> {
    let quantity = Quantity::parse(quantity).ok()?;
    let price = Money::parse(&price.replace(' ', "")).ok()?;
    if name.is_empty() || price.is_negative() {
        return None;
    }
    // The mail prints the price of one piece; the price of the line is that times the
    // quantity, and the prices of the lines sum to the subtotal.
    let final_price = price.times(quantity).ok()?;
    Some(LineItem {
        line_no,
        department: None,
        raw_name: name.to_owned(),
        product_url_path: None,
        qty_first: quantity,
        qty_second: quantity,
        weight: None,
        unit_price: Some(UnitPrice {
            amount: price,
            per: PricePer::Each,
        }),
        options_price: None,
        final_price,
        flags: Flags::default(),
    })
}

/// The items of the page, the rows of the shape of an item that could not be read, and the
/// place of the first line after the last item, where the totals start.
struct Items {
    lines: Vec<LineItem>,
    unread: Vec<Anomaly>,
    end: usize,
}

fn items(lines: &[Vec<String>]) -> Result<Items, ParseError> {
    let start = items_start(lines).ok_or(ParseError::NoItemTable)?;
    let mut found = Items {
        lines: Vec::new(),
        unread: Vec::new(),
        end: start,
    };
    let mut before: Option<&str> = None;
    for (index, cells) in lines.iter().enumerate().skip(start) {
        let line_no = u32::try_from(found.lines.len())
            .ok()
            .and_then(|count| count.checked_add(1))
            .ok_or(ParseError::TooManyLines)?;
        // A line of the shape of an item: a row of three cells that is not the head of the
        // table, or a line "quantity price".
        let (shaped, read) = match cells.as_slice() {
            [_, quantity, price] if is_table_head(quantity, price) => (false, None),
            [name, quantity, price] => (true, item(line_no, name, quantity, price)),
            [one] => match (QUANTITY_AND_PRICE.captures(one), before) {
                (Some(pair), Some(name)) => (
                    true,
                    item(
                        line_no,
                        name,
                        pair.get(1).map_or("", |m| m.as_str()),
                        pair.get(2).map_or("", |m| m.as_str()),
                    ),
                ),
                (Some(_), None) => (true, None),
                (None, _) => (false, None),
            },
            _ => (false, None),
        };
        // The line of a name is used one time: the line after an item is no name of it.
        before = match (shaped, cells.as_slice()) {
            (false, [one]) => Some(one.as_str()),
            _ => None,
        };
        if shaped {
            found.end = index.saturating_add(1);
            match read {
                Some(line) => found.lines.push(line),
                // The row is kept as it is, so that a later version of the parser can be
                // taught to read it; the check of the amounts shows that a row is missing.
                None => found.unread.push(Anomaly {
                    row_index: index,
                    cells: cells.clone(),
                    reason: "a row of the shape of an item was not read".to_owned(),
                }),
            }
        }
    }
    if found.lines.is_empty() {
        return Err(ParseError::NoItems);
    }
    Ok(found)
}

fn add(sum: Option<Money>, amount: Money) -> Result<Option<Money>, ParseError> {
    match sum {
        None => Ok(Some(amount)),
        Some(sum) => sum
            .checked_add(amount)
            .map(Some)
            .map_err(|_| ParseError::TotalsOutOfRange),
    }
}

/// The totals: the lines with a label and an amount below the last item. The start of the
/// mail prints some of them a second time, and offers with prices; nothing above the items
/// is read. Two lines with one label, such as two coupons, are added.
fn totals(below_the_items: &[Vec<String>]) -> Result<Totals, ParseError> {
    let mut subtotal = None;
    let mut paid = None;
    let mut payment_total = None;
    let mut order_total = None;
    let mut read = Totals {
        subtotal: Money::from_cents(0),
        tax: None,
        bottle_deposit: None,
        delivery_fee: None,
        service_fee: None,
        tip: None,
        discount: None,
        total: Money::from_cents(0),
    };
    for cells in below_the_items {
        let Some((label, amount)) = labelled_amount(cells) else {
            continue;
        };
        if amount.is_negative() {
            // A line that takes an amount off the order: a coupon, points.
            let off = Money::from_cents(0)
                .checked_sub(amount)
                .map_err(|_| ParseError::TotalsOutOfRange)?;
            read.discount = add(read.discount, off)?;
            continue;
        }
        match label.as_str() {
            // The first line of each of these is the one that is read.
            "subtotal" => subtotal = subtotal.or(Some(amount)),
            "amount paid" => paid = paid.or(Some(amount)),
            "payment total" => payment_total = payment_total.or(Some(amount)),
            "order total" => order_total = order_total.or(Some(amount)),
            "shipping" | "shipping fee" | "delivery" | "delivery fee" => {
                read.delivery_fee = add(read.delivery_fee, amount)?;
            }
            "service fee" => read.service_fee = add(read.service_fee, amount)?,
            "tips" | "tip" => read.tip = add(read.tip, amount)?,
            "tax" | "taxes" | "sales tax" => read.tax = add(read.tax, amount)?,
            _ => {}
        }
    }
    read.subtotal = subtotal.ok_or(ParseError::NoSubtotal)?;
    read.total = paid
        .or(payment_total)
        .or(order_total)
        .ok_or(ParseError::NoTotal)?;
    Ok(read)
}

fn read(lines: &[Vec<String>], number: &str) -> Result<Receipt, ParseError> {
    let order_number = OrderNumber::parse_for(Grocer::Weee, number)
        .map_err(|error| ParseError::BadOrderNumber(number.to_owned(), error.to_string()))?;
    let delivery_date = delivery_date(lines)?;
    let items = items(lines)?;
    let totals = totals(lines.get(items.end..).unwrap_or(&[]))?;
    Ok(Receipt {
        order_number,
        delivery_date,
        delivery_window: delivery_window(lines),
        lines: items.lines,
        anomalies: items.unread,
        totals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::receipt::reconcile;

    /// The design of 2021 to 2023: a table with a row for each item.
    pub(crate) fn table_page(rows: &[(&str, &str, &str)], totals: &[(&str, &str)]) -> String {
        let items: String = rows
            .iter()
            .map(|(name, qty, price)| {
                format!("<tr><td>{name}</td><td>{qty}</td><td>{price}</td></tr>")
            })
            .collect();
        let totals: String = totals
            .iter()
            .map(|(label, amount)| format!("<tr><td>{label}</td><td>{amount}</td></tr>"))
            .collect();
        format!(
            "<html><body><p>Hi Pat (1234567) ,</p><h2>Order Number # 12345678</h2>\
             <table><tr><td>Amount paid</td><td>$19.28</td></tr>\
             <tr><td>Order date</td><td>2022-11-15</td></tr>\
             <tr><td>Delivery date</td><td>2022-11-17</td></tr>\
             <tr><td>Delivery window</td><td>3:00 PM - 9:00 PM</td></tr></table>\
             <h2>Items</h2><table><tr><th>Ordered items</th><th>Quantity</th><th>Price</th></tr>\
             {items}{totals}</table></body></html>"
        )
    }

    /// The design since 2023: offers first, then a name line and a line of quantity and price.
    pub(crate) fn stacked_page(rows: &[(&str, &str, &str)], totals: &[(&str, &str)]) -> String {
        let items: String = rows
            .iter()
            .map(|(name, qty, price)| {
                format!("<div>{name}</div><div><span>{qty}</span> <span>{price}</span></div>")
            })
            .collect();
        let totals: String = totals
            .iter()
            .map(|(label, amount)| format!("<div><span>{label}</span> <span>{amount}</span></div>"))
            .collect();
        format!(
            "<html><body><div>Get something for free?</div><div>30% off</div>\
             <div>$3.99</div><div>$5.49</div><div>1 $3.99</div>\
             <div>Order number #123456789</div><div>Order date 2026-03-01</div>\
             <div>Delivery date 2026-03-03</div>\
             <div>Delivery window Tuesday 03:00 PM - 09:00 PM</div>\
             <div>Items</div><div>Ordered items</div><div>Qty Price</div>\
             {items}{totals}</body></html>"
        )
    }

    fn parsed(html: &str) -> Receipt {
        match WeeeReceipts.parse(html) {
            ParseAttempt::Parsed { parser, receipt } => {
                assert_eq!((parser.name, parser.version), (NAME, VERSION));
                *receipt
            }
            other @ (ParseAttempt::Unsupported | ParseAttempt::Failed { .. }) => {
                panic!("not parsed: {other:?}")
            }
        }
    }

    const ROWS: &[(&str, &str, &str)] = &[
        ("Jasmine Rice 5lb", "1", "$8.99"),
        ("Pork and Chive Dumplings, Frozen 1lb", "2", "$4.49"),
    ];

    #[test]
    fn the_table_design_gives_the_order_its_items_and_totals_that_reconcile() {
        let receipt = parsed(&table_page(
            ROWS,
            &[
                ("Shipping", "$0.00"),
                ("Subtotal", "$17.97"),
                ("Coupon", "-$1.69"),
                ("Tips", "$3.00"),
                ("Amount paid", "$19.28"),
            ],
        ));
        assert_eq!(receipt.order_number.as_str(), "12345678");
        assert_eq!(receipt.delivery_date.to_string(), "2022-11-17");
        assert_eq!(
            receipt.delivery_window.as_deref(),
            Some("3:00 PM - 9:00 PM")
        );
        let lines: Vec<(u32, &str, String, String)> = receipt
            .lines
            .iter()
            .map(|line| {
                (
                    line.line_no,
                    line.raw_name.as_str(),
                    line.billed_qty().as_decimal().to_string(),
                    line.final_price.as_decimal().to_string(),
                )
            })
            .collect();
        assert_eq!(
            lines,
            [
                (1, "Jasmine Rice 5lb", "1".to_owned(), "8.99".to_owned()),
                (
                    2,
                    "Pork and Chive Dumplings, Frozen 1lb",
                    "2".to_owned(),
                    "8.98".to_owned()
                ),
            ]
        );
        assert_eq!(receipt.totals.subtotal, Money::from_cents(1797));
        assert_eq!(receipt.totals.discount, Some(Money::from_cents(169)));
        assert_eq!(receipt.totals.tip, Some(Money::from_cents(300)));
        assert_eq!(receipt.totals.delivery_fee, Some(Money::from_cents(0)));
        assert_eq!(receipt.totals.total, Money::from_cents(1928));
        assert!(reconcile(&receipt).expect("amounts").reconciled());
    }

    #[test]
    fn the_stacked_design_reads_the_items_below_the_head_and_no_offer_above_it() {
        let receipt = parsed(&stacked_page(
            ROWS,
            &[
                ("Subtotal", "$17.97"),
                ("Service fee", "$1.00"),
                ("Delivery fee", "$2.00"),
                ("Tips", "$3.00"),
                ("Payment total", "$23.97"),
            ],
        ));
        assert_eq!(receipt.order_number.as_str(), "123456789");
        assert_eq!(receipt.delivery_date.to_string(), "2026-03-03");
        assert_eq!(
            receipt.delivery_window.as_deref(),
            Some("Tuesday 03:00 PM - 09:00 PM")
        );
        let names: Vec<&str> = receipt.lines.iter().map(|l| l.raw_name.as_str()).collect();
        assert_eq!(
            names,
            ["Jasmine Rice 5lb", "Pork and Chive Dumplings, Frozen 1lb"]
        );
        assert_eq!(receipt.totals.service_fee, Some(Money::from_cents(100)));
        assert_eq!(receipt.totals.delivery_fee, Some(Money::from_cents(200)));
        assert_eq!(receipt.totals.total, Money::from_cents(2397));
        assert!(reconcile(&receipt).expect("amounts").reconciled());
    }

    /// The design of the first half of 2021: no line "Items", totals with a colon, and a
    /// space after the dollar sign.
    #[test]
    fn the_design_of_2021_is_read_too() {
        let html = "<html><body><p>Hi Pat (1234567), thanks.</p><p>Order Number #12345678</p>\
            <table><tr><td>Order date</td><td>2021-03-07</td></tr>\
            <tr><td>Order total</td><td>$ 13.47</td></tr>\
            <tr><td>Weee! Points used</td><td>0</td></tr>\
            <tr><td>Amount paid</td><td>$ 13.47</td></tr>\
            <tr><td>Delivery date</td><td>2021-03-09</td></tr></table>\
            <table><tr><td>Product name</td><td>Quantity</td><td>Price</td></tr>\
            <tr><td>Jasmine Rice 5lb</td><td>1</td><td>$ 8.99</td></tr>\
            <tr><td>Shoyu Ramen 12.5oz</td><td>2</td><td>$ 2.99</td></tr></table>\
            <table><tr><td>Subtotal:</td><td>$ 14.97</td></tr>\
            <tr><td>Coupon:</td><td>-$ 3.50</td></tr>\
            <tr><td>Tips:</td><td>$ 2.00</td></tr>\
            <tr><td>Amount paid:</td><td>$ 13.47</td></tr></table></body></html>";
        let receipt = parsed(html);
        assert_eq!(receipt.order_number.as_str(), "12345678");
        assert_eq!(receipt.delivery_date.to_string(), "2021-03-09");
        assert_eq!(receipt.delivery_window, None);
        assert_eq!(receipt.lines.len(), 2);
        assert_eq!(receipt.totals.discount, Some(Money::from_cents(350)));
        assert_eq!(receipt.totals.total, Money::from_cents(1347));
        assert!(reconcile(&receipt).expect("amounts").reconciled());
    }

    #[test]
    fn items_that_do_not_sum_to_the_subtotal_are_an_order_that_does_not_reconcile() {
        // R11: the order is read, and the check of the amounts says that it does not hold.
        let receipt = parsed(&table_page(
            ROWS,
            &[("Subtotal", "$20.00"), ("Amount paid", "$20.00")],
        ));
        let check = reconcile(&receipt).expect("amounts");
        assert!(!check.subtotal_matches);
        assert!(!check.reconciled());
    }

    fn failure(html: &str) -> String {
        match WeeeReceipts.parse(html) {
            ParseAttempt::Failed { parser, error } => {
                assert_eq!(parser.name, NAME);
                error
            }
            other @ (ParseAttempt::Unsupported | ParseAttempt::Parsed { .. }) => {
                panic!("not failed: {other:?}")
            }
        }
    }

    #[test]
    fn a_page_without_a_part_of_an_order_is_a_failed_attempt_that_names_the_part() {
        let whole = table_page(ROWS, &[("Subtotal", "$17.97"), ("Amount paid", "$17.97")]);
        assert!(matches!(
            WeeeReceipts.parse(&whole),
            ParseAttempt::Parsed { .. }
        ));
        let without = |part: &str| whole.replace(part, "");
        assert_eq!(
            failure(&without(
                "<tr><td>Delivery date</td><td>2022-11-17</td></tr>"
            )),
            ParseError::NoDeliveryDate.to_string()
        );
        assert_eq!(
            failure(&whole.replace("2022-11-17", "2022-13-45")),
            ParseError::BadDeliveryDate("2022-13-45".to_owned()).to_string()
        );
        assert_eq!(
            failure(&without("<tr><td>Subtotal</td><td>$17.97</td></tr>")),
            ParseError::NoSubtotal.to_string()
        );
        assert_eq!(
            failure(&whole.replace("Amount paid", "Something else")),
            ParseError::NoTotal.to_string()
        );
        assert_eq!(
            failure(&table_page(
                &[],
                &[("Subtotal", "$0.00"), ("Amount paid", "$0.00")]
            )),
            ParseError::NoItems.to_string()
        );
        assert_eq!(
            failure(
                &whole
                    .replace("<h2>Items</h2>", "")
                    .replace("<th>Quantity</th>", "<th>How many</th>")
            ),
            ParseError::NoItemTable.to_string()
        );
        assert!(
            failure(&whole.replace("# 12345678", "# 1234567")).contains("8 to 10 ASCII digits")
        );
    }

    #[test]
    fn a_page_without_an_order_number_is_no_mail_of_an_order() {
        let whole = table_page(ROWS, &[("Subtotal", "$17.97"), ("Amount paid", "$17.97")]);
        // The words of the label are not read: the mail prints other words than these.
        for label in ["Order Details", "Order summary", "Reference"] {
            assert!(matches!(
                WeeeReceipts.parse(&whole.replace("Order Number", label)),
                ParseAttempt::Parsed { .. }
            ));
        }
        // No sign `#`, or a text that is not only a label before it: no order mail.
        for line in ["Order Number 12345678", "Save 20% with code #12345678"] {
            assert_eq!(
                WeeeReceipts.parse(&whole.replace("Order Number # 12345678", line)),
                ParseAttempt::Unsupported,
                "{line}"
            );
        }
        assert_eq!(
            WeeeReceipts.parse("<html><body><p>Fresh deals</p></body></html>"),
            ParseAttempt::Unsupported
        );
    }

    #[test]
    fn an_offer_above_the_head_and_a_line_after_an_item_are_no_items() {
        // The page opens with "1 $3.99" below a price: a line of the shape of an item, above
        // the head. Below the head, a line of that shape with no name before it is no item.
        let receipt = parsed(&stacked_page(
            &[("Jasmine Rice 5lb", "1", "$8.99"), ("", "3", "$1.00")],
            &[("Subtotal", "$8.99"), ("Payment total", "$8.99")],
        ));
        assert_eq!(receipt.lines.len(), 1);
        assert_eq!(receipt.lines[0].raw_name, "Jasmine Rice 5lb");
    }

    #[test]
    fn the_totals_are_read_below_the_items_and_nothing_above_them() {
        // The start of a mail since 2023, as nine of ten of them have it: an offer with an
        // amount below zero, and three totals in one cell each, one of them with other
        // amounts than the order has. Below the items: two coupons, and the totals in the
        // order of the mails of late 2021.
        let html = "<html><body><div>Save now -$10.00</div>\
            <div>Order number #12345678</div><div>Amount paid $99.99</div>\
            <div>Amount to be paid by this card $99.99</div><div>Order date 2025-12-13</div>\
            <div>Order total $99.99</div><div>Delivery date 2025-12-15</div>\
            <div>Delivery window 3:00 PM - 9:00 PM (A 2-hour window will be sent to you)</div>\
            <div>Items</div><div>Ordered items</div><div>Qty Price</div>\
            <div>Jasmine Rice 5lb</div><div>1 $8.99</div>\
            <div>Shoyu Ramen 12.5oz</div><div>2 $2.99</div>\
            <div>Coupon -$1.00</div><div>Amount paid $13.47</div><div>Subtotal $14.97</div>\
            <div>Coupon -$2.50</div><div>Shipping $0.00</div><div>Tips $2.00</div>\
            </body></html>";
        let receipt = parsed(html);
        assert_eq!(receipt.totals.subtotal, Money::from_cents(1497));
        assert_eq!(receipt.totals.discount, Some(Money::from_cents(350)));
        assert_eq!(receipt.totals.total, Money::from_cents(1347));
        assert_eq!(
            receipt.delivery_window.as_deref(),
            Some("3:00 PM - 9:00 PM")
        );
        assert!(receipt.anomalies.is_empty());
        assert!(reconcile(&receipt).expect("amounts").reconciled());
    }

    #[test]
    fn a_page_with_both_totals_takes_the_amount_paid_one_time() {
        let receipt = parsed(&stacked_page(
            ROWS,
            &[
                ("Subtotal", "$17.97"),
                ("Amount paid", "$17.97"),
                ("Payment total", "$17.97"),
            ],
        ));
        assert_eq!(receipt.totals.total, Money::from_cents(1797));
    }

    #[test]
    fn a_row_of_the_shape_of_an_item_that_is_not_read_is_kept_as_an_anomaly() {
        let receipt = parsed(&table_page(
            &[("Jasmine Rice 5lb", "1", "$8.99"), ("A gift", "1", "Free")],
            &[("Subtotal", "$8.99"), ("Amount paid", "$8.99")],
        ));
        assert_eq!(receipt.lines.len(), 1);
        assert_eq!(receipt.anomalies.len(), 1);
        assert_eq!(receipt.anomalies[0].cells, ["A gift", "1", "Free"]);
        // The head of the table is no such row.
        assert!(
            parsed(&table_page(
                ROWS,
                &[("Subtotal", "$17.97"), ("Amount paid", "$17.97")]
            ))
            .anomalies
            .is_empty()
        );
    }

    #[test]
    fn the_later_of_two_days_is_the_delivery_when_the_labels_have_other_words() {
        let whole = table_page(ROWS, &[("Subtotal", "$17.97"), ("Amount paid", "$17.97")]);
        // The day of the order after the day of the delivery, as one mail of 2021 has it,
        // and with words that the parser does not know.
        let other_words = whole
            .replace("<tr><td>Order date</td><td>2022-11-15</td></tr>", "")
            .replace(
                "<tr><td>Delivery date</td><td>2022-11-17</td></tr>",
                "<tr><td>Arrives on</td><td>2022-11-17</td></tr>\
                 <tr><td>Placed on</td><td>2022-11-15</td></tr>",
            );
        assert_eq!(parsed(&other_words).delivery_date.to_string(), "2022-11-17");
        // With its own label, the day of the order is never the day of the delivery.
        let late_order_day = whole.replace("2022-11-15", "2022-11-30");
        assert_eq!(
            parsed(&late_order_day).delivery_date.to_string(),
            "2022-11-17"
        );
    }

    #[test]
    fn the_head_of_a_mail_of_2026_is_read() {
        // The words that a picture of the maintainer shows: "Order details" before the
        // number, and "Arrival" before the hours of the window.
        let page = stacked_page(ROWS, &[("Subtotal", "$17.97"), ("Payment total", "$17.97")])
            .replace("Order number #123456789", "Order details #123456789")
            .replace(
                "Delivery window Tuesday 03:00 PM - 09:00 PM",
                "Delivery window Arrival 07:00 AM - 08:00 PM",
            );
        let receipt = parsed(&page);
        assert_eq!(receipt.order_number.as_str(), "123456789");
        assert_eq!(receipt.delivery_date.to_string(), "2026-03-03");
        assert_eq!(
            receipt.delivery_window.as_deref(),
            Some("Arrival 07:00 AM - 08:00 PM")
        );
    }

    #[test]
    fn the_number_is_read_from_a_label_and_a_number_in_two_parts_of_one_block() {
        // The tags of the line in a mail of 2026, with a made-up number: the label in
        // nested parts, and line breaks around the number.
        let line = "<div style=\"display:table\">\n  <span style=\"font-weight:500\">\
            <span class=\"il\"><span class=\"il\">Order</span></span> details</span>\n  \
            <span>\n      #123456789\n  </span>\n</div>";
        let page = stacked_page(ROWS, &[("Subtotal", "$17.97"), ("Payment total", "$17.97")])
            .replace("<div>Order number #123456789</div>", line);
        assert_eq!(parsed(&page).order_number.as_str(), "123456789");
    }

    #[test]
    fn a_coupon_that_is_taken_off_a_line_reconciles() {
        // The tags of the table of a mail of 2021, with made-up items: the price in two
        // parts of its cell, and the totals in the foot of the table, the coupon first. The
        // prices of the lines are printed after the coupon, and the subtotal before it.
        let html = "<html><body><div>Order details #12345678</div>\
            <table><tr><td>Order date</td><td>2021-11-15</td></tr>\
            <tr><td>Delivery date</td><td>2021-11-17</td></tr></table>\
            <table><thead><tr><th>Ordered items</th><th nowrap=\"\">Quantity</th>\
            <th nowrap=\"\">Price</th></tr></thead><tbody>\
            <tr><td>Jasmine Tea 6pk 1box</td><td>1</td><td>$<span>3.98</span></td></tr>\
            <tr><td>Jasmine Rice 15lb</td><td>2</td><td>$<span>32.99</span></td></tr>\
            </tbody><tfoot>\
            <tr><td colspan=\"2\">Coupon</td><td>-$1.71</td></tr>\
            <tr><td colspan=\"2\">Amount paid</td><td>$77.96</td></tr>\
            <tr><td colspan=\"2\">Subtotal</td><td>$<span><span>71.67</span></span></td></tr>\
            <tr><td colspan=\"2\">Shipping</td><td>$0.00</td></tr>\
            <tr><td colspan=\"2\">Tips</td><td>$8.00</td></tr></tfoot></table></body></html>";
        let receipt = parsed(html);
        assert_eq!(receipt.lines.len(), 2);
        assert_eq!(receipt.totals.subtotal, Money::from_cents(7167));
        assert_eq!(receipt.totals.discount, Some(Money::from_cents(171)));
        assert_eq!(receipt.totals.total, Money::from_cents(7796));
        let check = reconcile(&receipt).expect("amounts");
        // The lines sum to $69.96, the subtotal without the coupon.
        assert_eq!(check.line_sum, Money::from_cents(6996));
        assert!(check.reconciled());
    }
}
