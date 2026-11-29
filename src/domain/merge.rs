//! Merging products: the user says which receipt names are interchangeable to them, and the
//! names then count as one item (ADR 0023).
//!
//! A receipt name with its size is an alias, and an alias points at a product. Each alias has
//! a home: the product that the import made for it. To merge is to point an alias at the home
//! of another alias; to take it apart is to point it at its own home again. No order line
//! changes.
//!
//! Two sizes are never one item: a maker that sells less under the same name sells another
//! thing.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use super::ids::{AliasId, ProductId};
use super::states::SoldBy;

/// What the store says about one alias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliasFacts {
    /// The alias.
    pub alias: AliasId,
    /// The product that the alias points at now.
    pub product: ProductId,
    /// The product that the import made for this alias.
    pub home: ProductId,
    /// The normalized name, without the size.
    pub name_norm: String,
    /// The normalized size; empty when the printed name had none.
    pub size_norm: String,
    /// Whether the home product is priced by the piece or by weight.
    pub sold_by: SoldBy,
}

/// What the user wants: the aliases that are one item, and the aliases that stand alone again.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wanted {
    /// Each element is one item: two or more aliases.
    pub items: Vec<Vec<AliasId>>,
    /// The aliases that go back to their home.
    pub apart: Vec<AliasId>,
}

/// One change of the store: the alias points at the product from now on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    /// The alias that changes.
    pub alias: AliasId,
    /// The product that it points at afterwards.
    pub to: ProductId,
}

/// Why a wanted grouping is refused. Nothing is changed then.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum MergeError {
    /// The store has no alias with this number.
    #[error("no receipt name has the number {0}")]
    UnknownAlias(i64),
    /// An alias is named two times.
    #[error("the receipt name with the number {0} is named two times")]
    NamedTwice(i64),
    /// An item with fewer than two aliases.
    #[error("an item to merge needs two or more receipt names")]
    TooFew,
    /// Two aliases of one item differ in size, or one is by the piece and one by weight.
    #[error(
        "the receipt names with the numbers {0} and {1} have different sizes; two sizes are never merged"
    )]
    DifferentSizes(i64, i64),
    /// The result would leave a product without the alias that it was made for, while another
    /// alias points at it: the choices were made on an older state of the store.
    #[error("the choices do not fit the products of today; write the page again and choose again")]
    OutOfDate,
}

/// The changes that make the store what the user wants. An alias that the user did not name
/// stays as it is. The changes are empty when the store is already so.
///
/// The item points at the product that all its aliases share now, when that product is the
/// home of one of them; else at the home of the first alias.
///
/// # Errors
///
/// - [`MergeError::UnknownAlias`] when an alias of `wanted` is not in `aliases`.
/// - [`MergeError::NamedTwice`] when an alias is in two places of `wanted`.
/// - [`MergeError::TooFew`] when an item has fewer than two aliases.
/// - [`MergeError::DifferentSizes`] when two aliases of an item differ in size or in how they
///   are sold.
/// - [`MergeError::OutOfDate`] when, afterwards, an alias would point at a product whose own
///   alias points elsewhere.
pub fn plan(aliases: &[AliasFacts], wanted: &Wanted) -> Result<Vec<Move>, MergeError> {
    let known: BTreeMap<AliasId, &AliasFacts> = aliases.iter().map(|a| (a.alias, a)).collect();
    let fact = |id: &AliasId| {
        known
            .get(id)
            .copied()
            .ok_or(MergeError::UnknownAlias(id.get()))
    };
    let mut target: BTreeMap<AliasId, ProductId> = BTreeMap::new();
    for item in &wanted.items {
        let [first, second, ..] = item.as_slice() else {
            return Err(MergeError::TooFew);
        };
        let _ = second;
        let first = fact(first)?;
        let mut shared = Some(first.product);
        let mut homes = BTreeSet::new();
        for id in item {
            let member = fact(id)?;
            if member.size_norm != first.size_norm || member.sold_by != first.sold_by {
                return Err(MergeError::DifferentSizes(
                    first.alias.get(),
                    member.alias.get(),
                ));
            }
            if shared != Some(member.product) {
                shared = None;
            }
            homes.insert(member.home);
        }
        let to = shared
            .filter(|product| homes.contains(product))
            .unwrap_or(first.home);
        for id in item {
            if target.insert(*id, to).is_some() {
                return Err(MergeError::NamedTwice(id.get()));
            }
        }
    }
    for id in &wanted.apart {
        let home = fact(id)?.home;
        if target.insert(*id, home).is_some() {
            return Err(MergeError::NamedTwice(id.get()));
        }
    }

    // Afterwards, a product that an alias points at still has the alias that it was made for.
    let after = |a: &AliasFacts| target.get(&a.alias).copied().unwrap_or(a.product);
    let at_home: BTreeSet<ProductId> = aliases
        .iter()
        .filter(|a| after(a) == a.home)
        .map(|a| a.home)
        .collect();
    if aliases.iter().any(|a| !at_home.contains(&after(a))) {
        return Err(MergeError::OutOfDate);
    }

    Ok(aliases
        .iter()
        .filter(|a| after(a) != a.product)
        .map(|a| Move {
            alias: a.alias,
            to: after(a),
        })
        .collect())
}

