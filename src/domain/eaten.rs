//! What the household eats most: the dishes of the restaurant orders, counted (ADR 0027).
//!
//! A dish is what was ordered, and that is the name of the menu and the options that were
//! chosen with it. The 53 orders of a "Margherita Pizza" of the maintainer were each a large
//! pizza with pepperoni: a list by the name of the menu alone says the wrong thing. So the
//! report gives each dish with the options that it usually has.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use jiff::civil::Date;
use regex::Regex;
use rust_decimal::{Decimal, RoundingStrategy};

use super::money::{Money, Quantity};
use super::pattern::fixed;

/// One dish line of a restaurant order, as the store holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DishLine {
    /// The order that the line is of: its number in the store.
    pub order: i64,
    /// The restaurant of the order.
    pub restaurant: String,
    /// The day of the order.
    pub ordered_on: Date,
    /// The name of the dish as the receipt printed it.
    pub name: String,
    /// The options of the dish as the receipt printed them; `None` when it printed none.
    pub detail: Option<String>,
    /// How many were ordered.
    pub quantity: Quantity,
    /// The price of the line, for the quantity.
    pub price: Money,
}

/// What kind of thing an option says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OptionKind {
    /// How much: `Large`, `Pint`, `Regular Roll`.
    Size,
    /// What is in or on the dish: `Pepperoni`, `Brown Rice`.
    Choice,
}

/// An option of a dish with the number of orders that have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionCount {
    /// The option as a receipt printed it, without a price and without a note in parentheses.
    pub text: String,
    /// Whether it is a size or a choice.
    pub kind: OptionKind,
    /// On how many orders of the dish the option is.
    pub orders: usize,
}

/// One dish of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eaten {
    /// The name of the dish, without the number of the menu.
    pub name: String,
    /// On how many orders the dish is.
    pub orders: usize,
    /// How many were ordered in all.
    pub times: Decimal,
    /// At how many restaurants.
    pub places: usize,
    /// The day of the latest order.
    pub last: Date,
    /// The median price of one, over the lines of the dish; `None` when no line has a price
    /// that divides.
    pub price_of_one: Option<Money>,
    /// The options that are on a half of the orders or more, the most frequent first.
    pub usually: Vec<OptionCount>,
    /// The options that are on a fifth of the orders or more and on fewer than a half.
    pub sometimes: Vec<OptionCount>,
    /// Whether the name is one of a drink.
    pub drink: bool,
}

/// A number of the menu before the name of a dish: `74. `, `E3. `, `002. `.
static MENU_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^[A-Za-z]{0,2}\d{1,3}[A-Za-z]?\.\s+"));
/// A note in parentheses in an option: `(Whole Pizza)`, `(+ $3.99)`.
static IN_PARENTHESES: LazyLock<Regex> = LazyLock::new(|| fixed(r"\([^)]*\)"));
/// An amount in an option.
static AMOUNT: LazyLock<Regex> = LazyLock::new(|| fixed(r"\+?\s*\$\s*[\d,]+(?:\.\d{2})?"));

/// The first word of an option that says a size.
const SIZE_WORDS: &[&str] = &[
    "small", "medium", "large", "regular", "personal", "pint", "quart", "half", "full", "single",
    "double", "xl", "sm", "lg", "md",
];

/// Words that say that a dish is a drink. A drink is ordered with a meal and is not cooked.
const DRINK_WORDS: &[&str] = &[
    "soda",
    "coke",
    "cola",
    "pepsi",
    "sprite",
    "water",
    "coffee",
    "tea",
    "latte",
    "cappuccino",
    "capp",
    "mocha",
    "espresso",
    "juice",
    "lemonade",
    "jarritos",
    "snapple",
    "seltzer",
    "beer",
    "wine",
    "ale",
    "smoothie",
    "shake",
    "chai",
    "milkshake",
    "galvanina",
    "liter",
];

