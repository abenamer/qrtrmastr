//! Home swaps: what the household uses at home in place of what a recipe says (ADR 0029).
//!
//! A user says a swap in plain words, `rice` to `brown rice`, and does not pick the exact
//! name of an ingredient. The rule finds the ingredients that the words mean: `rice` is the
//! sushi rice, the cooked rice and the jasmine rice of the recipes, and not the rice
//! vinegar, which is a vinegar. A recipe is never changed; a swap is read on top of it.

use thiserror::Error;

use super::recipe::{Ingredient, Recipe, RecipeBook};

/// The longest text of one side of a swap, in bytes.
pub const SWAP_MAX_BYTES: usize = 80;

/// Why a text is no side of a swap.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SwapError {
    /// The text has no letter and no digit.
    #[error("say the ingredient in words")]
    Empty,
    /// The text is longer than [`SWAP_MAX_BYTES`].
    #[error("an ingredient of a swap has at most {SWAP_MAX_BYTES} bytes")]
    TooLong,
    /// The two sides are the same ingredient.
    #[error("a swap needs two different ingredients")]
    Same,
}

/// One home swap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swap {
    says: String,
    at_home: String,
    dietary: bool,
}

/// One side of a swap as the store and the rule read it: small letters, one space between
/// words.
fn side(raw: &str) -> Result<String, SwapError> {
    let text = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if !text.chars().any(char::is_alphanumeric) {
        return Err(SwapError::Empty);
    }
    if text.len() > SWAP_MAX_BYTES || text.chars().any(char::is_control) {
        return Err(SwapError::TooLong);
    }
    Ok(text)
}

impl Swap {
    /// Makes a swap from what the user typed. Each side is kept in small letters.
    ///
    /// # Errors
    ///
    /// - [`SwapError::Empty`] when a side has no letter and no digit.
    /// - [`SwapError::TooLong`] when a side is longer than the limit or has a control
    ///   character.
    /// - [`SwapError::Same`] when the two sides are the same.
    pub fn new(says: &str, at_home: &str, dietary: bool) -> Result<Self, SwapError> {
        let (says, at_home) = (side(says)?, side(at_home)?);
        if says == at_home {
            return Err(SwapError::Same);
        }
        Ok(Self {
            says,
            at_home,
            dietary,
        })
    }

    /// What a recipe says: `rice`.
    pub fn says(&self) -> &str {
        &self.says
    }

    /// What the household uses: `brown rice`.
    pub fn at_home(&self) -> &str {
        &self.at_home
    }

    /// Whether the user avoids the ingredient for a reason of diet.
    pub fn dietary(&self) -> bool {
        self.dietary
    }

    /// Whether the swap means this ingredient of a recipe.
    ///
    /// An ingredient is named by its kind last: `rice vinegar` is a vinegar, `sushi rice` is
    /// a rice. The swap means an ingredient when each of its words is a word of the
    /// ingredient and its last word is the kind. A text after a comma says how the thing is
    /// (`salmon, sashimi grade`) and is not read. A plural and a singular are one word.
    pub fn means(&self, item: &str) -> bool {
        let item = item.split(',').next().unwrap_or(item);
        is_of_the_kind(&words(&self.says), &words(item))
    }
}

/// Whether a thing is of the kind that some words ask for: each of the words is a word of
/// the thing, and the last word of both, the kind, is the same.
pub(super) fn is_of_the_kind(asked: &[String], thing: &[String]) -> bool {
    let (Some(kind), Some(asked_kind)) = (thing.last(), asked.last()) else {
        return false;
    };
    kind == asked_kind && asked.iter().all(|word| thing.contains(word))
}

/// The words of a text, in small letters, each without a plural `s`.
pub(super) fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            // `eggs` and `egg` are one word; a word of three letters or fewer keeps its `s`.
            match word.strip_suffix('s') {
                Some(stem) if stem.len() >= 3 && !stem.ends_with('s') => stem.to_owned(),
                _ => word.to_owned(),
            }
        })
        .collect()
}

/// The swap for an ingredient: the first of the swaps that means it. The swaps are in the
/// order of the store, so the answer is the same on each run.
pub fn swap_for<'a>(swaps: &'a [Swap], ingredient: &Ingredient) -> Option<&'a Swap> {
    swaps.iter().find(|swap| swap.means(&ingredient.item))
}

