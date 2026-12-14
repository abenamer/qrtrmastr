//! The order list (ADR 0039): the ticked rows of the next order that a person stored with
//! "I'm ready to order". It waits for its receipt and is then compared with it.

use jiff::Timestamp;
use jiff::civil::Date;
use thiserror::Error;

use super::basket::is_the_thing;
use super::ids::{OrderListId, ProductId};
use super::states::{BoughtBy, Grocer, ListOrigin, NotBoughtAnswer, OrderListState, SetAside};

/// The longest text of a line; the check constraint `order_list_lines_line_text_check`
/// states the same.
pub const MAX_LINE_CHARS: usize = 400;
/// The longest quantity of a line; `order_list_lines_quantity_text_check` states the same.
pub const MAX_QUANTITY_CHARS: usize = 40;

/// Why a text is not a part of a line of an order list.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum OrderLineError {
    /// The text of the line is empty after the white space at its ends is removed.
    #[error("a line of an order list has no text")]
    NoText,
    /// The quantity of the line is empty after the white space at its ends is removed.
    #[error("a line of an order list has no quantity")]
    NoQuantity,
    /// A text is longer than its column. Holds the limit in characters.
    #[error("a text of an order list is longer than {0} characters")]
    TooLong(usize),
    /// A text has a line break or another control character: a line is one line.
    #[error("a text of an order list has a control character")]
    ControlCharacter,
}

fn one_line(text: &str, limit: usize, empty: OrderLineError) -> Result<String, OrderLineError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(empty);
    }
    if text.chars().any(char::is_control) {
        return Err(OrderLineError::ControlCharacter);
    }
    if text.chars().count() > limit {
        return Err(OrderLineError::TooLong(limit));
    }
    Ok(text.to_owned())
}

/// One line of an order list: one ticked row of the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderLine {
    text: String,
    quantity: String,
    product: Option<ProductId>,
    origin: ListOrigin,
}

impl OrderLine {
    /// A line from the texts of a row, and a stored line read back. The white space at the
    /// ends of a text is removed.
    ///
    /// # Errors
    ///
    /// - [`OrderLineError::NoText`] or [`OrderLineError::NoQuantity`] for an empty text.
    /// - [`OrderLineError::ControlCharacter`] for a text with a line break or another
    ///   control character.
    /// - [`OrderLineError::TooLong`] for a text that its column does not hold.
    pub fn new(
        text: &str,
        quantity: &str,
        product: Option<ProductId>,
        origin: ListOrigin,
    ) -> Result<Self, OrderLineError> {
        Ok(Self {
            text: one_line(text, MAX_LINE_CHARS, OrderLineError::NoText)?,
            quantity: one_line(quantity, MAX_QUANTITY_CHARS, OrderLineError::NoQuantity)?,
            product,
            origin,
        })
    }

    /// The name of the row with its size, as the person copies it.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The quantity of the row as the screen showed it: `3`, or `2.63 lb`.
    pub fn quantity(&self) -> &str {
        &self.quantity
    }

    /// The product of the row; `None` for an item that the person typed and that names no
    /// one product.
    pub fn product(&self) -> Option<ProductId> {
        self.product
    }

    /// The list of the screen that the row was ticked in.
    pub fn origin(&self) -> ListOrigin {
        self.origin
    }
}

/// An order list with no line: the person ticked no row.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("an order list needs one line or more")]
pub struct NoLine;

/// An order list to store: the day and the ticked rows, in the order of the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewOrderList {
    grocer: Grocer,
    saved_on: Date,
    lines: Vec<OrderLine>,
}

impl NewOrderList {
    /// The list of `saved_on` with `lines`, for an order at `grocer`. The caller supplies
    /// the day.
    ///
    /// # Errors
    ///
    /// [`NoLine`] when `lines` is empty.
    pub fn new(grocer: Grocer, saved_on: Date, lines: Vec<OrderLine>) -> Result<Self, NoLine> {
        if lines.is_empty() {
            return Err(NoLine);
        }
        Ok(Self {
            grocer,
            saved_on,
            lines,
        })
    }

    /// The grocer that the order is for.
    pub fn grocer(&self) -> Grocer {
        self.grocer
    }

    /// The day on which the person said "I'm ready to order".
    pub fn saved_on(&self) -> Date {
        self.saved_on
    }

    /// The lines, in the order of the screen. There is one or more.
    pub fn lines(&self) -> &[OrderLine] {
        &self.lines
    }
}

