//! The basket of a dish: what to buy to cook it at home (ADR 0030).
//!
//! A basket is a list for shopping, not the recipe again. It leads with the things that the
//! dish is made of and puts the things of a pantry, such as salt and oil, in one line after
//! them. It has no amounts; the recipe has them. A home swap is applied first, so the basket
//! names what the household uses. Each thing is matched to a product of the grocery orders
//! when the household bought one of that kind; until then the basket names the thing in
//! plain words, and a later receipt gives it its product.

use std::collections::BTreeSet;

use jiff::civil::Date;
use rust_decimal::RoundingStrategy;

use super::eaten::Eaten;
use super::money::{Money, Quantity};
use super::recipe::{Ingredient, Recipe, RecipeBook};
use super::states::SoldBy;
use super::swap::{Swap, is_of_the_kind, swap_for, words};

/// One product of the grocery orders, as the match reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bought {
    /// The name of the product without its size. The match reads it.
    pub name: String,
    /// The name with its size as the latest receipt printed it. The basket shows it.
    pub shown: String,
    /// The latest delivery date of an order with the product.
    pub last: Date,
    /// On how many orders the product is.
    pub orders: usize,
    /// The price last paid for one pack, or for the weight of the latest line: see
    /// [`price_last_paid`].
    pub price: Money,
}

/// What the things of a dish cost at the prices last paid. The sum is of whole packs and
/// not of the amounts that the recipe uses, and the pantry is not in it, so it is no price
/// of one meal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeCost {
    /// How many things the dish needs bought, the things that a basket above lists too.
    pub things: usize,
    /// How many of them have a product with a price.
    pub priced: usize,
    /// The sum of the prices last paid for those.
    pub sum: Money,
}

/// What the household pays when it orders the dish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ordered {
    /// The name of the dish on the orders.
    pub dish: String,
    /// The median price of one.
    pub price_of_one: Money,
    /// On how many orders the dish is.
    pub orders: usize,
}

/// One thing to buy for a dish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// What to buy, after the home swap: `brown rice`.
    pub want: String,
    /// What the recipe says, when a home swap changed it: `sushi rice`.
    pub recipe_says: Option<String>,
    /// Whether the recipe says that the thing can be left out.
    pub optional: bool,
    /// The product of that kind that the household bought last; `None` when it bought none.
    pub bought: Option<Bought>,
    /// The dishes later in the basket that need the thing too.
    pub also_for: Vec<String>,
}

/// The basket of one dish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DishBasket {
    /// The name of the recipe.
    pub dish: String,
    /// The things to buy, in the order of the recipe.
    pub to_buy: Vec<Line>,
    /// The things that a dish earlier in the basket lists already.
    pub listed_above: Vec<String>,
    /// The things of a pantry, which the household has in most weeks.
    pub pantry: Vec<String>,
    /// How much the recipe makes, as its page says.
    pub makes: String,
    /// What the things to buy cost at the prices last paid.
    pub at_home: HomeCost,
    /// What the dish costs ordered; `None` when no order has a dish of the recipe with a
    /// price.
    pub ordered: Option<Ordered>,
}

/// The price last paid for a product, from its latest line. For a product that is sold by
/// the piece it is the price of one: the price of the line by its quantity, to the cent,
/// half away from zero. For a product that is sold by weight it is the price of the line,
/// which is what the household paid for the weight that it takes. A result that no amount
/// holds leaves the price of the line.
pub fn price_last_paid(line_price: Money, quantity: Quantity, sold_by: SoldBy) -> Money {
    match sold_by {
        SoldBy::Weight => line_price,
        SoldBy::Each => line_price
            .as_decimal()
            .checked_div(quantity.as_decimal())
            .map(|one| one.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero))
            .and_then(|one| Money::new(one, line_price.currency()).ok())
            .unwrap_or(line_price),
    }
}

