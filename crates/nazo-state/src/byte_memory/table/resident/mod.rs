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

// A demotion retires the whole container. Otherwise only its old image
// (or the sequence's previous allocation) leaves the shard guard.
enum ResidentEdit {
    Demote(Box<[u8]>),
    Keep(Option<Box<[u8]>>),
}

impl<B: AsRef<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> Payload<B> {
    fn edit_resident(
        &mut self,
        edit: impl FnOnce(&mut Container) -> ResidentEdit,
    ) -> Option<RetiredPayload> {
        let Self::Native(container) = self else {
            unreachable!()
        };
        match edit(container) {
            ResidentEdit::Demote(raw) => {
                Some(std::mem::replace(self, Self::Raw(raw.into())).into_owner())
            }
            ResidentEdit::Keep(old) => old.map(|b| Payload::Raw(b.into_vec())),
        }
    }
}

impl Table {
    fn edit_resident(
        &mut self,
        b: Bucket,
        edit: impl FnOnce(&mut Container) -> ResidentEdit,
    ) -> Option<RetiredPayload> {
        match b {
            Bucket::Short(_) => unreachable!(),
            Bucket::Heap(i) => {
                let row = &mut self.heap.rows.get_bucket_mut(i).unwrap().body;
                let old = row.footprint();
                let retired = row.data.edit_resident(edit);
                self.heap.allocated = self.heap.allocated - old + row.footprint();
                retired
            }
            Bucket::Long(i) => {
                let row = &mut self.long.rows.get_bucket_mut(i).unwrap().body;
                let old = row.footprint();
                let key_len = row.bytes.len() - (row.value_len & !PACKED_NO_EVICT);
                let retired = row.bytes.edit_resident(edit);
                row.value_len = (row.value_len & PACKED_NO_EVICT) | (row.bytes.len() - key_len);
                self.long.allocated = self.long.allocated - old + row.footprint();
                retired
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/byte_memory/table/resident.rs"]
mod tests;
