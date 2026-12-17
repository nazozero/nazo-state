//! Publish local deltas under the table guard. Aggregate only on observation.
use super::Table;
#[cfg(feature = "persistence")]
use parking_lot::RwLockUpgradableReadGuard;
use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};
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
    /// Largest allocation sampled by memory_usage, including this call.
    /// A spike between observations need not be represented.
    pub peak_bytes: usize,
}
#[derive(Default)]
pub(super) struct Totals {
    // Base ownership plus signed corrections for concurrent observations or overflow.
    allocated: AtomicUsize,
    payload: AtomicUsize,
    keys: AtomicUsize,
    collecting: AtomicUsize,
    peak: AtomicUsize,
    // Zero unless admission needs a constant-time allocation check. A store
    // always owns at least its base, so an enabled total cannot reach zero.
    admission: AtomicUsize,
    resident: AtomicUsize,
}

impl Totals {
    pub(in crate::byte_memory) fn resident_delta(&self, delta: usize) {
        self.resident.fetch_add(delta, Ordering::SeqCst);
    }
    pub(super) fn add_base(&self, bytes: usize) {
        self.allocated.store(bytes, Ordering::Relaxed);
        self.peak.store(bytes, Ordering::Relaxed);
    }
    pub(super) fn allocated(&self, shards: &[super::Shard]) -> usize {
        match self.admission.load(Ordering::Acquire) {
            0 => self.counts(shards).0,
            bytes => bytes,
        }
        .wrapping_add(self.resident.load(Ordering::SeqCst))
    }
    pub(super) fn track_limit(&self, shards: &[super::Shard], enabled: bool) {
        if enabled == (self.admission.load(Ordering::Relaxed) != 0) {
            return;
        }
        // Configuration only. Exclude all publishers in the normal shard order
        // across the handoff, including writers already inside a transaction.
        let _guards: Vec<_> = shards.iter().map(|s| s.table.inner.write()).collect();
        let current = if enabled { self.counts(shards).0 } else { 0 };
        self.admission.store(current, Ordering::Release);
    }
    // Shard stamps only advance. Equal sums across the two passes prove that
    // every shard stayed at its observed version between its two reads.
    fn sample(&self, shards: &[super::Shard]) -> Option<(usize, usize, usize)> {
        let mut start = 0u128;
        for s in shards {
            let stamp = s.table.totals.stamp.load(Ordering::Acquire);
            if stamp & 1 != 0 {
                return None;
            }
            start += stamp as u128;
        }
        let mut allocated = self.allocated.load(Ordering::SeqCst);
        let mut payload = self.payload.load(Ordering::SeqCst);
        let mut keys = self.keys.load(Ordering::SeqCst);
        let mut end = 0u128;
        for s in shards {
            let a = &s.table.totals;
            allocated = allocated.wrapping_add(a.allocated.load(Ordering::Acquire));
            payload = payload.wrapping_add(a.payload.load(Ordering::Acquire));
            keys = keys.wrapping_add(a.keys.load(Ordering::Acquire));
            end += a.stamp.load(Ordering::Acquire) as u128;
        }
        (start == end).then_some((allocated, payload, keys))
    }
    fn counts(&self, shards: &[super::Shard]) -> (usize, usize, usize) {
        if let Some(result) = self.sample(shards) {
            return result;
        }
        // Only overlapping queries divert new publications. No table lock
        // is acquired: a user callback may itself be holding a write guard.
        self.collecting.fetch_add(1, Ordering::SeqCst);
        loop {
            if let Some(result) = self.sample(shards) {
                self.collecting.fetch_sub(1, Ordering::SeqCst);
                return result;
            }
            std::hint::spin_loop();
        }
    }
    pub(super) fn read(&self, shards: &[super::Shard]) -> MemoryUsage {
        let (allocated_bytes, payload_bytes, keys) = self.counts(shards);
        let allocated_bytes = allocated_bytes.wrapping_add(self.resident.load(Ordering::SeqCst));
        let peak_bytes = self
            .peak
            .fetch_max(allocated_bytes, Ordering::Relaxed)
            .max(allocated_bytes);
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
    stamp: AtomicUsize,
    allocated: AtomicUsize,
    payload: AtomicUsize,
    keys: AtomicUsize,
}
impl Account {
    // Local and shared contributions are signed deltas modulo usize. Their
    // sum is the actual current ownership, including changes during sampling.
    #[inline]
    fn change(&self, allocated: usize, payload: usize, keys: usize) {
        let stamp = self.stamp.load(Ordering::Relaxed);
        if stamp == usize::MAX - 1 || self.all.collecting.load(Ordering::SeqCst) != 0 {
            self.spill(allocated, payload, keys);
        } else {
            // Single writer. No calls out, allocation or fallible arithmetic
            // with an odd stamp. Reading a changed field acquires the odd
            // stamp too, so an overlapping sample cannot accept a torn update.
            self.stamp.store(stamp + 1, Ordering::Relaxed);
            let add = |field: &AtomicUsize, delta: usize| {
                if delta != 0 {
                    field.store(
                        field.load(Ordering::Relaxed).wrapping_add(delta),
                        Ordering::Release,
                    );
                }
            };
            add(&self.allocated, allocated);
            add(&self.payload, payload);
            add(&self.keys, keys);
            self.stamp.store(stamp + 2, Ordering::Release);
        }
        if allocated != 0 && self.all.admission.load(Ordering::Relaxed) != 0 {
            self.all.admission.fetch_add(allocated, Ordering::Release);
        }
    }
    #[cold]
    fn spill(&self, allocated: usize, payload: usize, keys: usize) {
        if allocated != 0 {
            self.all.allocated.fetch_add(allocated, Ordering::SeqCst);
        }
        if payload != 0 {
            self.all.payload.fetch_add(payload, Ordering::SeqCst);
        }
        if keys != 0 {
            self.all.keys.fetch_add(keys, Ordering::SeqCst);
        }
    }
    // A resident exchange keeps the bucket and key. Both physical banks
    // report only a changed footprint, at the point where it is known.
    #[inline(never)]
    fn exchange(&self, old: super::table::Footprint, new: super::table::Footprint) {
        self.change(
            new.allocated.wrapping_sub(old.allocated),
            new.payload.wrapping_sub(old.payload),
            0,
        );
    }
    fn resize(&self, before: usize, after: usize) {
        self.change(0, after.wrapping_sub(before), 0);
    }
    #[inline]
    fn removed_row(&self, allocated_bytes: usize, payload_bytes: usize) {
        self.change(
            allocated_bytes.wrapping_neg(),
            payload_bytes.wrapping_neg(),
            usize::MAX,
        );
    }
    #[inline(never)]
    fn publish(&self, before: MemoryUsage, after: MemoryUsage) {
        let allocated = after.allocated_bytes.wrapping_sub(before.allocated_bytes);
        let payload = after.payload_bytes.wrapping_sub(before.payload_bytes);
        let keys = after.keys.wrapping_sub(before.keys);
        if allocated | payload | keys != 0 {
            self.change(allocated, payload, keys);
        }
    }
}
impl TableLock {
    pub(super) fn new(totals: Arc<Totals>) -> Self {
        Self {
            inner: RwLock::new(Table::default()),
            totals: Account {
                all: totals,
                stamp: AtomicUsize::new(0),
                allocated: AtomicUsize::new(0),
                payload: AtomicUsize::new(0),
                keys: AtomicUsize::new(0),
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
    #[cfg(all(test, feature = "persistence"))]
    pub(crate) fn try_upgradable_read(&self) -> Option<RwLockUpgradableReadGuard<'_, Table>> {
        self.inner.try_upgradable_read()
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn upgradable_read(&self) -> RwLockUpgradableReadGuard<'_, Table> {
        self.inner.upgradable_read()
    }
    #[cfg(feature = "persistence")]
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
    #[cfg(feature = "persistence")]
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
    #[inline(always)]
    pub(super) fn take<const RETURN: bool>(
        &mut self,
        h: u64,
        key: &[u8],
    ) -> (
        Option<super::table::RetiredPayload>,
        Option<super::table::RetiredPayload>,
    ) {
        self.guard.take::<RETURN>(h, key, |charge| {
            self.totals.removed_row(charge.allocated, charge.payload)
        })
    }
    pub(super) fn exchange_resident<const RETURN_OLD: bool>(
        &mut self,
        h: u64,
        key: &[u8],
        value: &[u8],
    ) -> Option<Option<Vec<u8>>> {
        if self.guard.needs_external_observation()
            || !self.guard.plain_short(key)
            || super::ByteStore::search_metadata_key(key)
        {
            return None;
        }
        self.swap_compact::<RETURN_OLD>(h, key, value)
    }
    fn swap_compact<const RETURN_OLD: bool>(
        &mut self,
        h: u64,
        key: &[u8],
        value: &[u8],
    ) -> Option<Option<Vec<u8>>> {
        self.guard
            .exchange_resident::<RETURN_OLD>(h, key, value, |old, new| {
                self.totals.exchange(old, new)
            })
    }
    pub(super) fn insert_resident(
        &mut self,
        hash: &super::RandomState,
        h: u64,
        key: &[u8],
        val: &[u8],
        at: Option<std::time::Instant>,
    ) -> bool {
        let Some(bytes) = self.guard.insert_resident(hash, h, key, val, at) else {
            return false;
        };
        self.totals.change(bytes, key.len() + val.len(), 1);
        true
    }
    // Only the compact deadline directory can resize during an expiry edit.
    // Row owners, payload, table capacity and key count cannot change.
    fn settle_deadline(&self, before: usize) {
        let after = self.guard.deadline_bytes();
        if after != before {
            self.totals.change(after.wrapping_sub(before), 0, 0);
        }
    }
    pub(super) fn update_deadline(
        &mut self,
        bucket: super::table::Bucket,
        key: &[u8],
        at: Option<std::time::Instant>,
    ) {
        self.guard.touch(key);
        let before =
            matches!(bucket, super::table::Bucket::Short(_)).then(|| self.guard.deadline_bytes());
        self.guard.set_deadline(bucket, at);
        if let Some(before) = before {
            self.settle_deadline(before);
        }
    }
    pub(super) fn expire_if(
        mut self,
        h: u64,
        key: &[u8],
        at: Option<std::time::Instant>,
        accept: impl FnOnce(Option<std::time::Instant>) -> bool,
        notify: impl FnOnce(),
    ) -> bool {
        let before = self.guard.deadline_bytes();
        if !self.guard.expire_if(h, key, at, accept) {
            return false;
        }
        self.settle_deadline(before);
        self.guard.touch(key);
        notify();
        true
    }
    pub(super) fn track(self) -> TableWrite<'a> {
        TableWrite {
            guard: self.guard,
            totals: self.totals,
            before: None,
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
        replace: impl FnOnce(&mut super::table::Heap) -> Option<super::table::RetiredPayload>,
        finish: impl FnOnce(&Table, Option<std::time::Instant>),
    ) -> Option<super::table::RetiredPayload> {
        let mut row = TableWrite::<true> {
            before: Some(self.guard.heap_values()),
            guard: self.guard,
            totals: self.totals,
        };
        let (at, retired) = row
            .guard
            .update_heap(i, key, protected, expires_at, replace);
        finish(&row.guard, at);
        retired
    }
    pub(super) fn take_checked<E>(
        mut self,
        h: u64,
        key: &[u8],
        validate: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<Option<Vec<u8>>, E> {
        let Some((value, charge)) = self.guard.take_checked(h, key, validate)? else {
            return Ok(None);
        };
        self.totals.removed_row(charge.allocated, charge.payload);
        drop(self);
        Ok(Some(value.detached(key.len())))
    }

    // Removing an undated compact owner does not resize the table or
    // release expiry storage. Only the row contributes to the delta.
    pub(super) fn remove_compact(mut self, i: usize, key: &[u8]) {
        self.guard.touch(key);
        let (allocated_bytes, payload_bytes) = self.guard.remove_permanent(i);
        self.totals.removed_row(allocated_bytes, payload_bytes);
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
    #[inline(always)]
    pub(super) fn exchange_equal(
        mut self,
        store: &super::ByteStore,
        key: &[u8],
        i: usize,
        value: &mut Vec<u8>,
    ) {
        self.guard.exchange_equal(i, value);
        store.finish_patch(&mut self.guard, key, super::table::Bucket::Heap(i));
    }
    pub(super) fn patch(
        mut self,
        store: &super::ByteStore,
        key: &[u8],
        bucket: super::table::Bucket,
        patch: &crate::BytePatch,
    ) -> Option<super::table::RetiredPayload> {
        if self.guard.resident(bucket).is_some() {
            return store.apply_patch(&mut self.track(), key, bucket, patch);
        }
        store.apply_patch(&mut self.guard, key, bucket, patch)
    }
}

impl super::ByteStore {
    // Large payloads arrive owned, copied before locking. A small write can
    // still be borrowed, so a vacant compact row needs no temporary owner.
    #[inline]
    pub(super) fn exchange_tracked(
        &self,
        mut pending: Prepared<'_>,
        h: u64,
        key: &[u8],
        value: std::borrow::Cow<'_, [u8]>,
    ) -> (Option<super::table::RetiredPayload>, bool) {
        use std::borrow::Cow;
        if key.len() > super::table::SHORT_KEY
            || pending.needs_external_observation()
            || Self::search_metadata_key(key)
        {
            return self.exchange_observed(pending, h, key, value);
        }
        if !pending.heap_only() {
            if let Cow::Borrowed(v) = value
                && let Some(old) = pending.swap_compact::<true>(h, key, v)
            {
                return (old.map(super::table::Payload::Raw), true);
            }
            return self.exchange_observed(pending, h, key, value);
        }

        // A resident heap owner needs neither a compact lookup nor the
        // full-table accounting guard. Only its two byte totals can change.
        match pending
            .guard
            .swap_resident_heap(h, key, value, |old, new| pending.totals.exchange(old, new))
        {
            Ok(old) => old,
            Err(v) => {
                self.insert_vacant(pending, h, key, v);
                (None, false)
            }
        }
    }

    #[inline(never)]
    fn insert_vacant(
        &self,
        pending: Prepared<'_>,
        h: u64,
        key: &[u8],
        value: std::borrow::Cow<'_, [u8]>,
    ) {
        use std::borrow::Cow;
        match value {
            Cow::Borrowed(v) => self.install_bytes((h, pending), Some(None), key, v, None),
            Cow::Owned(v) => {
                pending.track().put_owned(&self.hash, h, None, key, v, None);
            }
        }
    }

    #[inline(never)]
    fn exchange_observed(
        &self,
        pending: Prepared<'_>,
        h: u64,
        key: &[u8],
        value: std::borrow::Cow<'_, [u8]>,
    ) -> (Option<super::table::RetiredPayload>, bool) {
        use std::borrow::Cow;
        let mut table = pending.track();
        let old = match value {
            Cow::Borrowed(v) => table.exchange(&self.hash, h, key, v),
            Cow::Owned(v) => table.exchange_heap(&self.hash, h, key, v),
        };
        self.note_search_post_image(&table, h, key);
        old
    }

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
        let observed = pending.needs_external_observation();
        if NATIVE {
            #[cfg(feature = "search")]
            {
                if self.search.generation() != 0 {
                    return false;
                }
                if observed {
                    self.put_observed((h, pending), key, val, at);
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
            let check_expiry = NATIVE && self.expiry_pause_armed();
            match pending
                .guard
                .overwrite_in_place(h, key, val, at, check_expiry)
            {
                Ok((prev, expired)) => {
                    if NATIVE && expired {
                        let _ = self.lazy_expiry_enabled();
                    }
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
        if matches!(found, Some(None)) && pending.insert_resident(&self.hash, h, key, val, at) {
            if at.is_some() {
                self.note(&self.shards[self.shard_id(h)], key, at);
            }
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
            Some(bucket) => {
                if let Some(pos) = bucket
                    && t.has_access()
                {
                    let _ = t.entry(pos, std::time::Instant::now);
                }
                t.put(&self.hash, h, bucket, key, val, at)
            }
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
    // Read-only inspection and fixed-size edits leave this empty. The first
    // structural edit arms drop accounting for the rest of the guard.
    before: Option<MemoryUsage>,
}
impl TableWrite<'_> {
    #[inline(always)]
    pub(super) fn replace_fixed(&mut self, bucket: super::table::Bucket, key: &[u8], value: &[u8]) {
        if self.guard.needs_write_observation() {
            self.guard.touch(key);
            self.guard.modified(bucket);
        }
        self.guard.value_mut(bucket).copy_from_slice(value);
    }
    // Reuse the same owner and bucket as a single SET. Once a structural
    // edit has armed the guard, its final snapshot includes later resizes.
    pub(super) fn replace_bytes(
        &mut self,
        hash: &super::RandomState,
        h: u64,
        key: &[u8],
        v: &[u8],
    ) -> Option<super::table::RetiredPayload> {
        if self.guard.needs_external_observation() {
            return self.upsert(hash, h, key, v, None);
        }
        match self.guard.overwrite_in_place(h, key, v, None, false) {
            Ok((old, _)) => {
                if old != v.len() && self.before.is_none() {
                    self.totals.resize(old, v.len());
                }
                None
            }
            Err(pos) => self.put(hash, h, pos, key, v, None),
        }
    }
}
impl Deref for TableWrite<'_> {
    type Target = Table;
    fn deref(&self) -> &Table {
        &self.guard
    }
}
impl DerefMut for TableWrite<'_> {
    fn deref_mut(&mut self) -> &mut Table {
        self.before.get_or_insert_with(|| self.guard.memory_usage());
        &mut self.guard
    }
}
impl<const HEAP_ONLY: bool> Drop for TableWrite<'_, HEAP_ONLY> {
    #[inline]
    fn drop(&mut self) {
        let Some(before) = self.before else {
            return;
        };
        let now = if HEAP_ONLY {
            self.guard.heap_values()
        } else {
            self.guard.memory_usage()
        };
        self.totals.publish(before, now);
    }
}
#[cfg(feature = "persistence")]
pub(super) struct TableEdit<'a> {
    table: &'a mut Table,
    totals: &'a Account,
    before: MemoryUsage,
}
#[cfg(feature = "persistence")]
impl Deref for TableEdit<'_> {
    type Target = Table;
    fn deref(&self) -> &Table {
        self.table
    }
}
#[cfg(feature = "persistence")]
impl DerefMut for TableEdit<'_> {
    fn deref_mut(&mut self) -> &mut Table {
        self.table
    }
}
#[cfg(feature = "persistence")]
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
    fn peak_samples_usage_without_charging_unseen_spikes() {
        let db = ByteStore::new(4);
        let initial = db.memory_usage();
        db.set(b"k", &[9; 8192]);
        let transient = db.memory_allocated().unwrap();
        drop(db.take(b"k"));
        let now = db.memory_usage();
        assert_eq!(now.peak_bytes, initial.peak_bytes.max(now.allocated_bytes));
        assert!(now.peak_bytes < transient);
        db.set(b"k", &[8; 4096]);
        let observed = db.memory_usage();
        drop(db.take(b"k"));
        assert_eq!(db.memory_usage().peak_bytes, observed.allocated_bytes);
    }

    #[test]
    fn writers_spill_during_observation_and_never_wrap_stamps() {
        let db = ByteStore::new(1);
        let a = &db.shards[0].table.totals;
        db.set(b"k", &[0; 64]);
        let stamp = a.stamp.load(Ordering::Relaxed);
        db.totals.collecting.store(1, Ordering::SeqCst);
        assert_eq!(db.take(b"k").unwrap(), [0; 64]);
        assert_eq!(db.memory_usage().payload_bytes, 0);
        assert_eq!(a.stamp.load(Ordering::Relaxed), stamp);
        db.totals.collecting.store(0, Ordering::SeqCst);
        a.stamp.store(usize::MAX - 3, Ordering::Relaxed);
        for n in [4096, 64, 8192, 2] {
            db.set(b"k", &vec![0; n]);
            let view = db.memory_usage();
            assert_eq!((view.keys, view.payload_bytes), (1, n + 1));
            assert_eq!(a.stamp.load(Ordering::Relaxed), usize::MAX - 1);
        }
        drop(db.take(b"k"));
        assert_eq!(db.memory_usage().keys, 0);
    }

    #[test]
    fn payload_counts_both_directions_and_allows_queries_inside_a_writer() {
        let db = ByteStore::new(2);
        db.set(b"k", &[1; 64]);
        db.update_borrowed(b"k", |_| {
            let view = db.memory_usage();
            assert_eq!(view.payload_bytes, 65);
            assert_eq!(db.memory_allocated().unwrap(), view.allocated_bytes);
            (Change::Keep, ())
        })
        .unwrap();
        assert_eq!(db.take(b"k").unwrap(), [1; 64]);
        assert_eq!(db.memory_usage().payload_bytes, 0);
    }

    #[test]
    fn mixed_owners_charge_only_committed_removals() {
        let db = ByteStore::new(1);
        db.set(b"wide", &[5; 64]);
        db.set(b"heap", &[8; 4096]);
        let before = db.memory_usage();
        let rejected = db.try_take(b"heap", |_| Err(()));
        assert_eq!(rejected, Err(()));
        assert_eq!(db.memory_usage(), before);
        let taken = db
            .try_take(b"heap", |v| {
                assert_eq!(v, &[8; 4096]);
                Ok::<_, ()>(())
            })
            .unwrap()
            .unwrap();
        let after = db.memory_usage();
        assert_eq!(
            before.allocated_bytes - after.allocated_bytes,
            taken.capacity()
        );
        assert_eq!(after.payload_bytes, 68);
        assert_eq!(after.keys, 1);
        assert_eq!(after.peak_bytes, before.peak_bytes);
        db.set(b"heap", &[9; 4096]);
        assert_eq!(
            db.try_take(b"wide", |_| Ok::<_, ()>(())).unwrap().unwrap(),
            [5; 64]
        );
        assert_eq!(db.memory_usage().payload_bytes, 4100);
        db.put(b"heap", &[9; 4096], Some(std::time::Instant::now()))
            .unwrap();
        assert_eq!(db.try_take(b"heap", |_| Err(())).unwrap(), None);
    }

    #[test]
    fn admission_switch_balances_concurrent_owners_and_callbacks() {
        let db = ByteStore::new(32);
        db.set(b"seed", &[4; 1024]);
        std::thread::scope(|scope| {
            let gate = std::sync::Arc::new(std::sync::Barrier::new(5));
            for worker in 0..4u8 {
                let (db, gate) = (&db, gate.clone());
                scope.spawn(move || {
                    gate.wait();
                    for i in 0..1024 {
                        db.set(&[worker], &[9; 4096]);
                        if i % 8 == 0 {
                            db.update_borrowed(&[worker], |_| {
                                assert!(db.memory_allocated().unwrap() >= 4096);
                                (Change::Keep, ())
                            })
                            .unwrap();
                        }
                        drop(db.take(&[worker]));
                    }
                });
            }
            gate.wait();
            for i in 0..128 {
                db.track_memory_limit(i % 2 == 0);
                assert!(db.memory_usage().allocated_bytes >= 1024);
            }
        });
        for enabled in [true, false, true] {
            db.track_memory_limit(enabled);
            for n in [64, 4096, 16, 8192, 1] {
                db.set(b"seed", &vec![9; n]);
                assert_eq!(
                    db.memory_allocated().unwrap(),
                    db.memory_usage().allocated_bytes
                );
            }
        }
    }
}