/// The name of a dish without the number of the menu, with one space between its words.
pub fn dish_name(printed: &str) -> String {
    let printed = printed.trim();
    let name = MENU_NUMBER.replace(printed, "");
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The options of a dish from the text that a receipt printed after its name. The options
/// stand between bullets or semicolons. A note in parentheses and an amount are no part of an
/// option: `Pepperoni (Left Half) (+ $2.75)` is the option `Pepperoni`.
pub fn options(detail: &str) -> Vec<(String, OptionKind)> {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for part in detail.split(['\u{2022}', ';']) {
        let part = IN_PARENTHESES.replace_all(part, " ");
        let part = AMOUNT.replace_all(&part, " ");
        let text = part
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .trim_matches([',', ':', '-', ' '])
            .to_owned();
        if text.is_empty() || !seen.insert(text.to_lowercase()) {
            continue;
        }
        let first = text.split_whitespace().next().unwrap_or("").to_lowercase();
        let kind = if SIZE_WORDS.contains(&first.as_str()) {
            OptionKind::Size
        } else {
            OptionKind::Choice
        };
        found.push((text, kind));
    }
    found
}

/// Words that say that a dish is a thing to eat, also when a drink word is beside them:
/// a coffee cake is a cake.
const FOOD_WORDS: &[&str] = &[
    "cake", "cookie", "cookies", "bread", "muffin", "donut", "pie", "tart", "churros", "float",
    "brownie", "bar", "bars",
];

/// Whether the name of a dish is one of a drink: one of its words is a drink word, or the
/// name is a hot chocolate, and none of its words is a food word.
pub fn is_drink(name: &str) -> bool {
    let name = name.to_lowercase();
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let drink =
        words.iter().any(|word| DRINK_WORDS.contains(word)) || name.contains("hot chocolate");
    drink && !words.iter().any(|word| FOOD_WORDS.contains(word))
}

/// The median of prices; of two in the middle, the lower.
fn median(mut prices: Vec<Decimal>) -> Option<Decimal> {
    prices.sort_unstable();
    let middle = prices.len().checked_sub(1)? / 2;
    prices.get(middle).copied()
}

/// The dishes of the lines, the one on the most orders first. Two lines are one dish when
/// their names are the same without the number of the menu and without regard to capitals.
/// A name that the store of a shop gives to an amount that was typed, `Custom Amount`, is no
/// dish.
pub fn most_eaten(lines: &[DishLine]) -> Vec<Eaten> {
    struct Group<'a> {
        names: BTreeMap<String, usize>,
        orders: BTreeSet<i64>,
        places: BTreeSet<&'a str>,
        times: Decimal,
        last: Date,
        prices: Vec<Decimal>,
        options: BTreeMap<String, (String, OptionKind, BTreeSet<i64>)>,
    }
    let mut groups: BTreeMap<String, Group<'_>> = BTreeMap::new();
    for line in lines {
        let name = dish_name(&line.name);
        let key = name.to_lowercase();
        if key.is_empty() || key == "custom amount" {
            continue;
        }
        let group = groups.entry(key).or_insert_with(|| Group {
            names: BTreeMap::new(),
            orders: BTreeSet::new(),
            places: BTreeSet::new(),
            times: Decimal::ZERO,
            last: line.ordered_on,
            prices: Vec::new(),
            options: BTreeMap::new(),
        });
        let seen = group.names.entry(name).or_default();
        *seen = seen.saturating_add(1);
        group.orders.insert(line.order);
        group.places.insert(line.restaurant.as_str());
        group.times = group.times.saturating_add(line.quantity.as_decimal());
        group.last = group.last.max(line.ordered_on);
        if let Some(one) = line
            .price
            .as_decimal()
            .checked_div(line.quantity.as_decimal())
        {
            // The one rounding of this module: to the cent, half away from zero.
            group
                .prices
                .push(one.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero));
        }
        for (text, kind) in line.detail.as_deref().map(options).unwrap_or_default() {
            group
                .options
                .entry(text.to_lowercase())
                .or_insert_with(|| (text, kind, BTreeSet::new()))
                .2
                .insert(line.order);
        }
    }

    let mut eaten: Vec<Eaten> = groups
        .into_values()
        .map(|group| {
            let orders = group.orders.len();
            // The name that the receipts print most; of two, the first in the alphabet.
            let name = group
                .names
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .map(|(name, _)| name.clone())
                .unwrap_or_default();
            let mut counted: Vec<OptionCount> = group
                .options
                .into_values()
                .map(|(text, kind, on)| OptionCount {
                    text,
                    kind,
                    orders: on.len(),
                })
                .collect();
            counted.sort_by(|a, b| b.orders.cmp(&a.orders).then_with(|| a.text.cmp(&b.text)));
            // On a half of the orders or more: usually. On a fifth or more: sometimes.
            let (usually, rest): (Vec<_>, Vec<_>) = counted
                .into_iter()
                .partition(|option| option.orders.saturating_mul(2) >= orders);
            let sometimes = rest
                .into_iter()
                .filter(|option| option.orders.saturating_mul(5) >= orders)
                .collect();
            Eaten {
                drink: is_drink(&name),
                name,
                orders,
                times: group.times,
                places: group.places.len(),
                last: group.last,
                price_of_one: median(group.prices).and_then(|p| Money::from_decimal(p).ok()),
                usually,
                sometimes,
            }
        })
        .collect();
    eaten.sort_by(|a, b| {
        b.orders
            .cmp(&a.orders)
            .then_with(|| b.last.cmp(&a.last))
            .then_with(|| a.name.cmp(&b.name))
    });
    eaten
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn line(
        order: i64,
        place: &str,
        day: i8,
        name: &str,
        detail: Option<&str>,
        price: &str,
    ) -> DishLine {
        DishLine {
            order,
            restaurant: place.to_owned(),
            ordered_on: date(2026, 3, day),
            name: name.to_owned(),
            detail: detail.map(str::to_owned),
            quantity: Quantity::parse("1").unwrap(),
            price: Money::parse(price).unwrap(),
        }
    }

    #[test]
    fn the_name_of_a_dish_has_no_number_of_the_menu() {
        assert_eq!(
            dish_name("74. Chicken with Broccoli"),
            "Chicken with Broccoli"
        );
        assert_eq!(dish_name("E3. Coconut  Rice "), "Coconut Rice");
        assert_eq!(dish_name("002. Wonton Soup"), "Wonton Soup");
        // The control: a number that is a part of the name stays.
        assert_eq!(
            dish_name("10 Piece Buffalo Chicken Wings"),
            "10 Piece Buffalo Chicken Wings"
        );
        assert_eq!(dish_name("2 Liter Soda"), "2 Liter Soda");
        assert_eq!(dish_name("7. "), "7.");
    }

    #[test]
    fn an_option_has_no_price_and_no_note_and_a_size_is_told_from_a_choice() {
        assert_eq!(
            options(
                "Large (+ $24.99) \u{2022} Pepperoni (Left Half) (+ $2.75) \u{2022} Sausage (Right Half) (+ $2.75)"
            ),
            [
                ("Large".to_owned(), OptionKind::Size),
                ("Pepperoni".to_owned(), OptionKind::Choice),
                ("Sausage".to_owned(), OptionKind::Choice),
            ]
        );
        assert_eq!(
            options("Regular Roll"),
            [("Regular Roll".to_owned(), OptionKind::Size)]
        );
        // The options of a counter receipt stand between semicolons; one that is there two
        // times counts one time, and a text of signs only is none.
        assert_eq!(
            options("Oat milk; oat milk; $0.50; -"),
            [("Oat milk".to_owned(), OptionKind::Choice)]
        );
        assert!(options("").is_empty());
    }

    #[test]
    fn a_dish_is_given_with_the_options_that_it_usually_has() {
        // Five orders of one pizza at two places: pepperoni on each, large on three,
        // sausage on one.
        let lines = [
            line(1, "A", 1, "Margherita Pizza", Some("Pepperoni"), "20.00"),
            line(
                2,
                "A",
                2,
                "1. margherita pizza",
                Some("Large (+ $24.99) \u{2022} Pepperoni (Whole Pizza) (+ $3.99)"),
                "30.00",
            ),
            line(
                3,
                "B",
                3,
                "Margherita Pizza",
                Some("Large \u{2022} Pepperoni (Left Half) \u{2022} Sausage (Right Half)"),
                "32.00",
            ),
            line(
                4,
                "B",
                9,
                "Margherita Pizza",
                Some("Large \u{2022} Pepperoni"),
                "31.00",
            ),
            line(
                5,
                "A",
                4,
                "Margherita Pizza",
                Some("Pepperoni (+ $5.00)"),
                "21.00",
            ),
            line(5, "A", 4, "Garlic Knots", None, "6.00"),
        ];
        let eaten = most_eaten(&lines);
        assert_eq!(eaten.len(), 2);
        let pizza = &eaten[0];
        assert_eq!(pizza.name, "Margherita Pizza");
        assert_eq!((pizza.orders, pizza.places), (5, 2));
        assert_eq!(pizza.times, Decimal::from(5));
        assert_eq!(pizza.last, date(2026, 3, 9));
        // The median of 20, 21, 30, 31 and 32.
        assert_eq!(pizza.price_of_one, Some(Money::parse("30.00").unwrap()));
        let texts = |options: &[OptionCount]| -> Vec<(String, usize)> {
            options.iter().map(|o| (o.text.clone(), o.orders)).collect()
        };
        assert_eq!(
            texts(&pizza.usually),
            [("Pepperoni".to_owned(), 5), ("Large".to_owned(), 3)]
        );
        assert_eq!(pizza.usually[1].kind, OptionKind::Size);
        // One of five is a fifth: sometimes.
        assert_eq!(texts(&pizza.sometimes), [("Sausage".to_owned(), 1)]);
        assert!(!pizza.drink);
        assert_eq!(eaten[1].name, "Garlic Knots");
        assert!(eaten[1].usually.is_empty() && eaten[1].sometimes.is_empty());
    }

    #[test]
    fn the_shares_of_usually_and_sometimes_have_their_limits() {
        // Ten orders. An option on five is usually; on four and on two, sometimes; on one,
        // neither.
        let mut lines = Vec::new();
        for order in 1..=10_i64 {
            let mut options = Vec::new();
            if order <= 5 {
                options.push("Five");
            }
            if order <= 4 {
                options.push("Four");
            }
            if order <= 2 {
                options.push("Two");
            }
            if order <= 1 {
                options.push("One");
            }
            let detail = options.join(" \u{2022} ");
            lines.push(line(order, "A", 1, "Soup", Some(&detail), "5.00"));
        }
        let soup = &most_eaten(&lines)[0];
        let texts = |options: &[OptionCount]| -> Vec<String> {
            options.iter().map(|o| o.text.clone()).collect()
        };
        assert_eq!(texts(&soup.usually), ["Five"]);
        assert_eq!(texts(&soup.sometimes), ["Four", "Two"]);
    }

    #[test]
    fn a_drink_is_marked_and_an_amount_that_was_typed_is_no_dish() {
        for name in [
            "Canned Soda",
            "2 Liter Soda",
            "Iced Coffee",
            "Chai Latte",
            "Jarritos",
        ] {
            assert!(is_drink(name), "{name}");
        }
        // The control: a dish with the letters of a drink word inside a word is no drink.
        assert!(is_drink("Hot Chocolate 12oz") && is_drink("Large Chocolate Milkshake"));
        // A food word wins over a drink word: these are things to eat.
        for name in [
            "Coffee Cake",
            "Chocolate Chip Cookie",
            "Churros con Chocolate",
            "Tea Bread",
        ] {
            assert!(!is_drink(name), "{name}");
        }
        for name in ["Steak Taco", "Pale Lentil Stew", "Teriyaki Salmon"] {
            assert!(!is_drink(name), "{name}");
        }
        let lines = [
            line(1, "A", 1, "Custom Amount", None, "5.00"),
            line(2, "A", 1, "Iced Coffee", None, "4.00"),
        ];
        let eaten = most_eaten(&lines);
        assert_eq!(eaten.len(), 1);
        assert!(eaten[0].drink);
    }

    #[test]
    fn the_price_of_one_is_the_price_of_the_line_by_its_quantity() {
        let mut two = line(1, "A", 1, "Roll", None, "13.01");
        two.quantity = Quantity::parse("2").unwrap();
        let eaten = most_eaten(&[two]);
        // 6.505 is 6.51, half away from zero.
        assert_eq!(eaten[0].price_of_one, Some(Money::parse("6.51").unwrap()));
        assert_eq!(eaten[0].times, Decimal::from(2));
        assert!(most_eaten(&[]).is_empty());
    }

    #[test]
    fn the_dish_of_the_most_orders_is_first_and_then_the_latest() {
        let lines = [
            line(1, "A", 1, "Old", None, "1.00"),
            line(2, "A", 5, "New", None, "1.00"),
            line(3, "A", 2, "Often", None, "1.00"),
            line(4, "A", 3, "Often", None, "1.00"),
        ];
        let names: Vec<_> = most_eaten(&lines).into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Often", "New", "Old"]);
    }
}
