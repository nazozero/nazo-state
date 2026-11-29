//! Experimental integration of a shared routing/expiry witness with native state.
//! Locks and hash routing are explicit controls, not new concurrency claims.
#![forbid(unsafe_code)]

pub mod joint_cell;
pub mod lifecycle;
mod map;
mod store;
pub use store::{
    Change, DuplicateKey, EntryRef, NarrowPreparedRead, PreparedRead, Store, SweepStats,
};

#[cfg(feature = "persistence")]
mod durable;
#[cfg(feature = "persistence")]
#[allow(dead_code)] // Reuse the pinned baseline journal; checkpoint API is not exposed here.
#[path = "../../../../src/journal.rs"]
mod journal;
#[cfg(feature = "persistence")]
pub use durable::DurableStore;
