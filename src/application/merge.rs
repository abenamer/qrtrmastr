//! `qm merge page` and `qm merge apply`: the user says which receipt names are one item to
//! them (ADR 0023). The page shows the names; the user chooses in a browser and saves a file;
//! the file is applied here. The rules are in `domain::merge`.

use thiserror::Error;

use super::ports::{AliasOverview, Catalog, StoreError};
use crate::domain::merge::{MergeError, Suggestion, Wanted, plan, suggest};
use crate::domain::states::Grocer;

/// What the merge page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeOverview {
    /// Every alias, with the product it points at.
    pub aliases: Vec<AliasOverview>,
    /// The groups of aliases whose names are alike and that are not one item.
    pub suggestions: Vec<Suggestion>,
}

/// What an applied file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    /// How many items of two or more receipt names the file holds.
    pub items: usize,
    /// How many receipt names the file sets apart.
    pub apart: usize,
    /// How many receipt names changed their item. Zero when the store was so already.
    pub moved: usize,
}

/// Why a file of choices was not applied. Nothing is changed then.
#[derive(Debug, Error)]
pub enum ApplyError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The choices do not fit the store or the rules.
    #[error(transparent)]
    Refused(#[from] MergeError),
}

/// Shows and changes which aliases are one product.
pub struct MergeProducts<S: Catalog> {
    store: S,
    /// The grocer whose names are shown and merged.
    grocer: Grocer,
}

impl<S: Catalog> MergeProducts<S> {
    /// Builds the use case over the catalog.
    pub fn new(store: S) -> Self {
        Self {
            store,
            grocer: Grocer::FIRST,
        }
    }

    /// The same use case for the names of another grocer. A merge is of the names of one
    /// grocer: the page shows them alone, and a file of choices that names an alias of
    /// another grocer is refused as one that names an alias that is not there (ADR 0041).
    #[must_use]
    pub fn for_grocer(mut self, grocer: Grocer) -> Self {
        self.grocer = grocer;
        self
    }

    /// The grocer whose names this use case shows and merges.
    pub fn grocer(&self) -> Grocer {
        self.grocer
    }

    /// The aliases and the suggestions for the page.
    ///
    /// # Errors
    ///
    /// - [`StoreError::Database`] when the connection or the statement fails.
    /// - [`StoreError::InvalidRow`] when a stored alias is not a value that the domain accepts.
    pub async fn overview(&self) -> Result<MergeOverview, StoreError> {
        let aliases = self.store.alias_overviews(self.grocer).await?;
        let facts: Vec<_> = aliases.iter().map(|a| a.facts.clone()).collect();
        let suggestions = suggest(&facts);
        Ok(MergeOverview {
            aliases,
            suggestions,
        })
    }

    /// Makes the store what the user wants, all of it or nothing.
    ///
    /// # Errors
    ///
    /// - [`ApplyError::Refused`] with the [`MergeError`] of the rule that the choices break.
    /// - [`ApplyError::Store`] when the store cannot be read or written.
    pub async fn apply(&self, wanted: &Wanted) -> Result<Applied, ApplyError> {
        let aliases = self.store.alias_overviews(self.grocer).await?;
        let facts: Vec<_> = aliases.into_iter().map(|a| a.facts).collect();
        let moves = plan(&facts, wanted)?;
        if !moves.is_empty() {
            self.store.move_aliases(&moves).await?;
        }
        Ok(Applied {
            items: wanted.items.len(),
            apart: wanted.apart.len(),
            moved: moves.len(),
        })
    }
}
