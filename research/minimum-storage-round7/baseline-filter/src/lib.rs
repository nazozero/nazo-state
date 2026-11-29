//! Experiment-only six-predicate ablation of the repository's frozen Baseline.
//!
//! Record layout, allocation, hash calculation, locks, TTL and native ownership
//! are unchanged. A full-hash match remains a filter, never a key identity test.
#![forbid(unsafe_code)]

mod store {
    include!(concat!(env!("OUT_DIR"), "/filtered_store.rs"));
}

pub use store::{Change, DuplicateKey, EntryRef, PreparedRead, Store, SweepStats};
