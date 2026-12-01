//! Native typed state with atomic operations, monotonic TTLs, and isolated transactions.
//!
//! Reads borrow values for the duration of a closure. Updates build their replacement
//! before publishing it. No executor or background thread is required.
//!
//! ```
//! use nazo_state::{Change, Store};
//! let store = Store::<String, u64>::new();
//! store.insert("counter".into(), 0);
//! let next = store.update("counter".into(), |entry| {
//!     let next = entry.map_or(1, |e| *e.value + 1);
//!     (Change::set(next), next)
//! });
//! assert_eq!(next, 1);
//! assert_eq!(store.read("counter", |v| v.copied()), Some(1));
//! ```
#![forbid(unsafe_code)]

mod store;
pub use store::{Change, DuplicateKey, EntryRef, PreparedRead, Store, SweepStats};

#[cfg(feature = "persistence")]
mod commit;
#[cfg(feature = "persistence")]
mod durable;
#[cfg(feature = "persistence")]
mod journal;
#[cfg(feature = "persistence")]
pub use durable::{DurablePreparedRead, DurableStore};

#[cfg(feature = "persistence")]
mod async_commit;
#[cfg(feature = "persistence")]
mod async_store;
#[cfg(feature = "persistence")]
pub use async_commit::{AsyncOptions, AsyncStatus, AsyncSyncPolicy};
#[cfg(feature = "persistence")]
pub use async_store::{Accepted, AsyncPreparedRead, AsyncStore, Receipt};
