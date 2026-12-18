#[cfg(target_os = "linux")]
use super::Committer;
use super::{OrderedBatch, PersistentStore};
use crate::SweepStats;
use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

/// Publish to memory after reserving an ordinary WAL position and wait for
/// the selected OS write (false) or sync (true) before returning success.
/// Concurrent readers may observe an unacknowledged change. After I/O fails,
/// all future access is fenced until reopen, which restores complete frames.
/// A callback must not make its own externally visible acknowledgement.
/// A new directory uses the ordinary WAL. Existing extent stores are rejected.
pub struct PublishFirstStore<const SYNC: bool>(PersistentStore<SYNC>);

impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn ordinary(&self) -> &crate::commit::Committer<SYNC> {
        // The caller has excluded extent roots before accessing the ordinary journal.
        #[cfg(target_os = "linux")]
        {
            let Committer::Original(journal) = &self.journal else {
                unreachable!("extent on ordinary-only handle")
            };
            journal
        }
        #[cfg(not(target_os = "linux"))]
        {
            &self.journal
        }
    }
}

impl<const SYNC: bool> crate::MemoryIntrospection for PublishFirstStore<SYNC> {
    fn track_access(&self, word: u32) -> Option<Box<crate::AccessState>> {
        crate::MemoryIntrospection::track_access(&self.0, word)
    }
    fn access_config(&self) -> crate::AccessConfig {
        crate::MemoryIntrospection::access_config(&self.0)
    }
    fn configure_access(&self, config: crate::AccessConfig) -> io::Result<()> {
        crate::MemoryIntrospection::configure_access(&self.0, config)
    }
    fn track_memory_limit(&self, enabled: bool) {
        crate::MemoryIntrospection::track_memory_limit(&self.0, enabled);
    }
    fn memory_allocated(&self) -> io::Result<usize> {
        crate::MemoryIntrospection::memory_allocated(&self.0)
    }
    fn memory_usage(&self) -> io::Result<crate::MemoryUsage> {
        crate::MemoryIntrospection::memory_usage(&self.0)
    }
    fn key_memory(&self, key: &[u8]) -> io::Result<Option<crate::KeyMemory>> {
        crate::MemoryIntrospection::key_memory(&self.0, key)
    }
    fn eviction_candidates(
        &self,
        cursor: u64,
        count: usize,
    ) -> io::Result<(u64, Vec<crate::EvictionCandidate>)> {
        crate::MemoryIntrospection::eviction_candidates(&self.0, cursor, count)
    }
    fn reclaim_memory(&self) -> io::Result<()> {
        crate::MemoryIntrospection::reclaim_memory(&self.0)
    }
    fn defer_reclaim(&self) -> io::Result<()> {
        crate::MemoryIntrospection::defer_reclaim(&self.0)
    }
}

