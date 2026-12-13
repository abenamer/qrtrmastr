//! Product identity from the text a receipt prints (REAS-ARCH-005): a name and a size text
//! become one normalized pair, and that pair is the alias that points at a product. Renamed
//! products are joined later by merging aliases; nothing here guesses.

use std::sync::LazyLock;

use regex::Regex;

use crate::domain::pattern::fixed;
use crate::domain::states::Grocer;
use unicode_normalization::UnicodeNormalization;

/// The normalized identity of one receipt name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Normalized {
    /// The name without its size suffix: NFKC, lowercase, one space between words, no trailing
    /// punctuation, dash variants unified, `approx.` removed.
    pub name_norm: String,
    /// The size with units in one spelling: `0.5 gal`, `8 oz`, `12 ct`; empty when there is none.
    pub size_norm: String,
    /// What to show for the product the first time it is seen: the raw name without the size.
    pub display_name: String,
    /// The size as printed, without the parentheses, for display.
    pub size_text: Option<String>,
}

/// The most bytes that the normalized name and the normalized size of one alias hold
/// together. The two are the key of an alias, and the store keeps a unique index on them; an
/// index entry has a size limit of its own, about 2,700 bytes in PostgreSQL. A product name
/// on a receipt is far shorter than this. A name from a receipt is outside data, so the
/// limit is checked before the store is asked (REAS-SEC-001).
pub const ALIAS_KEY_MAX_BYTES: usize = 1024;

impl Normalized {
    /// Whether the normalized name and size are short enough to be the key of an alias: at
    /// most [`ALIAS_KEY_MAX_BYTES`] bytes together.
    pub fn fits_an_alias(&self) -> bool {
        self.name_norm.len().saturating_add(self.size_norm.len()) <= ALIAS_KEY_MAX_BYTES
    }
}

static SIZE_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    // "Name - (1/2 gallon)", "Name (approx. 8oz)", "Name - 16 oz" at the end of the name.
    fixed(r"(?i)\s*(?:[-\u{2013}\u{2014}]\s*)?\((?P<size>[^()]*)\)\s*$")
});
static MULTI_SPACE: LazyLock<Regex> = LazyLock::new(|| fixed(r"\s+"));
static APPROX: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"(?i)\b(approx\.?|approximately|about)\s*"));
static DASHES: LazyLock<Regex> = LazyLock::new(|| fixed(r"[\u{2010}-\u{2015}\u{2212}]"));
static TRAILING_PUNCT: LazyLock<Regex> = LazyLock::new(|| fixed(r"[\s,.;:\-]+$"));
static HALF_GALLON: LazyLock<Regex> = LazyLock::new(|| fixed(r"(?i)\b(1/2|half)\s*(gallon|gal)\b"));
static QUANTITY_UNIT: LazyLock<Regex> = LazyLock::new(|| {
    fixed(
        r"(?i)\b(?P<n>\d+(?:\.\d+)?)\s*(?P<unit>fl\.?\s*oz\.?|fluid ounces?|ounces?|oz\.?|pounds?|lbs?\.?|gallons?|gal\.?|quarts?|qt\.?|pints?|pt\.?|liters?|litres?|l\b|ml\b|milliliters?|grams?|g\b|kg\b|kilograms?|count|ct\.?|pack|pk\.?|pieces?|pcs?\.?|each|ea\.?|dozen|doz\.?)",
    )
});

fn canonical_unit(unit: &str) -> &'static str {
    let unit = unit.to_ascii_lowercase().replace('.', "");
    let unit = MULTI_SPACE.replace_all(&unit, " ");
    match unit.as_ref() {
        "fl oz" | "floz" | "fluid ounce" | "fluid ounces" => "fl oz",
        "ounce" | "ounces" | "oz" => "oz",
        "pound" | "pounds" | "lb" | "lbs" => "lb",
        "gallon" | "gallons" | "gal" => "gal",
        "quart" | "quarts" | "qt" => "qt",
        "pint" | "pints" | "pt" => "pt",
        "liter" | "liters" | "litre" | "litres" | "l" => "l",
        "ml" | "milliliter" | "milliliters" => "ml",
        "gram" | "grams" | "g" => "g",
        "kg" | "kilogram" | "kilograms" => "kg",
        "count" | "ct" => "ct",
        "pack" | "pk" => "pk",
        "piece" | "pieces" | "pc" | "pcs" => "pc",
        "each" | "ea" => "ea",
        "dozen" | "doz" => "doz",
        _ => "",
    }
}

