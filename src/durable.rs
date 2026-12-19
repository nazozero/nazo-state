//! Persistent byte transactions with selectable visibility and acknowledgement boundaries.
mod byte_recovery;
mod edit;
mod recovery;
#[cfg(test)]
mod renewal_tests;
pub(crate) use recovery::Recovery;
#[cfg(test)]
mod field_tests;
mod ordered;
#[cfg(test)]
mod patch_tests;
mod pipeline;
mod publish_first;
pub use pipeline::CommitPort;
#[cfg(all(test, feature = "fixed-clock"))]
mod replay_prefix_tests;
pub use ordered::OrderedBatch;
pub use publish_first::PublishFirstStore;
#[cfg(target_os = "linux")]
mod overlap;
use crate::byte_memory::{BytePreparedRead, detached_value};
#[cfg(not(target_os = "linux"))]
use crate::commit::Committer;
#[cfg(any(test, not(target_os = "linux")))]
use crate::journal::Journal;
#[cfg(target_os = "linux")]
use crate::route::Committer;
use crate::{ByteStore, Change, EntryRef, SweepStats};
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::Path,
    time::{Duration, Instant, SystemTime},
};

// Serde encodes SystemTime as (seconds since the Unix epoch, nanoseconds),
// the same Postcard layout as Duration. Windows SystemTime has 100 ns ticks;
// keep all the bits on the wire until the mapping to a monotonic deadline.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "Duration")]
struct WireStamp(Duration);

#[cfg(windows)]
impl TryFrom<Duration> for WireStamp {
    type Error = &'static str;

    fn try_from(stamp: Duration) -> Result<Self, Self::Error> {
        // Postcard's original Unix SystemTime tops out at (i64::MAX, 999_999_999).
        if stamp.as_secs() > i64::MAX as u64 {
            return Err("expiration exceeds the WAL timestamp range");
        }
        Ok(Self(stamp))
    }
}

#[cfg(not(windows))]
type WireStamp = SystemTime;

#[derive(Serialize, Deserialize)]
enum Operation<K, V, S = WireStamp> {
    Put {
        key: K,
        value: V,
        expires_at: Option<S>,
        no_evict: bool,
    },
    Delete {
        key: K,
    },
    Deadline {
        key: K,
        expires_at: S,
    },
    Field {
        key: K,
        offset: usize,
        bytes: V,
    },
    TimedField {
        key: K,
        offset: usize,
        expires_at: S,
        bytes: V,
    },
    Renew {
        key: K,
        value_len: usize,
        expires_at: Option<S>,
        no_evict: bool,
    },
    Suffix {
        key: K,
        old_len: usize,
        prefix: usize,
        bytes: V,
        expires_at: Option<S>,
    },
    SetDelta {
        key: K,
        prior: Option<usize>,
        len: usize,
        edits: Vec<(V, Option<u64>)>,
        expires_at: Option<S>,
        no_evict: bool,
    },
    SetMember {
        key: K,
        member: V,
        add: bool,
        before: usize,
        after: usize,
        expires_at: Option<S>,
    },
    HashDelta {
        key: K,
        prior: Option<usize>,
        len: usize,
        edits: Vec<(V, hash_redo::ResultField<V>)>,
        expires_at: Option<S>,
        no_evict: bool,
    },
    SequenceDelta {
        key: K,
        before: usize,
        after: usize,
        log: V,
        expires_at: Option<S>,
        no_evict: bool,
    },
    ScoreDelta {
        key: K,
        prior: Option<usize>,
        len: usize,
        edits: Vec<(V, Option<u64>)>,
        expires_at: Option<S>,
        no_evict: bool,
    },
}

impl Operation<&[u8], &[u8]> {
    fn replay(self, table: &mut ByteStore, wall: SystemTime, mono: Instant) -> io::Result<()> {
        match self {
            Self::Put {
                key,
                value,
                expires_at,
                no_evict,
            } => {
                let deadline = match expires_at {
                    None => None,
                    Some(stamp) => match recovered_deadline(stamp, wall, mono)? {
                        Some(at) => Some(at),
                        None => {
                            table.restore(key, None, None);
                            return Ok(());
                        }
                    },
                };
                table.restore(key, Some(value), deadline);
                table.restore_no_evict(key, no_evict)?;
            }
            Self::SetDelta {
                key,
                prior,
                len,
                edits,
                expires_at,
                no_evict,
            } => {
                let at = if let Some(stamp) = expires_at {
                    let Some(t) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    Some(t)
                } else {
                    None
                };
                set_redo::apply_delta(table, key, prior, len, &edits, at, no_evict)?;
            }
            Self::HashDelta {
                key,
                prior,
                len,
                edits,
                expires_at,
                no_evict,
            } => {
                let at = if let Some(stamp) = expires_at {
                    let Some(t) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    Some(t)
                } else {
                    None
                };
                hash_redo::apply_delta(table, key, prior, len, &edits, at, no_evict)?;
            }
            Self::SequenceDelta {
                key,
                before,
                after,
                log,
                expires_at,
                no_evict,
            } => {
                let at = if let Some(stamp) = expires_at {
                    let Some(t) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    Some(t)
                } else {
                    None
                };
                table.restore_sequences(key, before, at, log, after, no_evict)?;
            }
            Self::ScoreDelta {
                key,
                prior,
                len,
                edits,
                expires_at,
                no_evict,
            } => {
                let at = if let Some(stamp) = expires_at {
                    let Some(t) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    Some(t)
                } else {
                    None
                };
                zset_redo::apply_delta(table, key, prior, len, &edits, at, no_evict)?;
            }
            Self::SetMember {
                key,
                member,
                add,
                before,
                after,
                expires_at,
            } => {
                if let Some(stamp) = expires_at {
                    let Some(at) = recovered_deadline(stamp, wall, mono)? else {
                        table.restore(key, None, None);
                        return Ok(());
                    };
                    table.suspend_set_deadline(key, at)?;
                    replay_set(table, key, member, add, before, after)?;
                    table.resume_set_deadline(key, at)?;
                } else {
                    replay_set(table, key, member, add, before, after)?;
                }
            }
            Self::Delete { key } => table.restore(key, None, None),
            Self::Deadline { key, expires_at } => {
                if let Some(at) = recovered_deadline(expires_at, wall, mono)? {
                    table.restore_deadline(key, at, mono)?;
                } else {
                    table.restore(key, None, None);
                }
            }
            Self::Field { key, offset, bytes } => {
                table.restore_field(key, offset, bytes, None, mono)?
            }
            Self::Suffix {
                key,
                old_len,
                prefix,
                bytes,
                expires_at,
            } => {
                let at = match expires_at {
                    Some(stamp) => match recovered_deadline(stamp, wall, mono)? {
                        Some(at) => Some(at),
                        None => {
                            table.restore(key, None, None);
                            return Ok(());
                        }
                    },
                    None => None,
                };
                table.restore_suffix(key, old_len, prefix, bytes, at, mono)?;
            }
            Self::Renew { .. } => return Err(invalid("renewal outside ordinary WAL recovery")),
            Self::TimedField {
                key,
                offset,
                expires_at,
                bytes,
            } => {
                if let Some(at) = recovered_deadline(expires_at, wall, mono)? {
                    table.restore_field(key, offset, bytes, Some(at), mono)?;
                } else {
                    table.restore(key, None, None);
                }
            }
        }
        Ok(())
    }
}

fn recovered_deadline(
    stamp: WireStamp,
    wall: SystemTime,
    mono: Instant,
) -> io::Result<Option<Instant>> {
    #[cfg(not(windows))]
    let remaining = stamp.duration_since(wall).ok();
    #[cfg(windows)]
    let remaining = match wall.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(base) => stamp.0.checked_sub(base),
        Err(before) => Some(
            stamp
                .0
                .checked_add(before.duration())
                .ok_or_else(|| invalid("recovered deadline exceeds the monotonic clock range"))?,
        ),
    };
    match remaining {
        Some(remaining) if !remaining.is_zero() => mono
            .checked_add(remaining)
            .map(Some)
            .ok_or_else(|| invalid("recovered deadline exceeds the monotonic clock range")),
        _ => Ok(None),
    }
}

// A live compact record must imply a live replay predecessor at every restart
// wall time. Independent clock samples cannot prove this for two finite times.
fn can_shorten_deadline(old: Option<Instant>, new: Option<Instant>, fixed_clock: bool) -> bool {
    new.is_some_and(|new| old.is_none_or(|old| fixed_clock && new <= old))
}

impl<'a> Operation<Bytes<'a>, Bytes<'a>> {
    fn with_no_evict(mut self, enabled: bool) -> Self {
        if let Self::Put { no_evict, .. } | Self::Renew { no_evict, .. } = &mut self {
            *no_evict = enabled;
        }
        self
    }
    fn deadline_only(self, renew: bool) -> Self {
        // A full post-image spends exactly the value length beyond a renewal.
        // Avoid deferring a body cheaper than its key and recovery descriptor.
        if renew
            && let Self::Put { key, value, .. } = &self
            && value.0.len() <= key.0.len().saturating_add(recovery::RENEW_BASE_BYTES)
        {
            return self;
        }
        match self {
            Self::Put {
                key,
                value,
                expires_at,
                no_evict,
            } if renew => Self::Renew {
                key,
                value_len: value.0.len(),
                expires_at,
                no_evict,
            },
            Self::Put {
                key,
                expires_at: Some(expires_at),
                ..
            } => Self::Deadline { key, expires_at },
            // The deadline can pass between admission and serialization.
            op => op,
        }
    }
}

