//! A recipe that the program reads from a page that the person chose (ADR 0036): the
//! address of the page, the recipe with its ingredient lines, and the rule that takes the
//! item of a line. No language model is in this path; the rule is a list of words.
//!
//! An ingredient line and the title of a recipe are texts that another party wrote. They
//! are data here: a sink encodes them (REAS-SEC-006).

use thiserror::Error;

/// The most characters of an address of a page.
pub const ADDRESS_MAX: usize = 2000;
/// The most characters of the title of a recipe, and of what it makes.
pub const TITLE_MAX: usize = 200;
/// The most characters of one ingredient line.
pub const LINE_MAX: usize = 300;
/// The most ingredient lines of one recipe.
pub const LINES_MAX: usize = 200;
/// The version of the rule that takes the item of an ingredient line ([`item_of`]). A kept
/// recipe stores it with each item, so that a later version can read the lines again.
pub const ITEM_RULE_VERSION: u32 = 1;

/// Why a text is no address of a page that the program reads.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PageAddressError {
    /// The text is empty, or longer than [`ADDRESS_MAX`] characters.
    #[error("an address of a page has 1 to {ADDRESS_MAX} characters")]
    Length,
    /// The text holds a space, a line break or a control character.
    #[error("an address of a page has no space and no control character")]
    Whitespace,
    /// The text does not start with `https://`.
    #[error("an address of a page starts with https://")]
    NotHttps,
    /// The host is no name of a site: it is empty, has no dot, is a number address or
    /// `localhost`, has a port or a sign-in, or has a character that no host name has.
    #[error("the address names no site by its name")]
    Host,
}

/// The address of a page on the open web: `https://`, then the name of a site, then a path.
/// The program reads no other address, so that a pasted text cannot name a machine of the
/// person or of their network by a number, a port or `localhost`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageAddress {
    text: String,
    host_len: usize,
}

const SCHEME: &str = "https://";

impl PageAddress {
    /// Reads an address that a person pasted, without the spaces at its ends.
    ///
    /// # Errors
    ///
    /// - [`PageAddressError::Length`] when nothing is left, or more than [`ADDRESS_MAX`]
    ///   characters.
    /// - [`PageAddressError::Whitespace`] when the text holds a space, a line break or a
    ///   control character.
    /// - [`PageAddressError::NotHttps`] when the text does not start with `https://`.
    /// - [`PageAddressError::Host`] when the host is not the name of a site: no dot, a
    ///   last part with a digit (each form of a number address has one), `localhost`, a
    ///   port, a sign-in, or another character than a letter, a digit, `-` and `.`.
    pub fn parse(raw: &str) -> Result<Self, PageAddressError> {
        let text = raw.trim();
        let length = text.chars().count();
        if length == 0 || length > ADDRESS_MAX {
            return Err(PageAddressError::Length);
        }
        if text.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(PageAddressError::Whitespace);
        }
        let rest = text
            .get(..SCHEME.len())
            .filter(|start| start.eq_ignore_ascii_case(SCHEME))
            .and_then(|_| text.get(SCHEME.len()..))
            .ok_or(PageAddressError::NotHttps)?;
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let labels: Vec<&str> = host.split('.').collect();
        let label_ok = |label: &&str| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        };
        // The last label of a name of a site is letters only, or a name in the form of
        // other alphabets. A number address has a last label with a digit, also in the
        // forms that a lookup reads as a number: `127.1`, `0x7f.0x1`.
        let named = labels.last().is_some_and(|last| {
            last.bytes().all(|b| b.is_ascii_alphabetic())
                || last
                    .get(..4)
                    .is_some_and(|start| start.eq_ignore_ascii_case("xn--"))
        });
        if labels.len() < 2
            || !labels.iter().all(label_ok)
            || !named
            || host.eq_ignore_ascii_case("localhost")
        {
            return Err(PageAddressError::Host);
        }
        Ok(Self {
            text: text.to_owned(),
            host_len: host.len(),
        })
    }

    /// The whole address, as the person gave it.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The name of the site, such as `cooking.example.com`.
    pub fn host(&self) -> &str {
        self.text
            .get(SCHEME.len()..)
            .and_then(|rest| rest.get(..self.host_len))
            .unwrap_or_default()
    }
}

/// One ingredient line of a recipe page, and the item that the rule took from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngredientLine {
    /// The line as the page has it: `1 egg, beaten lightly with 1 teaspoon water`.
    pub text: String,
    /// The plain name that a basket matches on: `egg`. `None` when the rule found none.
    pub item: Option<String>,
}

impl IngredientLine {
    /// A line with the item that [`item_of`] takes from it.
    pub fn of(text: String) -> Self {
        let item = item_of(&text);
        Self { text, item }
    }
}

/// A recipe as a page gives it: its title, how much it makes, and its ingredient lines. The
/// method of the recipe is not taken: the page has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRecipe {
    /// The title of the recipe.
    pub title: String,
    /// How much it makes, as the page says it: `2 to 3 servings`. `None` when it says none.
    pub makes: Option<String>,
    /// The ingredient lines, in the order of the page.
    pub lines: Vec<IngredientLine>,
}