fn tidy(text: &str) -> String {
    let nfkc: String = text.nfkc().collect();
    let dashed = DASHES.replace_all(&nfkc, "-");
    let spaced = MULTI_SPACE.replace_all(dashed.trim(), " ");
    TRAILING_PUNCT.replace(&spaced, "").to_lowercase()
}

/// Normalizes a size text: `approx. 8oz` to `8 oz`, `1/2 gallon` to `0.5 gal`, `12 Count` to `12 ct`.
pub fn normalize_size(size: &str) -> String {
    let without_approx = APPROX.replace_all(size, "");
    let halves = HALF_GALLON.replace_all(&without_approx, "0.5 gal");
    let units = QUANTITY_UNIT.replace_all(&halves, |caps: &regex::Captures<'_>| {
        let unit = canonical_unit(&caps["unit"]);
        if unit.is_empty() {
            caps[0].to_owned()
        } else {
            format!("{} {}", &caps["n"], unit)
        }
    });
    tidy(&units)
}

/// The units and the words of a size at the end of a name of Weee.
const WEEE_UNITS: &str = r"fl\.?oz|oz|lbs?|kg|g|ml|l|gal|qt|pt|ct|count|dozen|doz|pk|packs?|pcs?|pieces?|each|ea|bags?|bottles?|cans?|boxes|box|sheets?|servings?";
/// A number of a size, or a range of two, with or without its unit: "15lb", "230-240g",
/// "250ml*6", and "12" of "12 oz".
static WEEE_SIZE_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    fixed(&format!(
        r"(?i)^\d+(?:\.\d+)?(?:-\d+(?:\.\d+)?)?(?:{WEEE_UNITS})?(?:[*x]\d+)?$"
    ))
});
/// A number of a size with its unit in the same word: "15lb", "6pk".
static WEEE_SIZE_WITH_UNIT: LazyLock<Regex> = LazyLock::new(|| {
    fixed(&format!(
        r"(?i)^\d+(?:\.\d+)?(?:-\d+(?:\.\d+)?)?(?:{WEEE_UNITS})(?:[*x]\d+)?$"
    ))
});
/// A word of a size that stands alone after its number: "oz" of "12 oz", "packs" of "4 packs".
static WEEE_SIZE_WORD: LazyLock<Regex> =
    LazyLock::new(|| fixed(&format!(r"(?i)^(?:{WEEE_UNITS}|fl)(?:[*x]\d+)?$")));
static PACKS: LazyLock<Regex> = LazyLock::new(|| fixed(r"(?i)\bpacks\b"));