/// The existing Postcard WAL encodes byte sequences and byte slices identically.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);
impl Serialize for Bytes<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(self.0)
    }
}
type WalOp<'a> = Operation<Bytes<'a>, Bytes<'a>>;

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

struct CheckpointCut {
    prefix: u64,
    first_expiry: Option<Instant>,
}

/// The same byte table as in-memory collections, plus this instance's journal.
/// Callbacks execute once under the affected shard guards and must not re-enter.
/// A failed journal closes admission until the store is reopened.
pub struct PersistentStore<const SYNC: bool> {
    inner: ByteStore,
    #[cfg(target_os = "linux")]
    put_lanes: Box<[std::sync::OnceLock<Box<overlap::Lane>>]>,
    journal: Committer<SYNC>,
    checkpoint: parking_lot::Mutex<Option<CheckpointCut>>,
    checkpoint_capture: std::sync::atomic::AtomicU64,
    #[cfg(feature = "fixed-clock")]
    clock: Option<crate::FixedClock>,
}

/// A prehashed read still checks journal health and the live entry on each call.
pub struct PersistentPreparedRead<'a, const SYNC: bool> {
    prepared: BytePreparedRead<'a>,
    journal: &'a Committer<SYNC>,
}
impl<const SYNC: bool> PersistentPreparedRead<'_, SYNC> {
    pub fn read<R>(&self, f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        healthy(self.journal)?;
        let mut pending = Some(f);
        self.prepared.read(|value| {
            healthy(self.journal)?;
            Ok(pending.take().unwrap()(value))
        })
    }
}