/// The recipes of the book that a swap touches, each with the ingredients that it means.
pub fn touches<'a>(swap: &Swap, book: &'a RecipeBook) -> Vec<(&'a Recipe, Vec<&'a str>)> {
    book.recipes()
        .iter()
        .filter_map(|recipe| {
            let mut items: Vec<&str> = recipe
                .ingredients
                .iter()
                .filter(|ingredient| swap.means(&ingredient.item))
                .map(|ingredient| ingredient.item.as_str())
                .collect();
            items.dedup();
            (!items.is_empty()).then_some((recipe, items))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swap(says: &str, at_home: &str) -> Swap {
        Swap::new(says, at_home, false).unwrap()
    }

    #[test]
    fn a_swap_in_plain_words_means_each_ingredient_of_that_kind() {
        let rice = swap("Rice", "brown rice");
        for item in [
            "sushi rice",
            "cooked rice",
            "short-grain white rice",
            "jasmine rice",
            "rice",
        ] {
            assert!(rice.means(item), "{item}");
        }
        // The control: a thing with the word in its name that is of another kind.
        for item in [
            "rice vinegar",
            "rice wine",
            "rice paper wrappers",
            "fried rice sauce",
        ] {
            assert!(!rice.means(item), "{item}");
        }
    }

    #[test]
    fn more_words_mean_fewer_ingredients() {
        let oil = swap("coconut oil", "canola oil");
        assert!(oil.means("coconut oil"));
        assert!(oil.means("refined coconut oil"));
        // The swap says the oil: the milk of the coconut and another oil are not meant.
        for item in [
            "coconut milk",
            "desiccated coconut",
            "canola oil",
            "neutral oil",
            "sesame oil",
        ] {
            assert!(!oil.means(item), "{item}");
        }
        // One word, the kind: each oil.
        let any_oil = swap("oil", "olive oil");
        assert!(any_oil.means("neutral oil") && any_oil.means("sesame oil"));
    }

    #[test]
    fn a_plural_is_its_singular_and_a_note_after_a_comma_is_not_read() {
        assert!(swap("egg", "egg whites").means("eggs"));
        assert!(swap("eggs", "egg whites").means("egg"));
        assert!(swap("tomatoes", "passata").means("canned diced tomatoes"));
        assert!(swap("salmon", "smoked salmon").means("salmon, sashimi grade"));
        // The note is not the kind: `grade` is no ingredient.
        assert!(!swap("grade", "other").means("salmon, sashimi grade"));
        assert!(swap("pea", "bean").means("snow peas"));
        // A short word keeps its `s`: `gas` is no plural of `ga`.
        assert!(!swap("ga", "other").means("gas"));
    }

    #[test]
    fn a_side_of_a_swap_is_words_within_the_limit_and_the_two_differ() {
        let made = Swap::new("  Sushi   RICE ", "Brown Rice", true).unwrap();
        assert_eq!(
            (made.says(), made.at_home(), made.dietary()),
            ("sushi rice", "brown rice", true)
        );
        assert_eq!(Swap::new("", "x", false), Err(SwapError::Empty));
        assert_eq!(Swap::new("rice", " - ", false), Err(SwapError::Empty));
        assert_eq!(Swap::new("Rice", "rice", false), Err(SwapError::Same));
        let at_the_limit = "a".repeat(SWAP_MAX_BYTES);
        assert!(Swap::new(&at_the_limit, "b", false).is_ok());
        assert_eq!(
            Swap::new(&"a".repeat(SWAP_MAX_BYTES + 1), "b", false),
            Err(SwapError::TooLong)
        );
        assert_eq!(Swap::new("ri\u{1b}ce", "b", false), Err(SwapError::TooLong));
    }

    #[test]
    fn the_first_swap_that_means_an_ingredient_is_its_swap() {
        let swaps = [
            swap("jasmine rice", "basmati rice"),
            swap("rice", "brown rice"),
        ];
        let ingredient = |item: &str| Ingredient {
            part: None,
            item: item.to_owned(),
            amount: "1 cup".to_owned(),
            detail: None,
            optional: false,
        };
        assert_eq!(
            swap_for(&swaps, &ingredient("jasmine rice")).map(Swap::at_home),
            Some("basmati rice")
        );
        assert_eq!(
            swap_for(&swaps, &ingredient("sushi rice")).map(Swap::at_home),
            Some("brown rice")
        );
        assert_eq!(swap_for(&swaps, &ingredient("rice vinegar")), None);
    }
}
