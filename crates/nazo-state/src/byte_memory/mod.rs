//! Volatile embedded storage for binary keys and values.
//! Callbacks borrow live bytes under the affected shard locks and must not re-enter the store.
//! Typed handles encode their keys and values before using these same shards.

use crate::{Change, EntryRef, MAX_READ_KEYS, MAX_WRITE_KEYS};
use ahash::RandomState;
use hashbrown::HashTable;

use crate::time::Instant;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

// Each input is one complete byte key. AHash::write mixes the full slice
// and its length; there are no tuple-field boundaries to encode here.
trait HashBytes {
    fn hash_bytes(&self, key: &[u8]) -> u64;
}
impl HashBytes for RandomState {
    #[inline]
    fn hash_bytes(&self, key: &[u8]) -> u64 {
        use std::hash::{BuildHasher, Hasher};
        if let Ok(word) = <[u8; 8]>::try_from(key) {
            return self.hash_one(u64::from_le_bytes(word));
        }
        let mut state = self.build_hasher();
        state.write(key);
        state.finish()
    }
}

const NEVER: u64 = u64::MAX;

// At most 65,536 shards. The low byte orders equal-shard keys by input
// position while keeping both read and write route arrays at four bytes/key.
fn batch_route(shard: usize, position: usize) -> u32 {
    const { assert!(MAX_READ_KEYS <= 256 && MAX_WRITE_KEYS <= 256) };
    ((shard as u32) << 8) | position as u32
}
fn route_shard(route: u32) -> usize {
    (route >> 8) as usize
}
fn route_position(route: u32) -> usize {
    route as u8 as usize
}
fn shard_groups(routes: &[u32]) -> impl Iterator<Item = &[u32]> {
    routes.chunk_by(|&a, &b| route_shard(a) == route_shard(b))
}

mod access;
pub use access::{
    AccessConfig, AccessMetadata, AccessMode, AccessNoTouch, AccessRef, AccessSnapshot,
    AccessState, EvictionCandidate, KeyMemory, MemoryIntrospection,
};
#[cfg(target_os = "linux")]
mod reuse;
mod usage;
pub use usage::MemoryUsage;
#[cfg(any(feature = "vector", feature = "search"))]
pub(crate) use usage::Totals;
pub(crate) use usage::{TableLock, TableWrite};
mod clock;
mod edit;
mod read;
mod scan;
mod scope;
pub(crate) mod signals;
mod table;
#[cfg(feature = "vector")]
mod vector;
pub(crate) use table::resident::NativeHash;
#[cfg(feature = "vector")]
pub(crate) use table::resident::ResidentVector;
pub(crate) use table::resident::{Ids, NativeZSet};
pub use table::{ContainerDelta, NativeSet, ScopeEntry, ScopedSets};
#[cfg(all(feature = "persistence", not(target_family = "wasm")))]
pub(crate) type ShardRestoreOp<'a> = (u64, &'a [u8], Option<&'a [u8]>, Option<Instant>, bool);

