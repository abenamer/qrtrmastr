//! The domain: types, invariants and rules.
//!
//! Nothing in this module performs I/O, reads the clock, or names a database, file or network
//! type (REAS-ARCH-002, REAS-ARCH-005). A function here takes values and returns values; the
//! application layer loads the data and calls it, and an adapter serializes the result.

pub mod basket;
pub mod close;
pub mod eaten;
pub mod identity;
pub mod ids;
pub mod leave_out;
pub mod list;
pub mod meal;
pub mod merge;
pub mod money;
pub mod order_list;
pub mod outline;
pub mod pack;
pub(crate) mod pattern;
pub mod receipt;
pub mod recipe;
pub mod recipe_page;
pub mod recommend;
pub mod states;
pub mod swap;
pub mod usage;