/// The kinds of thing that a pantry has. A thing of one of these kinds is in the line of
/// the pantry and not in the list to buy.
const PANTRY: &[&str] = &[
    "salt",
    "pepper",
    "sugar",
    "oil",
    "vinegar",
    "flour",
    "cornstarch",
    "cornmeal",
    "yeast",
    "soy sauce",
    "oregano",
    "turmeric",
    "sesame seeds",
];

/// The things that no one buys for a recipe.
const NEVER_BOUGHT: &[&str] = &["water"];

/// The words at the end of a name that say the form of the thing and not its kind:
/// `Salmon Fillet` is a salmon.
const FORM_WORDS: &[&str] = &["fillet", "cheese", "pack"];

/// The words of a name that say its kind: the text before the first comma, parenthesis,
/// ` with ` or ` in `, without a form word at its end. `Red Onion, Large` gives `red onion`;
/// `Hummus with Olive Oil` gives `hummus`.
pub(super) fn kind_words(name: &str) -> Vec<String> {
    let lower = name.to_lowercase();
    let head = [",", "(", " with ", " in "]
        .iter()
        .filter_map(|mark| lower.find(mark))
        .min()
        .and_then(|end| lower.get(..end))
        .unwrap_or(&lower);
    let mut found = words(head);
    while found.len() > 1
        && found
            .last()
            .is_some_and(|last| FORM_WORDS.contains(&last.as_str()))
    {
        found.pop();
    }
    found
}

/// Whether a thing is of one of the kinds of a list.
fn is_one_of(kinds: &[&str], thing: &[String]) -> bool {
    kinds.iter().any(|kind| is_of_the_kind(&words(kind), thing))
}

/// The product for a thing: of the products of that kind, the one that the household
/// bought last, and of two of one day the one on more orders. The latest is the one that
/// the shop sells now.
fn product_for<'a>(want: &[String], bought: &'a [Bought]) -> Option<&'a Bought> {
    bought
        .iter()
        .filter(|product| is_of_the_kind(want, &kind_words(&product.name)))
        .max_by(|a, b| (a.last, a.orders).cmp(&(b.last, b.orders)))
}

/// The products in the order of the list of what the household buys: the one on the most
/// orders first; of two on as many orders, the one that was bought later; of two of one
/// day, by name, and two sizes of one name by the name with the size.
pub fn most_bought_first(mut products: Vec<Bought>) -> Vec<Bought> {
    products.sort_by(|a, b| {
        (b.orders, b.last, a.name.as_str(), a.shown.as_str()).cmp(&(
            a.orders,
            a.last,
            b.name.as_str(),
            b.shown.as_str(),
        ))
    });
    products
}

/// Whether a line of the next order is the thing to buy: the name of a product, or what a
/// person added, is of the kind of the thing. It is the test that finds the product of a
/// thing, so `egg` is `Organic Large Brown Eggs (12 Count)` and `2 eggs, beaten`, and
/// `rice` is not `Rice Vinegar`.
pub fn is_the_thing(thing: &str, line_of_the_order: &str) -> bool {
    is_of_the_kind(&kind_words(thing), &kind_words(line_of_the_order))
}

/// The ingredients of a recipe and of the recipes that it needs, its own first.
fn all_ingredients<'a>(recipe: &'a Recipe, book: &'a RecipeBook) -> Vec<&'a Ingredient> {
    let mut seen = BTreeSet::from([recipe.name.to_lowercase()]);
    let mut waiting = vec![recipe];
    let mut found = Vec::new();
    while let Some(next) = waiting.pop() {
        found.extend(&next.ingredients);
        // A recipe that two recipes need, or a ring of recipes, is read one time.
        for used in next.uses.iter().rev() {
            if let Some(used) = book.named(used)
                && seen.insert(used.name.to_lowercase())
            {
                waiting.push(used);
            }
        }
    }
    found
}

