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

#[cfg(not(target_pointer_width = "64"))]
compile_error!("nazo-state requires a 64-bit target");

mod byte_memory;
mod engine;
pub use engine::{CollectionKey, NazoState};
mod memory_map;
mod physical;
pub use byte_memory::ByteStore;
pub use memory_map::MemoryMap;
mod store;
/// Linux single-key byte storage with memory admission and per-shard persistence.
#[cfg(all(feature = "sharded-bytes", target_os = "linux"))]
pub use nazo_shard_persistence as sharded_bytes;
pub use store::{
    Change, DuplicateKey, EntryRef, MAX_READ_KEYS, MAX_WRITE_KEYS, PreparedRead, Store, SweepStats,
    TooManyKeys, TooManyWriteKeys, default_shard_count,
};

#[cfg(feature = "persistence")]
mod commit;
#[cfg(feature = "persistence")]
mod durable;
#[cfg(feature = "persistence")]
mod journal;
#[cfg(feature = "persistence")]
pub use durable::{
    DurablePreparedRead, DurableStore, PersistentStore, WritePreparedRead, WriteStore,
    WrittenPrefix,
};

#[cfg(feature = "fixed-clock")]
mod clock;
#[cfg(feature = "fixed-clock")]
pub use clock::FixedClock;

#[cfg(all(feature = "persistence", target_os = "linux"))]
mod prefix;
#[cfg(all(feature = "persistence", target_os = "linux"))]
mod route;
