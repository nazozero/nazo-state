//! Embedded byte storage with type-directed access, atomic operations and monotonic TTLs.
//!
//! ```
//! use nazo_state::NazoState;
//! let db = NazoState::new();
//! let cache = db.bytes("cache");
//! cache.set(b"language", b"Rust");
//! assert!(cache.read(b"language", |value| value == Some(b"Rust")));
//! ```
#![forbid(unsafe_code)]

#[cfg(all(
    feature = "persistence",
    not(any(
        all(target_family = "wasm", target_os = "unknown"),
        target_pointer_width = "64",
        all(
            any(target_os = "linux", target_os = "android"),
            target_pointer_width = "32"
        )
    ))
))]
compile_error!(
    "nazo-state persistence requires a 64-bit target, 32-bit Linux or Android, or browser Wasm"
);

#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
use std::time;
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
use {getrandom as _, web_time as time};

mod byte_edit;
mod byte_memory;
pub use byte_edit::{ByteEdit, BytePatch};
mod codec;
#[cfg(feature = "postcard-codec")]
mod postcard_codec;
#[cfg(feature = "postcard-codec")]
pub use postcard_codec::Postcard;
mod contract;
mod database;
mod engine;
mod glob;
#[doc(hidden)]
pub use glob::ByteGlob;
pub mod native;
pub mod pubsub;
pub use byte_memory::{
    AccessConfig, AccessMetadata, AccessMode, AccessNoTouch, AccessRef, AccessSnapshot,
    AccessState, BytePreparedRead, ByteStore, EvictionCandidate, KeyMemory, MemoryIntrospection,
    MemoryUsage, SnapshotEntry, TransactionRead, TransactionVisitor, TypeVisitor,
};
#[cfg(feature = "key-watch")]
#[doc(hidden)]
pub use byte_memory::{KeyObserver, KeyPublication, KeyWatch};
pub use codec::{Codec, DecimalI64, OwnedBytes, TypedEntry, TypedSnapshot, TypedStore};
pub use contract::{
    Change, DuplicateKey, EntryRef, MAX_READ_KEYS, MAX_WRITE_KEYS, SweepStats, TooManyKeys,
    TooManyWriteKeys, TransactionEdit, default_shard_count,
};
pub use database::{DatabaseId, Keyspace};
pub use engine::NazoState;
#[cfg(feature = "persistence")]
mod commit;
#[cfg(feature = "persistence")]
#[doc(hidden)]
pub use durable::CommitPort;
#[cfg(feature = "persistence")]
mod durable;
#[cfg(feature = "persistence")]
mod journal;
#[cfg(all(test, feature = "persistence"))]
#[path = "../tests/support/directory.rs"]
mod test_directory;
#[cfg(feature = "persistence")]
pub use durable::{
    DurablePreparedRead, DurableStore, OrderedBatch, PersistentStore, WritePreparedRead,
    WriteStore, WrittenPrefix,
};

#[cfg(feature = "fixed-clock")]
mod clock;
#[cfg(feature = "fixed-clock")]
pub use clock::FixedClock;
#[cfg(all(feature = "persistence", target_family = "wasm", target_os = "unknown"))]
pub use durable::BrowserWal;

#[cfg(all(feature = "disk", any(unix, windows)))]
pub use codec::TypedBackend;
#[cfg(all(feature = "disk", any(unix, windows)))]
pub use durable::DiskStore;