impl<const SYNC: bool> crate::MemoryIntrospection for PersistentStore<SYNC> {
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

impl PersistentStore<true> {
    #[cfg(target_os = "linux")]
    pub fn open_parallel_with_shards(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        Self::open_default::<false>(path.as_ref(), shards, true)
    }
}
type DurableEditsFn<'a> =
    dyn FnMut(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<Vec<crate::TransactionEdit>> + 'a;
type DurableObservedEditsFn<'a> =
    dyn FnMut(&[Option<EntryRef<'_, [u8]>>], u64) -> io::Result<Vec<crate::TransactionEdit>> + 'a;
type DurableScopeFn<'a> = dyn FnMut(&dyn crate::TransactionRead) -> io::Result<Vec<(Vec<u8>, crate::TransactionEdit)>>
    + 'a;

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
        Self::open_default::<false>(path.as_ref(), shards, SYNC && cfg!(target_os = "linux"))
    }
    fn open_default<const ORDINARY_ONLY: bool>(
        path: &Path,
        shards: usize,
        parallel: bool,
    ) -> io::Result<Self> {
        #[cfg(feature = "fixed-clock")]
        let clock = crate::FixedClock::shared();
        #[cfg(feature = "fixed-clock")]
        let (wall, mono) = clock.sample().ok_or_else(|| invalid("clock range"))?;
        #[cfg(not(feature = "fixed-clock"))]
        let (wall, mono) = (SystemTime::now(), Instant::now());
        Self::open_at::<ORDINARY_ONLY>(
            path,
            shards,
            wall,
            mono,
            parallel,
            #[cfg(feature = "fixed-clock")]
            Some(clock),
        )
    }
    #[cfg(feature = "fixed-clock")]
    pub fn open_with_shards_and_clock(
        path: impl AsRef<Path>,
        shards: usize,
        clock: crate::FixedClock,
    ) -> io::Result<Self> {
        let (wall, mono) = clock.sample().ok_or_else(|| invalid("clock range"))?;
        Self::open_at::<false>(path.as_ref(), shards, wall, mono, false, Some(clock))
    }
    fn open_at<const ORDINARY_ONLY: bool>(
        path: &Path,
        shards: usize,
        wall: SystemTime,
        mono: Instant,
        _parallel: bool,
        #[cfg(feature = "fixed-clock")] clock: Option<crate::FixedClock>,
    ) -> io::Result<Self> {
        let mut inner = ByteStore::new(shards);
        let replay = Recovery::new(&mut inner, wall, mono);
        #[cfg(target_os = "linux")]
        let (journal, overlap) = Committer::open_frames::<ORDINARY_ONLY>(path, _parallel, replay)?;
        #[cfg(not(target_os = "linux"))]
        let journal = {
            let mut replay = replay;
            let (path, lock) = crate::journal::lock_directory(path)?;
            Committer::new(Journal::open_locked(path, lock, |file| {
                replay.ordinary(file)
            })?)
        };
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
            checkpoint_capture: std::sync::atomic::AtomicU64::new(0),
            inner,
            #[cfg(feature = "fixed-clock")]
            clock,
        })
    }
    fn healthy(&self) -> io::Result<()> {
        healthy(&self.journal)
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
    fn ordinary_wal(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.journal.is_ordinary()
        }
        #[cfg(not(target_os = "linux"))]
        {
            true
        }
    }
    fn fixed_deadline_mapping(&self) -> bool {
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
        if self.ordinary_wal() && self.ordinary().capturing() {
            self.ordinary().control(false);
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
        self.read_entry_at(key, Instant::now(), read)
    }
    pub fn read_entry_at<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.healthy()?;
        self.inner.read_entry_at(key, at, |entry| {
            self.healthy()?;
            Ok(read(entry))
        })
    }
    /// Pure presence probe used by routing and control operations.
    pub fn read_entry_no_expire_at<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.inner.read_entry_no_expire_at(key, at, |entry| {
            self.healthy()?;
            Ok(read(entry))
        })
    }
    pub fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        self.healthy()?;
        Ok(self.inner.expiration(key))
    }
    pub fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.healthy()?;
        let ttl = self.inner.ttl(key);
        self.healthy()?;
        Ok(ttl)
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
    pub fn insert(&self, key: Vec<u8>, value: Vec<u8>) -> io::Result<Option<Vec<u8>>> {
        #[cfg(target_os = "linux")]
        if SYNC && let Committer::Parallel(prefix) = &self.journal {
            return self.blind_put(prefix, key, value);
        }
        self.exchange(&key, Change::set(value))
    }
    pub fn insert_until(
        &self,
        key: Vec<u8>,
        value: Vec<u8>,
        at: Instant,
    ) -> io::Result<Option<Vec<u8>>> {
        self.exchange(&key, Change::until(value, at))
    }
    pub fn remove(&self, key: impl AsRef<[u8]>) -> io::Result<Option<Vec<u8>>> {
        self.exchange(key.as_ref(), Change::Delete)
    }
    /// Validate a live value under its shard guard, then journal the deletion
    /// and transfer ownership. Missing and expired keys return `Ok(None)`.
    /// A rejected or panicking validator leaves the live row and WAL untouched.
    /// The validator must not re-enter the store. I/O errors use the same
    /// commit and recovery semantics as other journaled mutations.
    pub fn try_take(
        &self,
        key: &[u8],
        validate: impl FnOnce(&[u8]) -> io::Result<()>,
    ) -> io::Result<Option<Vec<u8>>> {
        self.healthy()?;
        let mut pending = Some(validate);
        let old = self.inner.try_take(key, |value| {
            self.healthy()?;
            pending.take().unwrap()(value)?;
            self.append_change::<&[u8]>(key, &Change::Delete)
        })?;
        self.healthy()?;
        Ok(old)
    }
    fn exchange(&self, key: &[u8], change: Change<Vec<u8>>) -> io::Result<Option<Vec<u8>>> {
        self.healthy()?;
        let old = self
            .inner
            .exchange_committed(key, change, |change, no_evict| {
                self.append_change_with_metadata(key, change, no_evict)
            })?;
        self.healthy()?;
        Ok(detached_value(key.len(), old))
    }
    fn append_change<V: AsRef<[u8]>>(&self, key: &[u8], change: &Change<V>) -> io::Result<()> {
        self.append_change_with_metadata(key, change, false)
    }
    fn append_change_with_metadata<V: AsRef<[u8]>>(
        &self,
        key: &[u8],
        change: &Change<V>,
        no_evict: bool,
    ) -> io::Result<()> {
        self.healthy()?;
        if let Some(op) = operation(key, change, || self.times())? {
            self.append(&[op.with_no_evict(no_evict)])?;
        }
        Ok(())
    }
    fn update_operation<'a>(
        &self,
        key: &'a [u8],
        old: Option<EntryRef<'a, [u8]>>,
        change: &'a Change<Vec<u8>>,
        times: impl FnOnce() -> io::Result<(SystemTime, Instant)>,
    ) -> io::Result<Option<WalOp<'a>>> {
        let op = operation(key, change, times)?
            .map(|op| op.with_no_evict(old.is_some_and(|row| row.no_evict)));
        if let (Some(op), Change::Put { expires_at, .. }) = (&op, change)
            && let Some(delta) = self.set_delta(old, op, *expires_at)
        {
            return Ok(Some(delta));
        }
        if let (
            Some(row),
            Some(Operation::Put {
                key,
                value,
                expires_at,
                ..
            }),
            Change::Put {
                expires_at: new_at, ..
            },
        ) = (old, &op, change)
            && value.0.len() >= 1024
            && row.expires_at == *new_at
            && (new_at.is_none() || self.fixed_deadline_mapping())
            && let Some(prefix) = crate::native::stream_directory_offset(value.0)
            && prefix >= 512
            && crate::native::stream_directory_offset(row.value) == Some(prefix)
            && row.value[..prefix] == value.0[..prefix]
        {
            return Ok(Some(Operation::Suffix {
                key: Bytes(key.0),
                old_len: row.value.len(),
                prefix,
                bytes: Bytes(&value.0[prefix..]),
                expires_at: *expires_at,
            }));
        }
        Ok(op)
    }
    pub(crate) fn edit_field<const N: usize>(
        &self,
        key: &[u8],
        offset: usize,
        edit: impl FnOnce(&mut [u8; N]) -> io::Result<()>,
    ) -> io::Result<bool> {
        self.healthy()?;
        let mut pending = Some(edit);
        let updated = self.inner.edit_field(
            key,
            offset,
            |field| {
                self.healthy()?;
                pending.take().unwrap()(field)
            },
            |value, expires_at, no_evict| {
                let change = Change::Put { value, expires_at };
                if N >= value.len() || (expires_at.is_some() && !self.fixed_deadline_mapping()) {
                    return self.append_change_with_metadata(key, &change, no_evict);
                }
                let bytes = Bytes(&value[offset..][..N]);
                let op = match operation(key, &change, || self.times())?
                    .expect("a field edit changes a live value")
                {
                    Operation::Put {
                        key,
                        expires_at: Some(expires_at),
                        ..
                    } => Operation::TimedField {
                        key,
                        offset,
                        expires_at,
                        bytes,
                    },
                    Operation::Put { key, .. } => Operation::Field { key, offset, bytes },
                    op => op,
                };
                self.append(&[op])
            },
        )?;
        self.healthy()?;
        Ok(updated)
    }

    pub fn update<R>(
        &self,
        key: impl AsRef<[u8]>,
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.update_observed(key, |entry, _| update(entry))
    }

    pub(crate) fn update_observed<R>(
        &self,
        key: impl AsRef<[u8]>,
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        let key = key.as_ref();
        self.healthy()?;
        // Rejected callback results and unused captures may have arbitrary destructors.
        // Keep their ownership in this outer scope until the shard guard is gone.
        let mut pending = Some(update);
        let mut rejected = None;
        let result = self.inner.update_observed_encoded(key, |entry, expired| {
            if let Err(e) = self.healthy() {
                return (Change::Keep, Err(e));
            }
            let (change, result) = pending.take().unwrap()(entry, expired);
            let append = self
                .update_operation(key, entry, &change, || self.times())
                .and_then(|op| op.map_or(Ok(()), |op| self.append(&[op])));
            match append {
                Ok(()) => (change, Ok(result)),
                Err(e) => {
                    rejected = Some((change, result));
                    (Change::Keep, Err(e))
                }
            }
        })??;
        self.healthy()?;
        Ok(result)
    }
    pub fn put(&self, key: &[u8], value: &[u8], at: Option<Instant>) -> io::Result<()> {
        if at.is_some() {
            #[cfg(feature = "search")]
            return crate::native::search::order::borrowed_update(self, key, |_| {
                (
                    Change::Put {
                        value,
                        expires_at: at,
                    },
                    (),
                )
            });
            #[cfg(not(feature = "search"))]
            return self.update_borrowed(key, |_| {
                (
                    Change::Put {
                        value,
                        expires_at: at,
                    },
                    (),
                )
            });
        }
        self.put_permanent(
            key,
            value,
            #[cfg(not(feature = "search"))]
            false,
        )
    }

    pub(crate) fn put_permanent(
        &self,
        key: &[u8],
        value: &[u8],
        #[cfg(not(feature = "search"))] native: bool,
    ) -> io::Result<()> {
        // A blind permanent put's WAL bytes depend only on its input. Build the
        // exact frame outside the shard lock; append and publish under that lock.
        self.healthy()?;
        let mut frame = encode_put(key, value, Vec::new(), self.frame_prefix_len())?;
        #[cfg(not(feature = "search"))]
        let subexpiry = native && crate::native::has_subexpiry(value);
        #[cfg(target_os = "linux")]
        if SYNC
            && !self.put_lanes.is_empty()
            && let Committer::Original(original) = &self.journal
            && !original.capturing()
        {
            return self.original_put(
                original,
                key,
                value,
                frame,
                #[cfg(not(feature = "search"))]
                native,
                #[cfg(not(feature = "search"))]
                subexpiry,
            );
        }
        let direct = self.inner.update_borrowed(key, |entry| {
            #[cfg(feature = "search")]
            if self.search_cache().matches(key) {
                return (Change::Keep, Ok(false));
            }
            #[cfg(not(feature = "search"))]
            if native && self.opaque_search_catalog() {
                if let Err(error) =
                    crate::native::catalog::put(true, key, entry.map(|row| row.value), value)
                {
                    return (Change::Keep, Err(error));
                }
            }
            #[cfg(not(feature = "search"))]
            if subexpiry {
                self.native_expiry_note(key);
            }
            set_put_frame_metadata(&mut frame, entry.is_some_and(|row| row.no_evict));
            match self.journal.append(frame) {
                Ok(()) => (Change::set(value), Ok(true)),
                Err(error) => (Change::Keep, Err(error)),
            }
        })??;
        #[cfg(feature = "search")]
        if !direct {
            return crate::native::search::order::borrowed_update(self, key, |_| {
                (Change::set(value), ())
            });
        }
        #[cfg(not(feature = "search"))]
        let _ = direct;
        self.healthy()
    }
    pub fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.update_observed_borrowed(key, |entry, _| update(entry))
    }

    pub(crate) fn update_observed_borrowed<'a, R>(
        &self,
        key: &[u8],
        update: impl FnOnce(Option<EntryRef<'_, [u8]>>, bool) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.healthy()?;
        // Rejected callback results and unused captures may have arbitrary destructors.
        // Keep their ownership in this outer scope until the shard guard is gone.
        let mut pending = Some(update);
        let mut rejected = None;
        let result = self
            .inner
            .update_observed_borrowed(key, |entry, expired| {
                if let Err(e) = self.healthy() {
                    return (Change::Keep, Err(e));
                }
                let (change, result) = pending.take().unwrap()(entry, expired);
                match self.append_change_with_metadata(
                    key,
                    &change,
                    entry.is_some_and(|row| row.no_evict),
                ) {
                    Ok(()) => (change, Ok(result)),
                    Err(e) => {
                        rejected = Some((change, result));
                        (Change::Keep, Err(e))
                    }
                }
            })??;
        self.healthy()?;
        Ok(result)
    }
    pub fn insert_if_absent(
        &self,
        key: impl AsRef<[u8]>,
        value: Vec<u8>,
        expires_at: Option<Instant>,
    ) -> io::Result<bool> {
        self.update(key, |entry| {
            if entry.is_none() {
                (Change::Put { value, expires_at }, None)
            } else {
                // The caller may offer a large allocation. Retire it after unlocking.
                (Change::Keep, Some(value))
            }
        })
        .map(|rejected| rejected.is_none())
    }
    pub fn set_expiration(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.set_expiration_if(key, at, |_| true)
    }
    pub fn set_expiration_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.inspect_and_set_expiration(key, at, |entry| {
            entry.is_some_and(|e| accept(e.expires_at))
        })
    }

    /// Inspect the borrowed value and choose whether to apply the new deadline.
    /// The callback runs once on a healthy store, including on a miss, under
    /// the key's guard. It must not re-enter the store. Its result and any
    /// externally prepared reply remain provisional until this call succeeds.
    pub fn inspect_and_set_expiration(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> bool,
    ) -> io::Result<bool> {
        self.healthy()?;
        let mut pending = Some(accept);
        // A rejected predicate leaves the resident entry untouched, even if its
        // deadline passes while the predicate is running.
        let attempt = self.inner.try_update_expiration(key, |entry| {
            self.healthy().map_err(Some)?;
            if !pending.take().unwrap()(entry) {
                return Err(None);
            }
            let Some(e) = entry else { return Err(None) };
            let change = Change::Put {
                value: e.value,
                expires_at: at,
            };
            let shorten = can_shorten_deadline(e.expires_at, at, self.fixed_deadline_mapping());
            if shorten || self.ordinary_wal() {
                let op = operation(key, &change, || self.times())
                    .map_err(Some)?
                    .expect("an expiration changes a live key")
                    .with_no_evict(e.no_evict);
                self.append(&[op.deadline_only(!shorten)]).map_err(Some)?;
            } else {
                self.append_change_with_metadata(key, &change, e.no_evict)
                    .map_err(Some)?;
            }
            Ok((at, ()))
        });
        self.healthy()?;
        match attempt {
            Ok(()) => Ok(true),
            Err(None) => Ok(false),
            Err(Some(error)) => Err(error),
        }
    }
    /// Observes the keys together and applies the callback's changes atomically.
    /// If a single key can settle a failed request, an application may check it
    /// with [Self::read] first. Recheck every success condition in the callback.
    /// See `cargo run --features persistence --example consume_once -- ./new-receipt-db`.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [impl AsRef<[u8]>; N],
        update: impl FnOnce([Option<EntryRef<'_, [u8]>>; N]) -> ([Change<Vec<u8>>; N], R),
    ) -> io::Result<R> {
        self.transaction_encoded(keys.each_ref().map(AsRef::as_ref), update)
    }

    pub(crate) fn transaction_encoded<const N: usize, R, W: crate::OwnedBytes>(
        &self,
        keys: [&[u8]; N],
        update: impl FnOnce([Option<EntryRef<'_, [u8]>>; N]) -> ([Change<W>; N], R),
    ) -> io::Result<R> {
        self.commit_transaction(&keys, |entries| {
            Ok(update(std::array::from_fn(|i| entries[i])))
        })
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
        visit: impl FnMut(usize, Option<(&[u8], &[u8], Option<std::time::Instant>)>) -> io::Result<bool>,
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

    /// Atomically edit up to [crate::MAX_WRITE_KEYS] distinct keys chosen at runtime.
    /// The callback returns one change in caller order for every key, and must not
    /// re-enter the store. A callback or cardinality error publishes nothing and
    /// appends no WAL record. Successful edits are recorded as one transaction,
    /// not as the separately recoverable commands of [Self::ordered_batch].
    pub fn transaction_dyn<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<Change<Vec<u8>>>, R)>,
    ) -> io::Result<R> {
        if keys.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        self.commit_transaction(keys, edit)
    }

    /// Replace the physical keyspace with one recoverable frame before publication.
    pub fn replace_snapshot(&self, entries: Vec<crate::SnapshotEntry>) -> io::Result<()> {
        self.replace_snapshot_with_publish(entries, || {})
    }

    /// Notify after WAL success and all snapshot rows publish, while every
    /// shard remains locked. The callback must not panic or re-enter storage.
    pub fn replace_snapshot_with_publish(
        &self,
        entries: Vec<crate::SnapshotEntry>,
        published: impl FnOnce(),
    ) -> io::Result<()> {
        self.healthy()?;
        self.inner.replace_snapshot_after(
            entries,
            |obsolete, entries| {
                self.healthy()?;
                let mut clock = None;
                let mut times = || match clock {
                    Some(pair) => Ok(pair),
                    None => Ok(*clock.insert(self.times()?)),
                };
                let mut operations = Vec::with_capacity(obsolete.len() + entries.len());
                for key in obsolete {
                    operations.push(WalOp::Delete { key: Bytes(key) });
                }
                for row in entries {
                    operations.push(
                        put_operation(&row.key, &row.value, row.expires_at, &mut times)?
                            .with_no_evict(row.no_evict),
                    );
                }
                if !operations.is_empty() {
                    self.append(&operations)?;
                }
                Ok(())
            },
            published,
        )?;
        self.healthy()
    }

    pub fn transaction_edits<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.transaction_edits_with_publish(keys, edit, || {})
    }

    /// Publish an infallible notification after the selected WAL write/sync
    /// barrier and all row edits, before releasing the affected shard guards.
    /// No-op transactions invoke it too; rejected edits and WAL failures do not.
    /// The hook must not panic, re-enter the store, or wait for its locks.
    pub fn transaction_edits_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        let mut out = None;
        let mut edit = Some(edit);
        let mut published = Some(published);
        let mut adapt = |entries: &[Option<EntryRef<'_, [u8]>>]| {
            let (edits, value) = edit.take().unwrap()(entries)?;
            out = Some(value);
            Ok(edits)
        };
        let mut publish = || published.take().unwrap()();
        self.transaction_edits_with_publish_inner(keys, &mut adapt, &mut publish)?;
        Ok(out.unwrap())
    }

    #[inline(never)]
    fn transaction_edits_with_publish_inner(
        &self,
        keys: &[&[u8]],
        edit: &mut DurableEditsFn<'_>,
        published: &mut dyn FnMut(),
    ) -> io::Result<()> {
        self.healthy()?;
        self.inner.try_transaction_with_publish(
            keys,
            |entries| {
                self.healthy()?;
                let edits = edit(entries)?;
                crate::TransactionEdit::validate(&edits, entries).and_then(|()| {
                    self.append_transaction_edits(
                        keys.iter()
                            .copied()
                            .zip(entries.iter().copied())
                            .zip(edits.iter()),
                    )
                })?;
                Ok((edits, ()))
            },
            published,
        )?;
        self.healthy()?;
        Ok(())
    }

    /// Same WAL-before-publication contract, with physical-expiry observations
    /// supplied under the same guards as the logical entries.
    pub fn transaction_observed_with_publish<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            u64,
        ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        let mut edit = Some(edit);
        let mut published = Some(published);
        let mut out = None;
        let mut adapt = |entries: &[Option<EntryRef<'_, [u8]>>], expired| {
            let (edits, value) = edit.take().unwrap()(entries, expired)?;
            out = Some(value);
            Ok(edits)
        };
        let mut publish = || published.take().unwrap()();
        self.transaction_observed_with_publish_inner(keys, &mut adapt, &mut publish)?;
        Ok(out.unwrap())
    }

    #[inline(never)]
    fn transaction_observed_with_publish_inner(
        &self,
        keys: &[&[u8]],
        edit: &mut DurableObservedEditsFn<'_>,
        published: &mut dyn FnMut(),
    ) -> io::Result<()> {
        if keys.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        self.healthy()?;
        self.inner.try_transaction_observed_with_publish(
            keys,
            |entries, expired| {
                self.healthy()?;
                let edits = edit(entries, expired)?;
                crate::TransactionEdit::validate(&edits, entries).and_then(|()| {
                    self.append_transaction_edits(
                        keys.iter()
                            .copied()
                            .zip(entries.iter().copied())
                            .zip(edits.iter()),
                    )
                })?;
                Ok((edits, ()))
            },
            published,
        )?;
        self.healthy()?;
        Ok(())
    }

    /// Atomically discover keys, borrow rows and commit all resulting edits.
    /// The complete operation holds every shard guard. Sync mode persists one
    /// complete WAL frame before any edited row becomes visible.
    pub fn transaction_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        self.transaction_scope_with_publish(run, || {})
    }

    /// Discover and edit keys atomically, then notify after successful WAL
    /// write/sync and publication while every shard is still locked. The hook
    /// also runs for zero edits, and must not panic or re-enter the store.
    pub fn transaction_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_mode_with_publish(false, run, published)
    }

    /// Replay authoritative effects against physical rows, including locally
    /// expired predecessors. The WAL still commits before any publication.
    pub fn transaction_replay_scope_with_publish<R>(
        &self,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        self.transaction_scope_mode_with_publish(true, run, published)
    }

    fn transaction_scope_mode_with_publish<R>(
        &self,
        physical: bool,
        run: impl FnOnce(
            &dyn crate::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, crate::TransactionEdit)>, R)>,
        published: impl FnOnce(),
    ) -> io::Result<R> {
        let mut run = Some(run);
        let mut published = Some(published);
        let mut out = None;
        let mut adapt = |read: &dyn crate::TransactionRead| {
            let (edits, value) = run.take().unwrap()(read)?;
            out = Some(value);
            Ok(edits)
        };
        let mut publish = || published.take().unwrap()();
        self.transaction_scope_mode_inner(physical, &mut adapt, &mut publish)?;
        Ok(out.unwrap())
    }

    #[inline(never)]
    fn transaction_scope_mode_inner(
        &self,
        physical: bool,
        run: &mut DurableScopeFn<'_>,
        published: &mut dyn FnMut(),
    ) -> io::Result<()> {
        self.healthy()?;
        self.inner.transaction_scope_mode_after(
            physical,
            |read| {
                self.healthy()?;
                Ok((run(read)?, ()))
            },
            |read, edits| {
                self.append_transaction_edits(
                    edits.iter().map(|(key, edit)| {
                        ((key.as_slice(), edit.scope_predecessor(read, key)), edit)
                    }),
                )
            },
            published,
        )?;
        self.healthy()?;
        Ok(())
    }

    fn append_transaction_edits<'a>(
        &self,
        edits: impl Iterator<
            Item = (
                (&'a [u8], Option<EntryRef<'a, [u8]>>),
                &'a crate::TransactionEdit,
            ),
        >,
    ) -> io::Result<()> {
        let edits: smallvec::SmallVec<[_; 2]> = edits.collect();
        // Relative deadline clocks cannot prove the predecessor survives every
        // restart time. Also bound repeated key/span overhead: a long key with
        // many tiny patches must not cost more WAL bytes than its full image.
        // Own fallback buffers before borrowing any of them into WAL operations.
        let mut images = Vec::new();
        for (index, ((key, row), edit)) in edits.iter().enumerate() {
            if let crate::TransactionEdit::Patch { patch, .. } = edit {
                let row = row.expect("validated live patch predecessor");
                let redo_bytes = patch.changed_bytes().saturating_add(
                    patch
                        .segments()
                        .len()
                        .saturating_mul(key.len().saturating_add(32)),
                );
                if (row.expires_at.is_some() && !self.fixed_deadline_mapping())
                    || redo_bytes > row.value.len().saturating_add(key.len()).saturating_add(32)
                {
                    let mut value = row.value.to_vec();
                    patch.apply_validated(&mut value);
                    images.push((index, value));
                }
            }
        }
        let mut images = images.iter().peekable();
        let mut sample = None;
        let mut times = || match sample {
            Some(pair) => Ok(pair),
            None => Ok(*sample.insert(self.times()?)),
        };
        let mut operations = smallvec::SmallVec::<[WalOp<'_>; 2]>::new();
        for (index, ((key, row), edit)) in edits.into_iter().enumerate() {
            let op = match edit {
                crate::TransactionEdit::ContainerDelta(d) => {
                    if let Some((ops, before, after, at, protect)) = d.sequences() {
                        if !ops.is_empty() {
                            operations.push(
                                self.sequence_operation(key, ops, before, after, at, protect)?,
                            )
                        }
                        continue;
                    }
                    if let Some((ops, before, after, at, protect)) = d.scores() {
                        if !ops.is_empty() {
                            operations
                                .push(self.score_operation(key, ops, before, after, at, protect)?)
                        }
                        continue;
                    }
                    if let Some(g) = d.fields() {
                        if !g.ops.is_empty() {
                            operations.push(self.hash_operation(
                                key,
                                g.ops,
                                g.before,
                                g.after,
                                g.deadline,
                                g.protected,
                            )?)
                        }
                        continue;
                    }
                    let mut ops = Vec::new();
                    self.log_members(&mut ops, std::slice::from_ref(&d.group(key)))?;
                    operations.extend(ops);
                    continue;
                }
                crate::TransactionEdit::Patch { patch, .. } => {
                    if patch.is_empty() {
                        continue;
                    }
                    let row = row.expect("validated live patch predecessor");
                    if images.peek().is_some_and(|(i, _)| *i == index) {
                        let (_, value) = images.next().unwrap();
                        Some(
                            put_operation(key, value, row.expires_at, &mut times)?
                                .with_no_evict(row.no_evict),
                        )
                    } else {
                        let template = put_operation(key, row.value, row.expires_at, &mut times)?;
                        if let Operation::Put { expires_at, .. } = template {
                            operations.extend(patch.segments().map(|(offset, bytes)| {
                                match expires_at {
                                    Some(expires_at) => Operation::TimedField {
                                        key: Bytes(key),
                                        offset,
                                        expires_at,
                                        bytes: Bytes(bytes),
                                    },
                                    None => Operation::Field {
                                        key: Bytes(key),
                                        offset,
                                        bytes: Bytes(bytes),
                                    },
                                }
                            }));
                            None
                        } else {
                            Some(template)
                        }
                    }
                }
                crate::TransactionEdit::Touch => None,
                crate::TransactionEdit::Put {
                    value,
                    expires_at,
                    no_evict,
                    ..
                } => Some(
                    put_operation(key, value, *expires_at, &mut times)?.with_no_evict(*no_evict),
                ),
                crate::TransactionEdit::Metadata {
                    expires_at,
                    no_evict,
                } => {
                    let row = row.expect("validated metadata predecessor");
                    let op = put_operation(key, row.value, *expires_at, &mut times)?
                        .with_no_evict(*no_evict);
                    Some(if self.ordinary_wal() {
                        op.deadline_only(true)
                    } else {
                        op
                    })
                }
                crate::TransactionEdit::Value(change) => {
                    self.update_operation(key, row, change, &mut times)?
                }
                crate::TransactionEdit::Representation { value, expires_at } => Some(
                    put_operation(key, value, *expires_at, &mut times)?
                        .with_no_evict(row.is_some_and(|row| row.no_evict)),
                ),
                crate::TransactionEdit::Expiration(at) => {
                    let row = row.expect("validated live deadline predecessor");
                    let op =
                        put_operation(key, row.value, *at, &mut times)?.with_no_evict(row.no_evict);
                    let shorten =
                        can_shorten_deadline(row.expires_at, *at, self.fixed_deadline_mapping());
                    Some(if shorten || self.ordinary_wal() {
                        op.deadline_only(!shorten)
                    } else {
                        op
                    })
                }
            };
            if let Some(op) = op {
                let delta = match edit {
                    crate::TransactionEdit::Put { expires_at, .. }
                    | crate::TransactionEdit::Representation { expires_at, .. } => {
                        self.set_delta(row, &op, *expires_at)
                    }
                    _ => None,
                };
                operations.push(delta.unwrap_or(op));
            }
        }

        if !operations.is_empty() {
            self.append(operations.as_slice())?;
        }
        Ok(())
    }

    fn commit_transaction<R, C, W: crate::OwnedBytes>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(C, R)>,
    ) -> io::Result<R>
    where
        C: AsRef<[Change<W>]> + IntoIterator<Item = Change<W>>,
    {
        self.healthy()?;
        let mut rejected = None;
        let result = self.inner.try_transaction(keys, |entries| {
            self.healthy()?;
            let (changes, result) = edit(entries)?;
            // Check before appending, not at the table publication boundary:
            // zip would otherwise persist a prefix of a malformed change set.
            let write = if changes.as_ref().len() == keys.len() {
                self.append_changes(keys, changes.as_ref(), entries)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "wrong transaction change count",
                ))
            };
            if let Err(error) = write {
                // Drop user-owned results after the shard guards are released.
                rejected = Some((changes, result));
                return Err(error);
            }
            Ok((changes, result))
        })?;
        self.healthy()?;
        Ok(result)
    }

    fn append_changes<W: AsRef<[u8]>>(
        &self,
        keys: &[&[u8]],
        changes: &[Change<W>],
        entries: &[Option<EntryRef<'_, [u8]>>],
    ) -> io::Result<()> {
        self.healthy()?;
        if changes.iter().all(|op| matches!(op, Change::Keep)) {
            return Ok(());
        }
        let mut sample = None;
        let mut times = || match sample {
            Some(pair) => Ok(pair),
            None => Ok(*sample.insert(self.times()?)),
        };
        let operations = keys
            .iter()
            .zip(changes)
            .zip(entries)
            .filter_map(|((k, c), row)| {
                operation(k, c, &mut times)
                    .map(|op| op.map(|op| op.with_no_evict(row.is_some_and(|row| row.no_evict))))
                    .transpose()
            })
            .collect::<io::Result<Vec<_>>>()?;
        self.append(&operations)
    }
    pub fn replace_many_owned(&self, entries: Vec<(Vec<u8>, Vec<u8>)>) -> io::Result<()> {
        self.replace_many_owned_with_contract(
            entries,
            #[cfg(not(feature = "search"))]
            false,
        )
    }

    #[cfg(not(feature = "search"))]
    pub(crate) fn replace_native_many_owned(
        &self,
        entries: Vec<(Vec<u8>, Vec<u8>)>,
    ) -> io::Result<()> {
        self.replace_many_owned_with_contract(entries, true)
    }

    fn replace_many_owned_with_contract(
        &self,
        mut entries: Vec<(Vec<u8>, Vec<u8>)>,
        #[cfg(not(feature = "search"))] native: bool,
    ) -> io::Result<()> {
        self.healthy()?;
        if entries.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        if entries.is_empty() {
            return Ok(());
        }
        // Stable key order after reversal puts the last submitted value first.
        // This bounds long common-prefix comparisons even for a maximal batch.
        entries.reverse();
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        entries.dedup_by(|left, right| left.0 == right.0);
        let (keys, mut values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        #[cfg(not(feature = "search"))]
        let subexpiry = if native {
            const { assert!(crate::MAX_WRITE_KEYS <= u64::BITS as usize) };
            values.iter().enumerate().fold(0u64, |mask, (i, value)| {
                mask | (u64::from(crate::native::has_subexpiry(value)) << i)
            })
        } else {
            0
        };
        let result = self
            .inner
            .replace_owned_after(&keys, &mut values, |values, rows| {
                self.healthy()?;
                #[cfg(not(feature = "search"))]
                if native && self.opaque_search_catalog() {
                    for ((key, value), row) in keys.iter().zip(values).zip(rows) {
                        crate::native::catalog::put(true, key, row.map(|row| row.value), value)?;
                    }
                }
                // Validate the whole batch before registering its final
                // native values, independently of search catalog presence.
                #[cfg(not(feature = "search"))]
                {
                    let mut pending = subexpiry;
                    while pending != 0 {
                        self.native_expiry_note(&keys[pending.trailing_zeros() as usize]);
                        pending &= pending - 1;
                    }
                }
                if let [value] = values {
                    return self.append(&[WalOp::Put {
                        key: Bytes(&keys[0]),
                        value: Bytes(value),
                        expires_at: None,
                        no_evict: rows[0].is_some_and(|row| row.no_evict),
                    }]);
                }
                struct Puts<'a> {
                    keys: &'a [Vec<u8>],
                    values: &'a [Vec<u8>],
                    rows: &'a [Option<EntryRef<'a, [u8]>>],
                }
                impl Serialize for Puts<'_> {
                    fn serialize<S: serde::Serializer>(
                        &self,
                        serializer: S,
                    ) -> Result<S::Ok, S::Error> {
                        serializer.collect_seq(
                            self.keys.iter().zip(self.values).zip(self.rows).map(
                                |((key, value), row)| WalOp::Put {
                                    key: Bytes(key),
                                    value: Bytes(value),
                                    expires_at: None,
                                    no_evict: row.is_some_and(|row| row.no_evict),
                                },
                            ),
                        )
                    }
                }
                let puts = Puts {
                    keys: &keys,
                    values,
                    rows,
                };
                self.append_sized(&puts)
            });
        #[cfg(feature = "search")]
        if result
            .as_ref()
            .is_err_and(crate::native::search::order::deferred)
        {
            let pairs: Vec<_> = keys
                .iter()
                .zip(&values)
                .map(|(key, value)| (key.as_slice(), value.as_slice()))
                .collect();
            return crate::native::search::order::replace_many(self, &pairs);
        }
        result?;
        self.healthy()
    }
    pub fn remove_many_owned(&self, mut keys: Vec<Vec<u8>>) -> io::Result<usize> {
        self.dedup_delete_keys(&mut keys)?;
        let distinct: Vec<_> = keys.iter().map(Vec::as_slice).collect();
        self.remove_distinct(&distinct)
    }

    /// Delete a batch using the caller's key views as sorting scratch.
    /// Duplicate keys count once. All tombstones share one journal frame.
    pub fn remove_many_borrowed(&self, mut keys: Vec<&[u8]>) -> io::Result<usize> {
        self.dedup_delete_keys(&mut keys)?;
        self.remove_distinct(&keys)
    }

    fn dedup_delete_keys<K: Ord>(&self, keys: &mut Vec<K>) -> io::Result<()> {
        self.healthy()?;
        if keys.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                crate::TooManyWriteKeys,
            ));
        }
        keys.sort_unstable();
        keys.dedup();
        Ok(())
    }

    fn remove_distinct(&self, distinct: &[&[u8]]) -> io::Result<usize> {
        if distinct.is_empty() {
            return Ok(0);
        }
        struct Deletes<'a>(&'a [&'a [u8]]);
        impl Serialize for Deletes<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_seq(self.0.iter().map(|key| WalOp::Delete { key: Bytes(key) }))
            }
        }
        let removed = self.inner.remove_keys_after(distinct, || {
            self.healthy()?;
            // Count live rows at admission even if a deadline passes during I/O.
            let at = Instant::now();
            self.append_operations(&Deletes(distinct))?;
            Ok(Some(at))
        });
        #[cfg(feature = "search")]
        if removed
            .as_ref()
            .is_err_and(crate::native::search::order::deferred)
        {
            return crate::native::search::order::remove_many(self, distinct);
        }
        let removed = removed?;
        self.healthy()?;
        Ok(removed)
    }
    pub fn checkpoint(&self) -> io::Result<()> {
        if self.ordinary_wal() && self.ordinary().capturing() {
            self.ordinary().control(true);
            return self.healthy();
        }
        self.checkpoint_after(|| Ok(()))
    }
    fn checkpoint_after(&self, cut: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        self.healthy()?;
        // Queue other checkpoints before they can take any shard from a
        // foreground writer while the previous generation is being removed.
        use std::sync::atomic::Ordering;
        let entered = self.checkpoint_capture.load(Ordering::Acquire);
        let mut completed = self.checkpoint.lock();
        if let Some(previous) = completed.as_ref()
            && self.checkpoint_capture.load(Ordering::Relaxed) != entered
        {
            self.healthy()?;
            let (_, now) = self.times()?;
            if previous.first_expiry.is_none_or(|deadline| now < deadline) {
                return Ok(());
            }
        }
        // Only successful publication and reclamation can qualify this cut.
        let previous = completed.take();
        let mut shareable = None;
        let retired = self.inner.with_locked_tables(|tables| -> io::Result<_> {
            self.healthy()?;
            cut()?;
            let (wall, mono) = self.times()?;
            // All publication guards are held and publish-first has drained its
            // admitted writes. Every persistent change advances this prefix.
            let prefix = self.journal.written_prefix()?;
            if previous.as_ref().is_some_and(|cut| {
                cut.prefix == prefix && cut.first_expiry.is_none_or(|at| mono < at)
            }) {
                shareable = previous;
                return Ok(None);
            }
            let mut count = 0usize;
            let mut first = None;
            let mut last = mono;
            for (id, table) in tables.iter().enumerate() {
                count += table.len();
                table.visit_deadlines(self.inner.shard_deadline_banks(id), |at| {
                    if at <= mono {
                        count -= 1;
                    } else {
                        first = Some(first.map_or(at, |old: Instant| old.min(at)));
                        last = last.max(at);
                    }
                });
            }
            // The wall-clock mapping is monotone, and Postcard's absolute timestamp
            // domain is contiguous. Checking both endpoints rejects overflow or
            // times before UNIX_EPOCH before creation of the replacement journal.
            if let Some(first) = first {
                for at in [first, last] {
                    let stamp = absolute_deadline(Some(at), wall, mono)?;
                    postcard::to_io(&stamp, io::sink()).map_err(codec_error)?;
                }
            }
            let retired = self.journal.checkpoint(&mut |file| {
                use io::Write;
                let mut output = SnapshotFile {
                    file,
                    crc: crc32fast::Hasher::new(),
                    bytes: 0,
                    #[cfg(target_os = "linux")]
                    writeback: Some((0, Instant::now())),
                    error: None,
                    buffer: postcard::to_stdvec(&count).map_err(codec_error)?,
                };
                for table in tables {
                    table.visit_payloads(|key, value, at, no_evict| {
                        if at.is_none_or(|at| at > mono) {
                            use crate::byte_memory::SnapshotValue;
                            let value = match value {
                                SnapshotValue::Bytes(v) => v,
                                v @ (SnapshotValue::Set(_)
                                | SnapshotValue::Hash(_)
                                | SnapshotValue::Sequence(_)
                                | SnapshotValue::ZSet(_)) => {
                                    // Postcard Put: variant, key, value length and body, deadline and flag.
                                    postcard::to_io(&(0u32, key.len()), &mut output.buffer)
                                        .map_err(codec_error)?;
                                    output.write_all(key)?;
                                    let size = match v {
                                        SnapshotValue::Set(s) => s.canonical_len(),
                                        SnapshotValue::Hash(s) => s.canonical_len(),
                                        SnapshotValue::Sequence(s) => s.canonical_len(),
                                        SnapshotValue::ZSet(s) => s.canonical_len(),
                                        _ => unreachable!(),
                                    };
                                    postcard::to_io(&size, &mut output.buffer)
                                        .map_err(codec_error)?;
                                    match v {
                                        SnapshotValue::Set(s) => s.write_members(&mut output)?,
                                        SnapshotValue::Hash(s) => s.write_fields(&mut output)?,
                                        SnapshotValue::Sequence(s) => {
                                            s.write_sequence(&mut output)?
                                        }
                                        SnapshotValue::ZSet(s) => s.write_zset(&mut output)?,
                                        _ => unreachable!(),
                                    }
                                    postcard::to_io(
                                        &(absolute_deadline(at, wall, mono)?, no_evict),
                                        &mut output.buffer,
                                    )
                                    .map_err(codec_error)?;
                                    if output.buffer.len() >= byte_recovery::WINDOW {
                                        output.flush()?;
                                    }
                                    return Ok(());
                                }
                            };
                            let put = Operation::Put {
                                key: Bytes(key),
                                value: Bytes(value),
                                expires_at: absolute_deadline(at, wall, mono)?,
                                no_evict,
                            };
                            if key.len().max(value.len()) >= byte_recovery::WINDOW {
                                // Leave a window-sized field in its borrowed row.
                                // Only the surrounding Postcard metadata is staged.
                                let mut encoder = postcard::Serializer {
                                    output: postcard::ser_flavors::io::WriteFlavor::new(
                                        &mut output,
                                    ),
                                };
                                put.serialize(&mut encoder).map_err(|error| {
                                    output.error.take().unwrap_or_else(|| codec_error(error))
                                })?;
                            } else {
                                postcard::to_io(&put, &mut output.buffer).map_err(codec_error)?;
                            }
                            if output.buffer.len() >= byte_recovery::WINDOW {
                                output.flush()?;
                            }
                        }
                        Ok(())
                    })?;
                }
                output.flush()?;
                let next = self
                    .checkpoint_capture
                    .load(Ordering::Relaxed)
                    .checked_add(1);
                if (first.is_none() || self.fixed_deadline_mapping())
                    && let Some(next) = next
                {
                    // Carry the earliest expiry to the joining caller. The marker
                    // alone does not order clock samples across threads.
                    self.checkpoint_capture.store(next, Ordering::Release);
                    shareable = Some(CheckpointCut {
                        prefix,
                        first_expiry: first,
                    });
                }
                Ok((output.bytes, output.crc.finalize()))
            })?;
            Ok(Some(retired))
        })?;
        if let Some(retired) = retired {
            #[cfg(target_os = "linux")]
            retired.remove()?;
            #[cfg(not(target_os = "linux"))]
            drop(retired);
        }
        *completed = shareable;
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
    fn frame_prefix_len(&self) -> usize {
        #[cfg(target_os = "linux")]
        {
            self.journal.frame_prefix_len()
        }
        #[cfg(not(target_os = "linux"))]
        {
            0
        }
    }
    fn append(&self, operations: &[WalOp<'_>]) -> io::Result<()> {
        self.healthy()?;
        if let [
            Operation::Put {
                key,
                value,
                expires_at: None,
                no_evict,
            },
        ] = operations
        {
            let mut frame = encode_put(key.0, value.0, Vec::new(), self.frame_prefix_len())?;
            set_put_frame_metadata(&mut frame, *no_evict);
            return self.journal.append(frame);
        }
        // Wide multi-key writes can arrive through transaction edits as
        // well as replace_many_owned. Keep the same slice-oriented encoding.
        if matches!(operations, [Operation::Put { .. }, _, ..]) {
            return self.append_sized(operations);
        }
        self.append_operations(operations)
    }
    fn append_sized(&self, batch: &(impl Serialize + ?Sized)) -> io::Result<()> {
        // Count slice lengths without walking the payload. WriteFlavor
        // then appends whole slices, independent of iterator inlining.
        let prefix = self.frame_prefix_len();
        let size = postcard::experimental::serialized_size(batch).map_err(codec_error)?;
        let capacity = prefix
            .checked_add(size)
            .ok_or_else(|| invalid("byte transaction length overflow"))?;
        let mut frame = Vec::new();
        frame
            .try_reserve_exact(capacity)
            .map_err(io::Error::other)?;
        frame.resize(prefix, 0);
        postcard::to_io(batch, &mut frame).map_err(codec_error)?;
        self.journal.append(frame)
    }
    fn append_operations(&self, operations: &(impl Serialize + ?Sized)) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        let bytes = self.journal.encode(operations).map_err(codec_error)?;
        #[cfg(not(target_os = "linux"))]
        let bytes = postcard::to_stdvec(operations).map_err(codec_error)?;
        self.journal.append(bytes)
    }
    #[doc(hidden)]
    #[cfg(feature = "fixed-clock")]
    pub fn supports_independent_puts(&self) -> bool {
        SYNC && self.ordinary_wal()
    }
    #[doc(hidden)]
    #[cfg(feature = "fixed-clock")]
    pub fn sync_independent_puts(&self, key: Vec<u8>, mut values: Vec<Vec<u8>>) -> io::Result<()> {
        self.healthy()?;
        if values.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "too many independent puts",
            ));
        }
        let Some(last) = values.pop() else {
            return Ok(());
        };
        if !self.supports_independent_puts() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "not a single WAL",
            ));
        }
        let mut frames = Vec::with_capacity(values.len() + 1);
        let mut buffer = Vec::new();
        for value in values {
            frames.push(encode_put(&key, &value, buffer, 0)?);
            buffer = value;
            buffer.clear();
        }
        frames.push(encode_put(&key, &last, buffer, 0)?);
        let mut frames = Some(frames);
        let direct = self.inner.update(&key, |entry| {
            #[cfg(feature = "search")]
            if self.search_cache().matches(&key) {
                return (Change::Keep, Ok(false));
            }
            for frame in frames.as_mut().unwrap() {
                set_put_frame_metadata(frame, entry.is_some_and(|row| row.no_evict));
            }
            match self.journal.append_frames(frames.take().unwrap()) {
                Ok(()) => (Change::set(last), Ok(true)),
                Err(e) => (Change::Keep, Err(e)),
            }
        })??;
        #[cfg(feature = "search")]
        if !direct {
            for frame in frames.unwrap() {
                let operations: Vec<Operation<&[u8], &[u8]>> =
                    postcard::from_bytes(&frame).map_err(codec_error)?;
                let [
                    Operation::Put {
                        value,
                        expires_at: None,
                        ..
                    },
                ] = operations.as_slice()
                else {
                    return Err(invalid("unexpected independent put frame"));
                };
                crate::native::search::order::borrowed_update(self, &key, |_| {
                    (Change::set(*value), ())
                })?;
            }
        }
        #[cfg(not(feature = "search"))]
        let _ = direct;
        self.healthy()
    }
}
fn healthy<const SYNC: bool>(j: &Committer<SYNC>) -> io::Result<()> {
    if j.is_failed() {
        Err(io::Error::other(
            "persistence I/O failed; close and reopen the store",
        ))
    } else {
        Ok(())
    }
}
struct SnapshotFile<'a> {
    file: &'a mut std::fs::File,
    crc: crc32fast::Hasher,
    bytes: u64,
    #[cfg(target_os = "linux")]
    writeback: Option<(u64, Instant)>,
    error: Option<io::Error>,
    buffer: Vec<u8>,
}

