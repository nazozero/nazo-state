//! Exact owned allocation accounting, updated at the table publication boundary.
use super::Table;
use parking_lot::{RwLock, RwLockReadGuard, RwLockUpgradableReadGuard, RwLockWriteGuard};
use std::{
    ops::{Deref, DerefMut},
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryUsage {
    pub allocated_bytes: usize,
    pub payload_bytes: usize,
    pub keys: usize,
    pub peak_bytes: usize,
}
#[repr(C)]
#[derive(Default)]
pub(super) struct Totals {
    // Overflow and changes made while an overlapping reader retries.
    payload: AtomicUsize,
    collecting: AtomicUsize,
    // Signed correction modulo usize: removals and overlapping/spilled additions.
    keys: AtomicUsize,
    peak: AtomicUsize,
    // Keep the allocation RMW away from the reader announcement on 64 B lines.
    _pad: [usize; 5],
    allocated: AtomicUsize,
}
impl Totals {
    pub(super) fn add_base(&self, bytes: usize) {
        let current = self
            .allocated
            .fetch_add(bytes, Ordering::Relaxed)
            .saturating_add(bytes);
        self.peak.fetch_max(current, Ordering::Relaxed);
    }
    // Growth is the live high-water mark until the next decrease.
    // Save the exact pre-decrease value BEFORE publishing the decrease.
    // On a race retry against the new total. No peaked value is invented:
    // even a failed CAS observed an actual global allocation.
    fn shrink(&self, bytes: usize) {
        let mut current = self.allocated.load(Ordering::Relaxed);
        loop {
            if current > self.peak.load(Ordering::Relaxed) {
                self.peak.fetch_max(current, Ordering::Relaxed);
            }
            match self.allocated.compare_exchange_weak(
                current,
                current - bytes,
                Ordering::Release,
                Ordering::Relaxed,
            ) {
                Ok(_) => return,
                Err(observed) => current = observed,
            }
        }
    }
    pub(super) fn allocated(&self) -> usize {
        self.allocated.load(Ordering::Acquire)
    }
    // Equal sums in both directions imply that no cell moved between
    // passes. Comparing only their difference would miss cancelling writes.
    // Each sum contains at most 65,536 non-wrapping usize counters.
    fn collect(shards: &[super::Shard]) -> (u128, u128, u64, u64) {
        let (mut added, mut removed) = (0, 0);
        let (mut plus, mut minus) = (0, 0);
        for s in shards {
            let a = &s.table.totals;
            added += a.inserted.load(Ordering::Acquire) as u64;
            removed += a.removed.load(Ordering::Acquire) as u64;
            plus += a.plus.load(Ordering::Acquire) as u128;
            minus += a.minus.load(Ordering::Acquire) as u128;
        }
        (plus, minus, added, removed)
    }
    fn counts(&self, shards: &[super::Shard]) -> (usize, usize) {
        let mut before = Self::collect(shards);
        let mut announced = false;
        loop {
            let common = self.payload.load(Ordering::SeqCst);
            let keys = self.keys.load(Ordering::SeqCst);
            let after = Self::collect(shards);
            if before == after {
                if announced {
                    self.collecting.fetch_sub(1, Ordering::SeqCst);
                }
                return (
                    common
                        .wrapping_add(after.0 as usize)
                        .wrapping_sub(after.1 as usize),
                    keys.wrapping_add(after.2 as usize)
                        .wrapping_sub(after.3 as usize),
                );
            }
            if !announced {
                // Divert new changes to the shared word only on overlap.
                // At most one writer per shard can still finish locally.
                // Never wait for a lock held by a callback reading its usage.
                self.collecting.fetch_add(1, Ordering::SeqCst);
                announced = true;
            }
            before = after;
        }
    }
    pub(super) fn read(&self, shards: &[super::Shard]) -> MemoryUsage {
        let allocated_bytes = self.allocated();
        let (payload_bytes, keys) = self.counts(shards);
        let peak_bytes = self.peak.load(Ordering::Relaxed).max(allocated_bytes);
        MemoryUsage {
            allocated_bytes,
            payload_bytes,
            keys,
            peak_bytes,
        }
    }
}

#[repr(C)]
pub(crate) struct TableLock {
    totals: Account,
    inner: RwLock<Table>,
}
// The current writer is unique under TableLock, including exclusive
// access through &mut. A reader never needs to take the table lock.
struct Account {
    all: Arc<Totals>,
    plus: AtomicUsize,
    minus: AtomicUsize,
    inserted: AtomicU32,
    removed: AtomicU32,
}
impl Account {
    // The shard writer owns this monotone contribution. It is collected
    // alongside the existing payload counters, never while taking a lock.
    fn change_keys<const ADD: bool>(&self, n: usize) {
        let dst = if ADD { &self.inserted } else { &self.removed };
        let current = dst.load(Ordering::Relaxed);
        if n <= (u32::MAX - current) as usize && self.all.collecting.load(Ordering::SeqCst) == 0 {
            dst.store(current + n as u32, Ordering::Release);
        } else {
            self.all
                .keys
                .fetch_add(if ADD { n } else { n.wrapping_neg() }, Ordering::SeqCst);
        }
    }
    fn resize(&self, before: usize, after: usize) {
        let dst = if after > before {
            &self.plus
        } else {
            &self.minus
        };
        if let Some(next) = dst
            .load(Ordering::Relaxed)
            .checked_add(after.abs_diff(before))
            && self.all.collecting.load(Ordering::SeqCst) == 0
        {
            dst.store(next, Ordering::Release);
        } else {
            self.all
                .payload
                .fetch_add(after.wrapping_sub(before), Ordering::SeqCst);
        }
    }
    fn publish(&self, before: MemoryUsage, after: MemoryUsage) {
        if after.allocated_bytes > before.allocated_bytes {
            self.all.allocated.fetch_add(
                after.allocated_bytes - before.allocated_bytes,
                Ordering::Relaxed,
            );
        } else if after.allocated_bytes < before.allocated_bytes {
            self.all
                .shrink(before.allocated_bytes - after.allocated_bytes);
        }
        if before.payload_bytes != after.payload_bytes {
            self.resize(before.payload_bytes, after.payload_bytes);
        }
        if after.keys > before.keys {
            self.change_keys::<true>(after.keys - before.keys);
        } else if after.keys < before.keys {
            self.change_keys::<false>(before.keys - after.keys);
        }
    }
}
impl TableLock {
    pub(super) fn new(totals: Arc<Totals>) -> Self {
        Self {
            inner: RwLock::new(Table::default()),
            totals: Account {
                all: totals,
                plus: AtomicUsize::new(0),
                minus: AtomicUsize::new(0),
                inserted: AtomicU32::new(0),
                removed: AtomicU32::new(0),
            },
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
    totals: &'a Account,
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
    // Only update_heap has mutable access. Retain drop accounting across
    // notification, the sealed replacement and the catalog publication.
    pub(super) fn replace_heap(
        self,
        i: usize,
        key: &[u8],
        protected: bool,
        expires_at: Option<std::time::Instant>,
        replace: impl FnOnce(&mut super::table::Heap) -> Option<Vec<u8>>,
        finish: impl FnOnce(&Table, Option<std::time::Instant>),
    ) -> Option<Vec<u8>> {
        let mut row = TableWrite::<true> {
            before: self.guard.heap_values(),
            guard: self.guard,
            totals: self.totals,
        };
        let (at, retired) = row
            .guard
            .update_heap(i, key, protected, expires_at, replace);
        finish(&row.guard, at);
        retired
    }
    // Removing an undated compact owner does not resize the table or
    // release expiry storage. Only the row contributes to the delta.
    pub(super) fn remove_compact(mut self, i: usize, key: &[u8]) {
        self.guard.touch(key);
        let (allocated_bytes, payload_bytes) = self.guard.remove_permanent(i);
        self.totals.publish(
            MemoryUsage {
                allocated_bytes,
                payload_bytes,
                keys: 1,
                peak_bytes: 0,
            },
            MemoryUsage::default(),
        );
    }
    pub(super) fn replace_compact(
        mut self,
        i: usize,
        key: &[u8],
        value: &[u8],
        old: usize,
        word: Option<u32>,
    ) {
        // A stable owner can't move. Keep the same pre-write notification
        // and post-write access semantics without rediscovering the bucket.
        let bucket = super::table::Bucket::Short(i);
        self.guard.touch(key);
        if value.len() == old {
            self.guard.value_mut(bucket).copy_from_slice(value);
        } else {
            self.guard.resize_compact(i, old, value);
            self.totals.resize(old, value.len());
        }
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
                        pending.totals.resize(prev, val.len());
                    }
                    return true;
                }
                Err(bucket) => Some(bucket),
            }
        } else {
            None
        };
        self.install_bytes((h, pending), found, key, val, at);
        true
    }

    // Reusing an owner above needs neither a full accounting guard nor
    // the retirement frame. Keep the original lock and lookup on fallback.
    #[inline(never)]
    fn install_bytes(
        &self,
        (h, mut pending): (u64, Prepared<'_>),
        found: Option<Option<super::table::Bucket>>,
        key: &[u8],
        val: &[u8],
        at: Option<std::time::Instant>,
    ) {
        // The original exclusive lookup proved vacancy with no observers
        // or catalog metadata. Owner bytes are the only possible allocation.
        if matches!(found, Some(None))
            && at.is_none()
            && let Some(bytes) = pending.guard.insert_resident(&self.hash, h, key, val)
        {
            if bytes != 0 {
                pending
                    .totals
                    .all
                    .allocated
                    .fetch_add(bytes, Ordering::Relaxed);
            }
            pending.totals.resize(0, key.len() + val.len());
            pending.totals.change_keys::<true>(1);
            return;
        }
        self.install_tracked((h, pending), found, key, val, at);
    }

    #[inline(never)]
    fn install_tracked(
        &self,
        (h, pending): (u64, Prepared<'_>),
        found: Option<Option<super::table::Bucket>>,
        key: &[u8],
        val: &[u8],
        at: Option<std::time::Instant>,
    ) {
        let s = &self.shards[self.shard_id(h)];
        let mut t = pending.track();
        let retired = match found {
            Some(bucket) => t.put(&self.hash, h, bucket, key, val, at),
            None => t.upsert(&self.hash, h, key, val, at),
        };
        self.note_search_catalog(key, Some(val));
        self.note(s, key, at);
        drop(t);
        drop(retired);
    }
}
pub(crate) struct TableWrite<'a, const HEAP_ONLY: bool = false> {
    guard: RwLockWriteGuard<'a, Table>,
    totals: &'a Account,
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
impl<const HEAP_ONLY: bool> Drop for TableWrite<'_, HEAP_ONLY> {
    fn drop(&mut self) {
        let now = if HEAP_ONLY {
            self.guard.heap_values()
        } else {
            self.guard.memory_usage()
        };
        self.totals.publish(self.before, now);
    }
}
pub(super) struct TableEdit<'a> {
    table: &'a mut Table,
    totals: &'a Account,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ByteStore, Change, MemoryIntrospection};

    #[test]
    fn peak_retains_unqueried_growth_and_key_corrections_wrap() {
        let db = ByteStore::new(1);
        let totals = &db.totals;
        let a = &db.shards[0].table.totals;
        a.inserted.store(u32::MAX - 1, Ordering::Relaxed);
        a.removed.store(u32::MAX - 1, Ordering::Relaxed);
        for i in 0u32..256 {
            db.set(&i.to_le_bytes(), &[9; 64]);
        }
        assert_eq!(a.inserted.load(Ordering::Relaxed), u32::MAX);
        let top = db.memory_allocated().unwrap();
        for i in 0u32..256 {
            assert_eq!(db.take(&i.to_le_bytes()).unwrap(), [9; 64]);
        }
        let usage = db.memory_usage();
        assert_eq!((usage.keys, usage.payload_bytes), (0, 0));
        assert!(usage.allocated_bytes < top);
        assert_eq!(usage.peak_bytes, top);
        totals.collecting.store(1, Ordering::SeqCst);
        db.set(b"key", b"");
        assert_eq!(db.memory_usage().keys, 1);
        totals.collecting.store(0, Ordering::SeqCst);
    }

    #[test]
    fn payload_counts_both_directions_and_allows_queries_inside_a_writer() {
        let db = ByteStore::new(2);
        let start = Totals::collect(&db.shards);
        db.set(b"k", &[1; 64]);
        db.update_borrowed(b"k", |_| {
            let view = db.memory_usage();
            assert_eq!(view.payload_bytes, 65);
            assert_eq!(db.memory_allocated().unwrap(), view.allocated_bytes);
            (Change::Keep, ())
        })
        .unwrap();
        assert_eq!(db.take(b"k").unwrap(), [1; 64]);
        assert_eq!(
            Totals::collect(&db.shards),
            (start.0 + 65, start.1 + 65, start.2 + 1, start.3 + 1)
        );
        assert_eq!(db.memory_usage().payload_bytes, 0);
    }

    #[test]
    fn payload_spills_during_collection_and_at_the_counter_limit() {
        let db = ByteStore::new(1);
        db.set(b"k", &[0; 64]);
        let a = &db.shards[0].table.totals;
        let totals = &db.totals;
        let start = Totals::collect(&db.shards);
        totals.collecting.store(1, Ordering::SeqCst);
        db.set(b"k", &[1; 65]);
        assert_eq!(Totals::collect(&db.shards), start);
        assert_eq!(db.memory_usage().payload_bytes, 66);
        totals.collecting.store(0, Ordering::SeqCst);
        db.take(b"k").unwrap();
        assert_eq!(db.memory_usage().payload_bytes, 0);
        // Valid quiescent history, modulo the word size. Neither direction may wrap.
        {
            let _guard = db.shards[0].table.prepare();
            a.plus.store(usize::MAX, Ordering::Relaxed);
            a.minus.store(usize::MAX, Ordering::Relaxed);
            totals.payload.store(0, Ordering::SeqCst);
        }
        for n in [64, 65, 64, 2, 8192, 17] {
            db.set(b"k", &vec![1; n]);
            assert_eq!(db.memory_usage().payload_bytes, n + 1);
        }
        db.take(b"k").unwrap();
        assert_eq!(db.memory_usage().payload_bytes, 0);
        assert_eq!(a.plus.load(Ordering::Relaxed), usize::MAX);
        assert_eq!(a.minus.load(Ordering::Relaxed), usize::MAX);
    }
}
