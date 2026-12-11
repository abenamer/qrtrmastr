//! The order list (ADR 0039): the ticked rows of the next order that a person stored with
//! "I'm ready to order". It waits for its receipt and is then compared with it.

use jiff::Timestamp;
use jiff::civil::Date;
use thiserror::Error;

use super::ids::{OrderListId, ProductId};
use super::states::{ListOrigin, OrderListState, SetAside};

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
    saved_on: Date,
    lines: Vec<OrderLine>,
}

impl NewOrderList {
    /// The list of `saved_on` with `lines`. The caller supplies the day.
    ///
    /// # Errors
    ///
    /// [`NoLine`] when `lines` is empty.
    pub fn new(saved_on: Date, lines: Vec<OrderLine>) -> Result<Self, NoLine> {
        if lines.is_empty() {
            return Err(NoLine);
        }
        Ok(Self { saved_on, lines })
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
    /// The day on which the person said "I'm ready to order".
    pub saved_on: Date,
    /// The time at which the list was stored.
    pub saved_at: Timestamp,
    /// Where the list is in its lifecycle.
    pub state: OrderListState,
    /// Why the list no longer holds the screen; `None` for a list that holds it while it
    /// waits.
    pub set_aside: Option<SetAside>,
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
        let list = NewOrderList::new(date(2026, 12, 10), vec![milk.clone(), miso]).expect("a list");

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
            NewOrderList::new(date(2026, 12, 10), Vec::new()),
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
}
