//! Shard-owned container representations. Promotion and edits preserve the identity of the table entry.

use super::{
    Bucket, HashBytes, HashTable, Heap, Instant, PACKED_NO_EVICT, Packed, RandomState,
    RetiredPayload, SHORT_KEY, Storage, Table,
};
use crate::ByteStore;
use crate::byte_memory::usage::Totals;
use crate::native::{MemberState, ScoreView, SetBackend, SetView, StagedMembers};
use std::io;
use std::{
    ops::{Deref, DerefMut},
    sync::{Arc, OnceLock},
};

mod directory;
mod hash;
mod members;
mod ranks;
mod sequence;
mod transaction;
#[cfg(feature = "vector")]
mod vector_tx;
mod zset;

#[cfg(feature = "vector")]
pub use directory::ResidentVector;
pub(crate) use directory::{Container, Payload};
pub use directory::{Directory, Leaf, NativeSet};
use directory::{
    INITIAL_ITEMS, MAX_ITEMS, MemberTimes, compare_name, locate_name, prefix, search_leaf,
};
pub use hash::NativeHash;
pub(crate) use members::MemberEdit;
use members::{DEMOTE, next_edit};
pub(crate) use ranks::Ids;
pub use sequence::NativeSequence;
#[cfg(feature = "persistence")]
pub(crate) use transaction::MemberGroup;
use transaction::{Batch, Effects};
pub use transaction::{ContainerDelta, ScopeEntry, ScopedSets};
pub use zset::NativeZSet;

#[cfg(test)]
#[path = "../../../../tests/unit/byte_memory/table/resident.rs"]
mod tests;
