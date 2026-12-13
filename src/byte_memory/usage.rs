//! Exact owned allocation accounting, updated at the table publication boundary.
use super::Table;
use parking_lot::{RwLock, RwLockReadGuard, RwLockUpgradableReadGuard, RwLockWriteGuard};
use std::{
    ops::{Deref, DerefMut},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryUsage {
    pub allocated_bytes: usize,
    pub payload_bytes: usize,
    pub keys: usize,
    pub peak_bytes: usize,
}
#[derive(Default)]
pub(super) struct Totals {
    allocated: AtomicUsize,
    payload: AtomicUsize,
    keys: AtomicUsize,
    peak: AtomicUsize,
}
impl Totals {
    pub(super) fn add_base(&self, bytes: usize) {
        let current = self
            .allocated
            .fetch_add(bytes, Ordering::Relaxed)
            .saturating_add(bytes);
        self.peak.fetch_max(current, Ordering::Relaxed);
    }
    fn delta(target: &AtomicUsize, before: usize, after: usize) -> usize {
        if after > before {
            target.fetch_add(after - before, Ordering::Relaxed) + (after - before)
        } else if before > after {
            target.fetch_sub(before - after, Ordering::Relaxed) - (before - after)
        } else {
            target.load(Ordering::Relaxed)
        }
    }
    fn publish(&self, before: MemoryUsage, after: MemoryUsage) {
        if before.allocated_bytes != after.allocated_bytes {
            let current = Self::delta(
                &self.allocated,
                before.allocated_bytes,
                after.allocated_bytes,
            );
            if current > self.peak.load(Ordering::Relaxed) {
                self.peak.fetch_max(current, Ordering::Relaxed);
            }
        }
        if before.payload_bytes != after.payload_bytes {
            Self::delta(&self.payload, before.payload_bytes, after.payload_bytes);
        }
        if before.keys != after.keys {
            Self::delta(&self.keys, before.keys, after.keys);
        }
    }
    pub(super) fn read(&self) -> MemoryUsage {
        MemoryUsage {
            allocated_bytes: self.allocated.load(Ordering::Relaxed),
            payload_bytes: self.payload.load(Ordering::Relaxed),
            keys: self.keys.load(Ordering::Relaxed),
            peak_bytes: self.peak.load(Ordering::Relaxed),
        }
    }
}

pub(crate) struct TableLock {
    inner: RwLock<Table>,
    totals: Arc<Totals>,
}
impl TableLock {
    pub(super) fn new(totals: Arc<Totals>) -> Self {
        Self {
            inner: RwLock::new(Table::default()),
            totals,
        }
    }
    pub(crate) fn read(&self) -> RwLockReadGuard<'_, Table> {
        self.inner.read()
    }
    #[cfg(test)]
    pub(crate) fn try_read(&self) -> Option<RwLockReadGuard<'_, Table>> {
        self.inner.try_read()
    }
    #[cfg(test)]
    pub(crate) fn try_upgradable_read(&self) -> Option<RwLockUpgradableReadGuard<'_, Table>> {
        self.inner.try_upgradable_read()
    }
    pub(crate) fn upgradable_read(&self) -> RwLockUpgradableReadGuard<'_, Table> {
        self.inner.upgradable_read()
    }
    pub(crate) fn is_locked_exclusive(&self) -> bool {
        self.inner.is_locked_exclusive()
    }
    pub(crate) fn write(&self) -> TableWrite<'_> {
        self.prepare().track()
    }
    pub(crate) fn try_write(&self) -> Option<TableWrite<'_>> {
        Some(
            Prepared {
                guard: self.inner.try_write()?,
                totals: &self.totals,
            }
            .track(),
        )
    }
    pub(super) fn prepare(&self) -> Prepared<'_> {
        Prepared {
            guard: self.inner.write(),
            totals: &self.totals,
        }
    }
    pub(super) fn get_mut(&mut self) -> TableEdit<'_> {
        let table = self.inner.get_mut();
        let before = table.memory_usage();
        TableEdit {
            table,
            totals: &self.totals,
            before,
        }
    }
}

