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
pub(crate) use transaction::Effects;
pub use transaction::{ContainerDelta, ScopeEntry, ScopedSets};
pub use zset::NativeZSet;

// Counts in the native image are u32 even when the host uses 32-bit usize.
fn count_fits(count: usize, additions: usize) -> bool {
    count
        .checked_add(additions)
        .is_some_and(|n| u32::try_from(n).is_ok())
}

// A demotion retires the whole container. Otherwise only its old image
// (or the sequence's previous allocation) leaves the shard guard.
enum ResidentEdit {
    Demote(Box<[u8]>),
    Keep(Option<Box<[u8]>>),
}

impl<B: AsRef<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> Payload<B> {
    fn install_container(&mut self, native: Container) -> Vec<u8> {
        let Self::Raw(old) = std::mem::replace(self, Self::Native(Box::new(native))) else {
            unreachable!()
        };
        old.into()
    }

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

// The hash and sorted-set planners validate distinct edit formats. They
// share the same commit order and promotion lifetime under the shard guard.
impl crate::byte_memory::usage::Prepared<'_> {
    fn publish_directory(
        self,
        key: &[u8],
        bucket: Bucket,
        new_len: Option<usize>,
        promote: impl FnOnce() -> Option<Container>,
        submit: impl FnOnce(bool) -> io::Result<()>,
        apply: impl FnOnce(&mut Table) -> Option<RetiredPayload>,
    ) -> io::Result<()> {
        if new_len.is_some() {
            submit(self.bucket_protected(bucket))?;
        }
        let mut prior = None;
        let mut retired = None;
        let mut table = self.track();
        if new_len == Some(0) {
            table.touch(key);
            retired = table.remove(bucket);
        } else {
            if let Some(owner) = promote() {
                prior = Some(table.install_directory(bucket, owner));
            }
            if new_len.is_some() {
                retired = apply(&mut table);
                table.modified(bucket);
                table.touch(key);
            } else {
                table.observe_bucket(bucket);
            }
        }
        drop(table);
        drop((prior, retired));
        Ok(())
    }
}

impl Table {
    fn editable_deadline(&self, bucket: Bucket, fixed: bool) -> Option<Option<Instant>> {
        let at = self.bucket_deadline(bucket);
        at.is_none_or(|deadline| fixed && deadline > Instant::now())
            .then_some(at)
    }
    pub(in crate::byte_memory) fn install_directory(
        &mut self,
        b: Bucket,
        base: Container,
    ) -> Vec<u8> {
        match b {
            Bucket::Heap(row) => {
                let bank = &mut self.heap;
                let body = &mut bank
                    .rows
                    .get_bucket_mut(row)
                    .expect("validated container predecessor")
                    .body;
                let before = body.footprint();
                let prior = body.data.install_container(base);
                bank.allocated = bank.allocated - before + body.footprint();
                prior
            }
            Bucket::Long(row) => {
                let bank = &mut self.long;
                let body = &mut bank
                    .rows
                    .get_bucket_mut(row)
                    .expect("validated container predecessor")
                    .body;
                let before = body.footprint();
                let key_len = body.key().len();
                let prior = body.bytes.install_container(base);
                body.value_len = (body.value_len & PACKED_NO_EVICT) | (body.bytes.len() - key_len);
                bank.allocated = bank.allocated - before + body.footprint();
                prior
            }
            Bucket::Short(_) => unreachable!("resident container exceeds inline capacity"),
        }
    }

    #[inline]
    pub(super) fn container(&self, b: Bucket) -> Option<&Container> {
        match b {
            Bucket::Short(_) => None,
            Bucket::Heap(i) => match &self.heap.rows.get_bucket(i)?.body.data {
                Payload::Native(c) => Some(c),
                _ => None,
            },
            Bucket::Long(i) => match &self.long.rows.get_bucket(i)?.body.bytes {
                Payload::Native(c) => Some(c),
                _ => None,
            },
        }
    }

    pub(in crate::byte_memory) fn is_container(&self, b: Bucket) -> bool {
        self.container(b).is_some()
    }

    #[inline]
    fn read_container<'a, R>(
        &'a self,
        h: u64,
        key: &[u8],
        view: impl FnOnce(&'a Container) -> Option<R>,
        bytes: impl FnOnce(&'a [u8]) -> R,
    ) -> Option<R> {
        if key.len() <= SHORT_KEY
            && !self.short.is_empty()
            && let Some(v) = self.short.lookup(h, key, Instant::now)
        {
            return Some(bytes(v));
        }
        let b = if key.len() > SHORT_KEY {
            Bucket::Long(self.long.find(h, key)?)
        } else {
            Bucket::Heap(self.heap.find(h, key)?)
        };
        if self
            .bucket_deadline(b)
            .is_some_and(|at| at <= Instant::now())
        {
            return None;
        }
        self.observe_bucket(b);
        if let Some(v) = self.container(b).and_then(view) {
            return Some(v);
        }
        let raw = match b {
            Bucket::Heap(i) => self.heap.rows.get_bucket(i)?.body.value(),
            Bucket::Long(i) => self.long.rows.get_bucket(i)?.body.value(),
            _ => unreachable!(),
        };
        Some(bytes(raw))
    }

    #[cfg(feature = "persistence")]
    fn delta_predecessor(&self, hash: u64, key: &[u8], at: Option<Instant>) -> Option<Bucket> {
        self.find(hash, key)
            .filter(|&b| self.bucket_deadline(b) == at)
    }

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
