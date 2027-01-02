//! Embedded storage handles and written prefixes.

use super::Journal;
#[cfg(feature = "fixed-clock")]
use super::invalid;
#[cfg(target_os = "linux")]
use super::overlap;
use super::{
    BytePreparedRead, ByteStore, CheckpointCut, Committer, Duration, EntryRef, Instant, Path,
    Recovery, SweepStats, SystemTime, io,
};

/// Sync each acknowledged transaction before publishing its effects.
pub type DurableStore = PersistentStore<true>;
/// Publish after the complete OS write. A written prefix can be synchronized explicitly.
pub type WriteStore = PersistentStore<false>;
pub type DurablePreparedRead<'a> = PersistentPreparedRead<'a, true>;
pub type WritePreparedRead<'a> = PersistentPreparedRead<'a, false>;

/// A fixed completed prefix tied to the open WriteStore which issued it.
#[derive(Clone, Copy)]
pub struct WrittenPrefix<'a> {
    owner: &'a Committer<false>,
    sequence: u64,
}
impl WrittenPrefix<'_> {
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn sync(&self) -> io::Result<()> {
        self.owner.sync_prefix()
    }
}
impl PersistentStore<false> {
    pub fn written_prefix(&self) -> io::Result<WrittenPrefix<'_>> {
        Ok(WrittenPrefix {
            owner: &self.journal,
            sequence: self.journal.written_prefix()?,
        })
    }
    pub fn sync(&self) -> io::Result<()> {
        self.written_prefix()?.sync()
    }
}

/// The same byte table as in-memory collections, plus this instance's journal.
/// Callbacks execute once under the affected shard guards and must not re-enter.
/// A failed journal closes admission until the store is reopened.
pub struct PersistentStore<const SYNC: bool> {
    pub(super) inner: ByteStore,
    #[cfg(target_os = "linux")]
    pub(super) put_lanes: Box<[std::sync::OnceLock<Box<overlap::Lane>>]>,
    pub(super) journal: Committer<SYNC>,
    pub(super) checkpoint: parking_lot::Mutex<Option<CheckpointCut>>,
    #[cfg(feature = "fixed-clock")]
    pub(super) clock: Option<crate::FixedClock>,
}

/// A prehashed read still checks journal health and the live entry on each call.
pub struct PersistentPreparedRead<'a, const SYNC: bool> {
    prepared: BytePreparedRead<'a>,
    journal: &'a Committer<SYNC>,
}
impl<const SYNC: bool> PersistentPreparedRead<'_, SYNC> {
    pub fn read<R>(&self, f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.journal.healthy()?;
        let mut pending = Some(f);
        self.prepared.read(|value| {
            self.journal.healthy()?;
            Ok(pending.take().unwrap()(value))
        })
    }
}

impl<const SYNC: bool> crate::MemoryIntrospection for PersistentStore<SYNC> {
    fn key_shard(&self, key: &[u8]) -> Option<usize> {
        crate::MemoryIntrospection::key_shard(&self.inner, key)
    }
    fn track_access(&self, word: u32) -> Option<Box<crate::AccessState>> {
        crate::MemoryIntrospection::track_access(&self.inner, word)
    }
    fn access_config(&self) -> crate::AccessConfig {
        self.inner.access_config()
    }
    fn configure_access(&self, config: crate::AccessConfig) -> io::Result<()> {
        self.healthy()?;
        self.inner.configure_access(config)
    }
    fn track_memory_limit(&self, enabled: bool) {
        crate::MemoryIntrospection::track_memory_limit(&self.inner, enabled);
    }
    fn memory_allocated(&self) -> io::Result<usize> {
        self.healthy()?;
        crate::MemoryIntrospection::memory_allocated(&self.inner)
    }
    fn memory_usage(&self) -> io::Result<crate::MemoryUsage> {
        self.healthy()?;
        Ok(self.inner.memory_usage())
    }
    fn key_memory(&self, key: &[u8]) -> io::Result<Option<crate::KeyMemory>> {
        self.healthy()?;
        Ok(self.inner.key_memory(key))
    }
    fn eviction_candidates(
        &self,
        cursor: u64,
        count: usize,
    ) -> io::Result<(u64, Vec<crate::EvictionCandidate>)> {
        self.healthy()?;
        self.inner.eviction_candidates(cursor, count)
    }
    fn reclaim_memory(&self) -> io::Result<()> {
        self.healthy()?;
        crate::MemoryIntrospection::reclaim_memory(&self.inner)
    }
    fn defer_reclaim(&self) -> io::Result<()> {
        self.healthy()?;
        crate::MemoryIntrospection::defer_reclaim(&self.inner)
    }
}