/// Hold the original exclusive guard through admission and preparation.
/// No DerefMut: a structural change must pass through track() and publish
/// on guard exit, including unwinding. Fixed extents need no usage snapshots.
pub(super) struct Prepared<'a> {
    guard: RwLockWriteGuard<'a, Table>,
    totals: &'a Totals,
}
impl Deref for Prepared<'_> {
    type Target = Table;
    fn deref(&self) -> &Table {
        &self.guard
    }
}
impl<'a> Prepared<'a> {
    pub(super) fn track(self) -> TableWrite<'a> {
        let before = self.guard.memory_usage();
        TableWrite {
            guard: self.guard,
            totals: self.totals,
            before,
        }
    }
    pub(super) fn replace_compact(mut self, i: usize, key: &[u8], value: &[u8], word: Option<u32>) {
        // A stable owner can't move. Keep the same pre-write notification
        // and post-write access semantics without rediscovering the bucket.
        let bucket = super::table::Bucket::Short(i);
        self.guard.touch(key);
        self.guard.value_mut(bucket).copy_from_slice(value);
        if let Some(word) = word {
            self.guard.finish_access_at(bucket, word, true);
        }
    }
    pub(super) fn patch(
        mut self,
        store: &super::ByteStore,
        key: &[u8],
        bucket: super::table::Bucket,
        patch: &crate::BytePatch,
    ) {
        store.apply_patch(&mut self.guard, key, bucket, patch);
    }
}

impl super::ByteStore {
    // Native admission is specialized at compile time. Recheck Search under
    // the original source guard before any observation or expiry scheduling.
    #[inline]
    pub(super) fn store_bytes_if<const NATIVE: bool>(
        &self,
        key: &[u8],
        val: &[u8],
        at: Option<std::time::Instant>,
    ) -> bool {
        let (h, id) = self.write_route(key);
        let s = &self.shards[id];
        let mut pending = s.table.prepare();
        let observed = pending.needs_write_observation();
        if NATIVE {
            #[cfg(feature = "search")]
            {
                if self.search.generation() != 0 {
                    return false;
                }
                if observed {
                    self.put_observed((h, pending), key, val);
                    return true;
                }
            }
            #[cfg(not(feature = "search"))]
            if self.opaque_search_catalog() {
                return false;
            }
            if crate::native::has_subexpiry(val) {
                self.note_subexpiry(key)
            }
        }
        // Metadata and subscribers retain their normal notification ordering.
        // A successful reuse changes at most the payload length. On a miss or
        // promotion, pass the original lookup to the accounting guard.
        let found = if !observed && !Self::search_metadata_key(key) {
            match pending.guard.overwrite_in_place(h, key, val, at) {
                Ok(prev) => {
                    self.note(s, key, at);
                    if prev != val.len() {
                        Totals::delta(&pending.totals.payload, prev, val.len());
                    }
                    return true;
                }
                Err(bucket) => Some(bucket),
            }
        } else {
            None
        };
        let mut t = pending.track();
        let retired = match found {
            Some(bucket) => t.put(&self.hash, h, bucket, key, val, at),
            None => t.upsert(&self.hash, h, key, val, at),
        };
        self.note_search_catalog(key, Some(val));
        self.note(s, key, at);
        drop(t);
        drop(retired);
        true
    }
}
pub(crate) struct TableWrite<'a> {
    guard: RwLockWriteGuard<'a, Table>,
    totals: &'a Totals,
    before: MemoryUsage,
}
impl Deref for TableWrite<'_> {
    type Target = Table;
    fn deref(&self) -> &Table {
        &self.guard
    }
}
impl DerefMut for TableWrite<'_> {
    fn deref_mut(&mut self) -> &mut Table {
        &mut self.guard
    }
}
impl Drop for TableWrite<'_> {
    fn drop(&mut self) {
        self.totals.publish(self.before, self.guard.memory_usage());
    }
}
pub(super) struct TableEdit<'a> {
    table: &'a mut Table,
    totals: &'a Totals,
    before: MemoryUsage,
}
impl Deref for TableEdit<'_> {
    type Target = Table;
    fn deref(&self) -> &Table {
        self.table
    }
}
impl DerefMut for TableEdit<'_> {
    fn deref_mut(&mut self) -> &mut Table {
        self.table
    }
}
impl Drop for TableEdit<'_> {
    fn drop(&mut self) {
        self.totals.publish(self.before, self.table.memory_usage());
    }
}