#[cfg(feature = "persistence")]
pub(crate) use table::{Effects, MemberEdit};
pub(crate) enum SnapshotValue<'a> {
    Bytes(&'a [u8]),
    Set(&'a NativeSet),
    Hash(&'a table::resident::NativeHash),
    Sequence(&'a table::resident::NativeSequence),
    ZSet(&'a table::resident::NativeZSet),
    #[cfg(feature = "vector")]
    Vector(&'a ResidentVector),
}
impl<'a> SnapshotValue<'a> {
    pub(crate) fn has_subexpiry(&self) -> bool {
        match self {
            Self::Bytes(v) => crate::native::field_expiry::has_subexpiry(v),
            Self::Set(s) => s.has_terms(),
            Self::Hash(h) => h.has_terms(),
            Self::Sequence(s) => s.has_subexpiry(),
            Self::ZSet(_) => false,
            #[cfg(feature = "vector")]
            Self::Vector(_) => false,
        }
    }

    fn as_bytes(&self) -> &'a [u8] {
        match self {
            Self::Bytes(v) => v,
            Self::Set(s) => s.borrow_members(),
            Self::Hash(s) => s.borrow_fields(),
            Self::Sequence(s) => s.raw(),
            Self::ZSet(s) => s.borrow_zset(),
            #[cfg(feature = "vector")]
            Self::Vector(v) => v.borrow_vector(),
        }
    }
}
mod transaction;
#[cfg(feature = "key-watch")]
mod watch;
pub use scope::{TransactionRead, TransactionVisitor};
#[cfg(feature = "persistence")]
pub(crate) use transaction::RowChange;
pub use transaction::{BytePreparedRead, SnapshotEntry};
#[cfg(feature = "key-watch")]
pub use watch::{KeyObserver, KeyPublication, KeyWatch};
#[cfg(test)]
#[path = "../../tests/unit/byte_memory/tests.rs"]
mod tests;
pub(crate) use table::Table;

// Align the owner once so the lock and its counters can share the prefix.
#[repr(C, align(64))]
struct Shard {
    table: TableLock,
    // Short and long keys occupy disjoint physical tables. A wakeup in one
    // must not require a scan of permanent rows in the other.
    short_deadline: AtomicU64,
    long_deadline: AtomicU64,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Shard>() == 320);
impl Shard {
    fn deadline_hint(&self, key: &[u8]) -> &AtomicU64 {
        if key.len() > table::SHORT_KEY {
            &self.long_deadline
        } else {
            &self.short_deadline
        }
    }
}

// A packed row appends the key after the value. After unlocking, detach a
// disproportionately small result if the released key exceeds the ordinary
// slack budget. At most one eighth of the discarded key length is copied.
pub(crate) fn detached_value(key_len: usize, value: Option<Vec<u8>>) -> Option<Vec<u8>> {
    if key_len > table::MAX_VALUE_SLACK
        && let Some(v) = &value
        && v.len() <= key_len / 8
    {
        return Some(v.to_vec());
    }
    value
}

/// Embedded binary state. Key length selects a representation within the same locked shard.
pub struct ByteStore {
    totals: std::sync::Arc<usage::Totals>,
    access: std::sync::Arc<access::Settings>,
    reclaim_pending: AtomicBool,
    pub(crate) bitmap_roaring: AtomicBool,
    pub(crate) array_settings: crate::native::ArraySettings,
    pub(crate) stream_settings: crate::native::StreamSettings,
    #[cfg(feature = "search")]
    search: crate::native::search::order::Cache,
    #[cfg(not(feature = "search"))]
    opaque_search: AtomicBool,
    shards: Box<[Shard]>,
    hash: RandomState,
    origin: Instant,
    cursor: AtomicUsize,
    // Once set, the shard summaries govern all subsequent sweeps.
    ever_had_deadline: AtomicBool,
    pub(crate) native_expiry:
        std::sync::OnceLock<std::sync::Arc<crate::native::field_expiry::Scheduler>>,
    pub(crate) native_expiry_rebuild: AtomicBool,
    #[cfg(all(test, feature = "vector", feature = "persistence"))]
    last_vector_restore_used_graph: AtomicBool,
}
/// Restores the field if building or submitting the WAL frame fails or unwinds.
struct FieldEdit<'a> {
    value: &'a mut [u8],
    offset: usize,
    previous: Option<&'a [u8]>,
}
impl Drop for FieldEdit<'_> {
    fn drop(&mut self) {
        if let Some(bytes) = self.previous {
            self.value[self.offset..self.offset + bytes.len()].copy_from_slice(bytes);
        }
    }
}

impl Default for ByteStore {
    fn default() -> Self {
        Self::new(crate::default_shard_count())
    }
}
impl ByteStore {
    /// Create a store with an explicit power-of-two shard count, from 1 through 65,536.
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n <= 65536);
        let totals = std::sync::Arc::new(usage::Totals::default());
        totals.add_base(
            std::mem::size_of::<Self>()
                + n * std::mem::size_of::<Shard>()
                + std::mem::size_of::<usage::Totals>()
                + std::mem::size_of::<access::Settings>()
                + 4 * std::mem::size_of::<usize>(),
        );
        Self {
            totals: totals.clone(),
            access: Default::default(),
            reclaim_pending: AtomicBool::new(false),
            #[cfg(feature = "search")]
            search: crate::native::search::order::Cache::new(totals.clone()),
            #[cfg(not(feature = "search"))]
            opaque_search: AtomicBool::new(false),
            shards: (0..n)
                .map(|_| Shard {
                    table: TableLock::new(totals.clone()),
                    short_deadline: AtomicU64::new(NEVER),
                    long_deadline: AtomicU64::new(NEVER),
                })
                .collect(),
            hash: RandomState::new(),
            origin: Instant::now(),
            cursor: AtomicUsize::new(0),
            ever_had_deadline: AtomicBool::new(false),
            bitmap_roaring: AtomicBool::new(false),
            array_settings: Default::default(),
            stream_settings: Default::default(),
            native_expiry: Default::default(),
            native_expiry_rebuild: AtomicBool::new(false),
            #[cfg(all(test, feature = "vector", feature = "persistence"))]
            last_vector_restore_used_graph: AtomicBool::new(false),
        }
    }
    /// Read published totals without locking tables. Fields may reflect different
    /// instants. The high-water mark covers these observations only, not every
    /// intervening allocation or the process RSS.
    pub fn memory_usage(&self) -> MemoryUsage {
        self.totals.read(&self.shards)
    }
    /// Release complete anonymous pages wholly inside an exclusively-owned
    /// `Vec<T>` before dropping it. No-op on non-Linux platforms.
    #[cold]
    #[doc(hidden)]
    pub fn discard_vec_pages<T: Copy>(buffer: Vec<T>) {
        #[cfg(target_os = "linux")]
        nazo_linux_io::discard_vec_pages(buffer);
        #[cfg(not(target_os = "linux"))]
        drop(buffer);
    }
    pub fn access_config(&self) -> AccessConfig {
        self.access.config()
    }
    pub fn configure_access(&self, config: AccessConfig) -> io::Result<()> {
        let _transition = self.access.transition.lock();
        if self.access.config().mode != AccessMode::Disabled && config.mode != AccessMode::Disabled
        {
            self.access.set(config);
            return Ok(());
        }
        let mut guards: Vec<_> = self
            .shards
            .iter()
            .map(|shard| shard.table.write())
            .collect();
        self.access.set(config);
        for table in &mut guards {
            table.configure_access(
                (config.mode != AccessMode::Disabled).then(|| self.access.clone()),
            );
        }
        Ok(())
    }
    pub fn key_memory(&self, key: &[u8]) -> Option<KeyMemory> {
        let (hash, shard) = self.write_route(key);
        let table = self.shards[shard].table.read();
        let bucket = table.find(hash, key)?;
        if table
            .bucket_deadline(bucket)
            .is_some_and(|at| at <= Instant::now())
        {
            return None;
        }
        Some(table.key_memory(bucket))
    }
    pub fn eviction_candidates(
        &self,
        cursor: u64,
        count: usize,
    ) -> io::Result<(u64, Vec<EvictionCandidate>)> {
        let _peek = AccessNoTouch::enter();
        let mut keys = Vec::new();
        let bound = count.clamp(1, 1024);
        let next = self.scan_prefixes::<false>(cursor, bound, |key, _| {
            if keys.len() < bound {
                keys.push(key.to_vec());
            }
            Ok(keys.len() < bound)
        })?;
        let candidates = keys
            .into_iter()
            .filter_map(|key| {
                self.key_memory(&key)
                    .map(|metadata| EvictionCandidate { key, metadata })
            })
            .collect();
        Ok((next, candidates))
    }
    fn shard_id(&self, h: u64) -> usize {
        (h >> 32) as usize & (self.shards.len() - 1)
    }
    fn tick(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.origin)
            .as_nanos()
            .min(u128::from(NEVER - 1)) as u64
    }
    // All updates to this shard's deadline summary happen under its write lock.
    fn note(&self, s: &Shard, key: &[u8], at: Option<Instant>) {
        let hint = s.deadline_hint(key);
        if let Some(t) = at.map(|t| self.tick(t))
            && t < hint.load(Ordering::Relaxed)
        {
            hint.store(t, Ordering::Release);
            if !self.ever_had_deadline.load(Ordering::Relaxed) {
                self.ever_had_deadline.store(true, Ordering::Release);
            }
        }
    }
}
impl ByteStore {
    #[cfg(feature = "search")]
    pub fn search_cache(&self) -> &crate::native::search::order::Cache {
        &self.search
    }
    #[cfg(all(feature = "search", feature = "persistence"))]
    pub(crate) fn rebuild_search_cache(&self) {
        self.read(crate::native::search::order::CATALOG, |raw| {
            if raw.is_some() {
                self.search.publish(raw);
            }
        });
        for shard in &self.shards {
            let table = shard.table.read();
            let _ = table.visit_payloads(|key, value, _, _| {
                if Self::search_metadata_key(key) {
                    self.search.note_metadata(key, Some(value.as_bytes()));
                }
                Ok(())
            });
        }
    }
    /// Presence of opaque persisted document-index ownership in a reduced build.
    #[doc(hidden)]
    pub fn opaque_search_catalog(&self) -> bool {
        #[cfg(feature = "search")]
        {
            self.search.has_catalog()
        }
        #[cfg(not(feature = "search"))]
        {
            self.opaque_search.load(Ordering::Acquire)
        }
    }
    #[cfg(not(feature = "search"))]
    fn note_search_catalog(&self, key: &[u8], value: Option<&[u8]>) {
        if key == crate::native::catalog::SEARCH {
            self.opaque_search.store(value.is_some(), Ordering::Release);
        }
    }
    #[cfg(feature = "search")]
    fn note_search_catalog(&self, key: &[u8], value: Option<&[u8]>) {
        if key == crate::native::search::order::CATALOG {
            self.search.publish(value);
        } else {
            self.search.note_metadata(key, value);
        }
    }
    #[inline]
    fn search_metadata_key(key: &[u8]) -> bool {
        #[cfg(feature = "search")]
        {
            crate::native::catalog::search_metadata(key)
        }
        #[cfg(not(feature = "search"))]
        {
            key == crate::native::catalog::SEARCH
        }
    }
    /// Raw writes retain their byte-store contract. Only reserved metadata
    /// needs a second lookup, under the original writer guard, after commit.
    /// A deadline alone does not remove physical catalog ownership.
    #[inline]
    fn note_search_post_image(&self, table: &Table, hash: u64, key: &[u8]) {
        if Self::search_metadata_key(key) {
            self.note_search_catalog(
                key,
                table
                    .find(hash, key)
                    .map(|bucket| table.physical_entry(bucket).value),
            );
        }
    }
    #[inline]
    /// Read a live value under shared protection. To obtain independent bytes, copy inside the callback.
    pub fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Ok(self.read(key, f))
    }
    /// Insert or replace a permanent value, returning the previous live bytes.
    #[inline]
    pub fn insert(&self, key: &[u8], value: &[u8]) -> Option<Vec<u8>> {
        self.exchange_bytes(key, value, |_| false, table::copy_payload)
    }

    /// Exchange an owned value and return the previous live bytes. A heap-backed
    /// row can retain the input buffer. Compact rows use their physical width.
    pub fn insert_bytes(&self, key: &[u8], value: Vec<u8>) -> Option<Vec<u8>> {
        self.exchange_bytes(
            key,
            value,
            |v| {
                let spare = v.capacity() - v.len();
                spare == key.len()
                    || (spare < key.len() && key.len() <= (v.len() / 4).min(table::MAX_VALUE_SLACK))
            },
            std::convert::identity,
        )
    }

    fn exchange_bytes<V: AsRef<[u8]>>(
        &self,
        key: &[u8],
        value: V,
        can_pack: impl FnOnce(&V) -> bool,
        into_owned: impl FnOnce(V) -> Vec<u8>,
    ) -> Option<Vec<u8>> {
        let h = self.hash.hash_bytes(key);
        let table = &self.shards[self.shard_id(h)].table;
        let (old, live) = if Table::needs_heap(key, value.as_ref().len()) {
            let owned = into_owned(value);
            self.exchange_tracked(table.prepare(), h, key, std::borrow::Cow::Owned(owned))
        } else if key.len() > table::SHORT_KEY && can_pack(&value) {
            // Reuse an owned payload when the key fits exactly or needs only bounded growth.
            let packed = table::Packed::from_value(key, into_owned(value));
            let mut table = table.write();
            let old = table.exchange_packed(&self.hash, h, key, packed);
            self.note_search_post_image(&table, h, key);
            old
        } else {
            self.exchange_tracked(
                table.prepare(),
                h,
                key,
                std::borrow::Cow::Borrowed(value.as_ref()),
            )
        };
        if live {
            detached_value(key.len(), old.map(|v| v.detached(key.len())))
        } else {
            None
        }
    }
    /// Replace a live value, clearing its deadline. Missing or expired keys
    /// receive no replacement; an observed expired row follows lazy expiry.
    #[inline]
    pub fn replace_if_present(&self, key: &[u8], value: &[u8]) -> bool {
        let h = self.hash.hash_bytes(key);
        let mut guard = self.shards[self.shard_id(h)].table.prepare();
        if guard.exchange_resident::<false>(h, key, value).is_some() {
            return true;
        }
        let mut table = guard.track();
        let Some((changed, retired)) =
            table.replace_if_present(&self.hash, h, key, value, || self.lazy_expiry_enabled())
        else {
            return false;
        };
        if Self::search_metadata_key(key) {
            self.note_search_catalog(key, changed.then_some(value));
        }
        drop(table);
        drop(retired);
        changed
    }
    /// Test whether a key has a live value without acquiring ownership.
    #[inline]
    pub fn contains_key(&self, key: &[u8]) -> bool {
        let hash = self.hash.hash_bytes(key);
        let shard = &self.shards[self.shard_id(hash)];
        let table = shard.table.read();
        if shard.deadline_hint(key).load(Ordering::Relaxed) == NEVER {
            return table.contains_permanent(hash, key);
        }
        let (value, expired) = table.lookup_observed::<false>(hash, key, Instant::now);
        if !expired || !self.lazy_expiry_enabled() {
            return value.is_some();
        }
        drop(table);
        self.reclaimed_entry(hash, key, None, |entry, _| entry.is_some())
    }
    /// Borrow the live value for the duration of the callback.
    pub fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        self.read_routed(self.hash.hash_bytes(key), key, f)
    }
    /// Borrow the live value and its absolute deadline under one read guard.
    pub fn read_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> R {
        self.read_entry_with_time(key, None, read)
    }
    /// Read entry metadata at a command's fixed observation time.
    pub fn read_entry_at<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> R {
        self.read_entry_with_time(key, Some(at), read)
    }
    fn entry_guard(&self, key: &[u8]) -> (u64, parking_lot::RwLockReadGuard<'_, Table>) {
        let (hash, shard) = self.write_route(key);
        #[cfg(test)]
        tests::before_entry_lock();
        (hash, self.shards[shard].table.read())
    }
    fn read_entry_with_time<R>(
        &self,
        key: &[u8],
        fixed: Option<Instant>,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> R {
        let (hash, table) = self.entry_guard(key);
        let mut now = fixed;
        let located = table.locate(hash, key, clock::cached(&mut now));
        if !matches!(located, Some((_, None))) || !self.lazy_expiry_enabled() {
            return read(located.and_then(|(_, entry)| entry));
        }
        drop(table);
        // A new value can be published while switching guards. Only an
        // explicitly fixed command time survives that handoff.
        self.reclaimed_entry(hash, key, fixed, |entry, _| read(entry))
    }
    /// Observe liveness without reclaiming an expired row. Control-plane routing
    /// uses this operation so a presence probe does not publish a key mutation.
    pub fn read_entry_no_expire_at<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> R {
        let _peek = AccessNoTouch::enter();
        let hash = self.hash.hash_bytes(key);
        let table = self.shards[self.shard_id(hash)].table.read();
        read(
            table
                .locate(hash, key, clock::fixed(&at))
                .and_then(|(_, entry)| entry),
        )
    }
    /// Remove a live value and return owned bytes.
    pub fn remove(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.take(key)
    }
    /// Return an independent copy of a live value.
    #[inline]
    pub fn get_owned(&self, key: &[u8]) -> Option<Vec<u8>> {
        // An owned read does not need a second, pinned canonical image.
        self.read_set_view(key, |view| match view {
            crate::native::SetView::Resident(set) => Some(set.owned_value()),
            crate::native::SetView::List(z) => Some(z.owned()),
            crate::native::SetView::Stream(z) => Some(z.owned()),
            crate::native::SetView::Scores(z) => z.owned_value(),
            crate::native::SetView::Hash(h) => {
                let h = h.directory().expect("physical store has no overlays");
                let mut v = Vec::with_capacity(h.canonical_len());
                h.write_fields(&mut v).expect("infallible write to vec");
                Some(v)
            }
            crate::native::SetView::Bytes(v) => v.map(<[u8]>::to_vec),
            #[cfg(feature = "vector")]
            crate::native::SetView::Vector(v) => {
                Some(v.expect("physical store has no overlays").owned_value())
            }
            crate::native::SetView::Overlay(..) => unreachable!(),
        })
    }
    /// Remove and return a live value. Suitable heap-backed values transfer their
    /// allocation. A disproportionately large packed key is released separately
    /// so that retaining the returned value need not retain the key's storage.
    #[inline]
    pub fn take(&self, key: &[u8]) -> Option<Vec<u8>> {
        let (h, mut table) = self.prepare_write(key);
        let (value, retired) = table.take::<true>(h, key);
        self.note_search_catalog(key, None);
        drop(table);
        drop(retired);
        detached_value(key.len(), value.map(|v| v.detached(key.len())))
    }
    /// Validate a live value before taking ownership. Rejection or panic leaves it in the store.
    /// The validator runs once under the same write guard and must not re-enter the store.
    pub fn try_take<E>(
        &self,
        key: &[u8],
        validate: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<Option<Vec<u8>>, E> {
        // Rejected or missing keys never invoke the callback. Release any
        // unused captures only after the prepared guard has been dropped.
        let mut pending = Some(validate);
        self.take_prepared(self.prepare_write(key), key, |v| pending.take().unwrap()(v))
    }

    pub(crate) fn try_take_string(&self, key: &[u8]) -> Option<io::Result<Option<Vec<u8>>>> {
        let pending = self.prepare_write(key);
        // Check catalog ownership inside the same guard as the removal.
        #[cfg(feature = "search")]
        let indexed = self.search.generation() != 0;
        #[cfg(not(feature = "search"))]
        let indexed = self.opaque_search_catalog();
        if indexed || Self::search_metadata_key(key) {
            return None;
        }
        Some(self.take_prepared(pending, key, |bytes| {
            crate::native::decode_string(bytes).map(|_| ())
        }))
    }

    fn take_prepared<E>(
        &self,
        (h, guard): (u64, usage::Prepared<'_>),
        key: &[u8],
        validate: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<Option<Vec<u8>>, E> {
        if !guard.needs_external_observation()
            && guard.plain_short(key)
            && !Self::search_metadata_key(key)
        {
            return guard.take_checked(h, key, validate);
        }
        let Some((bucket, entry)) = guard.locate(h, key, Instant::now) else {
            return Ok(None);
        };
        if let Some(entry) = entry {
            validate(entry.value)?;
            let mut table = guard.track();
            table.touch(key);
            let value = table.take_live_at(bucket);
            self.note_search_catalog(key, None);
            drop(table);
            return Ok(detached_value(key.len(), Some(value.detached(key.len()))));
        }
        if !self.lazy_expiry_enabled() {
            return Ok(None);
        }
        let mut table = guard.track();
        table.touch(key);
        let expired = table.remove(bucket);
        self.note_search_catalog(key, None);
        drop(table);
        drop(expired);
        Ok(None)
    }
    /// Set a permanent byte value.
    pub fn set(&self, key: &[u8], val: &[u8]) {
        self.store_bytes_if::<false>(key, val, None);
    }
    pub fn put(&self, key: &[u8], val: &[u8], at: Option<Instant>) -> io::Result<()> {
        self.store_bytes_if::<false>(key, val, at);
        Ok(())
    }
    #[inline]
    fn prepare_write(&self, key: &[u8]) -> (u64, usage::Prepared<'_>) {
        let (h, id) = self.write_route(key);
        (h, self.shards[id].table.prepare())
    }

    // Keep the caller's deadline visible through store_bytes_if so permanent
    // writes can skip deadline handling in each compact row layout.
    #[inline(always)]
    pub(crate) fn try_native_put(&self, key: &[u8], val: &[u8], at: Option<Instant>) -> bool {
        #[cfg(feature = "search")]
        if self.search.generation() != 0 {
            return false;
        }
        self.store_bytes_if::<true>(key, val, at)
    }
    // Keep observed mutation and callback state out of the unobserved frame.
    // Paused expiration can resume when the predecessor is observed expired.
    #[cfg(feature = "search")]
    #[inline(never)]
    fn put_observed(
        &self,
        pending: (u64, usage::Prepared<'_>),
        key: &[u8],
        val: &[u8],
        at: Option<Instant>,
    ) {
        self.update_prepared(
            pending,
            None,
            key,
            |_, expired| {
                if expired {
                    let _ = self.lazy_expiry_enabled();
                }
                if crate::native::has_subexpiry(val) {
                    self.note_subexpiry(key)
                }
                (
                    Change::Put {
                        value: val,
                        expires_at: at,
                    },
                    (),
                )
            },
            table::Heap::replace_value,
            Table::put,
        );
    }
    /// Replay a validated operation while the opener still owns every shard exclusively.
    #[cfg(feature = "persistence")]
    #[inline]
    fn restore_in_table(
        hash_state: &RandomState,
        table: &mut Table,
        hash: u64,
        key: &[u8],
        value: Option<&[u8]>,
        at: Option<Instant>,
        no_evict: bool,
    ) {
        match value {
            Some(bytes) => {
                table.upsert(hash_state, hash, key, bytes, at);
                table.set_no_evict(table.find(hash, key).expect("restored row"), no_evict);
            }
            None => {
                if let Some(bucket) = table.find(hash, key) {
                    table.remove(bucket);
                }
            }
        }
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn restore(
        &mut self,
        key: &[u8],
        value: Option<&[u8]>,
        at: Option<Instant>,
        no_evict: bool,
    ) {
        self.note_search_catalog(key, value);
        let (hash, shard) = self.write_route(key);
        self.note(&self.shards[shard], key, at);
        let mut table = self.shards[shard].table.get_mut();
        Self::restore_in_table(&self.hash, &mut table, hash, key, value, at, no_evict);
    }

    #[cfg(all(feature = "persistence", not(target_family = "wasm")))]
    pub(crate) fn restore_parallel_shards(
        &mut self,
        worker_buckets: &[Vec<Vec<ShardRestoreOp<'_>>>],
        workers: usize,
    ) {
        let store: &Self = &*self;
        let nshards = store.shards.len();
        let per = nshards.div_ceil(workers.clamp(1, nshards));
        std::thread::scope(|scope| {
            for start in (0..nshards).step_by(per) {
                let end = (start + per).min(nshards);
                scope.spawn(move || {
                    for sid in start..end {
                        let shard = &store.shards[sid];
                        let mut table = shard.table.write();
                        for wb in worker_buckets {
                            for &(h, key, val, at, no_evict) in &wb[sid] {
                                store.note_search_catalog(key, val);
                                store.note(shard, key, at);
                                Self::restore_in_table(
                                    &store.hash,
                                    &mut table,
                                    h,
                                    key,
                                    val,
                                    at,
                                    no_evict,
                                );
                            }
                        }
                    }
                });
            }
        });
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn restore_no_evict(&mut self, key: &[u8], enabled: bool) -> io::Result<()> {
        let (hash, shard) = self.write_route(key);
        let mut table = self.shards[shard].table.get_mut();
        let bucket = table.find(hash, key).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "metadata lacks a predecessor")
        })?;
        table.set_no_evict(bucket, enabled);
        Ok(())
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn restore_deadline(
        &mut self,
        key: &[u8],
        at: Instant,
        mono: Instant,
    ) -> io::Result<()> {
        let (hash, shard) = self.write_route(key);
        self.note(&self.shards[shard], key, Some(at));
        let mut table = self.shards[shard].table.get_mut();
        let bucket = match table.find(hash, key) {
            Some(bucket)
                if table
                    .bucket_deadline(bucket)
                    .is_none_or(|old| mono < old && at <= old) =>
            {
                bucket
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "deadline lacks a matching predecessor",
                ));
            }
        };
        table.set_deadline(bucket, Some(at));
        Ok(())
    }
    // Legacy vector builds also wrote zero for arbitrary byte values with
    // this prefix. Recognize the on-disk marker even without vector support.
    #[cfg(feature = "persistence")]
    pub(crate) fn legacy_vector_length(value: &[u8]) -> bool {
        value.starts_with(&[crate::native::ESC, b'v'])
    }

    /// A renewal may make any physically retained predecessor live again.
    #[cfg(feature = "persistence")]
    pub(crate) fn restore_renewal(
        &mut self,
        key: &[u8],
        value_len: usize,
        deadline: Option<Option<Instant>>,
        mono: Instant,
        no_evict: bool,
    ) -> io::Result<bool> {
        let (hash, shard) = self.write_route(key);
        let mut table = self.shards[shard].table.get_mut();
        let Some(bucket) = table.find(hash, key) else {
            return Ok(false);
        };
        if table.bucket_deadline(bucket).is_some_and(|at| at <= mono) {
            return Ok(false);
        }
        // A deferred vector checkpoint may already include later member edits.
        // Its serialized length is not the predecessor of this metadata change.
        #[cfg(feature = "vector")]
        let check_len = table.resident_vector(bucket).is_none();
        #[cfg(not(feature = "vector"))]
        let check_len = true;
        if check_len {
            let value = table.physical_entry(bucket).value;
            if value.len() != value_len && !(value_len == 0 && Self::legacy_vector_length(value)) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "renewal length mismatch",
                ));
            }
        }
        if let Some(at) = deadline {
            table.set_deadline(bucket, at);
            table.set_no_evict(bucket, no_evict);
            drop(table);
            self.note(&self.shards[shard], key, at);
        } else {
            table.remove(bucket);
            drop(table);
            self.note_search_catalog(key, None);
        }
        Ok(true)
    }
    /// A field redo borrows its value and unchanged deadline from its predecessor.
    #[cfg(feature = "persistence")]
    pub(crate) fn restore_suffix(
        &mut self,
        key: &[u8],
        old_len: usize,
        prefix: usize,
        bytes: &[u8],
        expires_at: Option<Instant>,
        mono: Instant,
    ) -> io::Result<()> {
        let (hash, shard) = self.write_route(key);
        let mut table = self.shards[shard].table.get_mut();
        let (bucket, Some(entry)) =
            table
                .locate(hash, key, clock::fixed(&mono))
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "suffix redo lacks a predecessor",
                    )
                })?
        else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "suffix redo lacks a live predecessor",
            ));
        };
        if entry.expires_at != expires_at || entry.value.len() != old_len || prefix > old_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "suffix redo predecessor mismatch",
            ));
        }
        let mut new = Vec::new();
        new.try_reserve_exact(prefix.checked_add(bytes.len()).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "suffix redo length overflow")
        })?)
        .map_err(io::Error::other)?;
        new.extend_from_slice(&entry.value[..prefix]);
        new.extend_from_slice(bytes);
        table.put_owned(&self.hash, hash, Some(bucket), key, new, expires_at);
        Ok(())
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn restore_field(
        &mut self,
        key: &[u8],
        offset: usize,
        bytes: &[u8],
        expires_at: Option<Instant>,
        mono: Instant,
    ) -> io::Result<usize> {
        let (hash, shard) = self.write_route(key);
        let mut table = self.shards[shard].table.get_mut();
        let (bucket, len) = match table.locate(hash, key, clock::fixed(&mono)) {
            Some((bucket, Some(entry))) if entry.expires_at == expires_at => {
                (bucket, entry.value.len())
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "field redo lacks a matching predecessor",
                ));
            }
        };
        table.detach_for_patch(bucket);
        let field = table
            .value_mut(bucket)
            .get_mut(offset..)
            .and_then(|rest| rest.get_mut(..bytes.len()))
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "field redo exceeds value")
            })?;
        field.copy_from_slice(bytes);
        Ok(len)
    }
    pub fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.update_using(key, f, table::Heap::replace_owned, Table::put_owned)
    }
    /// Apply a conditional update using bytes borrowed from the caller.
    /// The callback runs once under the shard write lock. A stored value is independent of the input.
    pub fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.update_using(key, f, table::Heap::replace_value, Table::put)
    }
    pub(crate) fn update_observed_borrowed<'a, R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        Ok(self.update_prepared(
            self.prepare_write(key),
            None,
            key,
            f,
            table::Heap::replace_value,
            Table::put,
        ))
    }
    pub(crate) fn update_encoded<R, V: crate::OwnedBytes>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<V>, R),
    ) -> io::Result<R> {
        self.update_observed_encoded(key, |entry, _| f(entry))
    }

    pub(crate) fn update_observed_encoded<R, V: crate::OwnedBytes>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<V>, R),
    ) -> io::Result<R> {
        Ok(self.update_prepared(
            self.prepare_write(key),
            None,
            key,
            f,
            |heap, v| {
                // Keep the same inline stack budget as journaled typed updates.
                if !V::OWNS_BUFFER && size_of::<V>() <= size_of::<Vec<u8>>() {
                    heap.replace_value(v.as_ref())
                } else {
                    heap.replace_owned(v.into())
                }
            },
            |table, hash, h, bucket, key, v, at| {
                if Table::needs_heap(key, v.as_ref().len())
                    || (key.len() > table::SHORT_KEY && v.has_key_tail(key.len()))
                {
                    table.put_owned(hash, h, bucket, key, v.into(), at)
                } else {
                    table.put(hash, h, bucket, key, v.as_ref(), at)
                }
            },
        ))
    }

    fn update_using<R, V: AsRef<[u8]>>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<V>, R),
        replace_heap: impl FnOnce(&mut table::Heap, V) -> Option<table::RetiredPayload>,
        put: impl FnOnce(
            &mut Table,
            &RandomState,
            u64,
            Option<table::Bucket>,
            &[u8],
            V,
            Option<Instant>,
        ) -> Option<table::RetiredPayload>,
    ) -> io::Result<R> {
        Ok(self.update_prepared(
            self.prepare_write(key),
            None,
            key,
            |entry, _| f(entry),
            replace_heap,
            put,
        ))
    }

    fn update_prepared<R, V: AsRef<[u8]>>(
        &self,
        (h, mut guard): (u64, usage::Prepared<'_>),
        known: Option<table::Bucket>,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<V>, R),
        replace_heap: impl FnOnce(&mut table::Heap, V) -> Option<table::RetiredPayload>,
        put: impl FnOnce(
            &mut Table,
            &RandomState,
            u64,
            Option<table::Bucket>,
            &[u8],
            V,
            Option<Instant>,
        ) -> Option<table::RetiredPayload>,
    ) -> R {
        let s = &self.shards[self.shard_id(h)];
        // A caller that already resolved a live row under this same guard
        // can reuse its bucket. Apply exactly one access observation.
        let located = match known {
            Some(bucket) => {
                let mut row = guard.physical_entry(bucket);
                if let Some(access) = row.access {
                    row.access_word = access.observe();
                }
                Some((bucket, Some(row)))
            }
            None => guard.locate_update(h, key),
        };
        let index = located.map(|(bucket, _)| bucket);
        let prev = located.and_then(|(_, entry)| entry);
        let protected = prev.is_some_and(|row| row.no_evict);
        let (change, out) = f(prev, index.is_some() && prev.is_none());
        let finish = |table: &Table, at| {
            self.note_search_post_image(table, h, key);
            self.note(s, key, at);
        };
        let (t, at, retired) = match change {
            Change::Keep => return out,
            Change::Delete => {
                if let Some(table::Bucket::Short(i)) = index
                    && prev.is_some_and(|row| row.expires_at.is_none())
                    && !Self::search_metadata_key(key)
                {
                    guard.remove_compact(i, key);
                    return out;
                }
                let mut t = guard.track();
                if index.is_some() {
                    t.touch(key);
                }
                let retired = index.and_then(|i| t.remove(i));
                (t, None, retired)
            }
            Change::Put { value, expires_at } => {
                // An inline or fixed-size compact predecessor keeps its owner.
                // A heap replacement must still transfer an owned buffer.
                if let Some(table::Bucket::Short(i)) = index
                    && let Some(row) = prev
                    && row.expires_at == expires_at
                    && (expires_at.is_none() || row.access.is_none())
                    && !Self::search_metadata_key(key)
                    && (row.value.len() == value.as_ref().len()
                        || (expires_at.is_none()
                            && guard.reusable_compact(i, value.as_ref().len())))
                {
                    // Observe the word after the callback. A tracked finite
                    // predecessor can expire during it and needs recapture.
                    let word = row.access.map(|access| access.word());
                    let old = row.value.len();
                    guard.replace_compact(i, key, value.as_ref(), old, word);
                    return out;
                }
                if let Some(table::Bucket::Heap(i)) = index
                    && guard.heap_only()
                {
                    drop(guard.replace_heap(
                        i,
                        key,
                        protected,
                        expires_at,
                        |row| replace_heap(row, value),
                        finish,
                    ));
                    return out;
                }
                if index.is_none()
                    && expires_at.is_none()
                    && !guard.needs_external_observation()
                    && !Self::search_metadata_key(key)
                    && guard.insert_resident(&self.hash, h, key, value.as_ref(), None)
                {
                    return out;
                }
                let mut t = guard.track();
                let retired = put(&mut t, &self.hash, h, index, key, value, expires_at);
                if protected {
                    let bucket = t.find(h, key).unwrap();
                    t.set_no_evict(bucket, true);
                }
                (t, expires_at, retired)
            }
        };
        finish(&t, at);
        drop(t);
        drop(retired);
        out
    }
    pub(crate) fn edit_field<const N: usize>(
        &self,
        key: &[u8],
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
        commit: impl FnOnce(&[u8], Option<Instant>, bool) -> io::Result<()>,
    ) -> io::Result<bool> {
        // Large rollback buffers and unused callbacks retire after the shard guard.
        let mut inline = [0u8; 32];
        let mut overflow = Vec::new();
        let mut pending = Some(edit);
        let _retired;
        let (hash, shard) = self.write_route(key);
        let mut table = self.shards[shard].table.write();
        let Some((bucket, Some(entry))) = table.locate(hash, key, Instant::now) else {
            return Ok(false);
        };
        let expires_at = entry.expires_at;
        let no_evict = entry.no_evict;
        let field = entry
            .value
            .get(offset..)
            .and_then(|s| s.get(..N))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "field exceeds value"))?;
        let saved: &[u8] = if let Some(scratch) = inline.get_mut(..N) {
            scratch.copy_from_slice(field);
            scratch
        } else {
            overflow
                .try_reserve_exact(N)
                .map_err(|_| io::ErrorKind::OutOfMemory)?;
            overflow.extend_from_slice(field);
            &overflow
        };

        // The committer can borrow the field or its full post-image here.
        // Readers and checkpoint capture use the same shard lock.
        _retired = table.detach_for_patch(bucket);
        let mut staged = FieldEdit {
            value: table.value_mut(bucket),
            offset,
            previous: Some(saved),
        };
        let field = staged.value[offset..].first_chunk_mut::<N>().unwrap();
        pending.take().unwrap()(field)?;
        commit(staged.value, expires_at, no_evict)?;
        staged.previous = None;
        drop(staged);
        table.modified(bucket);
        table.touch(key);
        if Self::search_metadata_key(key) {
            self.note_search_catalog(key, Some(table.physical_entry(bucket).value));
        }
        Ok(true)
    }

    pub fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.delete_prepared(key, self.prepare_write(key))
    }

    fn delete_prepared(
        &self,
        key: &[u8],
        (h, mut guard): (u64, usage::Prepared<'_>),
    ) -> io::Result<bool> {
        if self.lazy_expiry_enabled()
            && !guard.needs_external_observation()
            && !Self::search_metadata_key(key)
        {
            let (live, retired) = guard.take::<false>(h, key);
            drop(guard);
            #[cfg(target_os = "linux")]
            if let Some(table::resident::Payload::Raw(v)) = retired {
                reuse::retire(v);
            }
            #[cfg(not(target_os = "linux"))]
            drop(retired);
            return Ok(live.is_some());
        }
        self.delete_after(key, (h, guard), || Ok(()))
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn delete_committed(
        &self,
        key: &[u8],
        commit: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<bool> {
        self.delete_after(key, self.prepare_write(key), commit)
    }

    fn delete_after(
        &self,
        key: &[u8],
        (h, guard): (u64, usage::Prepared<'_>),
        commit: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<bool> {
        // Determine the reply at admission. Preserve the tombstone even on
        // a miss: recovery can observe an earlier clock than this command.
        let found = guard.find(h, key);
        let live = found.is_some_and(|b| {
            guard
                .bucket_deadline(b)
                .is_none_or(|at| at > Instant::now())
        });
        commit()?;
        let Some(bucket) = found else {
            return Ok(false);
        };
        if !live && !self.lazy_expiry_enabled() {
            return Ok(false);
        }
        let mut table = guard.track();
        table.touch(key);
        let retired = table.remove(bucket);
        self.note_search_catalog(key, None);
        drop(table);
        drop(retired);
        Ok(live)
    }
    /// Read the current entry and atomically choose its new deadline.
    /// An error leaves the entry unchanged. Missing keys stay absent; a deadline
    /// already due retires the live value. The callback may not re-enter this store.
    pub fn try_update_expiration<R, E>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> Result<(Option<Instant>, R), E>,
    ) -> Result<R, E> {
        self.edit_expiration::<false, _, _>(key, false, |entry| {
            f(entry).map(|(at, result)| (Some(at), result))
        })
    }

    // None leaves the live row untouched, Some(None) clears its deadline.
    // Native commands also retire a previously expired row after a successful
    // callback, unless lazy expiration is paused.
    pub(crate) fn edit_expiration<const RECLAIM: bool, R, E>(
        &self,
        key: &[u8],
        reap: bool,
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> Result<(Option<Option<Instant>>, R), E>,
    ) -> Result<R, E> {
        // Only the native transaction entry supports deferred reclamation.
        let _reclaim = RECLAIM.then(|| access::ReclaimOnExit(self));
        let (h, id) = self.write_route(key);
        let shard = &self.shards[id];
        let table = shard.table.prepare();
        let Some((bucket, entry)) = table.locate(h, key, Instant::now) else {
            return f(None).map(|(_, result)| result);
        };
        let (requested, result) = f(entry)?;
        let (old, at) = match (entry, requested) {
            (Some(row), Some(at)) => (row.expires_at, at),
            (None, _) if reap => (None, None),
            _ => return Ok(result),
        };
        let retire = entry.is_none() || at.is_some_and(|time| Instant::now() >= time);
        self.apply_expiration(table, key, bucket, at, shard, retire, old);
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_expiration(
        &self,
        mut table: usage::Prepared<'_>,
        key: &[u8],
        bucket: table::Bucket,
        at: Option<Instant>,
        shard: &Shard,
        retire: bool,
        old: Option<Instant>,
    ) {
        if retire {
            let mut table = table.track();
            table.touch(key);
            let retired = table.remove(bucket);
            self.note_search_catalog(key, None);
            drop(table);
            drop(retired);
        } else if old != at {
            table.update_deadline(bucket, key, at);
            self.note(shard, key, at);
        }
    }
    /// Return the live key's deadline, or a present inner None for a permanent value.
    pub fn expiration(&self, key: &[u8]) -> Option<Option<Instant>> {
        self.read_deadline(key, None, |at, _| at)
    }

    /// Inspect a deadline at command time without observing a value or touching LRU/LFU.
    pub fn peek_expiration_at(&self, key: &[u8], now: Instant) -> Option<Option<Instant>> {
        self.read_deadline(key, Some(now), |at, _| at)
    }

    fn read_deadline<R>(
        &self,
        key: &[u8],
        fixed: Option<Instant>,
        measure: impl FnOnce(Instant, Instant) -> R,
    ) -> Option<Option<R>> {
        let (hash, table) = self.entry_guard(key);
        let Some(deadline) = table.deadline(hash, key)? else {
            return Some(None);
        };
        let now = fixed.unwrap_or_else(Instant::now);
        if deadline > now {
            return Some(Some(measure(deadline, now)));
        }
        if !self.lazy_expiry_enabled() {
            return None;
        }
        drop(table);
        let _peek = AccessNoTouch::enter();
        self.reclaimed_entry(hash, key, fixed, |row, now| {
            Some(row?.expires_at.map(|at| measure(at, now)))
        })
    }

    /// Remaining lifetime of a live key, measured under its shared guard.
    /// A permanent key returns `Some(None)`; an absent or expired key returns `None`.
    pub fn ttl(&self, key: &[u8]) -> Option<Option<std::time::Duration>> {
        self.read_deadline(key, None, |at, now| at.duration_since(now))
    }
    pub fn expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.expire_if(key, at, |_| true)
    }
    pub fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.expire_metadata::<false>(key, at, accept)
    }

    // Raw expire leaves due deadlines for sweep_budget. Typed updates retire
    // due rows immediately, matching the durable inspect-and-set contract.
    pub(crate) fn expire_metadata<const IMMEDIATE: bool>(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        let (hash, id) = self.write_route(key);
        let shard = &self.shards[id];
        let table = shard.table.prepare();
        let Some(bucket) = table.find(hash, key) else {
            return Ok(false);
        };
        let old = table.bucket_deadline(bucket);
        if old.is_some_and(|d| Instant::now() >= d) {
            return Ok(false);
        }
        table.observe_bucket(bucket);
        if !accept(old) {
            return Ok(false);
        }
        let retire = IMMEDIATE && at.is_some_and(|d| Instant::now() >= d);
        self.apply_expiration(table, key, bucket, at, shard, retire, old);
        Ok(true)
    }
    // Keep both write guards through both edits. The caller receives both
    // retired buffers only after the guards have been released.
    fn edit_pair<C>(
        &self,
        keys: [&[u8]; 2],
        prepare: impl FnOnce() -> io::Result<C>,
        mut edit: impl FnMut(&mut C, usize, &mut TableWrite<'_>, u64) -> Option<table::RetiredPayload>,
    ) -> io::Result<[Option<table::RetiredPayload>; 2]> {
        let hashes = keys.map(|key| self.hash.hash_bytes(key));
        let [a, b] = hashes.map(|hash| self.shard_id(hash));
        let mut first = self.shards[a.min(b)].table.write();
        if a == b {
            let mut context = prepare()?;
            return Ok([
                edit(&mut context, 0, &mut first, hashes[0]),
                edit(&mut context, 1, &mut first, hashes[1]),
            ]);
        }
        let mut second = self.shards[a.max(b)].table.write();
        let mut context = prepare()?;
        let (left, right) = if a < b {
            (&mut first, &mut second)
        } else {
            (&mut second, &mut first)
        };
        Ok([
            edit(&mut context, 0, left, hashes[0]),
            edit(&mut context, 1, right, hashes[1]),
        ])
    }

    pub fn replace_many<'a>(
        &self,
        entries: impl Iterator<Item = (&'a [u8], &'a [u8])>,
    ) -> io::Result<()> {
        // Finish consuming and dropping caller code before any state changes.
        let entries: Vec<_> = entries.take(MAX_WRITE_KEYS + 1).collect();
        self.replace_many_slice(&entries)
    }

    /// Atomically replace a slice of byte pairs. Repeated keys use the last value.
    pub fn replace_many_slice(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        if let [(key, value)] = entries {
            #[cfg(feature = "search")]
            return crate::native::search::order::borrowed_update(self, key, |_| {
                (Change::set(*value), ())
            });
            #[cfg(not(feature = "search"))]
            {
                self.set(key, value);
                return Ok(());
            }
        }
        let result = self.edit_keys(
            entries.len(),
            |i| entries[i].0,
            || {
                #[cfg(feature = "search")]
                crate::native::search::order::admit_unindexed(
                    &self.search,
                    entries.iter().map(|(key, _)| *key),
                )?;
                Ok(())
            },
            |(), i, table, hash| self.replace_entry(table, hash, entries[i]),
        );
        #[cfg(feature = "search")]
        if result
            .as_ref()
            .is_err_and(crate::native::search::order::deferred)
        {
            return crate::native::search::order::replace_many(self, entries);
        }
        result
    }

    #[cfg(not(feature = "search"))]
    pub(crate) fn try_native_replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<bool> {
        if let [(key, value)] = entries {
            return Ok(self.try_native_put(key, value, None));
        }
        if entries.len() > MAX_WRITE_KEYS {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too many keys"));
        }
        const { assert!(MAX_WRITE_KEYS <= u64::BITS as usize) };
        // The borrowed batch edits input positions in order. Only each key's
        // final value needs native maintenance; ordinary bytes need no scan.
        let subexpiry = entries
            .iter()
            .enumerate()
            .fold(0u64, |mask, (i, (key, value))| {
                if crate::native::has_subexpiry(value)
                    && !entries[i + 1..].iter().any(|(later, _)| later == key)
                {
                    mask | (1 << i)
                } else {
                    mask
                }
            });
        let result = self.edit_keys(
            entries.len(),
            |i| entries[i].0,
            || {
                // This private prepare callback is the only possible source
                // of WouldBlock. No row has changed when it asks for the
                // existing Native transaction to run after guard release.
                if self.opaque_search_catalog() {
                    return Err(io::ErrorKind::WouldBlock.into());
                }
                let mut pending = subexpiry;
                while pending != 0 {
                    self.note_subexpiry(entries[pending.trailing_zeros() as usize].0);
                    pending &= pending - 1;
                }
                Ok(())
            },
            |(), i, table, hash| {
                self.note_search_catalog(entries[i].0, Some(entries[i].1));
                table.replace_bytes(&self.hash, hash, entries[i].0, entries[i].1)
            },
        );
        match result {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn replace_entry(
        &self,
        table: &mut TableWrite<'_>,
        hash: u64,
        (key, value): (&[u8], &[u8]),
    ) -> Option<table::RetiredPayload> {
        let old = table.replace_bytes(&self.hash, hash, key, value);
        if key.first() == Some(&0xff) {
            self.note_search_catalog(key, Some(value));
        }
        old
    }

    #[cfg(all(feature = "persistence", feature = "search"))]
    pub(crate) fn replace_many_committed(
        &self,
        entries: &[(&[u8], &[u8])],
        commit: impl FnOnce(&[bool]) -> io::Result<()>,
    ) -> io::Result<()> {
        let key = |i: usize| entries[i].0;
        let edit = |_: &mut (), i: usize, table: &mut TableWrite<'_>, hash| {
            self.replace_entry(table, hash, entries[i])
        };
        let n = entries.len();
        if n <= 16 {
            self.edit_batch::<16, true, _>(n, key, commit, edit)
        } else {
            self.edit_batch::<MAX_WRITE_KEYS, true, _>(n, key, commit, edit)
        }
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn replace_owned_after(
        &self,
        keys: &[Vec<u8>],
        values: &mut [Vec<u8>],
        commit: impl FnOnce(&[Vec<u8>], &[Option<EntryRef<'_, [u8]>>]) -> io::Result<()>,
    ) -> io::Result<()> {
        let refs: smallvec::SmallVec<[&[u8]; 4]> = keys.iter().map(Vec::as_slice).collect();
        self.try_transaction(&refs, |rows| {
            #[cfg(feature = "search")]
            crate::native::search::order::admit_unindexed(&self.search, refs.iter().copied())?;
            commit(values, rows)?;
            let changes: Vec<_> = values
                .iter_mut()
                .map(|value| Change::set(std::mem::take(value)))
                .collect();
            Ok((changes, ()))
        })
    }

    fn edit_keys<'a, C>(
        &self,
        count: usize,
        key: impl Fn(usize) -> &'a [u8],
        prepare: impl FnOnce() -> io::Result<C>,
        mut edit: impl FnMut(&mut C, usize, &mut TableWrite<'_>, u64) -> Option<table::RetiredPayload>,
    ) -> io::Result<()> {
        match count {
            0 => {}
            1 => {
                let key = key(0);
                let (hash, id) = self.write_route(key);
                let mut table = self.shards[id].table.write();
                let mut context = prepare()?;
                let old = edit(&mut context, 0, &mut table, hash);
                drop(table);
                drop(old);
            }
            2 => drop(self.edit_pair([key(0), key(1)], prepare, edit)?),
            3..=16 => self.edit_batch::<16, false, _>(count, key, |_| prepare(), edit)?,
            17..=MAX_WRITE_KEYS => {
                self.edit_batch::<MAX_WRITE_KEYS, false, _>(count, key, |_| prepare(), edit)?
            }
            _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "too many keys")),
        }
        Ok(())
    }

    // Group keys by shard; the low bits preserve submission order within a
    // shard. Hold every guard before the first mutation, and release every
    // guard before destroying retired buffers.
    // Keep the sorting and guard arrays off the single-key and two-key call frames.
    #[inline(never)]
    fn edit_batch<'a, const N: usize, const WAL: bool, C>(
        &self,
        count: usize,
        key: impl Fn(usize) -> &'a [u8],
        prepare: impl FnOnce(&[bool]) -> io::Result<C>,
        mut edit: impl FnMut(&mut C, usize, &mut TableWrite<'_>, u64) -> Option<table::RetiredPayload>,
    ) -> io::Result<()> {
        let mut hashes = [0; N];
        let mut routes = [0u32; N];
        let routes = &mut routes[..count];
        for (i, route) in routes.iter_mut().enumerate() {
            let hash = self.hash.hash_bytes(key(i));
            hashes[i] = hash;
            *route = batch_route(self.shard_id(hash), i);
        }
        routes.sort_unstable();
        let mut retired = Vec::new();
        let mut tables = [const { None }; N];
        for (slot, group) in tables.iter_mut().zip(shard_groups(routes)) {
            *slot = Some(self.shards[route_shard(group[0])].table.write());
        }
        // A durable replacement must log the live protection bit before the
        // first edit. Sample expiry once, after acquiring the entire write set.
        #[cfg(not(feature = "persistence"))]
        let protected = [false; N];
        #[cfg(feature = "persistence")]
        let mut protected = [false; N];
        #[cfg(feature = "persistence")]
        if WAL {
            let now = Instant::now();
            for (table, group) in tables.iter().zip(shard_groups(routes)) {
                let table = table.as_ref().unwrap();
                for &route in group {
                    let i = route_position(route);
                    protected[i] = table.protected_at(hashes[i], key(i), now);
                }
            }
        }
        let mut context = prepare(&protected[..count])?;
        for (table, group) in tables.iter_mut().zip(shard_groups(routes)) {
            let table = table.as_mut().unwrap();
            for &route in group {
                let i = route_position(route);
                retired.extend(edit(&mut context, i, table, hashes[i]));
                #[cfg(feature = "persistence")]
                if WAL && protected[i] {
                    table.overwrite_metadata(hashes[i], key(i), true);
                }
            }
        }
        drop(tables);
        drop(retired);
        Ok(())
    }
    pub fn remove_many(&self, keys: Vec<Vec<u8>>) -> io::Result<usize> {
        self.remove_key_slice(&keys)
    }

    /// Atomically delete keys borrowed for the duration of this call.
    pub fn remove_many_borrowed(&self, keys: &[&[u8]]) -> io::Result<usize> {
        self.remove_key_slice(keys)
    }

    fn remove_key_slice<K: AsRef<[u8]>>(&self, keys: &[K]) -> io::Result<usize> {
        if let [key] = keys {
            #[cfg(feature = "search")]
            {
                let key = key.as_ref();
                let pending = self.prepare_write(key);
                // Admit and remove under the same shard guard. Catalog changes,
                // paused expiry and observers retain the indexed update protocol.
                if self.search.generation() == 0
                    && self.lazy_expiry_enabled()
                    && !pending.1.needs_external_observation()
                    && !Self::search_metadata_key(key)
                {
                    return self.delete_prepared(key, pending).map(usize::from);
                }
            }
            #[cfg(feature = "search")]
            return crate::native::search::order::update(
                self,
                key.as_ref(),
                crate::native::WriteIntent::All,
                |row| {
                    (
                        if row.is_some() {
                            Change::Delete
                        } else {
                            Change::Keep
                        },
                        usize::from(row.is_some()),
                    )
                },
            );
            #[cfg(not(feature = "search"))]
            return self.delete(key.as_ref()).map(usize::from);
        }
        let result = self.remove_keys_after(keys, || Ok(None));
        #[cfg(feature = "search")]
        if result
            .as_ref()
            .is_err_and(crate::native::search::order::deferred)
        {
            let keys: Vec<_> = keys.iter().map(AsRef::as_ref).collect();
            return crate::native::search::order::remove_many(self, &keys);
        }
        result
    }

    pub(crate) fn remove_keys_after<K: AsRef<[u8]>>(
        &self,
        keys: &[K],
        prepare: impl FnOnce() -> io::Result<Option<Instant>>,
    ) -> io::Result<usize> {
        let mut count = 0;
        self.edit_keys(
            keys.len(),
            |i| keys[i].as_ref(),
            || {
                #[cfg(feature = "search")]
                crate::native::search::order::admit_unindexed(
                    &self.search,
                    keys.iter().map(AsRef::as_ref),
                )?;
                prepare()
            },
            |now, i, table, hash| {
                let bucket = table.find(hash, keys[i].as_ref())?;
                if table
                    .bucket_deadline(bucket)
                    .is_none_or(|at| at > clock::cached(now)())
                {
                    count += 1;
                } else if !self.lazy_expiry_enabled() {
                    return None;
                }
                table.touch(keys[i].as_ref());
                let old = table.remove(bucket);
                self.note_search_catalog(keys[i].as_ref(), None);
                old
            },
        )?;
        Ok(count)
    }

    // Assign each input position its guard slot. Every path locks in ascending
    // shard order and finishes acquisition before reading a row or sampling time.
    fn lock_snapshot_shards<'a>(
        &'a self,
        hashes: &[u64],
        tables: &mut [Option<parking_lot::RwLockReadGuard<'a, Table>>],
        slots: &mut [u8],
    ) {
        const DIRECT_SHARDS: usize = 256;
        if self.shards.len() <= DIRECT_SHARDS {
            let mut required = [0u64; DIRECT_SHARDS / 64];
            for &hash in hashes {
                let shard = self.shard_id(hash);
                required[shard / 64] |= 1 << (shard % 64);
            }
            let mut guards = tables.iter_mut().enumerate();
            let mut slot_for = [0u8; DIRECT_SHARDS];
            for (group, mut bits) in required.into_iter().enumerate() {
                while bits != 0 {
                    let shard = group * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let (slot, guard) = guards.next().unwrap();
                    *guard = Some(self.shards[shard].table.read());
                    slot_for[shard] = slot as u8;
                }
            }
            for (slot, &hash) in slots.iter_mut().zip(hashes) {
                *slot = slot_for[self.shard_id(hash)];
            }
            return;
        }
        let mut routes = [0u32; MAX_READ_KEYS];
        let routes = &mut routes[..hashes.len()];
        for (i, (route, &hash)) in routes.iter_mut().zip(hashes).enumerate() {
            *route = batch_route(self.shard_id(hash), i);
        }
        routes.sort_unstable();
        for (slot, group) in shard_groups(routes).enumerate() {
            tables[slot] = Some(self.shards[route_shard(group[0])].table.read());
            for &route in group {
                slots[route_position(route)] = slot as u8;
            }
        }
    }
    /// Release spare hash table capacity after a sustained reduction in resident keys.
    /// This explicit maintenance locks each shard separately. Rehashing a sparse
    /// table may allocate and move rows, and subsequent growth can allocate again.
    /// Heap-backed payloads retain their allocations and all deadlines are preserved.
    pub fn shrink_to_fit(&self) {
        for shard in &self.shards {
            let mut guard = shard.table.write();
            let old = guard.release_images();
            guard.shrink_to_fit(&self.hash);
            drop(guard);
            drop(old);
        }
    }

    pub fn sweep(&self) -> io::Result<()> {
        self.sweep_budget(8);
        Ok(())
    }

    pub fn sweep_budget(&self, budget: usize) -> crate::SweepStats {
        let n = self.shards.len().min(budget);
        let mut stats = crate::SweepStats {
            shards: n,
            ..Default::default()
        };
        if n == 0 {
            return stats;
        }
        let start = self.cursor.fetch_add(n, Ordering::Relaxed);
        // Sample one shard per tick, including permanent-only stores. A
        // busy shard waits for the next rotation. The 1/8 low watermark
        // leaves a wide gap to hashbrown's 7/8 growth threshold.
        let reclaim = (start / self.shards.len()) % n;
        if !self.ever_had_deadline.load(Ordering::Acquire) {
            let s = &self.shards[start.wrapping_add(reclaim) & (self.shards.len() - 1)];
            if let Some(mut table) = s.table.try_write() {
                table.reclaim_sparse_short(&self.hash);
            }
            return stats;
        }
        let now = Instant::now();
        let tick = self.tick(now);
        for off in 0..n {
            let s = &self.shards[start.wrapping_add(off) & (self.shards.len() - 1)];
            let short = s.short_deadline.load(Ordering::Acquire);
            let due = short <= tick || s.long_deadline.load(Ordering::Acquire) <= tick;
            let reclaim_short = off == reclaim && short > tick && short != NEVER;
            let mut t = if due {
                s.table.write()
            } else if off == reclaim
                && let Some(t) = s.table.try_write()
            {
                t
            } else {
                continue;
            };
            let mut expired = Vec::new();
            if due {
                let before = t.len();
                for (long, hint) in [(false, &s.short_deadline), (true, &s.long_deadline)] {
                    if hint.load(Ordering::Relaxed) <= tick {
                        let mut earliest = None;
                        stats.examined += t.reap(
                            long,
                            now,
                            |at| earliest = Some(earliest.map_or(at, |old: Instant| old.min(at))),
                            &mut expired,
                            |key| self.note_search_catalog(key, None),
                        );
                        hint.store(
                            earliest.map_or(NEVER, |at| self.tick(at)),
                            Ordering::Release,
                        );
                    }
                }
                stats.removed += before - t.len();
            }
            if off == reclaim {
                t.reclaim_sparse_short(&self.hash);
            }
            // A busy long-key table must not postpone short-key reclamation.
            if reclaim_short && t.reclaim_idle_deadlines() {
                s.short_deadline.fetch_min(tick, Ordering::Release);
            }
            drop(t);
            drop(expired);
        }
        stats
    }
}