impl SnapshotFile<'_> {
    fn send(&mut self, field: &[u8]) -> io::Result<()> {
        let prefix = self.buffer.len();
        crate::journal::write_pair(self.file, &self.buffer, field)?;
        self.bytes += prefix as u64 + field.len() as u64;
        #[cfg(target_os = "linux")]
        self.request_writeback()?;
        self.crc.update(&self.buffer);
        self.crc.update(field);
        self.buffer.clear();
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn request_writeback(&mut self) -> io::Result<()> {
        use std::os::fd::AsFd;
        let Some((start, previous)) = self.writeback else {
            return Ok(());
        };
        // Payload consumption is a lower bound on the current file offset.
        // Header backpatches and the final partial range use the final fsync.
        const CHUNK: u64 = 4 << 20;
        let end = self.bytes / CHUNK * CHUNK;
        if end > start {
            let before = Instant::now();
            let supported = nazo_linux_io::start_writeback(self.file.as_fd(), start..end)?;
            let after = Instant::now();
            // A full writeback queue can make this advisory request block.
            // Stop if it consumed the time spent generating the preceding range.
            self.writeback =
                (supported && after - before < before - previous).then_some((end, after));
        }
        Ok(())
    }
}

impl io::Write for SnapshotFile<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() >= byte_recovery::WINDOW {
            if let Err(error) = self.send(bytes) {
                // Postcard flattens I/O errors. Keep the OS error for the caller.
                let kind = error.kind();
                self.error = Some(error);
                return Err(kind.into());
            }
        } else {
            if self.buffer.len() + bytes.len() > byte_recovery::WINDOW {
                self.flush()?;
            }
            self.buffer.extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.send(&[])
    }
}

