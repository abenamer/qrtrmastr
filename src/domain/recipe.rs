//! The recipes of the dishes that the household orders (ADR 0028, ADR 0037): for each, the
//! ingredients of one published recipe with the amounts of its page, and where the page is.
//! The program comes with no recipe: the book is made of the recipes that a person kept
//! (`recipe_page::book_of`).
//!
//! A recipe is data that a person reads and corrects. The book checks what a later step
//! relies on: each recipe has a name of its own, ingredients, and the address of its page;
//! a dish has one recipe; a recipe that needs another names one that is there.

use std::collections::BTreeSet;

use jiff::civil::Date;
use thiserror::Error;

/// One ingredient of a recipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ingredient {
    /// The part of the recipe that the ingredient is of, such as `Dough`; `None` when the
    /// recipe has no parts.
    pub part: Option<String>,
    /// The plain name of the ingredient, in small letters, the same for the same thing in
    /// each recipe: `rice vinegar`. A home substitution and a basket match on it.
    pub item: String,
    /// The amount as the page prints it: `1 1/2 cups, uncooked`.
    pub amount: String,
    /// What the page says more about the ingredient: `or thighs`.
    pub detail: Option<String>,
    /// Whether the page says that the ingredient can be left out.
    pub optional: bool,
}

/// One recipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    /// The name of the recipe in this book.
    pub name: String,
    /// The dishes of `qm eaten` that the recipe is for. Empty for a recipe that other
    /// recipes need, such as sushi rice.
    pub dishes: Vec<String>,
    /// How much the recipe makes, as its page says.
    pub makes: String,
    /// The site of the page.
    pub source: String,
    /// The title of the recipe on its page.
    pub title: String,
    /// The address of the page.
    pub url: String,
    /// The day when the page was read.
    pub read_on: Date,
    /// What a reader should know about the recipe and the dish that it is for.
    pub note: Option<String>,
    /// The recipes of the book that this one needs made first.
    pub uses: Vec<String>,
    /// The ingredients, in the order of the page.
    pub ingredients: Vec<Ingredient>,
}

/// Why a set of recipes is no book.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RecipeError {
    /// A recipe has no name, or an ingredient has no item.
    #[error("recipe {0}: a name or an item is empty")]
    Empty(usize),
    /// Two recipes have one name.
    #[error("two recipes are named {0:?}")]
    TwoOfOneName(String),
    /// A recipe has no ingredient.
    #[error("the recipe {0:?} has no ingredient")]
    NoIngredient(String),
    /// The item of an ingredient is not in small letters, so two recipes can spell one
    /// thing in two ways.
    #[error("the recipe {0:?} has the item {1:?}, which is not in small letters")]
    ItemNotSmall(String, String),
    /// The address of the page is not an `https://` address.
    #[error("the recipe {0:?} has no https address of its page")]
    NoAddress(String),
    /// A recipe needs a recipe that the book does not have, or needs itself.
    #[error("the recipe {0:?} uses {1:?}, which is not another recipe of the book")]
    UsesUnknown(String, String),
    /// Two recipes are for one dish.
    #[error("the dish {0:?} has two recipes")]
    TwoForOneDish(String),
}

/// The recipes, checked. The book without a recipe is the book of a person who kept none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecipeBook(Vec<Recipe>);

impl RecipeBook {
    /// Checks the recipes and makes the book.
    ///
    /// # Errors
    ///
    /// - [`RecipeError::Empty`] when a name or an item is empty; the number is the place of
    ///   the recipe, from 1.
    /// - [`RecipeError::TwoOfOneName`] when two recipes have one name, without regard to
    ///   capitals.
    /// - [`RecipeError::NoIngredient`] when a recipe has no ingredient.
    /// - [`RecipeError::ItemNotSmall`] when an item has a capital letter.
    /// - [`RecipeError::NoAddress`] when the address of a page does not start with
    ///   `https://`, in small letters or in capitals.
    /// - [`RecipeError::UsesUnknown`] when a recipe uses a name that is not another recipe.
    /// - [`RecipeError::TwoForOneDish`] when two recipes name one dish.
    pub fn new(recipes: Vec<Recipe>) -> Result<Self, RecipeError> {
        let mut names = BTreeSet::new();
        let mut dishes = BTreeSet::new();
        for (place, recipe) in (1..).zip(&recipes) {
            if recipe.name.trim().is_empty()
                || recipe.ingredients.iter().any(|i| i.item.trim().is_empty())
            {
                return Err(RecipeError::Empty(place));
            }
            if !names.insert(recipe.name.to_lowercase()) {
                return Err(RecipeError::TwoOfOneName(recipe.name.clone()));
            }
            if recipe.ingredients.is_empty() {
                return Err(RecipeError::NoIngredient(recipe.name.clone()));
            }
            if let Some(ingredient) = recipe
                .ingredients
                .iter()
                .find(|i| i.item != i.item.to_lowercase())
            {
                return Err(RecipeError::ItemNotSmall(
                    recipe.name.clone(),
                    ingredient.item.clone(),
                ));
            }
            // A person can paste the scheme in capitals, and the address is kept as pasted.
            let https = recipe
                .url
                .get(..8)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
            if !https {
                return Err(RecipeError::NoAddress(recipe.name.clone()));
            }
            for dish in &recipe.dishes {
                if !dishes.insert(dish.to_lowercase()) {
                    return Err(RecipeError::TwoForOneDish(dish.clone()));
                }
            }
        }
        for recipe in &recipes {
            for used in &recipe.uses {
                let known = names.contains(&used.to_lowercase());
                if !known || used.eq_ignore_ascii_case(&recipe.name) {
                    return Err(RecipeError::UsesUnknown(recipe.name.clone(), used.clone()));
                }
            }
        }
        Ok(Self(recipes))
    }

