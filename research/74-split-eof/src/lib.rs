#![deny(unsafe_op_in_unsafe_fn)]

#[allow(dead_code)]
#[path="../../../src/store.rs"]
mod store;
#[path="../../../src/commit.rs"]
mod commit;
#[path="../../../src/durable.rs"]
mod durable;
mod journal;
mod pool;

pub use durable::{DurablePreparedRead, DurableStore};
pub use store::{Change, DuplicateKey, EntryRef, PreparedRead, Store, SweepStats};

#[cfg(test)]
mod pool_tests;
