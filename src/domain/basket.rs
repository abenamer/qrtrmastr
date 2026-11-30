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

use super::recipe::{Ingredient, Recipe, RecipeBook};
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
fn kind_words(name: &str) -> Vec<String> {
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

/// The baskets of the chosen recipes, in their order. A thing that two dishes need is in
/// the list of the first, which names the other, and the second says that it is above.
pub fn baskets(
    chosen: &[&Recipe],
    book: &RecipeBook,
    swaps: &[Swap],
    bought: &[Bought],
) -> Vec<DishBasket> {
    let mut out: Vec<DishBasket> = Vec::new();
    for recipe in chosen {
        let mut basket = DishBasket {
            dish: recipe.name.clone(),
            to_buy: Vec::new(),
            listed_above: Vec::new(),
            pantry: Vec::new(),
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
                bought: product_for(&kind, bought).cloned(),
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
    fn a_basket_leads_with_the_dish_and_puts_the_pantry_after_it_and_has_no_water() {
        let book = book();
        let made = baskets(&[book.named("Tuna roll").unwrap()], &book, &[], &[]);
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
        let made = baskets(&[book.named("Tuna roll").unwrap()], &book, &swaps, &[]);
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
        let made = baskets(&[book.named("Tuna roll").unwrap()], &book, &swaps, &[]);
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
        let made = baskets(&chosen, &book, &[], &[]);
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
        let made = baskets(&[book.named("Salmon roll").unwrap()], &book, &[], &bought);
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
}