fn encode_put(key: &[u8], value: &[u8], mut buf: Vec<u8>, prefix: usize) -> io::Result<Vec<u8>> {
    let need = key
        .len()
        .checked_add(value.len())
        .and_then(|n| n.checked_add(prefix))
        .and_then(|n| n.checked_add(3 + 2 * (usize::BITS as usize).div_ceil(7)))
        .ok_or_else(|| invalid("byte transaction length overflow"))?;
    buf.try_reserve_exact(need).map_err(io::Error::other)?;
    buf.resize(prefix, 0);
    postcard::to_extend(
        &[WalOp::Put {
            key: Bytes(key),
            value: Bytes(value),
            expires_at: None,
            no_evict: false,
        }][..],
        buf,
    )
    .map_err(codec_error)
}
// The final field of a standalone Put frame is a Postcard bool. It can be
// filled under the row guard without re-encoding or copying its value.
fn set_put_frame_metadata(frame: &mut [u8], no_evict: bool) {
    *frame.last_mut().expect("complete Put frame") = u8::from(no_evict);
}
fn operation<'a, V: AsRef<[u8]>>(
    key: &'a [u8],
    change: &'a Change<V>,
    times: impl FnOnce() -> io::Result<(SystemTime, Instant)>,
) -> io::Result<Option<WalOp<'a>>> {
    let op = match change {
        Change::Keep => return Ok(None),
        Change::Delete => Operation::Delete { key: Bytes(key) },
        Change::Put { value, expires_at } => {
            put_operation(key, value.as_ref(), *expires_at, times)?
        }
    };
    Ok(Some(op))
}