/// Words of an amount: a line starts with a number and then one of these.
const UNITS: &[&str] = &[
    "cup",
    "cups",
    "tablespoon",
    "tablespoons",
    "tbsp",
    "teaspoon",
    "teaspoons",
    "tsp",
    "ounce",
    "ounces",
    "oz",
    "pound",
    "pounds",
    "lb",
    "lbs",
    "gram",
    "grams",
    "g",
    "kilogram",
    "kilograms",
    "kg",
    "milliliter",
    "milliliters",
    "ml",
    "liter",
    "liters",
    "l",
    "quart",
    "quarts",
    "pint",
    "pints",
    "gallon",
    "pinch",
    "pinches",
    "dash",
    "dashes",
    "clove",
    "cloves",
    "can",
    "cans",
    "jar",
    "jars",
    "package",
    "packages",
    "piece",
    "pieces",
    "slice",
    "slices",
    "stick",
    "sticks",
    "bunch",
    "bunches",
    "sprig",
    "sprigs",
    "head",
    "heads",
    "inch",
    "inches",
    "handful",
];

/// Words that say how a thing is cut or kept, or how large it is, and not what it is.
const DESCRIPTIONS: &[&str] = &[
    "fresh", "freshly", "minced", "diced", "chopped", "finely", "thinly", "coarsely", "roughly",
    "sliced", "grated", "shredded", "peeled", "cooked", "cold", "warm", "large", "medium", "small",
    "boneless", "skinless", "ripe", "of", "a", "an", "about", "plus", "more", "to", "taste", "or",
    "x",
];

/// Words after a thing that say how much of it or what for, and not what it is.
const TAILS: &[&str] = &[
    " as desired",
    " as needed",
    " to taste",
    " for serving",
    " for garnish",
    " for the pan",
];

/// Whether a word is a number of an amount: `2`, `1/2`, `1-2`, `2.5`, or a fraction sign;
/// or a number with its unit joined to it: `400g`, `1-inch`.
fn is_amount(word: &str) -> bool {
    let number = |c: char| c.is_numeric() || matches!(c, '/' | '-' | '.' | '–');
    let unit = word.trim_start_matches(number);
    word.chars().any(|c| c.is_numeric()) && (unit.is_empty() || UNITS.contains(&unit))
}