/// Aliases that can be one item, for the user to look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// Whether the names hold the same words, in another order. Such names are most likely
    /// one product that the store renamed. When `false`, the names share most of their words
    /// and can be two products.
    pub same_words: bool,
    /// The aliases, in the order of `aliases` of [`suggest`].
    pub aliases: Vec<AliasId>,
}

/// An alias with the words of its name.
type Named<'a> = (&'a AliasFacts, BTreeSet<&'a str>);

/// The words of a normalized name: its runs of letters and digits.
fn words(name_norm: &str) -> BTreeSet<&str> {
    name_norm
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Whether two names are alike enough to show them together: the same words, or names of
/// three or more words that share three of each four words of the two together.
fn alike(one: &BTreeSet<&str>, other: &BTreeSet<&str>) -> bool {
    if one == other {
        return true;
    }
    let shared = one.intersection(other).count();
    let all = one.union(other).count();
    one.len() >= 3 && other.len() >= 3 && shared.saturating_mul(4) >= all.saturating_mul(3)
}

/// Groups of aliases of one size whose names are alike and that are not one item yet. A group
/// is a proposal and nothing more: the names of two products can be alike.
///
/// Names are compared two by two inside one size, so the work grows with the square of the
/// number of names of that size.
pub fn suggest(aliases: &[AliasFacts]) -> Vec<Suggestion> {
    let mut by_size: BTreeMap<(&str, SoldBy), Vec<Named<'_>>> = BTreeMap::new();
    for alias in aliases {
        by_size
            .entry((alias.size_norm.as_str(), alias.sold_by))
            .or_default()
            .push((alias, words(&alias.name_norm)));
    }
    let mut suggestions = Vec::new();
    for bucket in by_size.values() {
        // The group of each alias is the smallest alias that it is alike to, through others.
        let mut group: BTreeMap<AliasId, AliasId> =
            bucket.iter().map(|(a, _)| (a.alias, a.alias)).collect();
        let root = |group: &BTreeMap<AliasId, AliasId>, mut id: AliasId| {
            while let Some(next) = group.get(&id).copied().filter(|next| *next != id) {
                id = next;
            }
            id
        };
        for (position, (one, one_words)) in bucket.iter().enumerate() {
            for (other, other_words) in bucket.iter().skip(position.saturating_add(1)) {
                if alike(one_words, other_words) {
                    let (a, b) = (root(&group, one.alias), root(&group, other.alias));
                    group.insert(a.max(b), a.min(b));
                }
            }
        }
        let mut members: BTreeMap<AliasId, Vec<&Named<'_>>> = BTreeMap::new();
        for entry in bucket {
            members
                .entry(root(&group, entry.0.alias))
                .or_default()
                .push(entry);
        }
        for found in members.into_values() {
            let products: BTreeSet<ProductId> = found.iter().map(|(a, _)| a.product).collect();
            if found.len() < 2 || products.len() < 2 {
                continue;
            }
            let word_sets: BTreeSet<&BTreeSet<&str>> = found.iter().map(|(_, w)| w).collect();
            suggestions.push(Suggestion {
                same_words: word_sets.len() == 1,
                aliases: found.iter().map(|(a, _)| a.alias).collect(),
            });
        }
    }
    suggestions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alias(id: i64, product: i64, name: &str, size: &str) -> AliasFacts {
        AliasFacts {
            alias: AliasId::new(id).unwrap(),
            product: ProductId::new(product).unwrap(),
            home: ProductId::new(id).unwrap(),
            name_norm: name.to_owned(),
            size_norm: size.to_owned(),
            sold_by: SoldBy::Each,
        }
    }

    fn ids(values: &[i64]) -> Vec<AliasId> {
        values.iter().map(|v| AliasId::new(*v).unwrap()).collect()
    }

    fn moves(found: &[Move]) -> Vec<(i64, i64)> {
        found.iter().map(|m| (m.alias.get(), m.to.get())).collect()
    }

    /// Three aliases, each at its home, of one size, and one of another size.
    fn eggs() -> Vec<AliasFacts> {
        vec![
            alias(1, 1, "cage-free large brown eggs", "1 dozen"),
            alias(2, 2, "free-range large brown eggs", "1 dozen"),
            alias(3, 3, "large brown eggs, free-range", "1 dozen"),
            alias(4, 4, "free-range large brown eggs", "18 ct"),
        ]
    }

    #[test]
    fn a_merge_points_each_alias_at_the_home_of_the_first_and_changes_no_other() {
        let wanted = Wanted {
            items: vec![ids(&[2, 1, 3])],
            apart: vec![],
        };
        let plan = plan(&eggs(), &wanted).unwrap();
        // Alias 2 is at its home already; alias 4 is not named.
        assert_eq!(moves(&plan), vec![(1, 2), (3, 2)]);
    }

    #[test]
    fn an_item_keeps_its_product_when_one_more_alias_joins_it() {
        let mut store = eggs();
        store[0].product = ProductId::new(2).unwrap();
        // Aliases 1 and 2 are one item at product 2. Alias 3 joins, named first.
        let wanted = Wanted {
            items: vec![ids(&[3, 1, 2])],
            apart: vec![],
        };
        // The home of the first alias is 3, and the item moves there: the three do not share
        // a product before.
        assert_eq!(moves(&plan(&store, &wanted).unwrap()), vec![(1, 3), (2, 3)]);
        // The same item, named again when it is in the store: nothing changes.
        let wanted = Wanted {
            items: vec![ids(&[1, 2])],
            apart: vec![],
        };
        assert_eq!(plan(&store, &wanted).unwrap(), vec![]);
    }

    #[test]
    fn an_alias_that_is_taken_out_goes_back_to_its_home() {
        let mut store = eggs();
        store[0].product = ProductId::new(2).unwrap();
        store[2].product = ProductId::new(2).unwrap();
        let wanted = Wanted {
            items: vec![ids(&[2, 3])],
            apart: ids(&[1]),
        };
        assert_eq!(moves(&plan(&store, &wanted).unwrap()), vec![(1, 1)]);
        // The alias whose home the item uses is taken out: the others move to another home.
        let wanted = Wanted {
            items: vec![ids(&[1, 3])],
            apart: ids(&[2]),
        };
        assert_eq!(moves(&plan(&store, &wanted).unwrap()), vec![(1, 1), (3, 1)]);
    }

    #[test]
    fn two_sizes_are_never_one_item() {
        let wanted = Wanted {
            items: vec![ids(&[2, 4])],
            apart: vec![],
        };
        assert_eq!(
            plan(&eggs(), &wanted),
            Err(MergeError::DifferentSizes(2, 4))
        );
        // The same size, one by the piece and one by weight, is refused too.
        let mut store = eggs();
        store[2].sold_by = SoldBy::Weight;
        let wanted = Wanted {
            items: vec![ids(&[2, 3])],
            apart: vec![],
        };
        assert_eq!(plan(&store, &wanted), Err(MergeError::DifferentSizes(2, 3)));
    }

    #[test]
    fn a_grouping_that_does_not_fit_the_store_is_refused() {
        let store = eggs();
        let item = |values: &[i64]| Wanted {
            items: vec![ids(values)],
            apart: vec![],
        };
        assert_eq!(plan(&store, &item(&[1])), Err(MergeError::TooFew));
        assert_eq!(plan(&store, &item(&[])), Err(MergeError::TooFew));
        assert_eq!(
            plan(&store, &item(&[1, 9])),
            Err(MergeError::UnknownAlias(9))
        );
        assert_eq!(
            plan(&store, &item(&[1, 2, 1])),
            Err(MergeError::NamedTwice(1))
        );
        let twice = Wanted {
            items: vec![ids(&[1, 2])],
            apart: ids(&[2]),
        };
        assert_eq!(plan(&store, &twice), Err(MergeError::NamedTwice(2)));
        let unknown = Wanted {
            items: vec![],
            apart: ids(&[9]),
        };
        assert_eq!(plan(&store, &unknown), Err(MergeError::UnknownAlias(9)));
    }

    #[test]
    fn choices_from_an_older_state_of_the_store_are_refused() {
        // Aliases 1 and 3 are at product 2 with alias 2. The file was made before that: it
        // knows alias 2 as a product of its own and merges it with alias 5.
        let mut store = eggs();
        store[0].product = ProductId::new(2).unwrap();
        store[2].product = ProductId::new(2).unwrap();
        store.push(alias(5, 5, "pasture large brown eggs", "1 dozen"));
        let wanted = Wanted {
            items: vec![ids(&[5, 2])],
            apart: vec![],
        };
        // Alias 2 would move to product 5, and aliases 1 and 3 would stay at a product whose
        // own alias left.
        assert_eq!(plan(&store, &wanted), Err(MergeError::OutOfDate));
        // The control: with the three named, the same merge is a plan.
        let wanted = Wanted {
            items: vec![ids(&[5, 2, 1, 3])],
            apart: vec![],
        };
        assert_eq!(
            moves(&plan(&store, &wanted).unwrap()),
            vec![(1, 5), (2, 5), (3, 5)]
        );
    }

    #[test]
    fn a_suggestion_holds_names_of_one_size_that_are_alike() {
        let mut store = eggs();
        store.push(alias(5, 5, "whole milk", "1 dozen"));
        let found = suggest(&store);
        // Aliases 2 and 3 have the same words. Alias 1 shares four of six words with each
        // (two thirds), which is below three of four, so it is not in the group. Alias 4 is
        // another size.
        assert_eq!(
            found,
            vec![Suggestion {
                same_words: true,
                aliases: ids(&[2, 3]),
            }]
        );
    }

    #[test]
    fn names_that_share_three_of_four_words_are_a_suggestion_and_fewer_are_not() {
        // Four words, three shared, five in all: 3 of 5 is below 3 of 4.
        let apart = vec![
            alias(1, 1, "organic whole milk carton", ""),
            alias(2, 2, "organic whole milk bottle", ""),
        ];
        assert_eq!(suggest(&apart), vec![]);
        // Four words and three of them: 3 of 4.
        let near = vec![
            alias(1, 1, "organic whole milk carton", ""),
            alias(2, 2, "organic whole milk", ""),
        ];
        assert_eq!(
            suggest(&near),
            vec![Suggestion {
                same_words: false,
                aliases: ids(&[1, 2]),
            }]
        );
        // A name of two words is in a group only with the same words.
        let short = vec![alias(1, 1, "whole milk", ""), alias(2, 2, "milk", "")];
        assert_eq!(suggest(&short), vec![]);
    }

    #[test]
    fn aliases_that_are_one_item_already_are_no_suggestion() {
        let mut store = eggs();
        store[2].product = ProductId::new(2).unwrap();
        assert_eq!(suggest(&store), vec![]);
    }
}