fn put_operation<'a>(
    key: &'a [u8],
    value: &'a [u8],
    expires_at: Option<Instant>,
    times: impl FnOnce() -> io::Result<(SystemTime, Instant)>,
) -> io::Result<WalOp<'a>> {
    let stamp = if let Some(at) = expires_at {
        let (wall, mono) = times()?;
        if at <= mono {
            return Ok(Operation::Delete { key: Bytes(key) });
        }
        absolute_deadline(Some(at), wall, mono)?
    } else {
        None
    };
    Ok(Operation::Put {
        key: Bytes(key),
        value: Bytes(value),
        expires_at: stamp,
        no_evict: false,
    })
}
fn absolute_deadline(
    deadline: Option<Instant>,
    wall: SystemTime,
    mono: Instant,
) -> io::Result<Option<WireStamp>> {
    deadline
        .map(|at| {
            let elapsed = at.saturating_duration_since(mono);
            #[cfg(not(windows))]
            let stamp = wall.checked_add(elapsed);
            #[cfg(windows)]
            let stamp = match wall.duration_since(SystemTime::UNIX_EPOCH) {
                Ok(base) => base.checked_add(elapsed),
                Err(before) => elapsed.checked_sub(before.duration()),
            }
            .and_then(|stamp| WireStamp::try_from(stamp).ok());
            stamp.ok_or_else(|| invalid("expiration exceeds the wall clock range"))
        })
        .transpose()
}
fn codec_error(error: postcard::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_hook_follows_wal_success_and_is_not_called_after_write_failure() {
        fn check<const SYNC: bool>(strategy: u8, fail: bool) {
            let dir = std::env::temp_dir().join(format!(
                "nazo-publication-hook-{SYNC}-{strategy}-{fail}-{}",
                std::process::id()
            ));
            let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
            if fail {
                journal.fail_writes();
            }
            let store = PersistentStore::<SYNC> {
                inner: ByteStore::new(4),
                #[cfg(target_os = "linux")]
                put_lanes: Box::default(),
                journal: Committer::new(journal),
                checkpoint: parking_lot::Mutex::new(None),
                checkpoint_capture: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "fixed-clock")]
                clock: None,
            };
            let expired = strategy >= 4;
            let expected = if strategy == 5 {
                Some(b"old".as_slice())
            } else {
                (!expired).then_some(b"new".as_slice())
            };
            store
                .inner
                .put(
                    b"key",
                    b"old",
                    expired.then(|| Instant::now() - Duration::from_secs(1)),
                )
                .unwrap();
            let wal = dir.join("state.wal");
            let before = std::fs::read(&wal).unwrap();
            let published = std::cell::Cell::new(0);
            let notify = || {
                assert!(!fail, "failed WAL must not publish");
                assert!(std::fs::metadata(&wal).unwrap().len() > before.len() as u64);
                published.set(published.get() + 1);
            };
            let result = if strategy == 5 {
                store.transaction_replay_scope_with_publish(
                    |read| {
                        let row = read.entry(b"key").unwrap();
                        assert_eq!(row.value, b"old");
                        assert!(row.expires_at.is_some_and(|at| at <= read.command_time()));
                        Ok((
                            vec![(b"key".to_vec(), crate::TransactionEdit::Expiration(None))],
                            17,
                        ))
                    },
                    notify,
                )
            } else if strategy >= 3 {
                store.transaction_observed_with_publish(
                    &[b"key"],
                    |entries, expired| {
                        assert_eq!(expired, u64::from(strategy == 4));
                        assert_eq!(entries[0].is_some(), strategy != 4);
                        let change = if strategy == 4 {
                            Change::Delete
                        } else {
                            Change::set(b"new".to_vec())
                        };
                        Ok((vec![change.into()], 17))
                    },
                    notify,
                )
            } else if strategy == 2 {
                store
                    .replace_snapshot_with_publish(
                        vec![crate::SnapshotEntry {
                            no_evict: false,
                            key: b"key".to_vec(),
                            value: b"new".to_vec(),
                            expires_at: None,
                        }],
                        notify,
                    )
                    .map(|()| 17)
            } else if strategy == 1 {
                store.transaction_scope_with_publish(
                    |_| {
                        Ok((
                            vec![(b"key".to_vec(), Change::set(b"new".to_vec()).into())],
                            17,
                        ))
                    },
                    notify,
                )
            } else {
                store.transaction_edits_with_publish(
                    &[b"key"],
                    |_| Ok((vec![Change::set(b"new".to_vec()).into()], 17)),
                    notify,
                )
            };
            if fail {
                assert!(result.is_err());
                assert_eq!(published.get(), 0);
                assert_eq!(store.inner.resident_len(), 1);
                store
                    .inner
                    .read_entry_no_expire_at(b"key", Instant::now(), |row| {
                        assert_eq!(row.map(|row| row.value), (!expired).then_some(&b"old"[..]));
                    });
                assert_eq!(std::fs::read(&wal).unwrap(), before);
            } else {
                assert_eq!(result.unwrap(), 17);
                assert_eq!(published.get(), 1);
                assert_eq!(store.inner.get_owned(b"key").as_deref(), expected);
                let committed = std::fs::read(&wal).unwrap();
                store
                    .transaction_scope_with_publish(
                        |_| Ok((vec![], ())),
                        || published.set(published.get() + 1),
                    )
                    .unwrap();
                store
                    .transaction_edits_with_publish(
                        &[],
                        |_| Ok((vec![], ())),
                        || published.set(published.get() + 1),
                    )
                    .unwrap();
                assert_eq!(published.get(), 3);
                assert_eq!(std::fs::read(&wal).unwrap(), committed);
            }
            drop(store);
            if !fail {
                let reopened = PersistentStore::<SYNC>::open_with_shards(&dir, 2).unwrap();
                reopened
                    .read(b"key", |value| assert_eq!(value, expected))
                    .unwrap();
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
        for strategy in 0..6 {
            for fail in [false, true] {
                check::<false>(strategy, fail);
                check::<true>(strategy, fail);
            }
        }
    }

    #[test]
    fn rejected_wal_keeps_the_original_field_and_conditional_take_value() {
        fn check<const SYNC: bool>(take: bool) {
            let name = format!("nazo-fail-mutation-{SYNC}-{take}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
            journal.fail_writes();
            let store = PersistentStore::<SYNC> {
                #[cfg(target_os = "linux")]
                put_lanes: Box::default(),
                inner: ByteStore::new(1),
                journal: Committer::new(journal),
                checkpoint: parking_lot::Mutex::new(None),
                checkpoint_capture: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "fixed-clock")]
                clock: None,
            };
            let wal = dir.join("state.wal");
            let before = std::fs::read(&wal).unwrap();
            store.inner.set(b"key", b"before");
            if take {
                assert!(store.try_take(b"key", |_| Ok(())).is_err());
            } else {
                let result = store.edit_field(b"key", 2, |n: &mut [u8; 2]| {
                    *n = [0, 0];
                    Ok(())
                });
                assert!(result.is_err());
            }
            let value = store.inner.get_owned(b"key").unwrap();
            assert_eq!(value, b"before");
            assert_eq!(std::fs::read(wal).unwrap(), before);
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
        for take in [false, true] {
            check::<false>(take);
            check::<true>(take);
        }
    }

    #[test]
    fn ordered_write_failure_rejects_publication_and_fences_followers() {
        fn check<const SYNC: bool>() {
            let dir = std::env::temp_dir()
                .join(format!("nazo-fail-ordered-{SYNC}-{}", std::process::id()));
            let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
            journal.fail_writes();
            let store = PersistentStore::<SYNC> {
                inner: ByteStore::new(2),
                #[cfg(target_os = "linux")]
                put_lanes: Box::default(),
                journal: Committer::new(journal),
                checkpoint: parking_lot::Mutex::new(None),
                checkpoint_capture: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "fixed-clock")]
                clock: None,
            };
            store.inner.set(b"a", b"old");
            assert!(
                store
                    .ordered_batch(&[b"a", b"b"], |batch| {
                        batch.set(0, Change::Delete)?;
                        batch.finish_command()?;
                        batch.set(1, Change::set(b"new".to_vec()))?;
                        batch.finish_command()
                    })
                    .is_err()
            );
            assert_eq!(store.inner.get_owned(b"a").as_deref(), Some(&b"old"[..]));
            assert!(store.inner.get_owned(b"b").is_none());
            assert!(
                store
                    .ordered_batch::<()>(&[b"a"], |_| unreachable!())
                    .is_err()
            );
            assert!(store.checkpoint().is_err());
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
        check::<false>();
        check::<true>();
    }

    #[test]
    fn concurrent_failure_after_admission_prevents_publication() {
        #[cfg(target_os = "linux")]
        struct GuardProbe<'a>(&'a ByteStore);
        #[cfg(target_os = "linux")]
        impl Drop for GuardProbe<'_> {
            fn drop(&mut self) {
                let (_, id) = self.0.write_route(b"existing");
                assert!(
                    self.0.write_table(id).try_write().is_some(),
                    "rejected user output was destroyed under the shard guard"
                );
            }
        }
        fn check<const SYNC: bool>() {
            let dir = std::env::temp_dir()
                .join(format!("nazo-fail-encode-{SYNC}-{}", std::process::id()));
            let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
            journal.fail_writes();
            let store = PersistentStore::<SYNC> {
                #[cfg(target_os = "linux")]
                put_lanes: Box::default(),
                inner: ByteStore::new(2),
                journal: Committer::new(journal),
                checkpoint: parking_lot::Mutex::new(None),
                checkpoint_capture: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "fixed-clock")]
                clock: None,
            };
            let before = std::fs::read(dir.join("state.wal")).unwrap();
            store.inner.set(b"existing", b"original");
            let result = store.update(b"existing", |_| {
                std::thread::scope(|s| s.spawn(|| store.journal.append(vec![0])).join().unwrap())
                    .unwrap_err();
                #[cfg(target_os = "linux")]
                let witness = GuardProbe(&store.inner);
                #[cfg(not(target_os = "linux"))]
                let witness = ();
                (Change::set(b"replacement".to_vec()), witness)
            });
            assert_eq!(result.err().unwrap().kind(), io::ErrorKind::Other);
            assert_eq!(
                store.inner.get_owned(b"existing").as_deref(),
                Some(&b"original"[..])
            );
            assert!(
                store
                    .read(b"existing", |_| unreachable!(
                        "failed journal admitted a read"
                    ))
                    .is_err()
            );
            assert_eq!(std::fs::read(dir.join("state.wal")).unwrap(), before);
            drop(store);
            std::fs::remove_dir_all(dir).unwrap();
        }
        check::<true>();
        check::<false>();
    }
}

mod hash_redo;
mod set_redo;
mod zset_redo;
use set_redo::replay_set;