/// The item of an ingredient line: the plain name of the thing, in small letters, which a
/// basket matches on. Version 1 of the rule ([`ITEM_RULE_VERSION`]):
///
/// 1. What is in parentheses is taken off. The line is read in its parts between commas.
/// 2. Of two things with ` or ` between them, the first is taken. Words after the thing
///    that say how much or what for, such as ` to taste`, are taken off.
/// 3. At the start of a part, the words of an amount are taken off: a number, a unit, and a
///    word that says how the thing is cut, kept or sized.
///
/// The item is what is left of the first part that has a word left.
/// `1 egg, beaten lightly with 1 teaspoon water` gives `egg`. `None` when no part has one.
/// The rule is a list of words and reads no meaning: it can be wrong, and the person sees
/// the item beside the line.
pub fn item_of(line: &str) -> Option<String> {
    let lowered = line.to_lowercase();
    // 1. Parentheses.
    let mut depth = 0usize;
    let mut plain = String::with_capacity(lowered.len());
    for c in lowered.chars() {
        match c {
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    // The parts between commas, in order: the first that names a thing. Mostly it is the
    // first part; in `1 1/2 pounds boneless, skinless chicken thighs` it is the second.
    plain.split(',').find_map(|part| {
        // 2. The first of two things, when it names a thing: in `2 or 3 tomatoes` it does
        // not, and the whole part is read.
        let first = part.split(" or ").next().unwrap_or_default();
        [first, part].into_iter().find_map(|text| {
            let text = TAILS
                .iter()
                .filter_map(|tail| text.split_once(tail).map(|(before, _)| before))
                .min_by_key(|before| before.len())
                .unwrap_or(text);
            // 3. The words of an amount at the start. A word with no letter and no digit,
            // such as a dash, is no word.
            let words: Vec<&str> = text
                .split_whitespace()
                .map(|word| {
                    word.trim_matches(|c: char| !c.is_alphanumeric() && c != '/' && c != '-')
                })
                .filter(|word| word.chars().any(char::is_alphanumeric))
                .skip_while(|word| {
                    is_amount(word) || UNITS.contains(word) || DESCRIPTIONS.contains(word)
                })
                .collect();
            let item = words.join(" ");
            // A change of the letters to small ones can make a text longer; an item is no
            // longer than a line.
            (item.chars().any(char::is_alphabetic) && item.chars().count() <= LINE_MAX)
                .then_some(item)
        })
    })
}

/// Why a text is no name of a dish, no item, or no text of a stored recipe.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum KeptRecipeError {
    /// The name of a dish has no letter and no digit, is longer than [`TITLE_MAX`]
    /// characters, or has a control character.
    #[error("that is no name of a dish")]
    Dish,
    /// An item has no letter, is longer than [`LINE_MAX`] characters, or has a control
    /// character.
    #[error("an item is the plain name of a thing, in at most {LINE_MAX} characters")]
    Item,
    /// A title, what a recipe makes or an ingredient line is empty, too long, or has a
    /// control character; or the recipe has no line, or more than [`LINES_MAX`].
    #[error("the recipe is not one that the program reads")]
    Recipe,
}

/// A text without spaces at its ends, with a letter or a digit, of at most `most`
/// characters and with no control character.
fn plain_text(raw: &str, most: usize) -> Option<&str> {
    let text = raw.trim();
    (text.chars().any(char::is_alphanumeric)
        && text.chars().count() <= most
        && !text.chars().any(char::is_control))
    .then_some(text)
}

/// The name of a dish, as "What we eat" lists it: the key of a kept recipe. The name is a
/// text of a receipt, which a restaurant wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DishName(String);

impl DishName {
    /// Reads the name of a dish, without the spaces at its ends.
    ///
    /// # Errors
    ///
    /// [`KeptRecipeError::Dish`] when the text has no letter and no digit, is longer than
    /// [`TITLE_MAX`] characters, or has a control character.
    pub fn parse(raw: &str) -> Result<Self, KeptRecipeError> {
        plain_text(raw, TITLE_MAX)
            .map(|text| Self(text.to_owned()))
            .ok_or(KeptRecipeError::Dish)
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The item of an ingredient line, as a person corrects it: small letters, one space
/// between words. It has the form of what [`item_of`] gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemName(String);

impl ItemName {
    /// Reads an item that a person typed.
    ///
    /// # Errors
    ///
    /// [`KeptRecipeError::Item`] when the text has no letter, is longer than [`LINE_MAX`]
    /// characters in small letters, or has a control character.
    pub fn parse(raw: &str) -> Result<Self, KeptRecipeError> {
        let text = raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if text.chars().any(char::is_alphabetic)
            && text.chars().count() <= LINE_MAX
            && !text.chars().any(char::is_control)
        {
            Ok(Self(text))
        } else {
            Err(KeptRecipeError::Item)
        }
    }

    /// The item.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One ingredient line of a kept recipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptLine {
    /// The line as the page has it.
    pub text: String,
    /// The item of the line; `None` when the rule found none and no person gave one.
    pub item: Option<ItemName>,
    /// Whether a person gave the item. A later version of the rule does not change it.
    pub corrected: bool,
}

/// A recipe that the person kept for a dish: where it is from, and its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptRecipe {
    /// The dish that the recipe is for.
    pub dish: DishName,
    /// The address of the page.
    pub address: PageAddress,
    /// The title of the recipe.
    pub title: String,
    /// How much it makes; `None` when the page says none.
    pub makes: Option<String>,
    /// The day the page was read.
    pub read_on: jiff::civil::Date,
    /// The ingredient lines, in the order of the page.
    pub lines: Vec<KeptLine>,
}

impl KeptRecipe {
    /// Makes a kept recipe from its parts: from a page that was read now, or from the
    /// store. Each text goes through the same checks, so a recipe that is read back is one
    /// that the reader of a page could have given.
    ///
    /// # Errors
    ///
    /// - [`KeptRecipeError::Recipe`] when the title, what it makes or a line is empty, too
    ///   long or has a control character; or when there is no line, or more than
    ///   [`LINES_MAX`].
    /// - [`KeptRecipeError::Item`] when an item of a line is no item.
    pub fn new(
        dish: DishName,
        address: PageAddress,
        title: &str,
        makes: Option<&str>,
        read_on: jiff::civil::Date,
        lines: Vec<(String, Option<String>, bool)>,
    ) -> Result<Self, KeptRecipeError> {
        let title = plain_text(title, TITLE_MAX).ok_or(KeptRecipeError::Recipe)?;
        let makes = makes
            .map(|text| plain_text(text, TITLE_MAX).ok_or(KeptRecipeError::Recipe))
            .transpose()?;
        if lines.is_empty() || lines.len() > LINES_MAX {
            return Err(KeptRecipeError::Recipe);
        }
        let lines = lines
            .into_iter()
            .map(|(text, item, corrected)| {
                let text = plain_text(&text, LINE_MAX).ok_or(KeptRecipeError::Recipe)?;
                Ok(KeptLine {
                    text: text.to_owned(),
                    item: item.as_deref().map(ItemName::parse).transpose()?,
                    corrected,
                })
            })
            .collect::<Result<Vec<_>, KeptRecipeError>>()?;
        Ok(Self {
            dish,
            address,
            title: title.to_owned(),
            makes: makes.map(str::to_owned),
            read_on,
            lines,
        })
    }

    /// The recipe of a page, kept for a dish on the day it was read. No item is corrected.
    ///
    /// # Errors
    ///
    /// As [`KeptRecipe::new`].
    pub fn of_page(
        dish: DishName,
        address: PageAddress,
        recipe: PageRecipe,
        read_on: jiff::civil::Date,
    ) -> Result<Self, KeptRecipeError> {
        let lines = recipe
            .lines
            .into_iter()
            .map(|line| (line.text, line.item, false))
            .collect();
        Self::new(
            dish,
            address,
            &recipe.title,
            recipe.makes.as_deref(),
            read_on,
            lines,
        )
    }
}

impl KeptRecipe {
    /// The kept recipe in the form of a recipe of the program, so that the basket of a dish
    /// (ADR 0030) reads it as it reads the recipes of the book: one ingredient for each
    /// line that has an item, with the line as its amount. A line without an item names
    /// nothing to buy and is left out. The recipe has the name of its dish: a person keeps
    /// one recipe for a dish, and two dishes can have pages of one title.
    pub fn as_recipe(&self) -> super::recipe::Recipe {
        super::recipe::Recipe {
            name: self.dish.as_str().to_owned(),
            dishes: vec![self.dish.as_str().to_owned()],
            makes: self.makes.clone().unwrap_or_default(),
            source: self.address.host().to_owned(),
            title: self.title.clone(),
            url: self.address.as_str().to_owned(),
            read_on: self.read_on,
            note: None,
            uses: Vec::new(),
            ingredients: self
                .lines
                .iter()
                .filter_map(|line| {
                    Some(super::recipe::Ingredient {
                        part: None,
                        item: line.item.as_ref()?.as_str().to_owned(),
                        amount: line.text.clone(),
                        detail: None,
                        optional: false,
                    })
                })
                .collect(),
        }
    }
}

/// The book of the recipes that a person kept: the one book that the program has, because
/// it comes with no recipe of its own. A kept recipe with no line that names an item has
/// nothing for a basket and is not in the book. When the store holds one dish in two ways
/// of capitals, the first that has an item is in the book.
///
/// # Errors
///
/// [`super::recipe::RecipeError`] when the recipes break a rule of the book that a kept
/// recipe cannot break by the checks of its parts. It is a fault of the program.
pub fn book_of(
    kept: &[KeptRecipe],
) -> Result<super::recipe::RecipeBook, super::recipe::RecipeError> {
    let mut dishes = std::collections::BTreeSet::new();
    let recipes = kept
        .iter()
        .map(KeptRecipe::as_recipe)
        .filter(|recipe| !recipe.ingredients.is_empty())
        .filter(|recipe| dishes.insert(recipe.name.to_lowercase()))
        .collect();
    super::recipe::RecipeBook::new(recipes)
}

/// The fewest ingredient lines of a recipe that raises no doubt, and the most.
pub const LINES_FEW: usize = 3;
/// See [`LINES_FEW`].
pub const LINES_MANY: usize = 40;

/// Why a recipe that was read looks wrong for a dish. A doubt is said to the person; it
/// stops nothing. The checks are plain: they read words and counts, and no meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doubt {
    /// The title of the recipe has no word of the name of the dish.
    AnotherDish,
    /// The recipe has fewer than [`LINES_FEW`] lines. Holds how many.
    FewLines(usize),
    /// The recipe has more than [`LINES_MANY`] lines. Holds how many.
    ManyLines(usize),
    /// A third of the lines or more, and two or more, have no item: the rule found
    /// nothing to buy in them. Holds how many, and of how many.
    LinesWithoutItem(usize, usize),
}

/// The words of a name that say what it is: small letters, three letters or more, without
/// an `s` at the end, and not a word that each recipe has.
fn name_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3)
        .filter(|word| !matches!(*word, "recipe" | "with" | "and" | "the" | "for" | "style"))
        .map(|word| word.strip_suffix('s').unwrap_or(word).to_owned())
        .collect()
}

