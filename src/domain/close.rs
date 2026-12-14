//! Close products (ADR 0042): a product that a household buys in place of another one. Two
//! products are close when their names have the same kind word. The rule reads the words of
//! the names and uses no model of a language: the person answers each question, and the
//! answer of a pair counts from then on.

use std::collections::{BTreeMap, BTreeSet};

use super::basket::kind_words;
use super::ids::ProductId;
use super::order_list::NamedProduct;
use super::swap::words;

/// The kind word of a name: the last of its kind words, as one form for a singular and a
/// plural. `Pork Sausage, Sage & Thyme` gives `sausage`, and `Grape Tomatoes` gives the
/// word that `Beefsteak Tomato` gives. `None` for a name with no word.
pub fn kind_word(name: &str) -> Option<String> {
    kind_words(name).pop().map(one_form)
}

/// One form for a word and its plural in `es`. The words of a name lose a plural `s` and
/// no `es`, so `tomatoes` is `tomatoe` there and `tomato` here.
fn one_form(word: String) -> String {
    match word.strip_suffix('e') {
        Some(stem) if stem.ends_with('o') && stem.len() >= 3 => stem.to_owned(),
        _ => word,
    }
}

/// The words of a name, each one time and in one form.
fn name_words(name: &str) -> BTreeSet<String> {
    words(name).into_iter().map(one_form).collect()
}

/// How close two names are by their words, in thousandths: 1,000 for two names with the
/// same words, and 0 for two names with no shared word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Closeness(u16);

impl Closeness {
    /// The score in thousandths, from 0 to 1,000.
    pub fn thousandths(self) -> u16 {
        self.0
    }
}

/// In how many names of the products of a grocer each word is. A word that few names have
/// says more about a product than a word that many have: the name of a maker more than
/// `organic`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WordWeights {
    names: u32,
    names_with: BTreeMap<String, u32>,
}

impl WordWeights {
    /// Counts the words of the names. A word counts one time for a name.
    pub fn of_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut weights = Self::default();
        for name in names {
            weights.names = weights.names.saturating_add(1);
            for word in name_words(name) {
                let count = weights.names_with.entry(word).or_insert(0);
                *count = count.saturating_add(1);
            }
        }
        weights
    }

    /// The weight of a word: 1 for a word that more than a half of the names have, 2 for a
    /// word of a half of them, and one more each time the share is half as large again. A word that no name
    /// has weighs as a word of one name.
    fn weight(&self, word: &str) -> u32 {
        let with = self.names_with.get(word).copied().unwrap_or(1).max(1);
        let times = self.names.max(1).checked_div(with).unwrap_or(1).max(1);
        times.ilog2().saturating_add(1)
    }

    /// How close two names are: the weight of the words that both have, by the weight of
    /// the words that one or both have (R2).
    pub fn closeness(&self, one: &str, other: &str) -> Closeness {
        let one = name_words(one);
        let other = name_words(other);
        let sum = |words: &mut dyn Iterator<Item = &String>| {
            words.fold(0_u32, |sum, word| sum.saturating_add(self.weight(word)))
        };
        let shared = sum(&mut one.intersection(&other));
        let all = sum(&mut one.union(&other));
        let thousandths = shared
            .saturating_mul(1000)
            .checked_div(all)
            .and_then(|score| u16::try_from(score).ok())
            .unwrap_or(0);
        Closeness(thousandths)
    }
}

/// The question of one line that was not bought: the purchase on no line that the program
/// asks about, and how close it is to the product of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseQuestion {
    /// The product of the purchase on no line.
    pub bought: ProductId,
    /// How close its name is to the name of the product of the line.
    pub closeness: Closeness,
}

