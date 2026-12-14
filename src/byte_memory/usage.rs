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
    // Signed correction modulo usize for overlapping or saturated key counters.
    keys: AtomicUsize,
    peak: AtomicUsize,
    // Keep the allocation RMW away from the reader announcement on 64 B lines.
    _pad: [usize; 5],
    allocated: AtomicUsize,
    phase: parking_lot::Mutex<()>,
    lanes: [Lane; LANES],
}
// Growth lanes are monotone. A release lane may also spend bytes
// already released in that lane: the total cannot exceed the peak
// recorded when the phase opened. Only the low bits carry the balance.
// CLOSED accepts no CAS. A store owns less than half the address space.
const LANES: usize = 8;
const ACTIVE: usize = 1 << (usize::BITS - 1);
const CLOSED: usize = usize::MAX;
// Separate hot words without increasing the alignment of Arc<Totals>.
#[repr(C)]
struct Lane(AtomicUsize, [usize; 7]);
impl Default for Lane {
    fn default() -> Self {
        Self(AtomicUsize::new(CLOSED), [0; 7])
    }
}
// Hints only. Threads may share a lane or switch stores. The lane CAS,
// not the thread identity, orders publication against a concurrent fold.
thread_local! {
    static SLOT: usize = {
        static ID: AtomicUsize = AtomicUsize::new(0);
        ID.fetch_add(1, Ordering::Relaxed) % LANES
    };
    static GROW: std::cell::Cell<u8> = const {std::cell::Cell::new(0)};
    static FREE: std::cell::Cell<u8> = const {std::cell::Cell::new(0)};
}
impl Totals {
    pub(super) fn add_base(&self, bytes: usize) {
        self.allocated.store(bytes, Ordering::Relaxed);
        self.peak.store(bytes, Ordering::Relaxed);
    }
    fn remember(&self, value: usize) {
        if value > self.peak.load(Ordering::Relaxed) {
            self.peak.fetch_max(value, Ordering::Release);
        }
    }
    #[inline(never)]
    fn adjust<const ADD: bool>(&self, n: usize) {
        const LIMIT: u8 = 64;
        let lane = &self.lanes[SLOT.with(|x| *x)].0;
        let tag = if ADD { 0 } else { ACTIVE };
        loop {
            let v = lane.load(Ordering::Relaxed);
            if v != CLOSED {
                let next = if v & ACTIVE == tag {
                    v + n
                } else if ADD && v - ACTIVE >= n {
                    // A successful CAS spends only existing credit. A
                    // concurrent fold either includes it or forces retry.
                    v - n
                } else if ADD && self.cover(lane, v, n) {
                    return;
                } else {
                    self.close();
                    continue;
                };
                if lane
                    .compare_exchange_weak(v, next, Ordering::Release, Ordering::Relaxed)
                    .is_ok()
                {
                    return;
                }
                continue;
            }
            let count = if ADD {
                &GROW
            } else {
                GROW.set(0);
                &FREE
            };
            let next = count.get() + 1;
            if next == LIMIT {
                count.set(0);
                self.open(tag);
                continue;
            }
            count.set(next);
            if ADD {
                // Growth racing a phase change belongs after the buffered
                // deltas. Complete the fold before releasing the row guard.
                if self.allocated.fetch_add(n, Ordering::Relaxed) & ACTIVE != 0 {
                    self.close();
                }
                return;
            }
            let mut old = self.allocated.load(Ordering::Relaxed);
            while old & ACTIVE == 0 {
                self.remember(old);
                match self.allocated.compare_exchange_weak(
                    old,
                    old - n,
                    Ordering::Release,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => return,
                    Err(now) => old = now,
                }
            }
            self.close();
        }
    }
    // A release phase may raise its reference total as far as a
    // previously reached peak. Exclude folds while consuming the lane
    // balance and transferring just its shortfall to the reference.
    #[cold]
    fn cover(&self, lane: &AtomicUsize, observed: usize, bytes: usize) -> bool {
        let extra = bytes - (observed - ACTIVE);
        let _phase = self.phase.lock();
        if lane.load(Ordering::Relaxed) != observed {
            return false;
        }
        let bound = self.peak.load(Ordering::Relaxed);
        let mut total = self.allocated.load(Ordering::Relaxed) & !ACTIVE;
        if total + extra > bound {
            // Only on shortage, fold other release balances into the
            // reference until the pending growth fits under the peak.
            for other in &self.lanes {
                if std::ptr::eq(&other.0, lane) || other.0.load(Ordering::Relaxed) == ACTIVE {
                    continue;
                }
                let released = other.0.swap(ACTIVE, Ordering::AcqRel) - ACTIVE;
                total -= released;
                self.allocated.fetch_sub(released, Ordering::Relaxed);
                if total + extra <= bound {
                    break;
                }
            }
        }
        if total + extra > bound
            || lane
                .compare_exchange(observed, ACTIVE, Ordering::Release, Ordering::Relaxed)
                .is_err()
        {
            return false;
        }
        // A concurrent scalar addition is ordered after the fold.
        self.allocated.fetch_add(extra, Ordering::Relaxed);
        true
    }
    #[cold]
    fn open(&self, tag: usize) {
        let _phase = self.phase.lock();
        let value = self.allocated.fetch_or(ACTIVE, Ordering::AcqRel);
        if value & ACTIVE != 0 {
            return;
        }
        if tag != 0 {
            self.remember(value);
        }
        for lane in &self.lanes {
            lane.0.store(tag, Ordering::Release);
        }
    }
    #[cold]
    fn close(&self) -> usize {
        let _phase = self.phase.lock();
        let value = self.allocated.load(Ordering::Acquire);
        if value & ACTIVE == 0 {
            return value;
        }
        let mut result = value & !ACTIVE;
        for lane in &self.lanes {
            let delta = lane.0.swap(CLOSED, Ordering::AcqRel);
            if delta & ACTIVE != 0 {
                result -= delta & !ACTIVE;
            } else {
                result += delta;
            }
        }
        // Remove ACTIVE and apply only the signed lane delta in one RMW:
        // a concurrent scalar add must never be overwritten by the fold.
        let delta = result.wrapping_sub(value);
        self.allocated
            .fetch_add(delta, Ordering::AcqRel)
            .wrapping_add(delta)
    }
    pub(super) fn allocated(&self) -> usize {
        let value = self.allocated.load(Ordering::Acquire);
        if value & ACTIVE == 0 {
            value
        } else {
            self.close()
        }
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
    #[inline]
    fn change<const ADD: bool>(&self, bytes: usize, keys: usize) {
        let (payload, count) = if ADD {
            (&self.plus, &self.inserted)
        } else {
            (&self.minus, &self.removed)
        };
        let current = count.load(Ordering::Relaxed);
        if let Some(next) = payload.load(Ordering::Relaxed).checked_add(bytes)
            && keys <= (u32::MAX - current) as usize
            && self.all.collecting.load(Ordering::SeqCst) == 0
        {
            if bytes != 0 {
                payload.store(next, Ordering::Release);
            }
            if keys != 0 {
                count.store(current + keys as u32, Ordering::Release);
            }
        } else {
            if bytes != 0 {
                self.all.payload.fetch_add(
                    if ADD { bytes } else { bytes.wrapping_neg() },
                    Ordering::SeqCst,
                );
            }
            if keys != 0 {
                self.all.keys.fetch_add(
                    if ADD { keys } else { keys.wrapping_neg() },
                    Ordering::SeqCst,
                );
            }
        }
    }
    fn resize(&self, before: usize, after: usize) {
        if after > before {
            self.change::<true>(after - before, 0);
        } else {
            self.change::<false>(before - after, 0);
        }
    }
    #[inline]
    fn removed_row(&self, allocated_bytes: usize, payload_bytes: usize) {
        if allocated_bytes != 0 {
            self.all.adjust::<false>(allocated_bytes);
        }
        self.change::<false>(payload_bytes, 1);
    }
    fn publish(&self, before: MemoryUsage, after: MemoryUsage) {
        if after.allocated_bytes > before.allocated_bytes {
            self.all
                .adjust::<true>(after.allocated_bytes - before.allocated_bytes);
        } else if after.allocated_bytes < before.allocated_bytes {
            self.all
                .adjust::<false>(before.allocated_bytes - after.allocated_bytes);
        }
        if before.payload_bytes != after.payload_bytes {
            self.resize(before.payload_bytes, after.payload_bytes);
        }
        if after.keys > before.keys {
            self.change::<true>(0, after.keys - before.keys);
        } else if after.keys < before.keys {
            self.change::<false>(0, before.keys - after.keys);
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
    #[inline(always)]
    pub(super) fn take<const RETURN: bool>(
        &mut self,
        h: u64,
        key: &[u8],
    ) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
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
        if self.guard.needs_write_observation()
            || !self.guard.plain_short(key)
            || super::ByteStore::search_metadata_key(key)
        {
            return None;
        }
        let (result, old, new) = self.guard.exchange_resident::<RETURN_OLD>(h, key, value)?;
        let usage = |f: super::table::Footprint| MemoryUsage {
            allocated_bytes: f.allocated,
            payload_bytes: f.payload,
            ..Default::default()
        };
        if old != new {
            self.totals.publish(usage(old), usage(new));
        }
        Some(result)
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
        if bytes != 0 {
            self.totals.all.adjust::<true>(bytes);
        }
        self.totals.change::<true>(key.len() + val.len(), 1);
        true
    }
    // Only the compact deadline directory can resize during an expiry edit.
    // Row owners, payload, table capacity and key count cannot change.
    fn settle_deadline(&self, before: usize) {
        let after = self.guard.deadline_bytes();
        if after > before {
            self.totals.all.adjust::<true>(after - before);
        } else if after < before {
            self.totals.all.adjust::<false>(before - after);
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
        replace: impl FnOnce(&mut super::table::Heap) -> Option<Vec<u8>>,
        finish: impl FnOnce(&Table, Option<std::time::Instant>),
    ) -> Option<Vec<u8>> {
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
        Ok(Some(value))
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
    // Large payloads arrive owned, copied before locking. A small write can
    // still be borrowed, so a vacant compact row needs no temporary owner.
    pub(super) fn exchange_tracked(
        &self,
        mut pending: Prepared<'_>,
        h: u64,
        key: &[u8],
        value: std::borrow::Cow<'_, [u8]>,
    ) -> (Option<Vec<u8>>, bool) {
        use std::borrow::Cow;
        if key.len() <= super::table::SHORT_KEY
            && pending.heap_only()
            && !pending.needs_write_observation()
            && !Self::search_metadata_key(key)
        {
            let before = pending.heap_values();
            match pending.guard.swap_resident_heap(h, key, value) {
                Ok(old) => {
                    let after = pending.heap_values();
                    if before != after {
                        pending.totals.publish(before, after);
                    }
                    return old;
                }
                Err(Cow::Borrowed(v)) => self.install_bytes((h, pending), Some(None), key, v, None),
                Err(Cow::Owned(v)) => {
                    pending.track().put_owned(&self.hash, h, None, key, v, None);
                }
            }
            return (None, false);
        }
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
    ) -> Option<Vec<u8>> {
        if self.guard.needs_write_observation() {
            return self.upsert(hash, h, key, v, None);
        }
        match self.guard.overwrite_in_place(h, key, v, None) {
            Ok(old) => {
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
    #[test]
    fn release_shortfall_uses_only_observed_headroom() {
        let t = Totals::default();
        t.add_base(180);
        t.adjust::<false>(80);
        t.open(ACTIVE);
        let lane = &t.lanes[SLOT.with(|x| *x)].0;
        t.adjust::<false>(12);
        t.adjust::<true>(90);
        assert_eq!(lane.load(Ordering::Acquire), ACTIVE);
        assert_eq!(t.allocated.load(Ordering::Acquire), ACTIVE + 178);
        t.adjust::<true>(2);
        assert_eq!(lane.load(Ordering::Acquire), ACTIVE);
        assert_eq!(t.allocated.load(Ordering::Acquire), ACTIVE + 180);
        t.adjust::<true>(1);
        t.adjust::<false>(18);
        let view = t.read(&[]);
        assert_eq!((view.allocated_bytes, view.peak_bytes), (163, 181));
    }

    #[test]
    fn variable_replacements_preserve_concurrent_totals() {
        let t = Totals::default();
        let n = LANES * 2;
        let bound = 4096 * n;
        t.add_base(bound);
        t.adjust::<false>(bound - 64 * n);
        t.open(ACTIVE);
        let start = std::sync::Barrier::new(n + 1);
        std::thread::scope(|scope| {
            for _ in 0..n {
                scope.spawn(|| {
                    start.wait();
                    for _ in 0..1024 {
                        t.adjust::<false>(64);
                        t.adjust::<true>(4096);
                        t.adjust::<false>(4096);
                        t.adjust::<true>(64);
                    }
                });
            }
            start.wait();
            for _ in 0..2048 {
                let view = t.read(&[]);
                assert!(view.allocated_bytes <= bound);
                assert_eq!(view.peak_bytes, bound);
            }
        });
        assert_eq!(t.allocated(), n * 64);
        assert_eq!(t.read(&[]).peak_bytes, bound);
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
    fn release_credit_is_local_bounded_and_preserves_the_peak() {
        let t = Totals::default();
        t.add_base(100);
        t.open(ACTIVE);
        t.adjust::<false>(24);
        t.adjust::<true>(17);
        let slot = SLOT.with(|x| *x);
        assert_eq!(t.lanes[slot].0.load(Ordering::Acquire), ACTIVE + 7);
        t.adjust::<true>(7);
        assert_eq!(t.lanes[slot].0.load(Ordering::Acquire), ACTIVE);
        t.adjust::<false>(10);
        t.adjust::<true>(11);
        assert_eq!(t.allocated(), 101);
        t.adjust::<false>(2);
        assert_eq!(t.read(&[]).peak_bytes, 101);
        assert_eq!(t.allocated(), 99);
    }
    #[test]
    fn credit_survives_lane_sharing_and_concurrent_observation() {
        let t = Totals::default();
        t.add_base(1024);
        t.open(ACTIVE);
        std::thread::scope(|scope| {
            for i in 1..=LANES * 2 {
                let totals = &t;
                scope.spawn(move || {
                    for _ in 0..4096 {
                        totals.adjust::<false>(i);
                        totals.adjust::<true>(i);
                    }
                });
            }
            for _ in 0..1024 {
                let view = t.read(&[]);
                assert!((888..=1024).contains(&view.allocated_bytes));
                assert_eq!(view.peak_bytes, 1024);
            }
        });
        assert_eq!(t.allocated(), 1024);
        assert_eq!(t.read(&[]).peak_bytes, 1024);
    }
    #[test]
    fn allocation_phases_keep_unobserved_peaks_and_balance_under_races() {
        use std::sync::Barrier;
        use std::thread;

        let totals = Totals::default();
        totals.add_base(100);
        for _ in 0..4096 {
            totals.adjust::<true>(7);
        }
        for _ in 0..4096 {
            totals.adjust::<false>(7);
        }
        assert_eq!(totals.allocated(), 100);
        assert_eq!(totals.peak.load(Ordering::Acquire), 100 + 4096 * 7);

        let start = Barrier::new(13);
        thread::scope(|s| {
            for i in 1..=12 {
                let (t, barrier) = (&totals, &start);
                s.spawn(move || {
                    barrier.wait();
                    for _ in 0..16 {
                        for _ in 0..512 {
                            t.adjust::<true>(i);
                        }
                        for _ in 0..512 {
                            t.adjust::<false>(i);
                        }
                    }
                });
            }
            start.wait();
            let mut last = 0;
            for _ in 0..8192 {
                let usage = totals.read(&[]);
                assert!((100..=100 + 78 * 512).contains(&usage.allocated_bytes));
                assert!(usage.peak_bytes >= last.max(usage.allocated_bytes));
                assert!(usage.peak_bytes <= 100 + 78 * 512);
                last = usage.peak_bytes;
            }
        });
        assert_eq!(totals.allocated(), 100);
    }
}