/// The dish of a recipe as the orders have it: of the dishes that the recipe is for, the
/// one on the most orders that has a price.
fn ordered_as(recipe: &Recipe, eaten: &[Eaten]) -> Option<Ordered> {
    eaten
        .iter()
        .filter(|dish| {
            recipe
                .dishes
                .iter()
                .any(|d| d.eq_ignore_ascii_case(&dish.name))
        })
        .filter_map(|dish| Some((dish, dish.price_of_one?)))
        .max_by_key(|(dish, _)| dish.orders)
        .map(|(dish, price_of_one)| Ordered {
            dish: dish.name.clone(),
            price_of_one,
            orders: dish.orders,
        })
}

/// The baskets of the chosen recipes, in their order. A thing that two dishes need is in
/// the list of the first, which names the other, and the second says that it is above. The
/// cost of a dish counts each thing that the dish needs, also one that is listed above.
pub fn baskets(
    chosen: &[&Recipe],
    book: &RecipeBook,
    swaps: &[Swap],
    bought: &[Bought],
    eaten: &[Eaten],
) -> Vec<DishBasket> {
    let mut out: Vec<DishBasket> = Vec::new();
    for recipe in chosen {
        let mut basket = DishBasket {
            dish: recipe.name.clone(),
            to_buy: Vec::new(),
            listed_above: Vec::new(),
            pantry: Vec::new(),
            makes: recipe.makes.clone(),
            at_home: HomeCost {
                things: 0,
                priced: 0,
                sum: Money::ZERO,
            },
            ordered: ordered_as(recipe, eaten),
        };
        let mut in_this_dish = BTreeSet::new();
        for ingredient in all_ingredients(recipe, book) {
            let swap = swap_for(swaps, ingredient);
            let want = swap.map_or(ingredient.item.as_str(), Swap::at_home);
            let kind = kind_words(want);
            if is_one_of(NEVER_BOUGHT, &kind) || !in_this_dish.insert(want.to_owned()) {
                continue;
            }
            if is_one_of(PANTRY, &kind) {
                basket.pantry.push(want.to_owned());
                continue;
            }
            let product = product_for(&kind, bought);
            basket.at_home.things = basket.at_home.things.saturating_add(1);
            // A price in another currency, or a sum that no amount holds, is no price here.
            if let Some(sum) = product.and_then(|p| basket.at_home.sum.checked_add(p.price).ok()) {
                basket.at_home.priced = basket.at_home.priced.saturating_add(1);
                basket.at_home.sum = sum;
            }
            let earlier = out
                .iter_mut()
                .flat_map(|dish| dish.to_buy.iter_mut())
                .find(|line| line.want == want);
            if let Some(earlier) = earlier {
                earlier.also_for.push(recipe.name.clone());
                basket.listed_above.push(want.to_owned());
                continue;
            }
            basket.to_buy.push(Line {
                want: want.to_owned(),
                recipe_says: swap.map(|_| ingredient.item.clone()),
                optional: ingredient.optional,
                bought: product.cloned(),
                also_for: Vec::new(),
            });
        }
        out.push(basket);
    }
    out
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn ingredient(item: &str) -> Ingredient {
        Ingredient {
            part: None,
            item: item.to_owned(),
            amount: "1".to_owned(),
            detail: None,
            optional: false,
        }
    }

    fn recipe(name: &str, uses: &[&str], items: &[&str]) -> Recipe {
        Recipe {
            name: name.to_owned(),
            dishes: Vec::new(),
            makes: "2".to_owned(),
            source: "Example".to_owned(),
            title: name.to_owned(),
            url: "https://example.com/r".to_owned(),
            read_on: date(2026, 11, 30),
            note: None,
            uses: uses.iter().map(|&u| u.to_owned()).collect(),
            ingredients: items.iter().map(|item| ingredient(item)).collect(),
        }
    }

    fn product(name: &str, last: Date, orders: usize) -> Bought {
        Bought {
            name: name.to_owned(),
            shown: format!("{name} (1ct)"),
            last,
            orders,
            price: Money::from_cents(250),
        }
    }

    fn book() -> RecipeBook {
        RecipeBook::new(vec![
            recipe(
                "Sushi rice",
                &[],
                &["sushi rice", "rice vinegar", "sugar", "water"],
            ),
            recipe(
                "Tuna roll",
                &["Sushi rice"],
                &["tuna, sashimi grade", "nori", "soy sauce"],
            ),
            recipe(
                "Salmon roll",
                &["Sushi rice"],
                &["salmon, sashimi grade", "nori", "avocado"],
            ),
        ])
        .unwrap()
    }

    fn wants(basket: &DishBasket) -> Vec<&str> {
        basket.to_buy.iter().map(|l| l.want.as_str()).collect()
    }

    #[test]
    fn the_list_of_what_is_bought_has_the_product_on_the_most_orders_first() {
        let product = |name: &str, orders: usize, day: i8| Bought {
            name: name.to_owned(),
            shown: name.to_owned(),
            last: date(2026, 3, day),
            orders,
            price: Money::ZERO,
        };
        let listed = most_bought_first(vec![
            Bought {
                shown: "Seltzer (6 pk)".to_owned(),
                ..product("Seltzer", 1, 3)
            },
            Bought {
                shown: "Seltzer (12 pk)".to_owned(),
                ..product("Seltzer", 1, 3)
            },
            product("Bread", 5, 3),
            product("Apples", 5, 3),
            product("Milk", 5, 10),
            product("Eggs", 9, 1),
        ]);
        let names: Vec<&str> = listed.iter().map(|p| p.shown.as_str()).collect();
        // The most orders; then the later day; then the name; then the name with its size.
        assert_eq!(
            names,
            [
                "Eggs",
                "Milk",
                "Apples",
                "Bread",
                "Seltzer (12 pk)",
                "Seltzer (6 pk)"
            ]
        );
        assert!(most_bought_first(Vec::new()).is_empty());
    }

    #[test]
    fn a_line_of_the_next_order_is_a_thing_when_it_is_of_the_kind_of_the_thing() {
        // The name of a product, with its size or its form.
        assert!(is_the_thing("egg", "Organic Large Brown Eggs (12 Count)"));
        assert!(is_the_thing(
            "beefsteak tomatoes",
            "Beefsteak Tomatoes, Large"
        ));
        assert!(is_the_thing("salmon", "Salmon Fillet"));
        // What a person added: the line of a recipe, or a plain name.
        assert!(is_the_thing("egg", "2 eggs, beaten"));
        assert!(is_the_thing("ginger", "1 teaspoon minced fresh ginger"));
        assert!(is_the_thing("brown rice", "brown rice"));
        // Another kind with a word of the thing is not the thing, and a kind is not its
        // narrower thing: brown rice is not covered by a white rice.
        assert!(!is_the_thing("rice", "Rice Vinegar"));
        assert!(!is_the_thing("brown rice", "White Rice"));
        assert!(!is_the_thing("egg", "Eggplant"));
        assert!(!is_the_thing("egg", ""));
        assert!(!is_the_thing("", "Eggs"));
    }

    #[test]
    fn a_basket_leads_with_the_dish_and_puts_the_pantry_after_it_and_has_no_water() {
        let book = book();
        let made = baskets(&[book.named("Tuna roll").unwrap()], &book, &[], &[], &[]);
        let [tuna] = made.as_slice() else {
            panic!("one dish, one basket");
        };
        // The things of the recipe that the roll needs are read too.
        assert_eq!(wants(tuna), ["tuna, sashimi grade", "nori", "sushi rice"]);
        assert_eq!(tuna.pantry, ["soy sauce", "rice vinegar", "sugar"]);
        assert!(tuna.listed_above.is_empty());
    }

    #[test]
    fn a_home_swap_names_what_to_buy_and_keeps_what_the_recipe_says() {
        let book = book();
        let swaps = [Swap::new("rice", "brown rice", false).unwrap()];
        let made = baskets(&[book.named("Tuna roll").unwrap()], &book, &swaps, &[], &[]);
        let rice = made
            .iter()
            .flat_map(|b| &b.to_buy)
            .find(|l| l.want == "brown rice")
            .unwrap();
        assert_eq!(rice.recipe_says.as_deref(), Some("sushi rice"));
        // The control: the vinegar of rice is no rice and stays in the pantry.
        assert!(
            made.iter()
                .any(|b| b.pantry.contains(&"rice vinegar".to_owned()))
        );
        // A swap to a thing of the pantry moves the thing there.
        let swaps = [Swap::new("nori", "sesame oil", false).unwrap()];
        let made = baskets(&[book.named("Tuna roll").unwrap()], &book, &swaps, &[], &[]);
        assert!(made.iter().all(|b| !wants(b).contains(&"sesame oil")));
        assert!(
            made.iter()
                .any(|b| b.pantry.contains(&"sesame oil".to_owned()))
        );
    }

    #[test]
    fn a_thing_for_two_dishes_is_in_the_first_basket_and_named_in_the_second() {
        let book = book();
        let chosen = [
            book.named("Tuna roll").unwrap(),
            book.named("Salmon roll").unwrap(),
        ];
        let made = baskets(&chosen, &book, &[], &[], &[]);
        let [tuna, salmon] = made.as_slice() else {
            panic!("two dishes, two baskets");
        };
        let nori = tuna.to_buy.iter().find(|l| l.want == "nori").unwrap();
        assert_eq!(nori.also_for, ["Salmon roll"]);
        assert_eq!(wants(salmon), ["salmon, sashimi grade", "avocado"]);
        assert_eq!(salmon.listed_above, ["nori", "sushi rice"]);
        // The tuna is for one dish.
        assert!(tuna.to_buy.iter().any(|l| l.also_for.is_empty()));
    }

    #[test]
    fn a_thing_gets_the_product_of_its_kind_that_was_bought_last() {
        let old = date(2020, 1, 5);
        let new = date(2026, 3, 1);
        let bought = [
            product("Sushi Chef Nori (Toasted Seaweed Sheets)", old, 3),
            product("Roasted Seaweed Snack, Nori", new, 9),
            product("Ora King Salmon Fillet", old, 61),
            product("Atlantic Salmon Fillet, Center Cut", new, 2),
            product("Smoked Salmon Cream Cheese", new, 50),
            product("Hummus with Avocado", new, 4),
            product("Avocado Oil Potato Chips", new, 33),
            product("Hass Avocados, Ready-to-Eat", old, 1),
        ];
        let book = book();
        let made = baskets(
            &[book.named("Salmon roll").unwrap()],
            &book,
            &[],
            &bought,
            &[],
        );
        let shown = |want: &str| {
            made.iter()
                .flat_map(|b| &b.to_buy)
                .find(|l| l.want == want)
                .and_then(|l| l.bought.as_ref())
                .map(|b| b.name.as_str())
        };
        // The text after a comma or in parentheses is not the kind.
        assert_eq!(
            shown("nori"),
            Some("Sushi Chef Nori (Toasted Seaweed Sheets)")
        );
        // Of two salmons the later one; `Fillet` is a form; the cream cheese is no salmon.
        assert_eq!(
            shown("salmon, sashimi grade"),
            Some("Atlantic Salmon Fillet, Center Cut")
        );
        // A hummus with avocado and chips of its oil are no avocado; the plural is.
        assert_eq!(shown("avocado"), Some("Hass Avocados, Ready-to-Eat"));
        // No rice was bought: the thing stays in plain words.
        assert_eq!(shown("sushi rice"), None);
    }

    #[test]
    fn of_two_products_of_one_day_the_one_on_more_orders_is_the_product() {
        let day = date(2026, 3, 1);
        let bought = [
            product("Organic Nori", day, 2),
            product("Plain Nori", day, 7),
            product("Old Nori", date(2026, 2, 28), 90),
        ];
        assert_eq!(
            product_for(&kind_words("nori"), &bought).map(|b| b.name.as_str()),
            Some("Plain Nori")
        );
    }

    #[test]
    fn the_cost_at_home_counts_each_thing_of_the_dish_and_sums_the_prices_last_paid() {
        let day = date(2026, 3, 1);
        let priced = |name: &str, cents| Bought {
            price: Money::from_cents(cents),
            ..product(name, day, 1)
        };
        let bought = [
            priced("Example Nori", 399),
            priced("Atlantic Salmon Fillet", 1250),
            priced("Soy Sauce", 500),
        ];
        let book = book();
        let chosen = [
            book.named("Tuna roll").unwrap(),
            book.named("Salmon roll").unwrap(),
        ];
        let made = baskets(&chosen, &book, &[], &bought, &[]);
        let [tuna, salmon] = made.as_slice() else {
            panic!("two dishes, two baskets");
        };
        // Tuna, nori, rice: the nori has a price. The soy sauce is of the pantry.
        assert_eq!(
            tuna.at_home,
            HomeCost {
                things: 3,
                priced: 1,
                sum: Money::from_cents(399)
            }
        );
        // Salmon, nori, avocado, rice: the nori is listed above and is still counted.
        assert_eq!(
            salmon.at_home,
            HomeCost {
                things: 4,
                priced: 2,
                sum: Money::from_cents(1649)
            }
        );
        assert_eq!(tuna.makes, "2");
    }

    #[test]
    fn the_ordered_dish_is_the_one_of_the_recipe_on_the_most_orders_with_a_price() {
        let dish = |name: &str, orders, cents: Option<i32>| Eaten {
            name: name.to_owned(),
            orders,
            times: rust_decimal::Decimal::from(1),
            places: 1,
            last: date(2026, 10, 3),
            price_of_one: cents.map(Money::from_cents),
            usually: Vec::new(),
            sometimes: Vec::new(),
            drink: false,
        };
        let mut pizza = recipe("Pizza", &[], &["mozzarella"]);
        pizza.dishes = vec!["Margherita Pizza".to_owned(), "Cheese Pie".to_owned()];
        let book = RecipeBook::new(vec![pizza]).unwrap();
        let eaten = [
            dish("margherita pizza", 53, Some(3097)),
            dish("Cheese Pie", 60, None),
            dish("Cheese Pie", 4, Some(2000)),
            dish("Pizza Bagel", 99, Some(500)),
        ];
        let made = baskets(&[book.named("Pizza").unwrap()], &book, &[], &[], &eaten);
        assert_eq!(
            made.first().and_then(|b| b.ordered.clone()),
            Some(Ordered {
                dish: "margherita pizza".to_owned(),
                price_of_one: Money::from_cents(3097),
                orders: 53,
            })
        );
        // The control: no order has the dish, so nothing is compared.
        let made = baskets(&[book.named("Pizza").unwrap()], &book, &[], &[], &[]);
        assert_eq!(made.first().map(|b| b.ordered.is_none()), Some(true));
    }

    #[test]
    fn the_price_last_paid_is_of_one_piece_or_of_the_weight_of_the_line() {
        let quantity = |text: &str| Quantity::parse(text).unwrap();
        let line = Money::from_cents(1497);
        // Three dozens of eggs on one line: one dozen is the third.
        assert_eq!(
            price_last_paid(line, quantity("3"), SoldBy::Each),
            Money::from_cents(499)
        );
        assert_eq!(price_last_paid(line, quantity("1"), SoldBy::Each), line);
        // The half of a cent goes away from zero: 10.01 by 2 is 5.005.
        assert_eq!(
            price_last_paid(Money::from_cents(1001), quantity("2"), SoldBy::Each),
            Money::from_cents(501)
        );
        // By weight the line is what was paid.
        assert_eq!(
            price_last_paid(line, quantity("1.37"), SoldBy::Weight),
            line
        );
    }
}