/// An order list as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredOrderList {
    /// The number of the list. A later list has a larger number.
    pub id: OrderListId,
    /// The grocer that the order is for. Only a receipt of this grocer gets the list.
    pub grocer: Grocer,
    /// The day on which the person said "I'm ready to order".
    pub saved_on: Date,
    /// The time at which the list was stored.
    pub saved_at: Timestamp,
    /// Where the list is in its lifecycle.
    pub state: OrderListState,
    /// Why the list no longer holds the screen; `None` for a list that holds it while it
    /// waits.
    pub set_aside: Option<SetAside>,
    /// When the person said of the list "Yes, it's still coming"; `None` when the person
    /// was not asked or gave no such answer.
    pub still_coming_at: Option<Timestamp>,
    /// The lines, in the order of the screen.
    pub lines: Vec<OrderLine>,
}

impl StoredOrderList {
    /// Whether the list holds the screen "Next order": it waits, and the person did not set
    /// it aside. While a list holds the screen, the person changes no tick.
    pub fn holds_the_screen(&self) -> bool {
        self.state == OrderListState::Waiting && self.set_aside.is_none()
    }
}

/// The fewest hours after which the program asks about an order list with no receipt (R16 of
/// ADR 0039): the person had a day to place the order, and can pass the question by.
pub const HOURS_BEFORE_THE_QUESTION: i64 = 24;

impl StoredOrderList {
    /// Whether the program asks "Did you place the order?" for the list at `now`: the list
    /// waits for the receipt of an order that was placed, it was stored 24 hours ago or
    /// earlier, a sync ended after the list was stored, and no "Yes, it's still coming" was
    /// given after that sync. `last_sync` is the time at which the latest sync ended.
    pub fn asks_if_placed(&self, now: Timestamp, last_sync: Option<Timestamp>) -> bool {
        let Some(sync) = last_sync else {
            return false;
        };
        let old_enough = now.duration_since(self.saved_at)
            >= jiff::SignedDuration::from_hours(HOURS_BEFORE_THE_QUESTION);
        self.state == OrderListState::Waiting
            && self.set_aside != Some(SetAside::Changing)
            && old_enough
            && sync > self.saved_at
            && self.still_coming_at.is_none_or(|answered| sync > answered)
    }
}

/// A line of an order list that its receipt does not have, with the answer of the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotBoughtLine {
    /// The number of the line in its list, from 1.
    pub line_no: i64,
    /// The text of the line.
    pub text: String,
    /// The product of the line; `None` for a line that the person typed.
    pub product: Option<ProductId>,
    /// The latest answer of the person; `None` when none was given.
    pub answer: Option<NotBoughtAnswer>,
    /// The purchase of the receipt that the person said the line was bought by (ADR 0042);
    /// `None` when the person said so of none.
    pub bought_instead: Option<ProductId>,
}

/// The lines of one compared order list that were not bought, while the person has not put
/// them away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenDifferences {
    /// The order list.
    pub list: OrderListId,
    /// The day on which the person said "I'm ready to order".
    pub saved_on: Date,
    /// The lines that the receipt does not have, in the order of the list. One or more.
    pub lines: Vec<NotBoughtLine>,
}

/// A product as a comparison knows it: its number, its name without the size, and its size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedProduct {
    /// The product.
    pub id: ProductId,
    /// The stored name of the product, without its size.
    pub name: String,
    /// The size as the receipt printed it; `None` when it printed none.
    pub size: Option<String>,
}

impl NamedProduct {
    /// The name with the size, as a line of a receipt has it.
    fn full_name(&self) -> String {
        match &self.size {
            Some(size) => format!("{} ({size})", self.name),
            None => self.name.clone(),
        }
    }
}

/// One line of an order list for the comparison with a receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparedLine<'a> {
    /// The text of the line.
    pub text: &'a str,
    /// The product of the line with its name; `None` for a line that the person typed and
    /// that names no one product.
    pub product: Option<&'a NamedProduct>,
}

/// What the comparison of an order list with its receipt found (ADR 0039).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// For each line, in the order of the lines: how the receipt has it, or `None` for a
    /// line that was not bought.
    pub bought: Vec<Option<BoughtBy>>,
    /// The products of the receipt that no line names, in the order of the receipt.
    pub unlisted: Vec<ProductId>,
}