    /// The recipes, in the order of the book.
    pub fn recipes(&self) -> &[Recipe] {
        &self.0
    }

    /// The recipe for a dish of `qm eaten`, without regard to capitals.
    pub fn for_dish(&self, dish: &str) -> Option<&Recipe> {
        // As the book counts two dishes as one: by the small letters of each alphabet.
        let dish = dish.to_lowercase();
        let dish = dish.as_str();
        self.0
            .iter()
            .find(|recipe| recipe.dishes.iter().any(|d| d.to_lowercase() == dish))
    }

    /// The recipe with this name, or else the recipe for a dish with this name.
    pub fn named(&self, name: &str) -> Option<&Recipe> {
        let name = name.trim();
        self.0
            .iter()
            .find(|recipe| recipe.name.to_lowercase() == name.to_lowercase())
            .or_else(|| self.for_dish(name))
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn recipe(name: &str, dishes: &[&str], uses: &[&str]) -> Recipe {
        Recipe {
            name: name.to_owned(),
            dishes: dishes.iter().map(|d| (*d).to_owned()).collect(),
            makes: "serves 2".to_owned(),
            source: "Example Kitchen".to_owned(),
            title: name.to_owned(),
            url: "https://recipes.example/one".to_owned(),
            read_on: date(2026, 11, 29),
            note: None,
            uses: uses.iter().map(|u| (*u).to_owned()).collect(),
            ingredients: vec![Ingredient {
                part: None,
                item: "rice".to_owned(),
                amount: "1 cup".to_owned(),
                detail: None,
                optional: false,
            }],
        }
    }

    #[test]
    fn a_recipe_is_found_by_its_name_and_by_its_dish() {
        let book = RecipeBook::new(vec![
            recipe("Sushi rice", &[], &[]),
            recipe("Large pepperoni pizza", &["Margherita Pizza"], &[]),
            recipe("Salmon roll", &["Salmon Roll"], &["Sushi rice"]),
        ])
        .unwrap();
        assert_eq!(book.recipes().len(), 3);
        assert_eq!(
            book.for_dish("margherita pizza").map(|r| r.name.as_str()),
            Some("Large pepperoni pizza")
        );
        assert_eq!(book.for_dish("Sushi rice"), None);
        assert_eq!(
            book.named(" sushi RICE ").map(|r| r.name.as_str()),
            Some("Sushi rice")
        );
        // The name of a dish finds its recipe when no recipe has that name.
        assert_eq!(
            book.named("Margherita Pizza").map(|r| r.name.as_str()),
            Some("Large pepperoni pizza")
        );
        assert_eq!(book.named("Lasagna"), None);
    }

    #[test]
    fn a_set_of_recipes_that_a_later_step_cannot_rely_on_is_no_book() {
        let one = |change: &dyn Fn(&mut Recipe)| {
            let mut r = recipe("Soup", &["Miso Soup"], &[]);
            change(&mut r);
            RecipeBook::new(vec![recipe("Rice", &[], &[]), r])
        };
        assert_eq!(
            one(&|r| r.name = " ".to_owned()),
            Err(RecipeError::Empty(2))
        );
        assert_eq!(
            one(&|r| r.ingredients[0].item = String::new()),
            Err(RecipeError::Empty(2))
        );
        assert_eq!(
            one(&|r| r.name = "RICE".to_owned()),
            Err(RecipeError::TwoOfOneName("RICE".to_owned()))
        );
        assert_eq!(
            one(&|r| r.ingredients.clear()),
            Err(RecipeError::NoIngredient("Soup".to_owned()))
        );
        assert_eq!(
            one(&|r| r.ingredients[0].item = "Miso".to_owned()),
            Err(RecipeError::ItemNotSmall(
                "Soup".to_owned(),
                "Miso".to_owned()
            ))
        );
        assert_eq!(
            one(&|r| r.url = "http://recipes.example".to_owned()),
            Err(RecipeError::NoAddress("Soup".to_owned()))
        );
        assert_eq!(
            one(&|r| r.uses = vec!["Dashi".to_owned()]),
            Err(RecipeError::UsesUnknown(
                "Soup".to_owned(),
                "Dashi".to_owned()
            ))
        );
        assert_eq!(
            one(&|r| r.uses = vec!["soup".to_owned()]),
            Err(RecipeError::UsesUnknown(
                "Soup".to_owned(),
                "soup".to_owned()
            ))
        );
        // The control: the same recipe with a use of the other recipe is a book.
        assert!(one(&|r| r.uses = vec!["rice".to_owned()]).is_ok());
        assert_eq!(
            RecipeBook::new(vec![
                recipe("Soup", &["Miso Soup"], &[]),
                recipe("Other soup", &["miso soup"], &[]),
            ]),
            Err(RecipeError::TwoForOneDish("miso soup".to_owned()))
        );
    }
}