/// The doubts about a recipe that was read for a dish; none when it looks right.
pub fn doubts(dish: &DishName, recipe: &PageRecipe) -> Vec<Doubt> {
    let mut found = Vec::new();
    let of_the_dish = name_words(dish.as_str());
    let of_the_title = name_words(&recipe.title);
    // A name with no word to compare, such as a number or a name in another script,
    // raises no doubt: the check has nothing to say about it.
    if !of_the_dish.is_empty() && !of_the_dish.iter().any(|word| of_the_title.contains(word)) {
        found.push(Doubt::AnotherDish);
    }
    let lines = recipe.lines.len();
    if lines < LINES_FEW {
        found.push(Doubt::FewLines(lines));
    }
    if lines > LINES_MANY {
        found.push(Doubt::ManyLines(lines));
    }
    let without = recipe
        .lines
        .iter()
        .filter(|line| line.item.is_none())
        .count();
    if without >= 2 && without.saturating_mul(3) >= lines {
        found.push(Doubt::LinesWithoutItem(without, lines));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_of_a_page_is_https_and_the_name_of_a_site() {
        let address = PageAddress::parse("  https://cooking.example.com/recipes/1-fried-rice?x=1 ")
            .expect("an address");
        assert_eq!(
            address.as_str(),
            "https://cooking.example.com/recipes/1-fried-rice?x=1"
        );
        assert_eq!(address.host(), "cooking.example.com");
        // The scheme in capital letters, a host with no path, a host with a hyphen and a
        // digit, and a query or a fragment right after the host.
        for (text, host) in [
            ("HTTPS://Example.COM", "Example.COM"),
            ("https://my-site2.example.org/", "my-site2.example.org"),
            ("https://example.com?q=1", "example.com"),
            ("https://example.com#top", "example.com"),
            ("https://1.2.3.example", "1.2.3.example"),
            ("https://xn--bcher-kva.xn--p1ai/", "xn--bcher-kva.xn--p1ai"),
        ] {
            assert_eq!(
                PageAddress::parse(text).expect("an address").host(),
                host,
                "{text}"
            );
        }
    }

    #[test]
    fn an_address_is_refused_below_and_above_its_length_and_with_a_space() {
        assert_eq!(PageAddress::parse(""), Err(PageAddressError::Length));
        assert_eq!(PageAddress::parse("  \t "), Err(PageAddressError::Length));
        let start = "https://example.com/";
        let at = format!("{start}{}", "a".repeat(ADDRESS_MAX - start.len()));
        assert_eq!(at.chars().count(), ADDRESS_MAX);
        assert!(PageAddress::parse(&at).is_ok());
        assert_eq!(
            PageAddress::parse(&format!("{at}a")),
            Err(PageAddressError::Length)
        );
        for text in [
            "https://example.com/a b",
            "https://example.com/a\nb",
            "https://exa\u{7}mple.com/",
        ] {
            assert_eq!(
                PageAddress::parse(text),
                Err(PageAddressError::Whitespace),
                "{text:?}"
            );
        }
    }

    #[test]
    fn an_address_that_is_not_https_or_names_no_site_is_refused() {
        for text in [
            "http://example.com/",
            "ftp://example.com/",
            "file:///etc/hosts",
            "example.com/recipe",
            "https:/example.com",
            "javascript:alert(1)",
            "h",
        ] {
            assert_eq!(
                PageAddress::parse(text),
                Err(PageAddressError::NotHttps),
                "{text}"
            );
        }
        for text in [
            // No host, no dot, the name of this computer.
            "https://",
            "https:///recipe",
            "https://intranet/recipe",
            "https://localhost/recipe",
            "https://LOCALHOST",
            // An address of a number, of four parts and of fewer, and of the other kind.
            "https://127.0.0.1/recipe",
            "https://192.168.1.10/",
            "https://10.1/",
            "https://2130706433/",
            "https://example.123/",
            // The forms of a number that a lookup reads: hexadecimal, and short.
            "https://0x7f.0x1/",
            "https://0x7f.0.0.0x1/x",
            "https://0xa9.0xfe.0xa9.0xfe/latest",
            "https://1.0x7f/",
            "https://0x7f.1/",
            "https://0177.0.0.01/",
            "https://example.c0m/",
            "https://[::1]/recipe",
            // A port, a sign-in, and a character that no name of a site has.
            "https://example.com:8443/recipe",
            "https://user@example.com/",
            "https://example.com@127.0.0.1/",
            "https://exa_mple.com/",
            "https://example..com/",
            "https://-example.com/",
            "https://example-.com/",
            "https://.example.com/",
            "https://example.com./",
            "https://ex\u{e4}mple.com/",
            "https://example.com\\@evil.example/",
        ] {
            assert_eq!(
                PageAddress::parse(text),
                Err(PageAddressError::Host),
                "{text}"
            );
        }
    }

    #[test]
    fn a_recipe_of_a_page_is_kept_for_a_dish_with_its_lines_and_no_corrected_item() {
        let recipe = PageRecipe {
            title: "Weeknight Fried Rice".to_owned(),
            makes: Some("2 servings".to_owned()),
            lines: vec![
                IngredientLine::of("1 egg, beaten".to_owned()),
                IngredientLine::of("1/2 cup".to_owned()),
            ],
        };
        let kept = KeptRecipe::of_page(
            DishName::parse(" Fried Rice ").expect("a dish"),
            PageAddress::parse("https://kitchen.example.com/fried-rice").expect("an address"),
            recipe,
            jiff::civil::date(2026, 12, 3),
        )
        .expect("a kept recipe");
        assert_eq!(kept.dish.as_str(), "Fried Rice");
        assert_eq!(kept.title, "Weeknight Fried Rice");
        let lines: Vec<(&str, Option<&str>, bool)> = kept
            .lines
            .iter()
            .map(|line| {
                (
                    line.text.as_str(),
                    line.item.as_ref().map(ItemName::as_str),
                    line.corrected,
                )
            })
            .collect();
        assert_eq!(
            lines,
            vec![
                ("1 egg, beaten", Some("egg"), false),
                ("1/2 cup", None, false)
            ]
        );
        assert_eq!(
            ItemName::parse("  Brown   RICE ")
                .expect("an item")
                .as_str(),
            "brown rice"
        );
    }

    #[test]
    fn a_name_of_a_dish_and_an_item_are_refused_at_their_limits_and_with_a_control_character() {
        // A dish: 1 to 200 characters, with a letter or a digit.
        assert!(DishName::parse(&"d".repeat(TITLE_MAX)).is_ok());
        assert_eq!(
            DishName::parse("#1 Special").expect("a dish").as_str(),
            "#1 Special"
        );
        for text in [
            "",
            "   ",
            "---",
            &"d".repeat(TITLE_MAX + 1),
            "Fried\nRice",
            "Fried\u{7}Rice",
        ] {
            assert_eq!(
                DishName::parse(text),
                Err(KeptRecipeError::Dish),
                "{text:?}"
            );
        }
        // An item: a letter, at most 300 characters in small letters.
        assert!(ItemName::parse(&"i".repeat(LINE_MAX)).is_ok());
        for text in [
            "",
            "  ",
            "123",
            "1/2",
            &"i".repeat(LINE_MAX + 1),
            "brown\u{7}rice",
            &"\u{130}".repeat(LINE_MAX),
        ] {
            assert_eq!(
                ItemName::parse(text),
                Err(KeptRecipeError::Item),
                "{text:?}"
            );
        }
        // A line break between two words is a space, as in a line that the reader cleaned.
        assert_eq!(
            ItemName::parse("brown\nrice").expect("an item").as_str(),
            "brown rice"
        );
    }

    #[test]
    fn a_kept_recipe_is_refused_when_a_text_of_it_is_not_one_of_a_recipe() {
        let make =
            |title: &str, makes: Option<&str>, lines: Vec<(String, Option<String>, bool)>| {
                KeptRecipe::new(
                    DishName::parse("Soup").expect("a dish"),
                    PageAddress::parse("https://kitchen.example.com/soup").expect("an address"),
                    title,
                    makes,
                    jiff::civil::date(2026, 12, 3),
                    lines,
                )
            };
        let line = |text: &str| (text.to_owned(), None, false);
        // At each limit it is taken, with its texts without the spaces at their ends.
        let at = make(
            &format!(" {} ", "t".repeat(TITLE_MAX)),
            Some(&"m".repeat(TITLE_MAX)),
            vec![line(&"l".repeat(LINE_MAX)); LINES_MAX],
        )
        .expect("a recipe");
        assert_eq!((at.title.len(), at.lines.len()), (TITLE_MAX, LINES_MAX));
        assert!(make("Soup", None, vec![line("1 onion")]).is_ok());
        // One above each limit, and each text that is empty or has a control character.
        for (title, makes, lines) in [
            ("", None, vec![line("1 onion")]),
            ("  ", None, vec![line("1 onion")]),
            ("So\u{7}up", None, vec![line("1 onion")]),
            (&*"t".repeat(TITLE_MAX + 1), None, vec![line("1 onion")]),
            ("Soup", Some(""), vec![line("1 onion")]),
            (
                "Soup",
                Some(&*"m".repeat(TITLE_MAX + 1)),
                vec![line("1 onion")],
            ),
            ("Soup", None, Vec::new()),
            ("Soup", None, vec![line("1 onion"); LINES_MAX + 1]),
            ("Soup", None, vec![line("1 onion"), line(" ")]),
            ("Soup", None, vec![line(&"l".repeat(LINE_MAX + 1))]),
            ("Soup", None, vec![line("1\nonion")]),
        ] {
            assert_eq!(
                make(title, makes, lines).err(),
                Some(KeptRecipeError::Recipe),
                "{title:?} {makes:?}"
            );
        }
        // An item of a line that is no item.
        let bad_item = vec![("1 onion".to_owned(), Some("123".to_owned()), true)];
        assert_eq!(
            make("Soup", None, bad_item).err(),
            Some(KeptRecipeError::Item)
        );
        // A corrected item is kept as it is, with its mark.
        let corrected = make(
            "Soup",
            None,
            vec![("1 onion".to_owned(), Some("Red  Onion".to_owned()), true)],
        )
        .expect("a recipe");
        let first = corrected.lines.first().expect("a line");
        assert_eq!(
            (first.item.as_ref().map(ItemName::as_str), first.corrected),
            (Some("red onion"), true)
        );
    }

    fn page_recipe(title: &str, lines: &[&str]) -> PageRecipe {
        PageRecipe {
            title: title.to_owned(),
            makes: None,
            lines: lines
                .iter()
                .map(|line| IngredientLine::of((*line).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn a_recipe_raises_a_doubt_when_its_title_or_its_lines_look_wrong_for_the_dish() {
        let dish = DishName::parse("Fried Rice").expect("a dish");
        let three = ["1 egg", "2 cups rice", "1 scallion"];
        // A title with a word of the dish raises none, also in another form of the word.
        for title in ["Weeknight Fried Rice", "RICE, fried", "Shrimp-Fried-Rices"] {
            assert_eq!(doubts(&dish, &page_recipe(title, &three)), [], "{title}");
        }
        for title in ["Chocolate Cake", "The Recipe with a Style", "Ri"] {
            assert_eq!(
                doubts(&dish, &page_recipe(title, &three)),
                [Doubt::AnotherDish],
                "{title}"
            );
        }
        // A dish whose name has no word of three letters raises no doubt about the title.
        for name in ["#5", "Ma Po", "\u{7092}\u{996d}"] {
            let dish = DishName::parse(name).expect("a dish");
            assert_eq!(
                doubts(&dish, &page_recipe("Chocolate Cake", &three)),
                [],
                "{name}"
            );
        }
        // Lines: below, at and above the fewest and the most.
        let many: Vec<String> = (0..=LINES_MANY)
            .map(|n| format!("1 cup thing{n}"))
            .collect();
        let lines = |count: usize| {
            many.iter()
                .take(count)
                .map(String::as_str)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            doubts(&dish, &page_recipe("Rice", &lines(LINES_FEW - 1))),
            [Doubt::FewLines(LINES_FEW - 1)]
        );
        assert_eq!(doubts(&dish, &page_recipe("Rice", &lines(LINES_FEW))), []);
        assert_eq!(doubts(&dish, &page_recipe("Rice", &lines(LINES_MANY))), []);
        assert_eq!(
            doubts(&dish, &page_recipe("Rice", &lines(LINES_MANY + 1))),
            [Doubt::ManyLines(LINES_MANY + 1)]
        );
        // Lines without an item: two or more, and a third of the lines or more.
        let with = |without: usize, items: usize| {
            let mut all = vec!["1/2 cup"; without];
            all.extend(vec!["1 egg"; items]);
            doubts(&dish, &page_recipe("Rice", &all))
        };
        assert_eq!(with(1, 2), []);
        assert_eq!(with(2, 4), [Doubt::LinesWithoutItem(2, 6)]);
        assert_eq!(with(2, 5), []);
        assert_eq!(with(3, 6), [Doubt::LinesWithoutItem(3, 9)]);
        // More than one doubt, in a fixed order.
        assert_eq!(
            doubts(&dish, &page_recipe("Cake", &["1/2 cup", "2"])),
            [
                Doubt::AnotherDish,
                Doubt::FewLines(2),
                Doubt::LinesWithoutItem(2, 2)
            ]
        );
    }

    #[test]
    fn the_book_is_the_kept_recipes_and_no_kept_recipe_is_the_book_without_a_recipe() {
        let kept = |dish: &str, title: &str, lines: &[&str]| {
            KeptRecipe::of_page(
                DishName::parse(dish).expect("a dish"),
                PageAddress::parse("https://kitchen.example.com/a-page").expect("an address"),
                page_recipe(title, lines),
                jiff::civil::date(2026, 12, 3),
            )
            .expect("a kept recipe")
        };
        // An address that was pasted with its scheme in capitals is an address of the book.
        let mut capitals = kept("Stew", "A Stew", &["1 leek"]);
        capitals.address = PageAddress::parse("HTTPS://Kitchen.Example.COM/stew").expect("one");
        assert_eq!(book_of(&[capitals]).expect("a book").recipes().len(), 1);

        // The program comes with no recipe.
        let none = book_of(&[]).expect("a book");
        assert!(none.recipes().is_empty());
        assert_eq!(none, super::super::recipe::RecipeBook::default());
        assert!(none.for_dish("Margherita Pizza").is_none());

        let book = book_of(&[
            // No line of the first way of capitals names an item: the second is the recipe.
            kept("CRÈME BRÛLÉE", "Nothing", &["1/2 cup"]),
            kept("Crème Brûlée", "A Custard", &["4 egg yolks"]),
            kept("Fried Rice", "A Dinner", &["1 egg", "2 cups rice"]),
            // A second dish with a page of the same title: each dish has its recipe.
            kept("Lentil Soup", "A Dinner", &["1 cup lentils"]),
            // One dish in a second way of capitals: the first is the recipe of the dish.
            kept("FRIED RICE", "Another", &["1 leek"]),
            // No line names an item: nothing for a basket.
            kept("Toast", "Toast", &["1/2 cup", "2 cups"]),
        ])
        .expect("a book");
        let names: Vec<&str> = book.recipes().iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Crème Brûlée", "Fried Rice", "Lentil Soup"]);
        // A dish is found in each way of capitals, also with a letter that is not ASCII.
        assert_eq!(
            book.for_dish("CRÈME BRÛLÉE").map(|r| r.title.as_str()),
            Some("A Custard")
        );
        assert_eq!(
            book.named("crème brûlée").map(|r| r.title.as_str()),
            Some("A Custard")
        );
        let rice = book
            .named("fried rice")
            .expect("by the dish, whatever the capitals");
        assert_eq!(rice.title, "A Dinner");
        assert_eq!(rice.ingredients.len(), 2);
        assert_eq!(
            book.for_dish("lentil soup").map(|r| r.ingredients.len()),
            Some(1)
        );
        assert!(book.for_dish("Toast").is_none());
    }

    #[test]
    fn a_kept_recipe_is_a_recipe_of_the_basket_with_an_ingredient_for_each_line_with_an_item() {
        let kept = KeptRecipe::of_page(
            DishName::parse("Fried Rice").expect("a dish"),
            PageAddress::parse("https://kitchen.example.com/fried-rice").expect("an address"),
            PageRecipe {
                makes: Some("2 servings".to_owned()),
                ..page_recipe(
                    "Weeknight Fried Rice",
                    &["1 egg, beaten", "1/2 cup", "Salt"],
                )
            },
            jiff::civil::date(2026, 12, 3),
        )
        .expect("a kept recipe");
        let recipe = kept.as_recipe();
        assert_eq!(
            (recipe.name.as_str(), recipe.title.as_str()),
            ("Fried Rice", "Weeknight Fried Rice")
        );
        assert_eq!(recipe.dishes, ["Fried Rice"]);
        assert_eq!(
            (recipe.makes.as_str(), recipe.source.as_str()),
            ("2 servings", "kitchen.example.com")
        );
        assert_eq!(recipe.url, "https://kitchen.example.com/fried-rice");
        assert_eq!(recipe.read_on, jiff::civil::date(2026, 12, 3));
        let items: Vec<(&str, &str)> = recipe
            .ingredients
            .iter()
            .map(|i| (i.item.as_str(), i.amount.as_str()))
            .collect();
        assert_eq!(items, vec![("egg", "1 egg, beaten"), ("salt", "Salt")]);
        assert!(
            recipe.uses.is_empty()
                && recipe
                    .ingredients
                    .iter()
                    .all(|i| !i.optional && i.part.is_none())
        );
    }

    #[test]
    fn the_rule_takes_the_item_of_a_line() {
        for (line, item) in [
            ("1 tablespoon peanut oil", "peanut oil"),
            ("Salt", "salt"),
            ("1 egg, beaten lightly with 1 teaspoon water", "egg"),
            ("1 teaspoon minced fresh ginger", "ginger"),
            ("\u{bc} cup diced cooked shrimp (see note)", "shrimp"),
            ("2 scallions, thinly sliced", "scallions"),
            ("1/2 cup soy sauce or tamari", "soy sauce"),
            ("2 to 3 large ripe tomatoes", "tomatoes"),
            ("1 (14-ounce) can coconut milk", "coconut milk"),
            (
                "1 1/2 pounds boneless, skinless chicken thighs",
                "chicken thighs",
            ),
            ("Freshly ground black pepper", "ground black pepper"),
            ("A pinch of sugar", "sugar"),
            ("2 cups cold cooked white rice", "white rice"),
            ("8 oz. Pizza Dough", "pizza dough"),
            ("White pepper as desired", "white pepper"),
            // A word with a digit and a letter is a part of a name, not an amount.
            ("1 can 7up", "7up"),
            ("2 tablespoons 00 flour", "flour"),
            // A number with its unit joined to it, and an amount of two numbers.
            ("400g flour", "flour"),
            ("2 x 400g tins tomatoes", "tins tomatoes"),
            ("1-inch piece ginger", "ginger"),
            ("2 or 3 tomatoes", "tomatoes"),
            ("2 or 3 cloves garlic", "garlic"),
            ("1 - 2 cups flour", "flour"),
            ("- salt", "salt"),
            ("1 tablespoon hot sauce", "hot sauce"),
            ("2 hot dogs", "hot dogs"),
            ("Kosher salt to taste", "kosher salt"),
            ("Lime wedges for serving, or lemon", "lime wedges"),
            ("Olive oil for the pan as needed", "olive oil"),
        ] {
            assert_eq!(item_of(line).as_deref(), Some(item), "{line}");
        }
    }

    #[test]
    fn a_line_with_no_word_of_a_thing_has_no_item() {
        for line in [
            "",
            "   ",
            "2",
            "1/2 cup",
            "(optional)",
            ", to taste",
            "2 to 3",
            "\u{bd}",
        ] {
            assert_eq!(item_of(line), None, "{line:?}");
        }
        // An item is no longer than a line: this letter is two when it is made small.
        assert_eq!(item_of(&"\u{130}".repeat(LINE_MAX)), None);
        assert!(item_of(&"\u{130}".repeat(LINE_MAX / 2)).is_some());
        // A line keeps its text, also when the rule finds no item in it.
        let line = IngredientLine::of("1/2 cup".to_owned());
        assert_eq!((line.text.as_str(), line.item), ("1/2 cup", None));
        assert_eq!(
            IngredientLine::of("Salt".to_owned()).item.as_deref(),
            Some("salt")
        );
    }
}
