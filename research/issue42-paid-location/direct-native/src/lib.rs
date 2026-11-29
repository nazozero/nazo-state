//! A direct native physical-table control with destination-paid expiry evidence.
//! Derived from the frozen C5 arena contract. This is a conventional grouped
//! linear-probe control, not a claimed globally original dictionary algorithm.
#![forbid(unsafe_code)]

#[path = "../../../round5-integrated/prototype/src/lifecycle.rs"]
pub mod lifecycle;
mod map;
pub use map::StorageStats;
mod store;
pub use store::{Change, DuplicateKey, EntryRef, PreparedRead, Store, SweepStats};

#[cfg(feature = "persistence")]
mod durable;
#[cfg(feature = "persistence")]
#[allow(dead_code)]
#[path = "../../../../src/journal.rs"]
mod journal;
#[cfg(feature = "persistence")]
pub use durable::DurableStore;
