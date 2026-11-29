//! Guard-scoped movable native owners with exact current-key arena locators.
//! This C5 experiment preserves the baseline callback contract, not permanent
//! outer-value addresses. Ordinary arenas and free lists are prior techniques.
#![forbid(unsafe_code)]

#[path = "../../prototype/src/lifecycle.rs"]
pub mod lifecycle;
mod map;
mod store;
pub use store::{
    Change, DuplicateKey, EntryRef, NarrowPreparedRead, PreparedRead, Store, SweepStats,
};

#[cfg(feature = "persistence")]
mod durable;
#[cfg(feature = "persistence")]
#[allow(dead_code)]
#[path = "../../../../src/journal.rs"]
mod journal;
#[cfg(feature = "persistence")]
pub use durable::DurableStore;
