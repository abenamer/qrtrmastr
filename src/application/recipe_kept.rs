//! The use cases of a recipe from a page (ADR 0036): read the recipe of a page that the
//! person chose, keep it for a dish, and correct the item of a line.

use jiff::civil::Date;
use thiserror::Error;

use super::ports::{KeptRecipes, PageError, RecipePages, StoreError};
use crate::domain::recipe_page::{
    DishName, ItemName, KeptRecipe, KeptRecipeError, PageAddress, PageAddressError, PageRecipe,
};

/// Why a recipe could not be read, kept or corrected.
#[derive(Debug, Error)]
pub enum RecipeError {
    /// The text is no address of a page that the program reads.
    #[error(transparent)]
    Address(#[from] PageAddressError),
    /// The page could not be read, or holds no recipe.
    #[error(transparent)]
    Page(#[from] PageError),
    /// The name of the dish, an item, or a text of the recipe is not one that the program
    /// takes.
    #[error(transparent)]
    Kept(#[from] KeptRecipeError),
    /// The dish has no kept recipe, or its recipe has no line with this number.
    #[error("that line is not in the recipe of the dish")]
    NoLine,
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The recipes of the person: read from a page, kept for a dish, corrected by hand.
pub struct Recipes<P: RecipePages, S: KeptRecipes> {
    pages: P,
    store: S,
}

impl<P: RecipePages, S: KeptRecipes> Recipes<P, S> {
    /// Builds the use cases over the reader of pages and the store of the kept recipes.
    pub fn new(pages: P, store: S) -> Self {
        Self { pages, store }
    }

    /// Reads the recipe of the page at an address that a person pasted. Nothing is stored.
    ///
    /// # Errors
    ///
    /// - [`RecipeError::Address`] when the text is no address of a page that the program
    ///   reads. No page is asked for.
    /// - [`RecipeError::Page`] when the page cannot be reached, moved, is too large, or
    ///   holds no recipe that the program can read.
    pub async fn read(&self, address: &str) -> Result<(PageAddress, PageRecipe), RecipeError> {
        let address = PageAddress::parse(address)?;
        let recipe = self.pages.recipe(&address).await?;
        Ok((address, recipe))
    }

    /// Keeps a recipe that was read for a dish, on the day `today`. A recipe that the dish
    /// had is replaced, with its corrected items. Gives the kept recipe, and whether the
    /// dish had none before.
    ///
    /// # Errors
    ///
    /// - [`RecipeError::Kept`] when `dish` is no name of a dish, or a text of the recipe
    ///   is not one that the program takes. Nothing is stored.
    /// - [`RecipeError::Store`] when the store fails. The recipe of before stays.
    pub async fn keep(
        &self,
        dish: &str,
        address: PageAddress,
        recipe: PageRecipe,
        today: Date,
    ) -> Result<(KeptRecipe, bool), RecipeError> {
        let kept = KeptRecipe::of_page(DishName::parse(dish)?, address, recipe, today)?;
        let first = self.store.keep(&kept).await?;
        Ok((kept, first))
    }

    /// The recipe that a dish has; `None` when it has none.
    ///
    /// # Errors
    ///
    /// - [`RecipeError::Kept`] when `dish` is no name of a dish.
    /// - [`RecipeError::Store`] when the store fails or holds a recipe that the domain
    ///   refuses.
    pub async fn kept(&self, dish: &str) -> Result<Option<KeptRecipe>, RecipeError> {
        Ok(self.store.kept(&DishName::parse(dish)?).await?)
    }

    /// Gives the line `line_no` of the recipe of a dish the item that a person typed, and
    /// gives the recipe again. A text with no letter takes the item of the line away: the
    /// line then names nothing to buy. The first line has the number 1.
    ///
    /// # Errors
    ///
    /// - [`RecipeError::Kept`] when `dish` is no name of a dish, or `item` has a letter and
    ///   is no item. Nothing changes.
    /// - [`RecipeError::NoLine`] when the dish has no recipe, or the recipe has no such
    ///   line.
    /// - [`RecipeError::Store`] when the store fails.
    pub async fn correct(
        &self,
        dish: &str,
        line_no: usize,
        item: &str,
    ) -> Result<KeptRecipe, RecipeError> {
        let dish = DishName::parse(dish)?;
        let item = if item.trim().is_empty() {
            None
        } else {
            Some(ItemName::parse(item)?)
        };
        if !self
            .store
            .correct_item(&dish, line_no, item.as_ref())
            .await?
        {
            return Err(RecipeError::NoLine);
        }
        self.store.kept(&dish).await?.ok_or(RecipeError::NoLine)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::domain::recipe_page::IngredientLine;

    /// A double for the pages: it gives one answer, and counts how often it was asked.
    struct Pages(Result<PageRecipe, PageError>, AtomicUsize);

    impl RecipePages for Pages {
        async fn recipe(&self, _address: &PageAddress) -> Result<PageRecipe, PageError> {
            self.1.fetch_add(1, Ordering::SeqCst);
            self.0.clone()
        }
    }

    /// A double for the store: it holds the kept recipes in memory, or fails each call.
    #[derive(Default)]
    struct Kept {
        recipes: Mutex<Vec<KeptRecipe>>,
        fails: bool,
    }

    impl Kept {
        fn check(&self) -> Result<(), StoreError> {
            if self.fails {
                Err(StoreError::InvalidRow {
                    table: "kept_recipes",
                    id: 1,
                    reason: "the store of the test fails".to_owned(),
                })
            } else {
                Ok(())
            }
        }
    }

    impl KeptRecipes for Kept {
        async fn keep(&self, recipe: &KeptRecipe) -> Result<bool, StoreError> {
            self.check()?;
            let mut recipes = self.recipes.lock().expect("lock");
            let before = recipes.len();
            recipes.retain(|kept| kept.dish != recipe.dish);
            let first = recipes.len() == before;
            recipes.push(recipe.clone());
            Ok(first)
        }

        async fn kept(&self, dish: &DishName) -> Result<Option<KeptRecipe>, StoreError> {
            self.check()?;
            Ok(self
                .recipes
                .lock()
                .expect("lock")
                .iter()
                .find(|kept| &kept.dish == dish)
                .cloned())
        }

        async fn all_kept(&self) -> Result<Vec<KeptRecipe>, StoreError> {
            self.check()?;
            Ok(self.recipes.lock().expect("lock").clone())
        }

        async fn correct_item(
            &self,
            dish: &DishName,
            line_no: usize,
            item: Option<&ItemName>,
        ) -> Result<bool, StoreError> {
            self.check()?;
            let mut recipes = self.recipes.lock().expect("lock");
            let line = recipes
                .iter_mut()
                .find(|kept| &kept.dish == dish)
                .and_then(|kept| line_no.checked_sub(1).and_then(|at| kept.lines.get_mut(at)));
            match line {
                Some(line) => {
                    line.item = item.cloned();
                    line.corrected = true;
                    Ok(true)
                }
                None => Ok(false),
            }
        }
    }

    fn soup() -> PageRecipe {
        PageRecipe {
            title: "Onion Soup".to_owned(),
            makes: None,
            lines: vec![
                IngredientLine::of("2 onions, sliced".to_owned()),
                IngredientLine::of("1 quart stock".to_owned()),
            ],
        }
    }

    fn recipes(page: Result<PageRecipe, PageError>, fails: bool) -> Recipes<Pages, Kept> {
        Recipes::new(
            Pages(page, AtomicUsize::new(0)),
            Kept {
                fails,
                ..Kept::default()
            },
        )
    }

    const ADDRESS: &str = "https://kitchen.example.com/soup";
    const DAY: Date = jiff::civil::date(2026, 12, 3);

    #[tokio::test]
    async fn a_text_that_is_no_address_asks_for_no_page_and_an_error_of_a_page_comes_through() {
        let none = recipes(Ok(soup()), false);
        for text in [
            "",
            "kitchen.example.com/soup",
            "http://kitchen.example.com/soup",
            "https://127.0.0.1/",
        ] {
            let error = none.read(text).await.expect_err("no address");
            assert!(
                matches!(error, RecipeError::Address(_)),
                "{text}: {error:?}"
            );
        }
        assert_eq!(none.pages.1.load(Ordering::SeqCst), 0);
        // A positive control: an address asks for the page one time.
        let (address, recipe) = none.read(ADDRESS).await.expect("the page");
        assert_eq!(
            (address.as_str(), recipe.title.as_str()),
            (ADDRESS, "Onion Soup")
        );
        assert_eq!(none.pages.1.load(Ordering::SeqCst), 1);

        for page_error in [
            PageError::NoRecipe,
            PageError::Moved,
            PageError::NotPublic,
            PageError::TooLarge,
            PageError::Unreachable("the site took too long"),
        ] {
            let error = recipes(Err(page_error.clone()), false)
                .read(ADDRESS)
                .await
                .expect_err("no recipe");
            assert!(
                matches!(&error, RecipeError::Page(inner) if inner == &page_error),
                "{error:?}"
            );
            assert_eq!(error.to_string(), page_error.to_string());
        }
    }

    #[tokio::test]
    async fn a_recipe_is_kept_one_for_a_dish_and_what_is_no_dish_stores_nothing() {
        let recipes = recipes(Ok(soup()), false);
        let address = || PageAddress::parse(ADDRESS).expect("an address");
        for dish in ["", "  ", "So\nup"] {
            let error = recipes
                .keep(dish, address(), soup(), DAY)
                .await
                .expect_err("no dish");
            assert!(
                matches!(error, RecipeError::Kept(KeptRecipeError::Dish)),
                "{error:?}"
            );
            assert!(matches!(
                recipes.kept(dish).await,
                Err(RecipeError::Kept(KeptRecipeError::Dish))
            ));
        }
        // A recipe that the reader would not give stores nothing.
        let no_lines = PageRecipe {
            lines: Vec::new(),
            ..soup()
        };
        let error = recipes
            .keep("Soup", address(), no_lines, DAY)
            .await
            .expect_err("no recipe");
        assert!(
            matches!(error, RecipeError::Kept(KeptRecipeError::Recipe)),
            "{error:?}"
        );
        assert!(recipes.store.recipes.lock().expect("lock").is_empty());

        let (kept, first) = recipes
            .keep(" Soup ", address(), soup(), DAY)
            .await
            .expect("kept");
        assert!(first);
        assert_eq!((kept.dish.as_str(), kept.read_on), ("Soup", DAY));
        // A second recipe for the dish takes the place of the first.
        let other = PageRecipe {
            title: "Leek Soup".to_owned(),
            ..soup()
        };
        let (_, first) = recipes
            .keep("Soup", address(), other, DAY)
            .await
            .expect("kept again");
        assert!(!first);
        assert_eq!(
            recipes
                .kept("Soup")
                .await
                .expect("read")
                .expect("a recipe")
                .title,
            "Leek Soup"
        );
        assert_eq!(recipes.store.recipes.lock().expect("lock").len(), 1);
        assert!(recipes.kept("Stew").await.expect("read").is_none());
    }

    #[tokio::test]
    async fn an_item_is_corrected_taken_away_and_refused_and_a_line_that_is_not_there_is_an_error()
    {
        let recipes = recipes(Ok(soup()), false);
        let address = PageAddress::parse(ADDRESS).expect("an address");
        recipes
            .keep("Soup", address, soup(), DAY)
            .await
            .expect("kept");
        let item = |kept: &KeptRecipe, at: usize| {
            let line = kept.lines.get(at).expect("a line");
            (
                line.item.as_ref().map(|item| item.as_str().to_owned()),
                line.corrected,
            )
        };

        let corrected = recipes
            .correct("Soup", 2, " Beef  STOCK ")
            .await
            .expect("corrected");
        assert_eq!(item(&corrected, 1), (Some("beef stock".to_owned()), true));
        assert_eq!(item(&corrected, 0), (Some("onions".to_owned()), false));
        // A text with no letter takes the item away, and the line stays corrected.
        let cleared = recipes.correct("Soup", 2, "   ").await.expect("cleared");
        assert_eq!(item(&cleared, 1), (None, true));
        // A text that is no item changes nothing.
        let error = recipes
            .correct("Soup", 1, "123")
            .await
            .expect_err("no item");
        assert!(
            matches!(error, RecipeError::Kept(KeptRecipeError::Item)),
            "{error:?}"
        );
        let after = recipes.kept("Soup").await.expect("read").expect("a recipe");
        assert_eq!(item(&after, 0), (Some("onions".to_owned()), false));
        // No such line, and no such dish.
        for (dish, line_no) in [("Soup", 0), ("Soup", 3), ("Soup", usize::MAX), ("Stew", 1)] {
            let error = recipes
                .correct(dish, line_no, "leeks")
                .await
                .expect_err("no line");
            assert!(
                matches!(error, RecipeError::NoLine),
                "{dish} {line_no}: {error:?}"
            );
        }
    }

    #[tokio::test]
    async fn an_error_of_the_store_comes_through_each_use_case() {
        let failing = recipes(Ok(soup()), true);
        let address = PageAddress::parse(ADDRESS).expect("an address");
        let kept = failing
            .keep("Soup", address, soup(), DAY)
            .await
            .expect_err("the store fails");
        let read = failing.kept("Soup").await.expect_err("the store fails");
        let corrected = failing
            .correct("Soup", 1, "leeks")
            .await
            .expect_err("the store fails");
        for error in [kept, read, corrected] {
            assert!(
                matches!(error, RecipeError::Store(StoreError::InvalidRow { .. })),
                "{error:?}"
            );
            assert!(
                error.to_string().contains("the store of the test fails"),
                "{error}"
            );
        }
        // Reading a page does not use the store.
        assert!(failing.read(ADDRESS).await.is_ok());
    }
}
