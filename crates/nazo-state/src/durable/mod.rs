//! Persistent byte transactions with selectable visibility and acknowledgement boundaries.
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
mod browser;
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
pub use browser::BrowserWal;
mod append;
mod byte_recovery;
mod checkpoint;
mod edit;
mod hash_redo;
mod mutation;
mod ordered;
#[cfg(target_os = "linux")]
mod overlap;
mod pipeline;
mod publish_first;
mod recovery;
mod set_redo;
mod store;
mod transaction;
mod wire;
mod zset_redo;

pub use ordered::OrderedBatch;
pub use pipeline::CommitPort;
pub use publish_first::PublishFirstStore;
pub(crate) use recovery::Recovery;
pub use store::{
    DurablePreparedRead, DurableStore, PersistentStore, WritePreparedRead, WriteStore,
    WrittenPrefix,
};

use crate::byte_memory::{BytePreparedRead, detached_value};
use crate::commit::Committer;
use crate::journal::Journal;
use crate::time::{Duration, Instant, SystemTime};
use crate::{ByteStore, Change, EntryRef, SweepStats};
use checkpoint::CheckpointCut;
use serde::{Deserialize, Serialize};
use set_redo::replay_set;
use std::{io, path::Path};
use wire::{
    Bytes, Operation, WalOp, WireStamp, absolute_deadline, can_shorten_deadline, codec_error,
    encode_put, encode_put_many, invalid, operation, put_operation, recovered_deadline,
    set_put_frame_metadata,
};

#[cfg(test)]
#[path = "../../tests/unit/durable/field_tests.rs"]
mod field_tests;
#[cfg(test)]
#[path = "../../tests/unit/durable/patch_tests.rs"]
mod patch_tests;
#[cfg(test)]
#[path = "../../tests/unit/durable/renewal_tests.rs"]
mod renewal_tests;
#[cfg(all(test, feature = "fixed-clock"))]
#[path = "../../tests/unit/durable/replay_prefix_tests.rs"]
mod replay_prefix_tests;
#[cfg(test)]
#[path = "../../tests/unit/durable.rs"]
mod tests;

#[cfg(all(feature = "disk", any(unix, windows)))]
mod disk;
#[cfg(all(feature = "disk", any(unix, windows)))]
pub use disk::DiskStore;
