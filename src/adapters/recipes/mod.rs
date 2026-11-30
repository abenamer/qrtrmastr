//! The recipes that are built into the program (ADR 0028). The file `recipes.toml` beside
//! this module holds them; it is read when the program needs a recipe, and checked by the
//! tests, so a mistake in the file fails the build of a change and not a run of a user.
//!
//! The file is written by a session from the pages that it names. It is a part of the
//! source and no outside data: a key that the reader does not know is an error.

use figment::Figment;
use figment::providers::{Format, Toml};
use jiff::civil::Date;
use serde::Deserialize;
use thiserror::Error;

use crate::domain::recipe::{Ingredient, Recipe, RecipeBook, RecipeError};

/// The file of the recipes.
const FILE: &str = include_str!("recipes.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileToml {
    recipe: Vec<RecipeToml>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipeToml {
    name: String,
    dishes: Vec<String>,
    makes: String,
    source: String,
    title: String,
    url: String,
    read_on: Date,
    note: Option<String>,
    #[serde(default)]
    uses: Vec<String>,
    ingredient: Vec<IngredientToml>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct IngredientToml {
    part: Option<String>,
    item: String,
    amount: String,
    detail: Option<String>,
    #[serde(default)]
    optional: bool,
}

/// Why the recipes cannot be read. It is a defect of the file, which the tests find.
#[derive(Debug, Error)]
pub enum RecipesError {
    /// The file is not TOML of the form that this module reads.
    #[error("the recipe file cannot be read: {0}")]
    Form(String),
    /// The recipes break a rule of the book.
    #[error(transparent)]
    Book(#[from] RecipeError),
}

fn read(text: &str) -> Result<RecipeBook, RecipesError> {
    // The reader of the settings file reads this file too: no other TOML reader is in the
    // program.
    let file: FileToml = Figment::from(Toml::string(text))
        .extract()
        .map_err(|e| RecipesError::Form(e.to_string()))?;
    let recipes = file
        .recipe
        .into_iter()
        .map(|r| Recipe {
            name: r.name,
            dishes: r.dishes,
            makes: r.makes,
            source: r.source,
            title: r.title,
            url: r.url,
            read_on: r.read_on,
            note: r.note,
            uses: r.uses,
            ingredients: r
                .ingredient
                .into_iter()
                .map(|i| Ingredient {
                    part: i.part,
                    item: i.item,
                    amount: i.amount,
                    detail: i.detail,
                    optional: i.optional,
                })
                .collect(),
        })
        .collect();
    Ok(RecipeBook::new(recipes)?)
}

/// The recipes that are built into the program.
///
/// # Errors
///
/// - [`RecipesError::Form`] when the file is not TOML of the form, or has a key that this
///   module does not know.
/// - [`RecipesError::Book`] when the recipes break a rule of [`RecipeBook::new`].
pub fn built_in() -> Result<RecipeBook, RecipesError> {
    read(FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_recipes_are_a_book_with_a_recipe_for_each_of_the_ten_dishes() {
        let book = built_in().expect("the file of the source is a book");
        assert_eq!(book.recipes().len(), 11);
        for dish in [
            "Margherita Pizza",
            "Salmon Avocado Roll",
            "Salmon Roll",
            "Tuna Avocado Roll",
            "Tuna Roll",
            "Chicken with Broccoli",
            "Fried Rice",
            "Shrimp Fried Rice",
            "Miso Soup",
            "Coconut Rice",
            "Avocado Salad",
        ] {
            assert!(book.for_dish(dish).is_some(), "{dish}");
        }
        // The pizza that the household orders has pepperoni, and the recipe is for that.
        let pizza = book.for_dish("Margherita Pizza").expect("pizza");
        assert_eq!(pizza.name, "Large pepperoni pizza");
        assert!(pizza.ingredients.iter().any(|i| i.item == "pepperoni"));
        // Each recipe has its page and the day when the page was read.
        for recipe in book.recipes() {
            assert!(
                !recipe.source.is_empty() && !recipe.title.is_empty(),
                "{}",
                recipe.name
            );
            assert!(
                recipe.ingredients.iter().all(|i| !i.amount.is_empty()),
                "{}",
                recipe.name
            );
        }
        // A roll that asks for sushi rice names the recipe of it.
        let roll = book.named("Salmon avocado roll").expect("roll");
        assert_eq!(roll.uses, ["Sushi rice"]);
    }

    #[test]
    fn the_two_swaps_of_the_maintainer_touch_what_he_means_in_the_built_in_recipes() {
        use crate::domain::swap::{Swap, touches};
        let book = built_in().expect("a book");
        // Rice in plain words: each recipe with a rice in it, and no rice vinegar.
        let rice = Swap::new("rice", "brown rice", false).expect("swap");
        let touched = touches(&rice, &book);
        let names: Vec<&str> = touched
            .iter()
            .map(|(recipe, _)| recipe.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "Sushi rice",
                "Salmon avocado roll",
                "Salmon roll",
                "Tuna roll",
                "Tuna avocado roll",
                "Shrimp fried rice",
                "Coconut rice",
            ]
        );
        assert!(
            touched
                .iter()
                .all(|(_, items)| items.iter().all(|item| !item.contains("vinegar")))
        );
        // The oil of the coconut is in none of these recipes: the coconut rice has the milk.
        let oil = Swap::new("coconut oil", "canola oil", true).expect("swap");
        assert!(touches(&oil, &book).is_empty());
    }

    #[test]
    fn a_file_with_a_key_that_the_reader_does_not_know_or_with_a_broken_rule_is_refused() {
        let good = "[[recipe]]\nname = \"Soup\"\ndishes = []\nmakes = \"2\"\nsource = \"S\"\n\
            title = \"T\"\nurl = \"https://recipes.example\"\nread_on = \"2026-11-29\"\n\
            ingredient = [{ item = \"miso\", amount = \"1 tbsp\" }]\n";
        assert_eq!(read(good).expect("a book").recipes().len(), 1);
        let unknown_key = good.replace("makes = ", "serves = 4\nmakes = ");
        assert!(matches!(read(&unknown_key), Err(RecipesError::Form(_))));
        let no_day = good.replace("2026-11-29", "last week");
        assert!(matches!(read(&no_day), Err(RecipesError::Form(_))));
        let capital = good.replace("item = \"miso\"", "item = \"Miso\"");
        assert!(matches!(
            read(&capital),
            Err(RecipesError::Book(RecipeError::ItemNotSmall(_, _)))
        ));
    }
}