impl<const SYNC: bool> PersistentStore<SYNC> {
    #[doc(hidden)]
    pub fn opaque_search_catalog(&self) -> bool {
        self.inner.opaque_search_catalog()
    }
    #[cfg(feature = "search")]
    pub fn search_cache(&self) -> &crate::native::search::order::Cache {
        self.inner.search_cache()
    }
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::open_with_shards(path, crate::default_shard_count())
    }
    pub fn open_with_shards(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        #[cfg(feature = "fixed-clock")]
        {
            Self::open_with_shards_and_clock(path, shards, crate::FixedClock::shared())
        }
        #[cfg(not(feature = "fixed-clock"))]
        {
            Self::open_at(path.as_ref(), shards, SystemTime::now(), Instant::now())
        }
    }
    #[cfg(feature = "fixed-clock")]
    pub fn open_with_shards_and_clock(
        path: impl AsRef<Path>,
        shards: usize,
        clock: crate::FixedClock,
    ) -> io::Result<Self> {
        let (wall, mono) = clock.sample().ok_or_else(|| invalid("clock range"))?;
        Self::open_at(path.as_ref(), shards, wall, mono, Some(clock))
    }
    pub(super) fn open_at(
        path: &Path,
        shards: usize,
        wall: SystemTime,
        mono: Instant,
        #[cfg(feature = "fixed-clock")] clock: Option<crate::FixedClock>,
    ) -> io::Result<Self> {
        let mut inner = ByteStore::new(shards);
        let fixed_dir = path.join(crate::journal::fixed::DIR);
        let mut replay = Recovery::new(&mut inner, Some(&fixed_dir), wall, mono);
        let (path, lock) = crate::journal::lock_directory(path)?;
        let raw = Journal::open_locked(path, lock, |file| replay.ordinary(file))?;
        #[cfg(target_os = "linux")]
        let overlap = SYNC && !raw.memory_filesystem();
        let journal = Committer::new(raw);
        inner.mark_native_expiry_rebuild();
        #[cfg(feature = "search")]
        inner.rebuild_search_cache();
        Ok(Self {
            #[cfg(target_os = "linux")]
            put_lanes: (0..if overlap { shards } else { 0 })
                .map(|_| std::sync::OnceLock::new())
                .collect(),
            journal,
            checkpoint: parking_lot::Mutex::new(None),
            inner,
            #[cfg(feature = "fixed-clock")]
            clock,
        })
    }
    #[cfg(all(test, feature = "vector"))]
    pub(crate) fn last_vector_restore_used_graph(&self) -> bool {
        self.inner.last_vector_restore_used_graph()
    }
    pub(super) fn healthy(&self) -> io::Result<()> {
        self.journal.healthy()
    }
    pub(crate) fn native_expiry_note(&self, key: &[u8]) {
        self.inner.note_subexpiry(key);
    }
    pub fn bitmap_default_roaring(&self) -> bool {
        self.inner.bitmap_default_roaring()
    }
    pub fn bitmap_roaring(&self) -> bool {
        self.inner.bitmap_roaring()
    }
    pub fn set_bitmap_default_roaring(&self, enabled: bool) {
        self.inner.set_bitmap_default_roaring(enabled);
    }
    pub fn array_config(&self) -> crate::native::ArrayConfig {
        self.inner.array_config()
    }
    pub fn stream_config(&self) -> crate::native::StreamConfig {
        self.inner.stream_config()
    }
    pub fn set_array_config(&self, config: crate::native::ArrayConfig) -> io::Result<()> {
        self.inner.set_array_config(config)
    }
    pub fn set_stream_config(&self, config: crate::native::StreamConfig) -> io::Result<()> {
        self.inner.set_stream_config(config)
    }
    pub(crate) fn native_expiry_enable(&self, enabled: bool) {
        self.inner.set_active_expiry(enabled);
    }
    pub(crate) fn native_expiry_enabled(&self) -> bool {
        self.inner.active_expiry_enabled()
    }
    #[cfg(feature = "replication")]
    pub(crate) fn native_expiry_replica(&self, replica: bool) {
        self.inner.set_replica_mode(replica);
    }
    pub(crate) fn native_expiry_pause(&self, until: u64) {
        self.inner.set_expiry_pause(until);
    }
    pub(crate) fn native_expiry_lazy_enabled(&self) -> bool {
        self.inner.lazy_expiry_enabled()
    }
    pub(crate) fn native_expiry_sweep(
        &self,
        backend: &impl crate::native::NativeBackend,
        budget: usize,
    ) -> io::Result<usize> {
        self.healthy()?;
        self.inner.sweep_native_expiry(backend, budget)
    }
    pub(crate) fn native_expiry_sweep_with(
        &self,
        backend: &impl crate::native::NativeBackend,
        budget: usize,
        sweep_keys: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<usize> {
        self.healthy()?;
        self.inner
            .sweep_native_expiry_with(backend, budget, sweep_keys)
    }
    pub(super) fn fixed_deadline_mapping(&self) -> bool {
        #[cfg(feature = "fixed-clock")]
        {
            self.clock.is_some()
        }
        #[cfg(not(feature = "fixed-clock"))]
        {
            false
        }
    }
    pub(crate) fn times(&self) -> io::Result<(SystemTime, Instant)> {
        #[cfg(feature = "fixed-clock")]
        if let Some(clock) = self.clock {
            return clock.sample().ok_or_else(|| invalid("clock range"));
        }
        Ok((SystemTime::now(), Instant::now()))
    }
    pub fn durability_barrier(&self) -> io::Result<()> {
        if self.journal.capturing() {
            self.journal.control(false);
            return self.healthy();
        }
        if SYNC {
            return self.healthy();
        }
        self.journal.written_prefix()?;
        self.journal.sync_prefix()
    }
    pub fn prepare_read<'a>(&'a self, key: &'a [u8]) -> PersistentPreparedRead<'a, SYNC> {
        PersistentPreparedRead {
            prepared: self.inner.prepare_read(key),
            journal: &self.journal,
        }
    }
    pub fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.healthy()?;
        let mut pending = Some(f);
        self.inner.read(key, |entry| {
            self.healthy()?;
            Ok(pending.take().unwrap()(entry))
        })
    }
    pub fn read_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.healthy()?;
        let mut pending = Some(read);
        self.inner.read_entry(key, |entry| {
            self.healthy()?;
            Ok(pending.take().unwrap()(entry))
        })
    }
    pub fn read_entry_at<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.healthy()?;
        let mut pending = Some(read);
        self.inner.read_entry_at(key, at, |entry| {
            self.healthy()?;
            Ok(pending.take().unwrap()(entry))
        })
    }
    /// Pure presence probe used by routing and control operations.
    pub fn read_entry_no_expire_at<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        let mut pending = Some(read);
        self.inner.read_entry_no_expire_at(key, at, |entry| {
            self.healthy()?;
            Ok(pending.take().unwrap()(entry))
        })
    }
    pub fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        self.healthy()?;
        let deadline = self.inner.expiration(key);
        self.healthy()?;
        Ok(deadline)
    }
    /// Inspect a deadline at the command's observation time without touching LRU/LFU.
    pub fn peek_expiration_at(
        &self,
        key: &[u8],
        now: Instant,
    ) -> io::Result<Option<Option<Instant>>> {
        self.healthy()?;
        let deadline = self.inner.peek_expiration_at(key, now);
        self.healthy()?;
        Ok(deadline)
    }
    pub fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.healthy()?;
        let ttl = self.inner.ttl(key);
        self.healthy()?;
        Ok(ttl)
    }
    pub(crate) fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        self.healthy()?;
        let present = self.inner.contains_key(key);
        self.healthy()?;
        Ok(present)
    }
    /// Count live keys under the same guards as a multi-key read.
    pub fn count_existing(&self, keys: &[&[u8]]) -> io::Result<usize> {
        self.healthy()?;
        let count = self.inner.count_existing(keys)?;
        self.healthy()?;
        Ok(count)
    }
    pub fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        if keys.len() > crate::MAX_READ_KEYS {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too many keys"));
        }
        self.read_many_all(keys, f)
    }

    pub fn read_many_all<R>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.healthy()?;
        let mut pending = Some(f);
        let result = self.inner.read_many_all(keys, |entries| {
            self.healthy()?;
            Ok::<_, io::Error>(pending.take().unwrap()(entries))
        })??;
        self.healthy()?;
        Ok(result)
    }
    #[cfg(feature = "search")]
    #[doc(hidden)]
    pub fn index_snapshot(
        &self,
        previous: &[crate::native::search::ShardStamp],
        visit: impl FnMut(usize, Option<crate::native::search::IndexDocument<'_>>) -> io::Result<bool>,
    ) -> io::Result<Vec<crate::native::search::ShardStamp>> {
        self.healthy()?;
        self.inner.index_snapshot(previous, visit)
    }
    #[cfg(feature = "search")]
    #[doc(hidden)]
    pub fn index_entries(
        &self,
        previous: &[crate::native::search::ShardStamp],
        visit: impl FnMut(usize, Option<(&[u8], &[u8], Option<Instant>)>) -> io::Result<bool>,
    ) -> io::Result<Vec<crate::native::search::ShardStamp>> {
        self.healthy()?;
        self.inner.index_entries(previous, visit)
    }
    pub fn visit_live_rows(
        &self,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.healthy()?;
        self.inner.visit_live_rows(visit)
    }
    #[doc(hidden)]
    pub fn visit_live_keys(
        &self,
        visit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.healthy()?;
        self.inner.visit_live_keys(visit)
    }
    #[doc(hidden)]
    pub fn scan_keys_only(
        &self,
        cursor: u64,
        count: usize,
        visit: impl FnMut(&[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.healthy()?;
        self.inner.scan_keys_only(cursor, count, visit)
    }
    #[doc(hidden)]
    pub fn scan_keys(
        &self,
        cursor: u64,
        count: usize,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.healthy()?;
        self.inner.scan_keys(cursor, count, visit)
    }

    #[cfg(feature = "key-watch")]
    #[doc(hidden)]
    pub fn watch_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<crate::KeyWatch>> {
        self.healthy()?;
        self.inner.watch_keys(keys)
    }

    #[cfg(feature = "key-watch")]
    #[doc(hidden)]
    pub fn observe_keys(&self, observer: &std::sync::Arc<crate::KeyObserver>) -> io::Result<()> {
        self.healthy()?;
        self.inner.observe_keys(observer);
        Ok(())
    }

    pub fn sweep(&self, budget: usize) -> io::Result<SweepStats> {
        self.healthy()?;
        Ok(self.inner.sweep_budget(budget))
    }
    pub fn shrink_to_fit(&self) -> io::Result<()> {
        self.healthy()?;
        self.inner.shrink_to_fit();
        Ok(())
    }
    pub fn resident_len(&self) -> io::Result<usize> {
        self.healthy()?;
        Ok(self.inner.resident_len())
    }
}