/// Compares the lines of an order list with the products of its receipt. A line is bought
/// when the receipt has its product (R19); or a product with the same name and another size
/// (R20), when no other line names that product; or, for a line with no product, a product whose name the words of the line name
/// (R21). The rules are a first form: the record says that real receipts must judge them.
///
/// A product of the receipt is unlisted when no line is bought by it. Two lines can be
/// bought by one product of the receipt: the receipt does not say for which line it is.
pub fn compare(lines: &[ComparedLine<'_>], receipt: &[NamedProduct]) -> Comparison {
    let mut listed: Vec<ProductId> = Vec::new();
    // A product that a line names is the purchase of that line, and of no line of another
    // size: two sizes are two items.
    let named: Vec<ProductId> = lines
        .iter()
        .filter_map(|line| line.product.map(|product| product.id))
        .collect();
    let bought = lines
        .iter()
        .map(|line| {
            let (by, product) = match line.product {
                Some(wanted) => {
                    if let Some(same) = receipt.iter().find(|bought| bought.id == wanted.id) {
                        (BoughtBy::Product, same)
                    } else {
                        let other = receipt.iter().find(|bought| {
                            bought.name.eq_ignore_ascii_case(&wanted.name)
                                && bought.size != wanted.size
                                && !named.contains(&bought.id)
                        })?;
                        (BoughtBy::AnotherSize, other)
                    }
                }
                None => {
                    let named = receipt
                        .iter()
                        .find(|bought| is_the_thing(line.text, &bought.full_name()))?;
                    (BoughtBy::Words, named)
                }
            };
            listed.push(product.id);
            Some(by)
        })
        .collect();
    let mut unlisted: Vec<ProductId> = Vec::new();
    for product in receipt {
        if !listed.contains(&product.id) && !unlisted.contains(&product.id) {
            unlisted.push(product.id);
        }
    }
    Comparison { bought, unlisted }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_list_keeps_its_lines_in_their_order_with_the_texts_trimmed() {
        let milk = OrderLine::new(
            "  Milk, Carton (1/2 gallon) ",
            " 3 ",
            Some(ProductId::new(7).expect("product")),
            ListOrigin::Essentials,
        )
        .expect("a line");
        let miso = OrderLine::new("miso", "1", None, ListOrigin::Additions).expect("a line");
        let list = NewOrderList::new(Grocer::FIRST, date(2026, 12, 10), vec![milk.clone(), miso])
            .expect("a list");

        assert_eq!(list.saved_on(), date(2026, 12, 10));
        assert_eq!(list.lines().len(), 2);
        assert_eq!(
            (milk.text(), milk.quantity()),
            ("Milk, Carton (1/2 gallon)", "3")
        );
        assert_eq!(milk.origin(), ListOrigin::Essentials);
        assert_eq!(list.lines()[1].product(), None);
    }

    #[test]
    fn a_text_that_is_no_line_is_refused_with_its_cause() {
        let line =
            |text: &str, quantity: &str| OrderLine::new(text, quantity, None, ListOrigin::Extras);
        assert_eq!(line("   ", "1"), Err(OrderLineError::NoText));
        assert_eq!(line("Milk", " "), Err(OrderLineError::NoQuantity));
        assert_eq!(
            line("two\nlines", "1"),
            Err(OrderLineError::ControlCharacter)
        );
        assert_eq!(
            line("Milk", "1\u{7}"),
            Err(OrderLineError::ControlCharacter)
        );
        // The limits are the ones of the columns: a text of the limit is a line.
        let long = "x".repeat(MAX_LINE_CHARS);
        assert!(line(&long, "1").is_ok());
        assert_eq!(
            line(&format!("{long}x"), "1"),
            Err(OrderLineError::TooLong(MAX_LINE_CHARS))
        );
        let amount = "9".repeat(MAX_QUANTITY_CHARS);
        assert!(line("Milk", &amount).is_ok());
        assert_eq!(
            line("Milk", &format!("{amount}9")),
            Err(OrderLineError::TooLong(MAX_QUANTITY_CHARS))
        );
        // A letter of two bytes counts as one character.
        assert!(line(&"é".repeat(MAX_LINE_CHARS), "1").is_ok());
    }

    #[test]
    fn a_list_with_no_line_is_refused() {
        assert_eq!(
            NewOrderList::new(Grocer::FIRST, date(2026, 12, 10), Vec::new()),
            Err(NoLine)
        );
    }

    #[test]
    fn only_a_list_that_waits_changes_its_state() {
        use crate::domain::states::NotWaiting;
        let waiting = OrderListState::Waiting;
        assert_eq!(waiting.receive(), Ok(OrderListState::Received));
        assert_eq!(waiting.not_ordered(), Ok(OrderListState::NotOrdered));
        assert_eq!(waiting.replace(), Ok(OrderListState::Replaced));
        for end in [
            OrderListState::Received,
            OrderListState::NotOrdered,
            OrderListState::Replaced,
        ] {
            assert_eq!(end.receive(), Err(NotWaiting(end)));
            assert_eq!(end.not_ordered(), Err(NotWaiting(end)));
            assert_eq!(end.replace(), Err(NotWaiting(end)));
        }
    }

    fn named(id: i64, name: &str, size: Option<&str>) -> NamedProduct {
        NamedProduct {
            id: ProductId::new(id).expect("product"),
            name: name.to_owned(),
            size: size.map(str::to_owned),
        }
    }

    #[test]
    fn a_line_is_bought_by_its_product_by_another_size_or_by_its_words() {
        let milk = named(1, "Whole Milk", Some("1/2 gallon"));
        let eggs = named(2, "Organic Large Brown Eggs", Some("12 Count"));
        let bananas = named(3, "Bananas", None);
        let lines = [
            ComparedLine {
                text: "Whole Milk (1/2 gallon)",
                product: Some(&milk),
            },
            ComparedLine {
                text: "Organic Large Brown Eggs (12 Count)",
                product: Some(&eggs),
            },
            ComparedLine {
                text: "Bananas",
                product: Some(&bananas),
            },
            ComparedLine {
                text: "seltzer",
                product: None,
            },
            ComparedLine {
                text: "miso",
                product: None,
            },
        ];
        let receipt = [
            // The product of the line, another size of the eggs, and what "seltzer" names.
            named(1, "Whole Milk", Some("1/2 gallon")),
            named(9, "Organic Large Brown Eggs", Some("18 Count")),
            named(10, "Lime Seltzer", Some("6 pk, 12 fl oz")),
            // On no line of the list.
            named(11, "Beefsteak Tomatoes, Large", None),
        ];

        let found = compare(&lines, &receipt);

        assert_eq!(
            found.bought,
            [
                Some(BoughtBy::Product),
                Some(BoughtBy::AnotherSize),
                None,
                Some(BoughtBy::Words),
                None,
            ]
        );
        assert_eq!(found.unlisted, [ProductId::new(11).expect("product")]);
    }

    #[test]
    fn two_sizes_on_one_list_are_two_items_and_one_purchase_buys_one_of_them() {
        let half = named(1, "Whole Milk", Some("1/2 gallon"));
        let gallon = named(2, "Whole Milk", Some("1 gallon"));
        let lines = [
            ComparedLine {
                text: "Whole Milk (1/2 gallon)",
                product: Some(&half),
            },
            ComparedLine {
                text: "Whole Milk (1 gallon)",
                product: Some(&gallon),
            },
        ];
        // The receipt has the gallon only: the line of the half gallon was not bought.
        let found = compare(&lines, &[named(2, "Whole Milk", Some("1 gallon"))]);
        assert_eq!(found.bought, [None, Some(BoughtBy::Product)]);
        assert!(found.unlisted.is_empty());
        // With no receipt product, no line is bought and nothing is unlisted.
        let nothing = compare(&lines, &[]);
        assert_eq!(nothing.bought, [None, None]);
        assert!(nothing.unlisted.is_empty());
    }

    #[test]
    fn a_list_with_no_receipt_is_asked_about_after_24_hours_and_a_sync() {
        let at = |text: &str| text.parse::<Timestamp>().expect("a time");
        let list = StoredOrderList {
            id: OrderListId::new(1).expect("id"),
            grocer: Grocer::FIRST,
            saved_on: date(2026, 12, 3),
            saved_at: at("2026-12-03T15:00:00Z"),
            state: OrderListState::Waiting,
            set_aside: None,
            still_coming_at: None,
            lines: Vec::new(),
        };
        let sync = Some(at("2026-12-03T16:00:00Z"));
        // 24 hours after the list and a sync after the list: the program asks. One minute
        // before the 24 hours: not yet.
        assert!(list.asks_if_placed(at("2026-12-04T15:00:00Z"), sync));
        assert!(!list.asks_if_placed(at("2026-12-04T14:59:00Z"), sync));
        // No sync, or a sync of before the list, says nothing about its receipt.
        let later = at("2026-12-06T09:00:00Z");
        assert!(!list.asks_if_placed(later, None));
        assert!(!list.asks_if_placed(later, Some(at("2026-12-03T14:00:00Z"))));

        // "Yes, it's still coming" after that sync: asked again only after a later sync.
        let answered = StoredOrderList {
            still_coming_at: Some(at("2026-12-04T16:00:00Z")),
            ..list.clone()
        };
        assert!(!answered.asks_if_placed(later, sync));
        assert!(answered.asks_if_placed(later, Some(at("2026-12-05T09:00:00Z"))));

        // A list that does not wait, and one that the person changes, are not asked about.
        for other in [
            StoredOrderList {
                state: OrderListState::Received,
                ..list.clone()
            },
            StoredOrderList {
                state: OrderListState::NotOrdered,
                ..list.clone()
            },
            StoredOrderList {
                set_aside: Some(SetAside::Changing),
                ..list.clone()
            },
        ] {
            assert!(!other.asks_if_placed(later, sync));
        }
        // A list that was set aside for another order is asked about.
        let another = StoredOrderList {
            set_aside: Some(SetAside::Another),
            ..list
        };
        assert!(another.asks_if_placed(later, sync));
    }
}