impl<const SYNC: bool> PublishFirstStore<SYNC> {
    #[doc(hidden)]
    pub fn opaque_search_catalog(&self) -> bool {
        self.0.opaque_search_catalog()
    }
    #[cfg(feature = "search")]
    pub fn search_cache(&self) -> &crate::native::search::order::Cache {
        self.0.search_cache()
    }
    /// A whole-keyspace atomic command uses the existing WAL-before-publication
    /// scope. It is independent of document indexing and does not change the
    /// early publication contract of ordinary ordered batches.
    pub fn transaction_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.0.transaction_scope_with_publish(run, published)
    }
    pub fn transaction_replay_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.0.transaction_replay_scope_with_publish(run, published)
    }
    #[cfg(feature = "search")]
    pub fn search_transaction_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.search_transaction_scope_with_publish(run, || {})
    }
    /// Search scopes already use the WAL-before-publication contract. Notify
    /// after that barrier and all edits, with every shard guard still held.
    /// This does not alter the early publication of `ordered_batch`.
    #[cfg(feature = "search")]
    pub fn search_transaction_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_with_publish(run, published)
    }
    /// Authoritative replay uses the same WAL-before-publication contract as
    /// the existing Search scope; ordinary ordered batches remain unchanged.
    #[cfg(feature = "search")]
    pub fn search_transaction_replay_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_replay_scope_with_publish(run, published)
    }
    #[cfg(feature = "key-watch")]
    #[doc(hidden)]
    pub fn observe_keys(&self, observer: &std::sync::Arc<crate::KeyObserver>) -> io::Result<()> {
        self.0.observe_keys(observer)
    }

    pub(crate) fn native_expiry_note(&self, key: &[u8]) {
        self.0.native_expiry_note(key);
    }
    pub fn bitmap_default_roaring(&self) -> bool {
        self.0.bitmap_default_roaring()
    }
    pub fn bitmap_roaring(&self) -> bool {
        self.0.bitmap_roaring()
    }
    pub fn set_bitmap_default_roaring(&self, enabled: bool) {
        self.0.set_bitmap_default_roaring(enabled);
    }
    pub fn array_config(&self) -> crate::native::ArrayConfig {
        self.0.array_config()
    }
    pub fn stream_config(&self) -> crate::native::StreamConfig {
        self.0.stream_config()
    }
    pub fn set_array_config(&self, config: crate::native::ArrayConfig) -> io::Result<()> {
        self.0.set_array_config(config)
    }
    pub fn set_stream_config(&self, config: crate::native::StreamConfig) -> io::Result<()> {
        self.0.set_stream_config(config)
    }
    pub(crate) fn native_expiry_enable(&self, enabled: bool) {
        self.0.native_expiry_enable(enabled);
    }
    pub(crate) fn native_expiry_enabled(&self) -> bool {
        self.0.native_expiry_enabled()
    }
    #[cfg(feature = "replication")]
    pub(crate) fn native_expiry_replica(&self, replica: bool) {
        self.0.native_expiry_replica(replica);
    }
    pub(crate) fn native_expiry_pause(&self, until: u64) {
        self.0.native_expiry_pause(until);
    }
    pub(crate) fn native_expiry_lazy_enabled(&self) -> bool {
        self.0.native_expiry_lazy_enabled()
    }
    pub(crate) fn native_expiry_sweep(&self, budget: usize) -> io::Result<usize> {
        self.0.native_expiry_sweep(self, budget)
    }
    pub(crate) fn native_expiry_sweep_all(&self, budget: usize) -> io::Result<()> {
        self.0
            .native_expiry_sweep_with(self, budget, || self.sweep(8).map(drop))
            .map(drop)
    }
    #[cfg(feature = "search")]
    #[doc(hidden)]
    pub fn index_snapshot(
        &self,
        previous: &[crate::native::search::ShardStamp],
        visit: impl FnMut(usize, Option<crate::native::search::IndexDocument<'_>>) -> io::Result<bool>,
    ) -> io::Result<Vec<crate::native::search::ShardStamp>> {
        self.0.index_snapshot(previous, visit)
    }
    pub fn visit_live_rows(
        &self,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.0.visit_live_rows(visit)
    }
    #[doc(hidden)]
    pub fn scan_keys(
        &self,
        cursor: u64,
        count: usize,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.0.scan_keys(cursor, count, visit)
    }

    #[cfg(test)]
    pub(crate) fn test_committer(&self) -> &crate::commit::Committer<SYNC> {
        self.0.ordinary()
    }

    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::open_with_shards(path, crate::default_shard_count())
    }
    pub fn open_with_shards(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        PersistentStore::open_default::<true>(path.as_ref(), shards, false).map(Self)
    }
    #[cfg(feature = "fixed-clock")]
    pub fn open_with_shards_and_clock(
        path: impl AsRef<Path>,
        shards: usize,
        clock: crate::FixedClock,
    ) -> io::Result<Self> {
        let (wall, mono) = clock
            .sample()
            .ok_or_else(|| super::invalid("clock range"))?;
        PersistentStore::open_at::<true>(path.as_ref(), shards, wall, mono, false, Some(clock))
            .map(Self)
    }

    /// Execute the same bounded, ordered commands as PersistentStore::ordered_batch.
    /// The group becomes visible before waiting for the ordinary WAL. A no-op
    /// still waits for earlier writes on which its result may depend.
    pub fn ordered_batch<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&mut OrderedBatch<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0.execute_ordered::<true, R>(keys, run)
    }
    pub fn read<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.0.read(key, read)
    }
    pub fn read_entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<crate::EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.0.read_entry(key, read)
    }
    pub fn read_entry_at<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<crate::EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.0.read_entry_at(key, at, read)
    }
    pub fn read_entry_no_expire_at<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<crate::EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.0.read_entry_no_expire_at(key, at, read)
    }

    pub(crate) fn wall_time_millis(&self) -> u64 {
        crate::native::NativeBackend::native_time_millis(&self.0)
    }
    pub fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.0.read_many_dyn(keys, read)
    }
    pub fn read_many_all<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.0.read_many_all(keys, read)
    }
    pub fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        self.0.expiration(key)
    }
    pub fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.0.ttl(key)
    }
    pub fn sweep(&self, budget: usize) -> io::Result<SweepStats> {
        self.0.sweep(budget)
    }

    /// Make every position visible at entry durable, including those for
    /// which another caller is still awaiting its acknowledgement.
    pub fn durability_barrier(&self) -> io::Result<()> {
        let journal = self.0.ordinary();
        journal.drain_visible()?;
        if SYNC {
            self.0.healthy()
        } else {
            journal.sync_prefix()
        }
    }
    pub fn checkpoint(&self) -> io::Result<()> {
        self.0
            .checkpoint_after(|| self.0.ordinary().drain_visible())
    }
}

// Once admitted, the table publishes the staged images under its shard guards.
// An unexpected unwind between admission and completion fences other callers.
pub(super) struct Ticket<'a, const SYNC: bool> {
    journal: &'a crate::commit::Committer<SYNC>,
    at: u64,
    armed: bool,
}
impl<'a, const SYNC: bool> Ticket<'a, SYNC> {
    pub(super) fn new(journal: &'a crate::commit::Committer<SYNC>, at: u64) -> Self {
        Self {
            journal,
            at,
            armed: true,
        }
    }
    pub(super) fn complete(mut self) -> io::Result<()> {
        let result = self.journal.complete_visible(self.at);
        self.armed = false;
        result
    }
}
impl<const SYNC: bool> Drop for Ticket<'_, SYNC> {
    fn drop(&mut self) {
        if self.armed {
            self.journal.fence();
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    #[test]
    fn rejects_an_existing_extent_generation_before_recovery() {
        let dir = std::env::temp_dir().join(format!("nazo-early-extent-{}", std::process::id()));
        let extent = PersistentStore::<true>::open_parallel_with_shards(&dir, 4).unwrap();
        extent.put(b"key", b"kept", None).unwrap();
        drop(extent);
        let before = std::fs::read(dir.join("state.wal")).unwrap();
        assert!(
            matches!(PublishFirstStore::<false>::open(&dir),Err(e) if e.kind()==io::ErrorKind::Unsupported)
        );
        assert_eq!(std::fs::read(dir.join("state.wal")).unwrap(), before);
        let db = PersistentStore::<true>::open_with_shards(&dir, 4).unwrap();
        db.read(b"key", |v| assert_eq!(v, Some(b"kept".as_slice())))
            .unwrap();
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
