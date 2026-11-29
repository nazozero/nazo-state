//! A direct strong control: native Swiss tables and logical hash-group expiry.
//! Keeps the ordinary guarded contract without physical per-record owners,
//! location directories or encoded relative-time gates. Uses established hashing.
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