/// Splits a name of a receipt of Weee, which prints the size at the end of the name with no
/// sign between: "Jasmine Rice 15lb", "Chrysanthemum Tea 6pk 1each". The size is the longest
/// run of words at the end that holds only numbers and words of a size, and that starts with
/// a number that has a unit, in its own word or in the next one. A number without a unit is
/// a part of the name: "Vitamin B 12 60ct" has the size "60ct". A name without such an end
/// has no size.
fn normalize_weee(raw_name: &str) -> Normalized {
    let raw = MULTI_SPACE.replace_all(raw_name.trim(), " ").into_owned();
    // Weee prints the word "Deal" before the name of a product that is on offer. It is no
    // part of the name: the product is the one without the word. A name that is only the
    // word stays as it is.
    let raw = match raw.strip_prefix("Deal ") {
        Some(rest) if !rest.is_empty() => rest.to_owned(),
        _ => raw,
    };
    let words: Vec<&str> = raw.split(' ').collect();
    // The first word of the name is never a part of the size: a name is not only a size.
    let mut start = words.len();
    for (index, word) in words.iter().enumerate().skip(1).rev() {
        if WEEE_SIZE_TOKEN.is_match(word) {
            start = index;
        } else if !WEEE_SIZE_WORD.is_match(word) {
            break;
        }
    }
    // The run starts at its first number that has a unit.
    let has_unit = |index: usize| {
        let word = words.get(index).copied().unwrap_or("");
        let next = index
            .checked_add(1)
            .and_then(|after| words.get(after))
            .copied()
            .unwrap_or("");
        WEEE_SIZE_WITH_UNIT.is_match(word)
            || (WEEE_SIZE_TOKEN.is_match(word) && WEEE_SIZE_WORD.is_match(next))
    };
    let start = (start..words.len())
        .find(|index| has_unit(*index))
        .unwrap_or(words.len());
    let name_part = words.get(..start).unwrap_or(&words).join(" ");
    let size = words.get(start..).unwrap_or(&[]).join(" ");
    let size_text = (!size.is_empty()).then_some(size);
    let display_name = TRAILING_PUNCT.replace(name_part.trim(), "").into_owned();
    let name_norm = tidy(&display_name);
    // "packs" and "pack" are one unit. The rule of the units of FreshDirect reads "packs"
    // as "pks", and it stays as it is: the keys of the stored aliases come from it.
    let size_norm = size_text
        .as_deref()
        .map(|size| normalize_size(&PACKS.replace_all(size, "pack")))
        .unwrap_or_default();
    Normalized {
        name_norm,
        size_norm,
        display_name,
        size_text,
    }
}

/// Splits the name of a receipt of `grocer` into its normalized identity: each grocer
/// prints the size in its own way (ADR 0041).
pub fn normalize_for(grocer: Grocer, raw_name: &str) -> Normalized {
    match grocer {
        Grocer::Freshdirect => normalize(raw_name),
        Grocer::Weee => normalize_weee(raw_name),
    }
}