/// The questions for the lines of one receipt that were not bought (R1 to R4, R6, R9).
///
/// `not_bought` are the products of those lines, in the order of the list, and `unlisted`
/// the purchases on no line, in the order of the receipt. `refused` are the pairs that the
/// person said "No" to, the product of the line first. The result has one place for each
/// line: its question, or `None` when no purchase is left for it.
///
/// A purchase is asked for one line. The pair with the highest score is taken first; of two
/// pairs with one score, the one of the earlier line, and then of the earlier purchase.
pub fn questions(
    not_bought: &[NamedProduct],
    unlisted: &[NamedProduct],
    weights: &WordWeights,
    refused: &[(ProductId, ProductId)],
) -> Vec<Option<CloseQuestion>> {
    let mut pairs: Vec<(Closeness, usize, usize)> = Vec::new();
    for (line, wanted) in not_bought.iter().enumerate() {
        let Some(kind) = kind_word(&wanted.name) else {
            continue;
        };
        for (place, bought) in unlisted.iter().enumerate() {
            let close = wanted.id != bought.id
                && kind_word(&bought.name).as_deref() == Some(kind.as_str())
                && !refused.contains(&(wanted.id, bought.id));
            if close {
                pairs.push((weights.closeness(&wanted.name, &bought.name), line, place));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

    let mut asked: Vec<Option<CloseQuestion>> = vec![None; not_bought.len()];
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    for (closeness, line, place) in pairs {
        let (Some(question), Some(bought)) = (asked.get_mut(line), unlisted.get(place)) else {
            continue;
        };
        if question.is_none() && taken.insert(place) {
            *question = Some(CloseQuestion {
                bought: bought.id,
                closeness,
            });
        }
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(id: i64, name: &str) -> NamedProduct {
        NamedProduct {
            id: ProductId::new(id).expect("a product"),
            name: name.to_owned(),
            size: None,
        }
    }

    #[test]
    fn a_line_is_asked_about_the_purchase_of_its_kind_and_about_no_other() {
        let not_bought = [
            product(1, "Hill Farm Naturals Pork Sausage, Sage & Thyme"),
            product(2, "Brook Whole Milk, Carton"),
        ];
        let unlisted = [
            product(3, "Red Barn Apple Juice"),
            product(4, "Hill Farm Organics Pork Sausage, Sage & Thyme"),
        ];
        let weights = WordWeights::of_names(
            not_bought
                .iter()
                .chain(&unlisted)
                .map(|product| product.name.as_str()),
        );

        let asked = questions(&not_bought, &unlisted, &weights, &[]);

        assert_eq!(asked.len(), 2);
        assert_eq!(
            asked[0].map(|question| question.bought),
            ProductId::new(4).ok()
        );
        assert_eq!(asked[1], None);
    }

    #[test]
    fn a_plural_and_a_singular_have_one_kind_word() {
        assert_eq!(
            kind_word("Sweet Grape Tomatoes (12oz)"),
            kind_word("Beefsteak Tomato, Large")
        );
        assert_eq!(
            kind_word("Pork Sausage, Sage & Thyme").as_deref(),
            Some("sausage")
        );
    }
    fn weights(products: &[&[NamedProduct]]) -> WordWeights {
        WordWeights::of_names(
            products
                .iter()
                .flat_map(|group| group.iter())
                .map(|product| product.name.as_str()),
        )
    }

    fn bought(asked: &[Option<CloseQuestion>]) -> Vec<Option<i64>> {
        asked
            .iter()
            .map(|question| question.map(|question| question.bought.get()))
            .collect()
    }

    #[test]
    fn of_two_purchases_of_the_kind_the_one_with_more_shared_words_is_asked() {
        let not_bought = [product(1, "Hill Farm Whole Milk, Carton")];
        let unlisted = [
            product(2, "Coconut Milk"),
            product(3, "Hill Farm Skim Milk, Carton"),
        ];
        let weights = weights(&[&not_bought, &unlisted]);

        let asked = questions(&not_bought, &unlisted, &weights, &[]);

        assert_eq!(bought(&asked), [Some(3)]);
        let near = weights.closeness(&not_bought[0].name, &unlisted[1].name);
        let far = weights.closeness(&not_bought[0].name, &unlisted[0].name);
        assert!(near > far, "{near:?} {far:?}");
        // Only the kind word is shared, and that is a question too: no score is too low.
        assert!(far.thousandths() > 0);
    }

    #[test]
    fn a_purchase_is_asked_for_one_line_and_the_other_line_gets_its_next_one() {
        let not_bought = [
            product(1, "Brook Whole Milk"),
            product(2, "Hill Farm Whole Milk, Carton"),
        ];
        let unlisted = [
            product(3, "Hill Farm Skim Milk, Carton"),
            product(4, "Oat Milk"),
        ];
        let weights = weights(&[&not_bought, &unlisted]);

        // The second line is closer to the first purchase, so it gets it.
        let asked = questions(&not_bought, &unlisted, &weights, &[]);
        assert_eq!(bought(&asked), [Some(4), Some(3)]);

        // With one purchase, one line is asked and the other has none.
        let asked = questions(&not_bought, &unlisted[..1], &weights, &[]);
        assert_eq!(bought(&asked), [None, Some(3)]);
    }

    #[test]
    fn a_pair_with_a_no_is_not_asked_and_the_next_purchase_is() {
        let not_bought = [product(1, "Hill Farm Whole Milk, Carton")];
        let unlisted = [
            product(2, "Hill Farm Skim Milk, Carton"),
            product(3, "Oat Milk"),
        ];
        let weights = weights(&[&not_bought, &unlisted]);
        let pair = |bought: i64| (not_bought[0].id, ProductId::new(bought).expect("a product"));

        assert_eq!(
            bought(&questions(&not_bought, &unlisted, &weights, &[])),
            [Some(2)]
        );
        assert_eq!(
            bought(&questions(&not_bought, &unlisted, &weights, &[pair(2)])),
            [Some(3)]
        );
        assert_eq!(
            bought(&questions(
                &not_bought,
                &unlisted,
                &weights,
                &[pair(2), pair(3)]
            )),
            [None]
        );
        // A "No" is for its pair: the same purchase is asked for another line.
        let other = [product(4, "Brook Whole Milk")];
        assert_eq!(
            bought(&questions(&other, &unlisted[..1], &weights, &[pair(2)])),
            [Some(2)]
        );
    }

    #[test]
    fn two_pairs_of_one_score_are_taken_in_the_order_of_the_lines_and_of_the_receipt() {
        let not_bought = [product(1, "Red Apple"), product(2, "Red Apple")];
        let unlisted = [product(3, "Green Apple"), product(4, "Green Apple")];
        let weights = weights(&[&not_bought, &unlisted]);

        let asked = questions(&not_bought, &unlisted, &weights, &[]);

        assert_eq!(bought(&asked), [Some(3), Some(4)]);
    }

    #[test]
    fn a_product_is_not_asked_for_its_own_line_and_a_name_with_no_word_has_no_question() {
        let milk = product(1, "Whole Milk");
        let weights = weights(&[std::slice::from_ref(&milk)]);
        assert_eq!(
            questions(
                std::slice::from_ref(&milk),
                std::slice::from_ref(&milk),
                &weights,
                &[]
            ),
            [None]
        );
        // The control: another product of the same name is asked.
        assert_eq!(
            bought(&questions(
                std::slice::from_ref(&milk),
                &[product(2, "Whole Milk")],
                &weights,
                &[]
            )),
            [Some(2)]
        );

        assert_eq!(kind_word(" (12oz)"), None);
        let no_word = [product(3, "(12oz)")];
        assert_eq!(questions(&no_word, &no_word, &weights, &[]), [None]);
        assert_eq!(questions(&[], &[milk], &weights, &[]), []);
    }

    #[test]
    fn the_score_is_the_share_of_the_weight_of_the_shared_words() {
        let names = [
            "Hill Farm Milk",
            "Hill Farm Cream",
            "Brook Milk",
            "Oat Drink",
        ];
        let weights = WordWeights::of_names(names);

        assert_eq!(
            weights
                .closeness("Hill Farm Milk", "hill farm milks")
                .thousandths(),
            1000
        );
        assert_eq!(
            weights
                .closeness("Hill Farm Milk", "Oat Drink")
                .thousandths(),
            0
        );
        assert_eq!(weights.closeness("", "").thousandths(), 0);
        // `hill` and `milk` are in a half of the names and weigh 2; `brook` is in a quarter
        // and weighs 3. The shared word is `milk`: 2 of 7.
        assert_eq!(
            weights.closeness("Hill Milk", "Brook Milk").thousandths(),
            285
        );
    }

    #[test]
    fn a_word_of_few_names_weighs_more_than_a_word_of_many() {
        // `organic` is in each of the eight names, and `brook` in one of them.
        let mut names: Vec<String> = (0..7).map(|n| format!("Organic Thing{n}")).collect();
        names.push("Organic Brook Milk".to_owned());
        let weights = WordWeights::of_names(names.iter().map(String::as_str));

        assert_eq!(weights.weight("organic"), 1);
        assert_eq!(weights.weight("brook"), 4);
        // A word of no name weighs as a word of one name, and the count of no name is safe.
        assert_eq!(weights.weight("unseen"), 4);
        assert_eq!(WordWeights::default().weight("unseen"), 1);

        let by_maker = weights.closeness("Brook Milk", "Brook Cream");
        let by_a_common_word = weights.closeness("Organic Milk", "Organic Cream");
        assert!(
            by_maker > by_a_common_word,
            "{by_maker:?} {by_a_common_word:?}"
        );
    }

    #[test]
    fn a_word_is_counted_one_time_for_a_name() {
        let weights = WordWeights::of_names(["Milk Milk Milk", "Cream", "Butter", "Salt"]);
        // One of four names has the word: a quarter, so two halvings.
        assert_eq!(weights.weight("milk"), 3);
    }

    #[test]
    fn a_plural_in_es_is_one_form_from_a_stem_of_three_letters() {
        assert_eq!(one_form("tomatoe".to_owned()), "tomato");
        assert_eq!(one_form("shoe".to_owned()), "sho");
        // A stem of two letters keeps its `e`, and a word with no `oe` is as it is.
        assert_eq!(one_form("toe".to_owned()), "toe");
        assert_eq!(one_form("grape".to_owned()), "grape");
        assert_eq!(
            name_words("Tomatoes, tomato"),
            BTreeSet::from(["tomato".to_owned()])
        );
    }
}