/// Splits a receipt name of FreshDirect into its normalized identity.
pub fn normalize(raw_name: &str) -> Normalized {
    let raw = MULTI_SPACE.replace_all(raw_name.trim(), " ").into_owned();
    let (name_part, size_text) = match SIZE_SUFFIX.captures(&raw) {
        Some(caps) => {
            let size = caps["size"].trim().to_owned();
            // The name is the text before the match. A match starts between two characters,
            // so `get` finds that text; the whole name stands in if it ever does not.
            let start = caps.get(0).map_or(raw.len(), |m| m.start());
            let name = raw.get(..start).unwrap_or(&raw).to_owned();
            (name, (!size.is_empty()).then_some(size))
        }
        None => (raw.clone(), None),
    };
    let display_name = TRAILING_PUNCT.replace(name_part.trim(), "").into_owned();
    let name_norm = tidy(&APPROX.replace_all(&display_name, ""));
    let size_norm = size_text.as_deref().map(normalize_size).unwrap_or_default();
    Normalized {
        name_norm,
        size_norm,
        display_name,
        size_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn each_way_to_write_a_unit_gives_one_unit() {
        for (written, normalized) in [
            ("1.5 Liters", "1.5 l"),
            ("2 litres", "2 l"),
            ("1L", "1 l"),
            ("250 grams", "250 g"),
            ("500g", "500 g"),
            ("1 Gram", "1 g"),
            ("750 Milliliters", "750 ml"),
            ("2 kilograms", "2 kg"),
            ("8 Fluid Ounces", "8 fl oz"),
            ("3 pounds", "3 lb"),
            ("6 pk", "6 pk"),
            ("6 Pack", "6 pk"),
            ("12 count", "12 ct"),
            ("2 pieces", "2 pc"),
            ("1 dozen", "1 doz"),
            ("3 quarts", "3 qt"),
            ("2 pints", "2 pt"),
            ("1 gallon", "1 gal"),
            ("8 ounces", "8 oz"),
            ("2 pcs", "2 pc"),
            ("1 doz", "1 doz"),
            ("4 each", "4 ea"),
        ] {
            assert_eq!(normalize_size(written), normalized, "{written}");
        }
    }

    #[rstest]
    #[case(
        "Lactaid 100% Lactose-Free Whole Milk, Carton - (1/2 gallon)",
        "lactaid 100% lactose-free whole milk, carton",
        "0.5 gal",
        Some("1/2 gallon")
    )]
    #[case(
        "Ark Foods Green Shishito Peppers - (approx. 8oz)",
        "ark foods green shishito peppers",
        "8 oz",
        Some("approx. 8oz")
    )]
    #[case("Beefsteak Tomatoes, Large", "beefsteak tomatoes, large", "", None)]
    #[case(
        "  Organic   Eggs \u{2013} (12 Count) ",
        "organic eggs",
        "12 ct",
        Some("12 Count")
    )]
    #[case(
        "Sparkling Water (6 pk, 12 fl. oz.)",
        "sparkling water",
        "6 pk, 12 fl oz",
        Some("6 pk, 12 fl. oz.")
    )]
    #[case(
        "Ground Beef 85% Lean (approx. 1 lb)",
        "ground beef 85% lean",
        "1 lb",
        Some("approx. 1 lb")
    )]
    fn names_and_sizes_normalize(
        #[case] raw: &str,
        #[case] name: &str,
        #[case] size: &str,
        #[case] size_text: Option<&str>,
    ) {
        let n = normalize(raw);
        assert_eq!(n.name_norm, name);
        assert_eq!(n.size_norm, size);
        assert_eq!(n.size_text.as_deref(), size_text);
    }

    #[test]
    fn the_display_name_keeps_the_printed_case_without_the_size() {
        let n = normalize("Ark Foods Green Shishito Peppers - (approx. 8oz)");
        assert_eq!(n.display_name, "Ark Foods Green Shishito Peppers");
    }

    #[test]
    fn two_spellings_of_one_product_share_an_identity() {
        let a = normalize("Lactaid 100% Lactose-Free Whole Milk, Carton - (1/2 gallon)");
        let b = normalize("Lactaid 100% Lactose\u{2011}Free Whole Milk, Carton (Half Gallon)");
        assert_eq!((a.name_norm, a.size_norm), (b.name_norm, b.size_norm));
    }

    #[test]
    fn a_normalized_name_is_lowercase_single_spaced_and_not_empty() {
        proptest::proptest!(|(raw in "[A-Za-z0-9 ,.()%'/-]{1,60}")| {
            let n = normalize(&raw);
            proptest::prop_assert_eq!(n.name_norm.clone(), n.name_norm.to_lowercase());
            proptest::prop_assert!(!n.name_norm.contains("  "));
            proptest::prop_assert_eq!(n.name_norm.trim(), n.name_norm.as_str());
            proptest::prop_assert_eq!(n.size_norm.trim(), n.size_norm.as_str());
            // Normalizing is a pure function of its input: the same text gives the same identity.
            proptest::prop_assert_eq!(&normalize(&raw), &n);
            let has_letters_outside_parens = raw
                .split(['(', ')'])
                .step_by(2)
                .any(|part| part.chars().any(|c| c.is_alphanumeric()));
            if has_letters_outside_parens {
                proptest::prop_assert!(!n.name_norm.is_empty(), "{:?}", raw);
            }
        });
    }

    #[test]
    fn every_group_that_the_code_indexes_takes_part_in_every_match() {
        // `caps["size"]` stops the program when the group took no part in the match, and no
        // lint sees it. The engine can say that each group of these patterns is in every match.
        for (name, pattern) in [
            ("SIZE_SUFFIX", &*SIZE_SUFFIX),
            ("QUANTITY_UNIT", &*QUANTITY_UNIT),
        ] {
            assert_eq!(
                pattern.static_captures_len(),
                Some(pattern.captures_len()),
                "{name}"
            );
        }
    }

    #[rstest]
    #[case("Jasmine Rice 15lb", "jasmine rice", "15 lb", Some("15lb"))]
    #[case(
        "Pork and Chicken Gyoza, Frozen 24.7oz",
        "pork and chicken gyoza, frozen",
        "24.7 oz",
        Some("24.7oz")
    )]
    #[case(
        "Chrysanthemum Tea 6pk 1each",
        "chrysanthemum tea",
        "6 pk 1 ea",
        Some("6pk 1each")
    )]
    #[case(
        "Double Fromage Cheesecake 230-240g",
        "double fromage cheesecake",
        "230-240 g",
        Some("230-240g")
    )]
    #[case(
        "TanTan Ramen, Sesame Flavor Frozen 2pk 13.9oz",
        "tantan ramen, sesame flavor frozen",
        "2 pk 13.9 oz",
        Some("2pk 13.9oz")
    )]
    #[case("Lemon Tea 250ml*6", "lemon tea", "250 ml*6", Some("250ml*6"))]
    #[case(
        "Oolong Tea 12 oz*4 pack",
        "oolong tea",
        "12 oz*4 pk",
        Some("12 oz*4 pack")
    )]
    #[case(
        "Cooked Gyoza with Pork & Napa Cabbage 450g",
        "cooked gyoza with pork & napa cabbage",
        "450 g",
        Some("450g")
    )]
    #[case(
        "Lemon Tea 250 ml*6 packs",
        "lemon tea",
        "250 ml*6 pk",
        Some("250 ml*6 packs")
    )]
    #[case(
        "Lemon Tea 250 ml*6 pack",
        "lemon tea",
        "250 ml*6 pk",
        Some("250 ml*6 pack")
    )]
    #[case("Vitamin B 12 60ct", "vitamin b 12", "60 ct", Some("60ct"))]
    #[case("Aged Tea 2015", "aged tea 2015", "", None)]
    #[case(
        "Fresh Eggs 20 count 1 box",
        "fresh eggs",
        "20 ct 1 box",
        Some("20 count 1 box")
    )]
    #[case(
        "Deal Double Fromage Cheesecake 230-240 g",
        "double fromage cheesecake",
        "230-240 g",
        Some("230-240 g")
    )]
    #[case("Deal", "deal", "", None)]
    #[case("Dealer's Choice Tea 6pk", "dealer's choice tea", "6 pk", Some("6pk"))]
    #[case("Seven Spice Blend", "seven spice blend", "", None)]
    #[case("Soda 7 Flavor", "soda 7 flavor", "", None)]
    #[case("500g", "500g", "", None)]
    fn a_name_of_weee_ends_with_its_size(
        #[case] raw: &str,
        #[case] name: &str,
        #[case] size: &str,
        #[case] size_text: Option<&str>,
    ) {
        let n = normalize_for(Grocer::Weee, raw);
        assert_eq!(
            (
                n.name_norm.as_str(),
                n.size_norm.as_str(),
                n.size_text.as_deref()
            ),
            (name, size, size_text)
        );
    }

    #[test]
    fn two_sizes_of_one_name_of_weee_are_two_identities_and_each_grocer_has_its_rule() {
        let small = normalize_for(Grocer::Weee, "Pork Gyoza 8.46oz");
        let large = normalize_for(Grocer::Weee, "Pork Gyoza 24.7oz");
        assert_eq!(small.name_norm, large.name_norm);
        assert_ne!(small.size_norm, large.size_norm);
        // The rule of FreshDirect reads no size at the end of such a name, and the rule of
        // Weee reads none in the parentheses of FreshDirect.
        assert_eq!(
            normalize_for(Grocer::Freshdirect, "Pork Gyoza 8.46oz").size_norm,
            ""
        );
        let in_parentheses = normalize_for(Grocer::Weee, "Milk - (1 qt)");
        assert_eq!(in_parentheses.size_norm, "");
        assert_eq!(
            normalize_for(Grocer::Freshdirect, "Milk - (1 qt)").size_norm,
            "1 qt"
        );
    }

    #[test]
    fn a_name_of_weee_on_offer_is_the_name_without_the_word_deal() {
        let regular = normalize_for(Grocer::Weee, "Chicken Karaage, Frozen 350g");
        let on_offer = normalize_for(Grocer::Weee, "Deal Chicken Karaage, Frozen 350 g");
        assert_eq!(
            (&on_offer.name_norm, &on_offer.size_norm),
            (&regular.name_norm, &regular.size_norm)
        );
        assert_eq!(on_offer.display_name, "Chicken Karaage, Frozen");
        // The word is a part of a name of FreshDirect, whose receipts do not print it so.
        assert_eq!(
            normalize_for(Grocer::Freshdirect, "Deal Brand Oats - (18oz)").name_norm,
            "deal brand oats"
        );
    }
}
