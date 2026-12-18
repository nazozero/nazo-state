use crate::resp::{Args, NIL, OK, bulk, error, int};
use crate::resp_codec::RespVersion;
#[cfg(feature = "search")]
use crate::sync_group::SyncGroup;
use nazo_state::native::NativeBackend;
use nazo_state::native::{decode_string, encode_string};
use nazo_state::{Change, Codec, EntryRef, FixedClock, PersistentStore};
use std::io;
use std::time::{Duration, Instant, UNIX_EPOCH};

mod dyn_engine;
pub(crate) use dyn_engine::DynEngineRef;

pub use crate::memory::Memory;
#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;

pub(crate) const WRONGTYPE: &str =
    "-WRONGTYPE Operation against a key holding the wrong kind of value";

pub(super) fn string_bulk(out: &mut Vec<u8>, value: Option<&[u8]>) -> bool {
    match value.map(decode_string).transpose() {
        Ok(value) => bulk(out, value),
        Err(_) => {
            error(out, WRONGTYPE);
            false
        }
    }
}

pub fn clock() -> FixedClock {
    FixedClock::shared()
}

pub type LiveRowVisitor<'a> = dyn FnMut(&[u8], &[u8]) -> io::Result<()> + 'a;

pub trait Engine {
    #[doc(hidden)]
    fn opaque_search_catalog(&self) -> bool {
        false
    }
    fn set_backend(&self) -> Option<&dyn nazo_state::native::SetBackend> {
        None
    }
    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        None
    }
    fn access_config(&self) -> nazo_state::AccessConfig {
        self.memory_view()
            .map_or_else(Default::default, |store| store.access_config())
    }
    fn configure_access(&self, config: nazo_state::AccessConfig) -> io::Result<()> {
        self.memory_view()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "access configuration"))?
            .configure_access(config)
    }
    fn memory_usage(&self) -> io::Result<nazo_state::MemoryUsage> {
        self.memory_view()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "memory accounting"))?
            .memory_usage()
    }
    /// Cold introspection walks the visible keyspace, without adding a logical
    /// key counter or allocation to every write. Internal FF keys are shorter
    /// than the nine-byte database namespace prefix and cannot be user keys.
    fn logical_key_count(&self) -> io::Result<usize> {
        let mut count = 0;
        self.visit_live_rows(&mut |key, _| {
            if key.first() != Some(&0xff) || key.len() >= 9 {
                count += 1;
            }
            Ok(())
        })?;
        Ok(count)
    }
    fn key_memory(&self, key: &[u8]) -> io::Result<Option<nazo_state::KeyMemory>> {
        self.memory_view()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "key memory accounting"))?
            .key_memory(key)
    }
    fn eviction_candidates(
        &self,
        cursor: u64,
        count: usize,
    ) -> io::Result<(u64, Vec<nazo_state::EvictionCandidate>)> {
        self.memory_view()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "eviction sampling"))?
            .eviction_candidates(cursor, count)
    }
    fn evict_if_eligible(&self, key: &[u8], volatile: bool) -> io::Result<bool>
    where
        Self: Sized,
    {
        nazo_state::native::Native::new(crate::commands::Adapter(self))
            .evict_if_eligible(key, volatile)
    }
    fn reclaim_memory(&self) -> io::Result<()> {
        self.memory_view()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "memory reclamation"))?
            .reclaim_memory()
    }

    fn pubsub(&self, _shard: bool) -> Option<&nazo_state::pubsub::PubSub> {
        None
    }
    fn publish(&self, channel: &[u8], payload: &[u8], shard: bool) -> io::Result<usize> {
        Ok(self
            .pubsub(shard)
            .map_or(0, |broker| broker.publish(channel, payload)))
    }

    #[doc(hidden)]
    #[cfg(feature = "replication")]
    fn replication_active(&self) -> bool {
        false
    }
    #[doc(hidden)]
    fn replication_database(&self) -> u64 {
        0
    }
    #[doc(hidden)]
    #[cfg(feature = "replication")]
    fn replicate_effect(&self, _frame: Vec<u8>, _keys: Vec<Vec<u8>>, _owner: u64) {}
    #[doc(hidden)]
    #[cfg(feature = "replication")]
    fn replication_failed(&self) {}
    #[doc(hidden)]
    #[cfg(feature = "replication")]
    fn replication_entry<R>(
        &self,
        physical: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.routing_entry(physical, self.command_time(), read)
    }
    fn cluster_mode(&self) -> bool {
        false
    }
    #[doc(hidden)]
    #[cfg(feature = "timeseries")]
    fn time_series_cluster(&self) -> Option<&crate::timeseries_cluster::Coordinator> {
        None
    }
    fn trim_slots(&self, _ranges: &[(u16, u16)]) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ERR This instance has cluster support disabled",
        ))
    }
    fn bitmap_max_bytes(&self) -> usize {
        512 * 1024 * 1024
    }
    fn bitmap_default_roaring(&self) -> bool {
        false
    }
    fn bitmap_roaring(&self) -> bool {
        self.bitmap_default_roaring()
    }
    fn set_bitmap_default_roaring(&self, _enabled: bool) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "bitmap configuration",
        ))
    }
    fn array_config(&self) -> nazo_state::native::ArrayConfig {
        Default::default()
    }
    fn stream_config(&self) -> nazo_state::native::StreamConfig {
        Default::default()
    }
    fn set_array_config(&self, _config: nazo_state::native::ArrayConfig) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "array configuration",
        ))
    }
    fn set_stream_config(&self, _config: nazo_state::native::StreamConfig) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "stream configuration",
        ))
    }

    fn indexed_move<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.indexed_commit(keys, run)
    }
    fn indexed_rename<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.indexed_commit(keys, run)
    }
    fn indexed_commit<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(feature = "search")]
        {
            self.commit_commands(keys, run)
        }
        #[cfg(not(feature = "search"))]
        {
            self.commit_commands(keys, |rows| {
                let (edits, result) = run(rows)?;
                nazo_state::native::catalog::batch(
                    self.opaque_search_catalog(),
                    keys,
                    rows,
                    &edits,
                )?;
                Ok((edits, result))
            })
        }
    }
    fn search_matches(&self, _key: &[u8]) -> bool {
        #[cfg(feature = "search")]
        {
            false
        }
        #[cfg(not(feature = "search"))]
        {
            self.opaque_search_catalog()
        }
    }
    #[cfg(feature = "search")]
    fn search_cache(&self) -> Option<&nazo_state::native::search::order::Cache> {
        None
    }
    #[cfg(feature = "search")]
    fn search_indexing_options(&self) -> nazo_state::native::search::IndexingOptions {
        self.search_cache()
            .map(|cache| cache.indexing_options())
            .unwrap_or_default()
    }
    fn indexed_update<R>(
        &self,
        key: &[u8],
        _intent: nazo_state::native::WriteIntent<'_>,
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        #[cfg(feature = "search")]
        {
            self.update(key, edit)
        }
        #[cfg(not(feature = "search"))]
        {
            self.update(key, |row| {
                let (change, result) = edit(row);
                match nazo_state::native::catalog::change(
                    self.opaque_search_catalog(),
                    key,
                    row,
                    &change,
                ) {
                    Ok(()) => (change, Ok(result)),
                    Err(error) => (Change::Keep, Err(error)),
                }
            })?
        }
    }
    fn replace_snapshot_with_publish(
        &self,
        _entries: Vec<nazo_state::SnapshotEntry>,
        _published: impl FnOnce(),
    ) -> io::Result<()> {
        Err(io::Error::other(
            "observed snapshot replacement unavailable",
        ))
    }

    fn visit_live_rows(&self, _visit: &mut LiveRowVisitor<'_>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "consistent key scan",
        ))
    }
    #[cfg(feature = "search")]
    fn index_snapshot(
        &self,
        _previous: &[nazo_state::native::search::ShardStamp],
        _visit: &mut nazo_state::native::search::ShardVisit<'_>,
    ) -> io::Result<Vec<nazo_state::native::search::ShardStamp>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "search snapshot",
        ))
    }

    fn command_time(&self) -> Instant {
        crate::command_clock::now()
    }
    fn set_active_expiry(&self, _enabled: bool) {}
    #[cfg(feature = "replication")]
    fn set_replica_mode(&self, _replica: bool) {}
    fn observe_keys(&self, _observer: &std::sync::Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "key publication observers",
        ))
    }
    fn set_expiry_pause(&self, _until: u64) {}
    fn lazy_expiry_enabled(&self) -> bool {
        true
    }
    fn list_pushed(&self, _key: &[u8]) {}
    fn barrier(&self) -> io::Result<bool> {
        Ok(false)
    }
    fn migration_cache(&self) -> Option<&crate::commands::migrate::Cache> {
        None
    }
    fn native_durable(&self) -> bool {
        false
    }
    fn checkpoint(&self) -> io::Result<bool> {
        Ok(false)
    }
    const MAY_BLOCK: bool = false;
    fn grouped_input(&self) -> bool {
        false
    }
    #[cfg(target_os = "linux")]
    const SYNC_EACH_WRITE: bool = false;
    /// Execute a bounded prefix already present in this connection's input.
    #[allow(clippy::too_many_arguments)]
    fn pipeline_in(
        &self,
        _id: u64,
        _version: crate::resp_codec::RespVersion,
        _first: Args<'_>,
        _input: &[u8],
        _remaining: usize,
        _out: &mut Vec<u8>,
        _record: &crate::client::Record,
    ) -> io::Result<Option<(usize, usize)>> {
        Ok(None)
    }

    fn scan_keys(
        &self,
        _id: u64,
        _cursor: u64,
        _count: usize,
        _visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "SCAN"))
    }

    const ATOMIC_COMMANDS: bool = false;
    const STAGED: bool = false;
    #[inline]
    fn is_staged(&self) -> bool {
        Self::STAGED
    }
    #[inline]
    fn atomic_commands(&self) -> bool {
        Self::ATOMIC_COMMANDS
    }
    fn flush(&self, selected: Option<nazo_state::DatabaseId>) -> io::Result<()> {
        crate::keyspace::flush(self, selected)
    }
    fn swap_databases(
        &self,
        first: nazo_state::DatabaseId,
        second: nazo_state::DatabaseId,
    ) -> io::Result<()> {
        crate::keyspace::swap(self, first, second)
    }
    fn parse_swap_databases(
        &self,
        first: &[u8],
        second: &[u8],
    ) -> Result<(nazo_state::DatabaseId, nazo_state::DatabaseId), &'static str> {
        crate::database::DatabaseLimit::current().swap(first, second)
    }
    fn command_scope<R>(
        &self,
        _run: impl FnOnce(
            &dyn nazo_state::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "atomic keyspace scope",
        ))
    }
    fn indexed_scope<R>(
        &self,
        now_ms: u64,
        written_keys: &[&[u8]],
        run: impl FnOnce(
            &dyn nazo_state::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        #[cfg(feature = "search")]
        {
            self.command_scope(|read| {
                let (changes, result) = run(read)?;
                let changes = nazo_state::native::search::order::scope_changes(
                    read,
                    changes,
                    now_ms,
                    written_keys,
                    self.search_indexing_options(),
                )?;
                Ok((changes, result))
            })
        }
        #[cfg(not(feature = "search"))]
        {
            let _ = (now_ms, written_keys);
            self.command_scope(|read| {
                let (changes, result) = run(read)?;
                nazo_state::native::catalog::scope(read, &changes)?;
                Ok((changes, result))
            })
        }
    }
    fn watch_keys(&self, _keys: &[&[u8]]) -> io::Result<Vec<nazo_state::KeyWatch>> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "WATCH"))
    }

    fn commit_observed<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            u64,
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.commit_commands(keys, |entries| run(entries, 0))
    }

    /// Borrow declared rows without treating every declaration as a business
    /// lookup. The callback must return explicit edits for observed expiry.
    fn commit_lookup<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        let lazy_expiry = self.lazy_expiry_enabled();
        if keys.len() > nazo_state::MAX_WRITE_KEYS {
            return self.command_scope(|read| {
                let (entries, expired): (Vec<_>, Vec<_>) =
                    keys.iter().map(|key| read.observed_entry(key)).unzip();
                let (edits, result) = run(&entries, &|index| lazy_expiry && expired[index])?;
                if edits.len() != keys.len() {
                    return Err(io::Error::other("wrong number of command edits"));
                }
                let edits = keys
                    .iter()
                    .zip(edits)
                    .filter(|(_, edit)| {
                        !matches!(edit, nazo_state::TransactionEdit::Value(Change::Keep))
                    })
                    .map(|(key, edit)| (key.to_vec(), edit))
                    .collect();
                Ok((edits, result))
            });
        }
        self.commit_observed(keys, |entries, expired| {
            run(entries, &|index| {
                lazy_expiry
                    && 1u64
                        .checked_shl(index as u32)
                        .is_some_and(|mask| expired & mask != 0)
            })
        })
    }

    fn commit_commands<R>(
        &self,
        _keys: &[&[u8]],
        _run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "atomic commands",
        ))
    }

    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R>;
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.update(key, |entry| (Change::Keep, read(entry)))
    }
    /// Observe a routing key at wall time without publishing expiry or access
    /// events.
    fn routing_entry<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.entry(key, |entry| {
            read(entry.filter(|entry| entry.expires_at.is_none_or(|deadline| deadline > at)))
        })
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R>;
    fn byte_edit<R>(
        &self,
        key: &[u8],
        _intent: nazo_state::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(nazo_state::ByteEdit, R)>,
    ) -> io::Result<R> {
        self.update(key, |entry| {
            match prepare(entry).and_then(|(edit, result)| Ok((edit.into_change(entry)?, result))) {
                Ok((change, result)) => (change, Ok(result)),
                Err(error) => (Change::Keep, Err(error)),
            }
        })?
    }
    fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.update(key, |old| {
            let (change, result) = f(old);
            let owned = match change {
                Change::Keep => Change::Keep,
                Change::Delete => Change::Delete,
                Change::Put { value, expires_at } => Change::Put {
                    value: value.to_vec(),
                    expires_at,
                },
            };
            (owned, result)
        })
    }
    fn put(&self, key: &[u8], val: &[u8], deadline: Option<Instant>) -> io::Result<()>;
    fn delete(&self, key: &[u8]) -> io::Result<bool>;
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()>;
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize>;
    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        let _peek = nazo_state::AccessNoTouch::enter();
        self.entry(key, |old| old.map(|entry| entry.expires_at))
    }
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        let _peek = nazo_state::AccessNoTouch::enter();
        let deadline = self.entry(key, |old| old.map(|entry| entry.expires_at))?;
        Ok(deadline.map(|d| d.map(|at| at.saturating_duration_since(Instant::now()))))
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool>;
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool>;
    fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        self.get(key, |v| v.is_some())
    }
    fn replace_if_present(&self, key: &[u8], value: &[u8]) -> io::Result<bool> {
        self.update_borrowed(key, |old| {
            if old.is_some() {
                (Change::set(value), true)
            } else {
                (Change::Keep, false)
            }
        })
    }
    fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>) -> io::Result<()> {
        self.update(key, |entry| {
            if !string_bulk(out, entry.map(|entry| entry.value)) {
                return (Change::Keep, ());
            }
            let change = match entry {
                None => Change::Keep,
                Some(entry) if at.is_none() && entry.expires_at.is_none() => Change::Keep,
                Some(_) if at.is_some_and(|at| at <= Instant::now()) => Change::Delete,
                Some(entry) => Change::Put {
                    value: entry.value.to_vec(),
                    expires_at: at,
                },
            };
            (change, ())
        })
    }
    fn getdel(
        &self,
        key: &[u8],
        out: &mut Vec<u8>,
        _emit: impl FnOnce(&mut Vec<u8>, Option<&[u8]>),
    ) -> io::Result<()> {
        self.update(key, |old| {
            let emitted = string_bulk(out, old.map(|entry| entry.value));
            let change = if emitted && old.is_some() {
                Change::Delete
            } else {
                Change::Keep
            };
            (change, ())
        })
    }
    fn sweep(&self) -> io::Result<()>;
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R>;
}

/// Keep runtime ownership out of the command tree's engine type. A worker
/// borrows its view after taking ownership of the source, then uses that view
/// for its whole loop. The callback cannot return a borrow of a temporary view.
pub(crate) trait EngineSource {
    type View<'a>: Engine
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R;
}

impl<E: Engine> EngineSource for E {
    type View<'a>
        = E
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        run(self)
    }
}

pub(super) struct Persisted<const SYNC: bool> {
    store: PersistentStore<SYNC>,
    #[cfg(feature = "search")]
    group: Option<Box<SyncGroup>>,
    grouped_pipeline: bool,
}
impl<const SYNC: bool> Persisted<SYNC> {
    #[cold]
    pub(super) fn open(
        path: std::path::PathBuf,
        _clients: usize,
        grouped_pipeline: bool,
    ) -> io::Result<Self> {
        let store = PersistentStore::open_with_shards_and_clock(
            path,
            nazo_state::default_shard_count(),
            clock(),
        )?;
        // The reduced service uses guarded document admission. Its existing
        // exact path cannot delegate to the raw independent-put group.
        #[cfg(feature = "search")]
        let group = (SYNC
            && _clients > 1
            && store.supports_independent_puts()
            && std::env::var_os("NAZO_TEST_DISABLE_GROUP").is_none())
        .then(|| {
            std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(_clients)
        })
        .filter(|&workers| workers > 1)
        .map(|workers| Box::new(SyncGroup::new(workers)));
        Ok(Self {
            store,
            #[cfg(feature = "search")]
            group,
            grouped_pipeline,
        })
    }
}

impl<const SYNC: bool> EngineSource for Persisted<SYNC> {
    type View<'a>
        = PersistedView<'a, SYNC>
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        run(&PersistedView {
            store: &self.store,
            #[cfg(feature = "search")]
            group: self.group.as_deref(),
            grouped_pipeline: self.grouped_pipeline,
        })
    }
}

/// TCP owners and embedded borrowers share this one command implementation.
/// Group state stays owned by `Persisted`; the embedded view has no group.
pub(super) struct PersistedView<'a, const SYNC: bool> {
    store: &'a PersistentStore<SYNC>,
    #[cfg(feature = "search")]
    group: Option<&'a SyncGroup>,
    grouped_pipeline: bool,
}

impl<'a, const SYNC: bool> PersistedView<'a, SYNC> {
    pub(super) fn borrowed(store: &'a PersistentStore<SYNC>) -> Self {
        Self {
            store,
            #[cfg(feature = "search")]
            group: None,
            grouped_pipeline: false,
        }
    }
}

impl<const SYNC: bool> Engine for PersistedView<'_, SYNC> {
    fn opaque_search_catalog(&self) -> bool {
        self.store.native_opaque_search_catalog()
    }
    fn set_backend(&self) -> Option<&dyn nazo_state::native::SetBackend> {
        Some(self.store)
    }
    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        Some(self.store)
    }
    fn indexed_move<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        crate::indexing::move_between(self.store, keys, run)
    }
    fn indexed_rename<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        crate::indexing::rename(self.store, keys, run)
    }
    fn indexed_commit<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        crate::indexing::transaction(self.store, keys, run)
    }
    #[cfg(feature = "search")]
    fn search_matches(&self, key: &[u8]) -> bool {
        self.store.search_cache().matches(key)
    }
    #[cfg(feature = "search")]
    fn search_cache(&self) -> Option<&nazo_state::native::search::order::Cache> {
        Some(self.store.search_cache())
    }
    fn indexed_update<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        crate::indexing::update(self.store, key, intent, edit)
    }
    fn bitmap_default_roaring(&self) -> bool {
        self.store.bitmap_default_roaring()
    }
    fn bitmap_roaring(&self) -> bool {
        self.store.bitmap_roaring()
    }
    fn set_bitmap_default_roaring(&self, enabled: bool) -> io::Result<()> {
        self.store.set_bitmap_default_roaring(enabled);
        Ok(())
    }
    fn array_config(&self) -> nazo_state::native::ArrayConfig {
        self.store.array_config()
    }
    fn stream_config(&self) -> nazo_state::native::StreamConfig {
        self.store.stream_config()
    }
    fn set_array_config(&self, config: nazo_state::native::ArrayConfig) -> io::Result<()> {
        self.store.set_array_config(config)
    }
    fn set_stream_config(&self, config: nazo_state::native::StreamConfig) -> io::Result<()> {
        self.store.set_stream_config(config)
    }
    fn set_active_expiry(&self, enabled: bool) {
        self.store.native_set_active_expiry(enabled);
    }
    #[cfg(feature = "replication")]
    fn set_replica_mode(&self, replica: bool) {
        self.store.native_set_replica_mode(replica);
    }
    fn observe_keys(&self, observer: &std::sync::Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        self.store.native_observe_keys(observer)
    }
    fn set_expiry_pause(&self, until: u64) {
        self.store.native_set_expiry_pause(until);
    }
    fn lazy_expiry_enabled(&self) -> bool {
        self.store.native_lazy_expiry_enabled()
    }
    fn visit_live_rows(&self, visit: &mut crate::engine::LiveRowVisitor<'_>) -> io::Result<()> {
        self.store.visit_live_rows(visit)
    }
    fn replace_snapshot_with_publish(
        &self,
        entries: Vec<nazo_state::SnapshotEntry>,
        published: impl FnOnce(),
    ) -> io::Result<()> {
        self.store.replace_snapshot_with_publish(entries, published)
    }

    #[cfg(feature = "search")]
    fn index_snapshot(
        &self,
        previous: &[nazo_state::native::search::ShardStamp],
        visit: &mut nazo_state::native::search::ShardVisit<'_>,
    ) -> io::Result<Vec<nazo_state::native::search::ShardStamp>> {
        self.store.index_snapshot(previous, visit)
    }

    fn scan_keys(
        &self,
        _id: u64,
        cursor: u64,
        count: usize,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.store.scan_keys(cursor, count, visit)
    }

    const ATOMIC_COMMANDS: bool = true;
    fn command_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn nazo_state::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        let apply = |read: &dyn nazo_state::TransactionRead| {
            let (edits, result) = run(read)?;
            for (key, edit) in &edits {
                nazo_state::native::note_subexpiry_edit(self.store, key, edit);
            }
            Ok((edits, result))
        };
        if crate::replay::replaying() {
            self.store
                .transaction_replay_scope_with_publish(apply, crate::client::tracking::published)
        } else {
            self.store
                .transaction_scope_with_publish(apply, crate::client::tracking::published)
        }
    }
    fn watch_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<nazo_state::KeyWatch>> {
        self.store.watch_keys(keys)
    }

    fn commit_observed<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            u64,
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        let store = self.store;
        store.transaction_observed_with_publish(
            keys,
            |entries, expired| {
                let (edits, result) = run(entries, expired)?;
                for (key, edit) in keys.iter().zip(&edits) {
                    nazo_state::native::note_subexpiry_edit(&*store, key, edit);
                }
                Ok((edits, result))
            },
            crate::client::tracking::published,
        )
    }

    fn commit_commands<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.store
            .native_transaction_with_publish(keys, run, crate::client::tracking::published)
    }

    fn grouped_input(&self) -> bool {
        self.grouped_pipeline
    }
    fn barrier(&self) -> io::Result<bool> {
        self.store.durability_barrier()?;
        Ok(true)
    }
    fn native_durable(&self) -> bool {
        true
    }
    fn checkpoint(&self) -> io::Result<bool> {
        PersistentStore::checkpoint(self.store)?;
        Ok(true)
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        #[cfg(feature = "search")]
        {
            self.store.native_put_many(entries)
        }
        #[cfg(not(feature = "search"))]
        {
            crate::indexing::replace_many(self.store, entries)
        }
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        #[cfg(feature = "search")]
        {
            self.store.remove_many_borrowed(keys.collect())
        }
        #[cfg(not(feature = "search"))]
        {
            crate::indexing::remove_many(self.store, &keys.collect::<Vec<_>>())
        }
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.store.read_many_all(keys, read)
    }
    const MAY_BLOCK: bool = true;
    #[cfg(target_os = "linux")]
    const SYNC_EACH_WRITE: bool = SYNC;
    #[allow(clippy::too_many_arguments)]
    fn pipeline_in(
        &self,
        id: u64,
        version: crate::resp_codec::RespVersion,
        first: Args<'_>,
        input: &[u8],
        remaining: usize,
        out: &mut Vec<u8>,
        record: &crate::client::Record,
    ) -> io::Result<Option<(usize, usize)>> {
        if !self.grouped_pipeline {
            return Ok(None);
        }
        crate::collect::execute(
            self.store, id, version, first, input, remaining, out, record,
        )
    }

    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.store.read(key, f)
    }
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.store.read_entry(key, read)
    }
    fn routing_entry<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.store.read_entry_no_expire_at(key, at, read)
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        crate::indexing::update(self.store, key, nazo_state::native::WriteIntent::All, f)
    }
    fn byte_edit<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(nazo_state::ByteEdit, R)>,
    ) -> io::Result<R> {
        crate::indexing::byte_edit(self.store, key, intent, prepare)
    }
    fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        crate::indexing::borrowed_update(self.store, key, f)
    }
    fn put(&self, key: &[u8], val: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        #[cfg(feature = "search")]
        {
            if SYNC
                && deadline.is_none()
                && (4096..=65536).contains(&val.len())
                && key.len() <= 256
                && let Some(group) = &self.group
            {
                group.put(self.store, key, val)?;
            } else {
                self.store.put(key, val, deadline)?;
            }
            if nazo_state::native::has_subexpiry(val) {
                self.store.native_note_subexpiry(key);
            }
            Ok(())
        }
        #[cfg(not(feature = "search"))]
        {
            crate::indexing::borrowed_update(self.store, key, |_| {
                (
                    Change::Put {
                        value: val,
                        expires_at: deadline,
                    },
                    (),
                )
            })
        }
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.update(key, |row| {
            (
                if row.is_some() {
                    Change::Delete
                } else {
                    Change::Keep
                },
                row.is_some(),
            )
        })
    }
    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        let _peek = nazo_state::AccessNoTouch::enter();
        self.entry(key, |row| row.map(|entry| entry.expires_at))
    }
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        let _peek = nazo_state::AccessNoTouch::enter();
        self.store.ttl(key)
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool> {
        self.expire_if(key, deadline, |_| true)
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.store.native_expire_if(key, at, |entry| {
            Ok(entry.is_some_and(|row| accept(row.expires_at)))
        })
    }
    fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>) -> io::Result<()> {
        self.store.native_expire_if(key, at, |entry| {
            Ok(string_bulk(out, entry.map(|row| row.value))
                && entry.is_some_and(|row| at.is_some() || row.expires_at.is_some()))
        })?;
        Ok(())
    }
    fn sweep(&self) -> io::Result<()> {
        self.store.native_sweep_expired(128)
    }
}

const SYNTAX: &str = "-ERR syntax error";

const INTEGER: &str = "-ERR value is not an integer or out of range";
const TIME: &str = "-ERR invalid expire time";
type Syntax<T> = Result<T, &'static str>;

fn is(word: &[u8], upper: &[u8]) -> bool {
    word.eq_ignore_ascii_case(upper)
}

fn number(bytes: &[u8]) -> Syntax<i64> {
    nazo_state::DecimalI64::decode(bytes).map_err(|_| INTEGER)
}

pub(crate) fn deadline(
    now: Instant,
    unit: &[u8],
    value: &[u8],
    set: bool,
) -> Syntax<(Instant, bool)> {
    let value = number(value)?;
    if set && value <= 0 {
        return Err(TIME);
    }
    let epoch = is(unit, b"EXAT") || is(unit, b"PXAT");
    let seconds = is(unit, b"EX") || is(unit, b"EXAT");
    let millis = value
        .checked_mul(if seconds { 1000 } else { 1 })
        .ok_or(TIME)?;
    let anchor = clock();
    let (wall, now) = anchor.sample_at(now).ok_or(TIME)?;
    let wall_ms = wall
        .duration_since(UNIX_EPOCH)
        .map_err(|_| TIME)?
        .as_millis();
    let wall_ms = i64::try_from(wall_ms).map_err(|_| TIME)?;
    let target = if epoch {
        millis
    } else {
        wall_ms.checked_add(millis).ok_or(TIME)?
    };
    if target <= wall_ms {
        return Ok((now, true));
    }
    let at = anchor
        .to_instant(
            UNIX_EPOCH
                .checked_add(Duration::from_millis(target as u64))
                .ok_or(TIME)?,
        )
        .ok_or(TIME)?;
    Ok((at, false))
}

#[derive(Default)]
struct SetOptions<'a> {
    condition: Option<(conditional::Comparison, &'a [u8])>,
    nx: bool,
    xx: bool,
    get: bool,
    keep: bool,
    until: Option<Instant>,
    due: bool,
}

impl SetOptions<'_> {
    fn set_deadline(&mut self, now: Instant, unit: &[u8], value: &[u8]) -> Syntax<()> {
        let (until, due) = deadline(now, unit, value, true)?;
        self.until = Some(until);
        self.due = due;
        Ok(())
    }
}

fn set_options<'a>(db: &impl Engine, args: Args<'a>) -> Syntax<SetOptions<'a>> {
    let mut opt = SetOptions::default();
    if args.len() == 4 {
        let arg = args.at(3);
        if is(arg, b"NX") {
            opt.nx = true;
            return Ok(opt);
        }
        if is(arg, b"XX") {
            opt.xx = true;
            return Ok(opt);
        }
        if is(arg, b"GET") {
            opt.get = true;
            return Ok(opt);
        }
        if is(arg, b"KEEPTTL") {
            opt.keep = true;
            return Ok(opt);
        }
        return Err(SYNTAX);
    }
    let mut time: Option<(&[u8], &[u8])> = None;
    let mut tail = args.tail(3);
    while let Some(arg) = tail.next() {
        if is(arg, b"NX") && !opt.xx && opt.condition.is_none() {
            opt.nx = true
        } else if is(arg, b"XX") && !opt.nx && opt.condition.is_none() {
            opt.xx = true
        } else if is(arg, b"GET") {
            opt.get = true
        } else if is(arg, b"KEEPTTL") && time.is_none() {
            opt.keep = true
        } else if matches_time(arg) && !opt.keep && time.is_none_or(|(unit, _)| is(unit, arg)) {
            time = Some((arg, tail.next().ok_or(SYNTAX)?));
        } else if let Some(cmp) = conditional::Comparison::parse(arg)
            && !opt.nx
            && !opt.xx
            && opt.condition.is_none_or(|(old, _)| old == cmp)
        {
            opt.condition = Some((cmp, tail.next().ok_or(SYNTAX)?));
        } else {
            return Err(SYNTAX);
        }
    }
    if let Some((unit, value)) = time {
        opt.set_deadline(db.command_time(), unit, value)?
    }
    Ok(opt)
}

fn matches_time(arg: &[u8]) -> bool {
    [b"EX".as_slice(), b"PX", b"EXAT", b"PXAT"]
        .iter()
        .any(|mode| is(arg, mode))
}

fn store(
    db: &impl Engine,
    out: &mut Vec<u8>,
    key: &[u8],
    value: &[u8],
    opt: SetOptions<'_>,
) -> io::Result<()> {
    let encoded = encode_string(value);
    let value = encoded.as_ref();
    if opt.condition.is_none() && !opt.nx && !opt.xx && !opt.get && !opt.keep {
        if opt.due {
            db.delete(key)?;
        } else {
            db.put(key, value, opt.until)?;
        }
        out.extend_from_slice(OK);
        return Ok(());
    }
    if db.is_staged()
        && let Some((count, deadline)) = db.set_backend().and_then(|s| s.staged_set(key))
    {
        let exists = count != 0;
        if exists && (opt.get || opt.condition.is_some()) {
            error(out, WRONGTYPE);
            return Ok(());
        }
        let accepted = !(opt.nx && exists || opt.xx && !exists)
            && opt
                .condition
                .is_none_or(|(cmp, wanted)| cmp.accepts(None, wanted) == Ok(true));
        if opt.get {
            string_bulk(out, None);
        } else {
            out.extend_from_slice(if accepted { OK } else { NIL });
        }
        if accepted {
            if opt.due {
                db.delete(key)?;
            } else {
                db.put(key, value, if opt.keep { deadline } else { opt.until })?;
            }
        }
        return Ok(());
    }
    if opt.xx && !opt.get && !opt.keep && opt.until.is_none() {
        let changed = db.replace_if_present(key, value)?;
        out.extend_from_slice(if changed { OK } else { NIL });
        return Ok(());
    }
    db.update_borrowed(key, |old| {
        let mut accepted = !(opt.nx && old.is_some() || opt.xx && old.is_none());
        if opt.get && !string_bulk(out, old.map(|old| old.value)) {
            return (Change::Keep, ());
        }
        if let Some((cmp, wanted)) = opt.condition {
            match cmp.accepts(old.map(|e| e.value), wanted) {
                Ok(pass) => accepted &= pass,
                Err(reason) => {
                    error(out, reason);
                    return (Change::Keep, ());
                }
            }
        }
        if !opt.get {
            out.extend_from_slice(if accepted { OK } else { NIL });
        }
        let change = if !accepted {
            Change::Keep
        } else if opt.due {
            Change::Delete
        } else {
            let expires_at = if opt.keep {
                old.and_then(|entry| entry.expires_at)
            } else {
                opt.until
            };
            Change::Put { value, expires_at }
        };
        (change, ())
    })
}

mod conditional;
pub(crate) mod multi_set;
mod wide;

fn exists(db: &impl Engine, args: Args<'_>) -> io::Result<i64> {
    let first = args.at(1);
    if args.tail(2).all(|key| key == first) {
        let count = (args.len() - 1) as i64;
        return Ok(if db.contains_key(first)? { count } else { 0 });
    }
    // EXEC already owns the physical write set. Count occurrences, including
    // duplicates, without asking for a value or acquiring another lock.
    if db.is_staged() && db.set_backend().is_some() {
        return args
            .tail(1)
            .try_fold(0i64, |n, key| Ok(n + i64::from(db.contains_key(key)?)));
    }
    with_read_keys(args, |keys| {
        db.read_many_dyn(keys, |values| {
            values.iter().filter(|v| v.is_some()).count() as i64
        })
    })
}

// Wide reads have already been routed separately. Keep the wire-only scratch
// array out of the shared dispatcher and use borrowed arguments as-is.
#[inline(always)]
fn with_read_keys<R>(args: Args<'_>, read: impl FnOnce(&[&[u8]]) -> R) -> R {
    if let Args::Borrowed(argv) = args {
        return read(&argv[1..]);
    }
    with_read_keys_wire(args, read)
}

#[inline(never)]
fn with_read_keys_wire<R>(args: Args<'_>, read: impl FnOnce(&[&[u8]]) -> R) -> R {
    let mut keys = [b"".as_slice(); nazo_state::MAX_READ_KEYS];
    let keys = &mut keys[..args.len() - 1];
    for (slot, key) in keys.iter_mut().zip(args.tail(1)) {
        *slot = key;
    }
    read(keys)
}

fn expire(db: &impl Engine, args: Args<'_>, out: &mut Vec<u8>, unit: &[u8]) -> io::Result<()> {
    let mut nx = false;
    let mut xx = false;
    let mut gt = false;
    let mut lt = false;
    for flag in args.tail(3) {
        if is(flag, b"NX") {
            nx = true;
        } else if is(flag, b"XX") {
            xx = true;
        } else if is(flag, b"GT") {
            gt = true;
        } else if is(flag, b"LT") {
            lt = true;
        } else {
            out.extend_from_slice(b"-ERR Unsupported option ");
            for &byte in flag.iter().take_while(|&&byte| byte != 0) {
                out.push(if matches!(byte, b'\r' | b'\n') {
                    b' '
                } else {
                    byte
                });
            }
            out.extend_from_slice(b"\r\n");
            return Ok(());
        }
    }
    if nx && (xx || gt || lt) {
        error(
            out,
            "-ERR NX and XX, GT or LT options at the same time are not compatible",
        );
        return Ok(());
    }
    if gt && lt {
        error(
            out,
            "-ERR GT and LT options at the same time are not compatible",
        );
        return Ok(());
    }
    let expire_at = match deadline(db.command_time(), unit, args.at(2), false) {
        Ok((at, _)) => at,
        Err(msg) => {
            expiry_error(out, msg, args.at(0));
            return Ok(());
        }
    };
    let key = args.at(1);
    let changed = if nx || xx || gt || lt {
        db.expire_if(key, Some(expire_at), |old| {
            !(nx && old.is_some()
                || xx && old.is_none()
                || gt && old.is_none_or(|at| expire_at <= at)
                || lt && old.is_some_and(|at| expire_at >= at))
        })?
    } else {
        db.expire(key, Some(expire_at))?
    };
    int(out, i64::from(changed));
    Ok(())
}

fn expiry_error(out: &mut Vec<u8>, message: &str, verb: &[u8]) {
    if message == TIME {
        out.extend_from_slice(b"-ERR invalid expire time in '");
        out.extend(verb.iter().map(u8::to_ascii_lowercase));
        out.extend_from_slice(b"' command\r\n");
    } else {
        error(out, message);
    }
}

fn getex(db: &impl Engine, args: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    let at = match args.len() {
        2 => {
            return db.get(args.at(1), |value| {
                string_bulk(out, value);
            });
        }
        3 if is(args.at(2), b"PERSIST") => None,
        4 if matches_time(args.at(2)) => {
            match deadline(db.command_time(), args.at(2), args.at(3), true) {
                Ok((at, _)) => Some(at),
                Err(msg) => {
                    return db.get(args.at(1), |value| match value {
                        None => out.extend_from_slice(NIL),
                        Some(raw) if decode_string(raw).is_err() => error(out, WRONGTYPE),
                        Some(_) => expiry_error(out, msg, args.at(0)),
                    });
                }
            }
        }
        _ => {
            error(out, SYNTAX);
            return Ok(());
        }
    };
    db.getex(args.at(1), at, out)
}

fn counter(
    db: &impl Engine,
    out: &mut Vec<u8>,
    key: &[u8],
    delta: i64,
    subtract: bool,
) -> io::Result<()> {
    db.update_borrowed(key, move |old| {
        let change = match nazo_state::native::counter_value(old.map(|e| e.value), delta, subtract)
        {
            Ok(value) => {
                let start = out.len();
                int(out, value);
                Change::Put {
                    // Store the same canonical digits already emitted between ':' and CRLF.
                    value: &out[start + 1..out.len() - 2],
                    expires_at: old.and_then(|entry| entry.expires_at),
                }
            }
            Err(msg) => {
                out.push(b'-');
                error(out, &msg.to_string());
                Change::Keep
            }
        };
        (change, ())
    })
}

/// Returns true to close the connection once this reply is sent.
#[cfg(test)]
pub fn execute(db: &impl Engine, args: Args<'_>, out: &mut Vec<u8>) -> io::Result<bool> {
    execute_version(db, args, out, RespVersion::Resp2)
}

pub fn execute_version(
    db: &impl Engine,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<bool> {
    let _command_clock = crate::command_clock::ensure();
    let observation = crate::diagnostics::Probe::start(args);
    let start = out.len();
    let mut scratch = [0; 32];
    let word = command_word(args.at(0), &mut scratch);
    let result = execute_observed(db, args, word, out, version, |out, reply| {
        reply.append(out, version)
    });
    observation.finish(args, out.get(start..).unwrap_or_default(), 0);
    result
}

impl ReadReply<'_> {
    #[inline(always)]
    pub(crate) fn append(self, out: &mut Vec<u8>, version: RespVersion) {
        match self {
            Self::Value { bytes, .. } => {
                bulk(out, bytes);
            }
            Self::Array(values) => crate::resp::bulk_array_version(out, values, version),
        }
    }
}

pub enum ReadReply<'a> {
    Value {
        bytes: Option<&'a [u8]>,
        detached: bool,
    },
    Array(&'a [Option<&'a [u8]>]),
}

/// Borrow canonical command words. Only mixed/lowercase verbs need scratch space.
/// Keep the input untouched for diagnostics, transaction replay and errors.
#[inline]
pub(crate) fn command_word<'a>(verb: &'a [u8], scratch: &'a mut [u8; 32]) -> Option<&'a [u8]> {
    let dst = scratch.get_mut(..verb.len())?;
    if !verb.iter().any(u8::is_ascii_lowercase) {
        return Some(verb);
    }
    dst.copy_from_slice(verb);
    dst.make_ascii_uppercase();
    Some(dst)
}

/// The session owns its observation. Nested callers use execute_version
/// to start a distinct observation for each child command.
pub(crate) fn execute_observed<E: Engine>(
    db: &E,
    args: Args<'_>,
    word: Option<&[u8]>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<bool> {
    crate::diagnostics::Probe::set_location(db.replication_database());
    #[cfg(feature = "replication")]
    let effects =
        crate::replication::effects::Command::capture(db, db.replication_database(), args);
    let read = crate::client::tracking::read(args, db.is_staged());
    let start = out.len();
    let result = match word {
        Some(name) => match fast_cmd(name) {
            Some(cmd) => execute_core(db, cmd, args, out, version, |out, reply, _| {
                emit(out, reply);
                0
            })
            .map(|_| false),
            None => execute_extended(db, args, name, out, version, emit),
        },
        None => {
            crate::resp::unknown_command(out, args);
            Ok(false)
        }
    };
    #[cfg(not(feature = "search"))]
    let result = crate::indexing::reply(result, out, start, false);
    read.finish(result.is_ok());
    #[cfg(feature = "replication")]
    if result.is_ok() {
        let id = db.replication_database();
        if let Some(effects) = effects {
            effects.finish(db, id, args, out.get(start..).unwrap_or_default());
        }
    }
    if version == RespVersion::Resp3 && out.get(start..) == Some(NIL) {
        out.truncate(start);
        out.extend_from_slice(b"_\r\n");
    }
    result
}

/// Single authoritative execution for extended (non-core) `Route::Native` commands
/// invoked through the unified Embedded/TCP pipeline.
#[inline(never)]
pub(crate) fn execute_native_unified<E: Engine>(
    db: &E,
    name: &[u8],
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: &mut dyn FnMut(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let start = out.len();
    let result = execute_extended(db, args, name, out, version, |out, reply| emit(out, reply));
    #[cfg(not(feature = "search"))]
    let result = crate::indexing::reply(result, out, start, false);
    if version == RespVersion::Resp3 && out.get(start..) == Some(NIL) {
        out.truncate(start);
        out.extend_from_slice(b"_\r\n");
    }
    result.map(|_| ())
}

// Both callers have already ruled out core commands. Keep a single
// implementation for the remaining verbs, including their arity errors.
fn execute_extended<E: Engine>(
    db: &E,
    args: Args<'_>,
    name: &[u8],
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<bool> {
    let verb = args.at(0);
    let n = args.len();
    let exact = |size| n == size;
    let unary = || args.at(1);
    match name {
        b"LOLWUT" => {
            crate::lolwut::run(args, version, out);
            return Ok(false);
        }
        b"MONITOR" => {
            if !exact(1) {
                crate::resp::wrong_arity(out, b"monitor");
            } else {
                error(out, "-ERR MONITOR isn't allowed for DENY BLOCKING client");
            }
            return Ok(false);
        }
        b"DBSIZE" => {
            if !exact(1) {
                crate::resp::wrong_arity(out, verb);
                return Ok(false);
            }
            let mut n = 0_i64;
            db.visit_live_rows(&mut |_, _| {
                n += 1;
                Ok(())
            })?;
            crate::resp::int(out, n);
            return Ok(false);
        }
        b"PUBLISH" | b"SPUBLISH" | b"PUBSUB" => {
            crate::pubsub::command(db, args, out)?;
            return Ok(false);
        }
        b"DIGEST" => {
            if exact(2) {
                conditional::digest(db, unary(), out)?;
                return Ok(false);
            }
        }
        b"DELEX" => {
            conditional::delete(db, args, out)?;
            return Ok(false);
        }
        b"TOUCH" => {
            if exact(2) {
                out.extend_from_slice(if db.contains_key(unary())? {
                    b":1\r\n"
                } else {
                    b":0\r\n"
                });
                return Ok(false);
            }
            if n >= 2 {
                if n - 1 > nazo_state::MAX_READ_KEYS {
                    wide::read(db, args, out, false, emit)?;
                } else {
                    int(out, exists(db, args)?);
                }
                return Ok(false);
            }
        }
        b"TIME" => {
            if exact(1) {
                let (wall, _) = clock()
                    .sample_at(db.command_time())
                    .ok_or_else(|| io::Error::other("invalid server time"))?;
                let t = wall.duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
                out.extend_from_slice(b"*2\r\n");
                bulk(out, Some(t.as_secs().to_string().as_bytes()));
                bulk(out, Some(t.subsec_micros().to_string().as_bytes()));
                return Ok(false);
            }
        }
        b"EXPIRETIME" | b"PEXPIRETIME" => {
            if exact(2) {
                let stamp = db.expiration(unary())?;
                let value = match stamp {
                    None => -2,
                    Some(None) => -1,
                    Some(Some(at)) => {
                        let ms = clock()
                            .sample_at(at)
                            .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
                            .ok_or_else(|| io::Error::other("deadline outside epoch milliseconds"))?
                            .as_millis();
                        i64::try_from(if name == b"EXPIRETIME" {
                            (ms + 500) / 1000
                        } else {
                            ms
                        })
                        .map_err(io::Error::other)?
                    }
                };
                int(out, value);
                return Ok(false);
            }
        }
        b"GETSET" => {
            if exact(3) {
                let options = SetOptions {
                    get: true,
                    ..SetOptions::default()
                };
                store(db, out, unary(), args.at(2), options)?;
                return Ok(false);
            }
        }
        b"SCAN" => {
            crate::commands::scan::run(db, args, out)?;
            return Ok(false);
        }
        b"MULTI" | b"WATCH" | b"UNWATCH" => {
            // Unsupported transaction entry must not reinterpret already-pipelined
            // transaction commands as independent writes. No transaction is started.
            error(
                out,
                "-ERR transactions are not supported; closing connection",
            );
            return Ok(true);
        }
        b"CLIENT" => {
            if exact(4)
                && is(unary(), b"SETINFO")
                && (is(args.at(2), b"LIB-NAME") || is(args.at(2), b"LIB-VER"))
            {
                out.extend_from_slice(OK);
            } else {
                error(out, "-ERR unsupported CLIENT subcommand");
            }
            return Ok(false);
        }
        b"MSETEX" | b"MSETNX" => {
            multi_set::execute(db, args, out)?;
            return Ok(false);
        }
        b"QUIT" => {
            out.extend_from_slice(OK);
            return Ok(true);
        }
        b"NZSYNC" | b"NZCHECKPOINT" => {
            if exact(1) {
                let enabled = if name == b"NZSYNC" {
                    db.barrier()?
                } else {
                    db.checkpoint()?
                };
                if enabled {
                    out.extend_from_slice(b"+OK\r\n");
                } else {
                    error(out, "-ERR persistence is disabled");
                }
                return Ok(false);
            }
        }
        b"DUMP" | b"RESTORE" | b"RESTORE-ASKING" => {
            if !crate::rdb::command(db, args, out)? {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
        b"SLOWLOG" | b"LATENCY" | b"HOTKEYS" => {
            if !crate::diagnostics::command(args, version, out) {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
        b"OBJECT" | b"MEMORY" => {
            if !crate::memory_controls::command(db, args, version, out)? {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
        b"BLPOP" | b"BRPOP" | b"LMPOP" | b"BLMPOP" | b"LMOVE" | b"BLMOVE" | b"LMOVEM"
        | b"BLMOVEM" | b"RPOPLPUSH" | b"BRPOPLPUSH" | b"BZPOPMIN" | b"BZPOPMAX" | b"BZMPOP"
        | b"BZMOVE" => {
            if !crate::blocking_list::execute_immediate(db, args, version, out)? {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
        _ => {
            if !crate::commands::execute(db, name, args, out, version)? {
                crate::resp::unknown_command(out, args);
            }
            return Ok(false);
        }
    }
    crate::resp::wrong_arity(out, verb);
    Ok(false)
}

pub(crate) const FAST_CMD_COUNT: usize = 25;

pub(crate) const FAST_CMD_IDS: [u16; FAST_CMD_COUNT] = {
    use crate::commands::metadata::id;
    [
        id::PING,
        id::GET,
        id::SET,
        id::EXISTS,
        id::DEL,
        id::UNLINK,
        id::GETDEL,
        id::INCR,
        id::DECR,
        id::INCRBY,
        id::DECRBY,
        id::SETEX,
        id::PSETEX,
        id::GETEX,
        id::EXPIRE,
        id::PEXPIRE,
        id::EXPIREAT,
        id::PEXPIREAT,
        id::TTL,
        id::PTTL,
        id::PERSIST,
        id::MGET,
        id::MSET,
        id::STRLEN,
        id::ECHO,
    ]
};

#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FastCmd {
    Ping = 0,
    Get = 1,
    Set = 2,
    Exists = 3,
    Del = 4,
    Unlink = 5,
    Getdel = 6,
    Incr = 7,
    Decr = 8,
    Incrby = 9,
    Decrby = 10,
    Setex = 11,
    Psetex = 12,
    Getex = 13,
    Expire = 14,
    Pexpire = 15,
    Expireat = 16,
    Pexpireat = 17,
    Ttl = 18,
    Pttl = 19,
    Persist = 20,
    Mget = 21,
    Mset = 22,
    Strlen = 23,
    Echo = 24,
}

impl FastCmd {
    #[inline(always)]
    pub(crate) fn slot(self) -> usize {
        self as usize
    }

    #[inline(always)]
    pub(crate) fn id(self) -> u16 {
        FAST_CMD_IDS[self as usize]
    }

    #[inline(always)]
    pub(crate) fn needs_command_clock(self, argc: usize) -> bool {
        matches!(
            self,
            Self::Setex
                | Self::Psetex
                | Self::Getex
                | Self::Expire
                | Self::Pexpire
                | Self::Expireat
                | Self::Pexpireat
                | Self::Ttl
                | Self::Pttl
        ) || (self == Self::Set && argc >= 5)
    }

    #[inline(always)]
    pub(crate) fn touches_storage(self) -> bool {
        !matches!(self, Self::Ping | Self::Echo)
    }

    #[inline(always)]
    pub(crate) fn is_write(self) -> bool {
        !matches!(
            self,
            Self::Ping
                | Self::Echo
                | Self::Get
                | Self::Exists
                | Self::Ttl
                | Self::Pttl
                | Self::Mget
                | Self::Strlen
        )
    }

    #[inline(always)]
    pub(crate) fn deny_oom(self) -> bool {
        matches!(
            self,
            Self::Set
                | Self::Incr
                | Self::Decr
                | Self::Incrby
                | Self::Decrby
                | Self::Setex
                | Self::Psetex
                | Self::Mset
        )
    }
}

/// ASCII case-insensitive recognition for the 25 core commands.
/// Every target byte is an uppercase ASCII letter (`0x41..=0x5A`), whose only
/// two preimages under `& 0xDF` are the uppercase and lowercase ASCII letters.
#[inline(always)]
pub(crate) fn fast_cmd(verb: &[u8]) -> Option<FastCmd> {
    const PING: u32 = u32::from_ne_bytes(*b"PING");
    const MGET: u32 = u32::from_ne_bytes(*b"MGET");
    const MSET: u32 = u32::from_ne_bytes(*b"MSET");
    const INCR: u32 = u32::from_ne_bytes(*b"INCR");
    const DECR: u32 = u32::from_ne_bytes(*b"DECR");
    const PTTL: u32 = u32::from_ne_bytes(*b"PTTL");
    const ECHO: u32 = u32::from_ne_bytes(*b"ECHO");
    match verb.len() {
        3 => match [verb[0] & 0xDF, verb[1] & 0xDF, verb[2] & 0xDF] {
            [b'G', b'E', b'T'] => Some(FastCmd::Get),
            [b'S', b'E', b'T'] => Some(FastCmd::Set),
            [b'D', b'E', b'L'] => Some(FastCmd::Del),
            [b'T', b'T', b'L'] => Some(FastCmd::Ttl),
            _ => None,
        },
        4 => match u32::from_ne_bytes([verb[0], verb[1], verb[2], verb[3]]) & 0xDFDF_DFDF {
            PING => Some(FastCmd::Ping),
            MGET => Some(FastCmd::Mget),
            MSET => Some(FastCmd::Mset),
            INCR => Some(FastCmd::Incr),
            DECR => Some(FastCmd::Decr),
            PTTL => Some(FastCmd::Pttl),
            ECHO => Some(FastCmd::Echo),
            _ => None,
        },
        _ => fast_cmd_long(verb),
    }
}

#[inline]
fn fast_cmd_long(verb: &[u8]) -> Option<FastCmd> {
    match verb.len() {
        5 => {
            if verb.eq_ignore_ascii_case(b"SETEX") {
                Some(FastCmd::Setex)
            } else if verb.eq_ignore_ascii_case(b"GETEX") {
                Some(FastCmd::Getex)
            } else {
                None
            }
        }
        6 => {
            let head = u32::from_ne_bytes([verb[0], verb[1], verb[2], verb[3]]) & 0xDFDF_DFDF;
            let tail = u16::from_ne_bytes([verb[4], verb[5]]) & 0xDFDF;
            const fn k6(s: &[u8; 6]) -> (u32, u16) {
                (
                    u32::from_ne_bytes([s[0], s[1], s[2], s[3]]),
                    u16::from_ne_bytes([s[4], s[5]]),
                )
            }
            const EXISTS: (u32, u16) = k6(b"EXISTS");
            const GETDEL: (u32, u16) = k6(b"GETDEL");
            const EXPIRE: (u32, u16) = k6(b"EXPIRE");
            const INCRBY: (u32, u16) = k6(b"INCRBY");
            const DECRBY: (u32, u16) = k6(b"DECRBY");
            const PSETEX: (u32, u16) = k6(b"PSETEX");
            const UNLINK: (u32, u16) = k6(b"UNLINK");
            const STRLEN: (u32, u16) = k6(b"STRLEN");
            match (head, tail) {
                EXISTS => Some(FastCmd::Exists),
                GETDEL => Some(FastCmd::Getdel),
                EXPIRE => Some(FastCmd::Expire),
                INCRBY => Some(FastCmd::Incrby),
                DECRBY => Some(FastCmd::Decrby),
                PSETEX => Some(FastCmd::Psetex),
                UNLINK => Some(FastCmd::Unlink),
                STRLEN => Some(FastCmd::Strlen),
                _ => None,
            }
        }
        7 => {
            if verb.eq_ignore_ascii_case(b"PERSIST") {
                Some(FastCmd::Persist)
            } else if verb.eq_ignore_ascii_case(b"PEXPIRE") {
                Some(FastCmd::Pexpire)
            } else {
                None
            }
        }
        8 if verb.eq_ignore_ascii_case(b"EXPIREAT") => Some(FastCmd::Expireat),
        9 if verb.eq_ignore_ascii_case(b"PEXPIREAT") => Some(FastCmd::Pexpireat),
        _ => None,
    }
}

/// Single authoritative execution for all 25 core commands, shared across
/// Embedded, TCP, and the slow path (`execute_inner`).
/// Returns direct-sent reply bytes (`0` when all reply bytes are buffered in `out`).
#[inline(always)]
pub(crate) fn execute_core<E: Engine>(
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, RespVersion) -> usize,
) -> io::Result<usize> {
    let n = args.len();
    match cmd {
        FastCmd::Ping if n == 1 => {
            out.extend_from_slice(b"+PONG\r\n");
            Ok(0)
        }
        FastCmd::Get if n == 2 => db.get(args.at(1), |value| {
            match value.map(decode_string).transpose() {
                Ok(Some(bytes)) => emit(
                    out,
                    ReadReply::Value {
                        bytes: Some(bytes),
                        detached: false,
                    },
                    version,
                ),
                Ok(None) => {
                    out.extend_from_slice(crate::resp::nil(version));
                    0
                }
                Err(_) => {
                    error(out, WRONGTYPE);
                    0
                }
            }
        }),
        FastCmd::Set if n == 3 => {
            db.put(args.at(1), &encode_string(args.at(2)), None)?;
            out.extend_from_slice(OK);
            Ok(0)
        }
        FastCmd::Mget if n >= 2 && n - 1 <= nazo_state::MAX_READ_KEYS => {
            with_read_keys(args, |keys| {
                db.read_many_dyn(keys, |rows| {
                    if rows.iter().flatten().all(|v| match decode_string(v) {
                        Ok(s) => s.len() == v.len(),
                        Err(_) => false,
                    }) {
                        return emit(out, ReadReply::Array(rows), version);
                    }
                    let mut decoded = [None; nazo_state::MAX_READ_KEYS];
                    for (slot, row) in decoded.iter_mut().zip(rows) {
                        *slot = row.and_then(|s| decode_string(s).ok());
                    }
                    emit(out, ReadReply::Array(&decoded[..rows.len()]), version)
                })
            })
        }
        FastCmd::Exists if n >= 2 && n - 1 <= nazo_state::MAX_READ_KEYS => {
            let _peek = nazo_state::AccessNoTouch::enter();
            if n == 2 {
                out.extend_from_slice(if db.contains_key(args.at(1))? {
                    b":1\r\n"
                } else {
                    b":0\r\n"
                });
            } else {
                int(out, exists(db, args)?);
            }
            Ok(0)
        }
        FastCmd::Del if n == 2 => {
            int(out, i64::from(db.delete(args.at(1))?));
            Ok(0)
        }
        _ => {
            let mut emit_once = Some(emit);
            let mut direct = 0;
            let mut dyn_emit = |out: &mut Vec<u8>, reply: ReadReply<'_>| {
                if let Some(f) = emit_once.take() {
                    direct = f(out, reply, version);
                }
            };
            execute_core_extended(db, cmd, args, out, version, &mut dyn_emit)?;
            Ok(direct)
        }
    }
}

/// Pipeline-safe core execution wrapper for unified Embedded and TCP callers.
/// Handles opaque-search catalog errors (when `search` feature is off);
/// RESP3 null normalization is handled inline in `execute_core` and `execute_core_extended`.
#[inline(always)]
pub(crate) fn execute_core_reply<E: Engine>(
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>, RespVersion) -> usize,
) -> io::Result<usize> {
    #[cfg(not(feature = "search"))]
    let start = out.len();
    let result = execute_core(db, cmd, args, out, version, emit);
    #[cfg(not(feature = "search"))]
    let result = crate::indexing::reply(result, out, start, 0);
    result
}

#[inline(never)]
fn execute_core_extended<E: Engine>(
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: &mut dyn FnMut(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let start = out.len();
    execute_core_extended_inner(db, cmd, args, out, emit)?;
    if version == RespVersion::Resp3 && out.get(start..) == Some(NIL) {
        out.truncate(start);
        out.extend_from_slice(b"_\r\n");
    }
    Ok(())
}

#[inline(always)]
fn execute_core_extended_inner<E: Engine>(
    db: &E,
    cmd: FastCmd,
    args: Args<'_>,
    out: &mut Vec<u8>,
    emit: &mut dyn FnMut(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<()> {
    let n = args.len();
    match cmd {
        FastCmd::Ping => {
            match n {
                1 => out.extend_from_slice(b"+PONG\r\n"),
                2 => {
                    bulk(out, Some(args.at(1)));
                }
                _ => crate::resp::wrong_arity(out, args.at(0)),
            }
            return Ok(());
        }
        FastCmd::Get => {}
        FastCmd::Set => {
            if n > 3 {
                match set_options(db, args) {
                    Ok(opt) => store(db, out, args.at(1), args.at(2), opt)?,
                    Err(msg) => expiry_error(out, msg, args.at(0)),
                }
                return Ok(());
            }
        }
        FastCmd::Mget => {
            if n >= 2 {
                wide::read(db, args, out, true, emit)?;
                return Ok(());
            }
        }
        FastCmd::Exists => {
            if n >= 2 {
                let _peek = nazo_state::AccessNoTouch::enter();
                wide::read(db, args, out, false, emit)?;
                return Ok(());
            }
        }
        FastCmd::Del | FastCmd::Unlink => {
            if n == 2 {
                int(out, i64::from(db.delete(args.at(1))?));
                return Ok(());
            }
            if n > 2 {
                if n - 1 > nazo_state::MAX_WRITE_KEYS
                    && !(db.is_staged() && db.set_backend().is_some())
                {
                    wide::remove(db, args, out)?;
                    return Ok(());
                }
                let count = db.remove_many(args.tail(1))?;
                int(out, count as i64);
                return Ok(());
            }
        }
        FastCmd::Getdel => {
            if n == 2 {
                db.getdel(args.at(1), out, |out, value| {
                    emit(
                        out,
                        ReadReply::Value {
                            bytes: value,
                            detached: true,
                        },
                    )
                })?;
                return Ok(());
            }
        }
        FastCmd::Incr | FastCmd::Decr | FastCmd::Incrby | FastCmd::Decrby => {
            let by = matches!(cmd, FastCmd::Incrby | FastCmd::Decrby);
            let subtract = matches!(cmd, FastCmd::Decr | FastCmd::Decrby);
            if n == if by { 3 } else { 2 } {
                match if by { number(args.at(2)) } else { Ok(1) } {
                    Ok(i64::MIN) if cmd == FastCmd::Decrby => {
                        error(out, "-ERR decrement would overflow")
                    }
                    Ok(delta) => counter(db, out, args.at(1), delta, subtract)?,
                    Err(msg) => error(out, msg),
                }
                return Ok(());
            }
        }
        FastCmd::Setex | FastCmd::Psetex => {
            if n == 4 {
                let unit = if cmd == FastCmd::Setex { b"EX" } else { b"PX" };
                let mut options = SetOptions::default();
                match options.set_deadline(db.command_time(), unit, args.at(2)) {
                    Ok(()) => store(db, out, args.at(1), args.at(3), options)?,
                    Err(msg) => expiry_error(out, msg, args.at(0)),
                }
                return Ok(());
            }
        }
        FastCmd::Getex => {
            if n >= 2 {
                getex(db, args, out)?;
                return Ok(());
            }
        }
        FastCmd::Expire | FastCmd::Pexpire | FastCmd::Expireat | FastCmd::Pexpireat => {
            if n >= 3 {
                let unit: &[u8] = match cmd {
                    FastCmd::Expire => b"EX",
                    FastCmd::Pexpire => b"PX",
                    FastCmd::Expireat => b"EXAT",
                    _ => b"PXAT",
                };
                expire(db, args, out, unit)?;
                return Ok(());
            }
        }
        FastCmd::Ttl | FastCmd::Pttl => {
            if n == 2 {
                let now = db.command_time();
                let result = match db.expiration(args.at(1))? {
                    None => -2,
                    Some(None) => -1,
                    Some(Some(deadline)) => {
                        let epoch_ms = |instant| {
                            clock()
                                .sample_at(instant)
                                .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
                                .map(|d| d.as_millis())
                                .ok_or_else(|| io::Error::other("invalid expiry clock"))
                        };
                        let ms = epoch_ms(deadline)?.saturating_sub(epoch_ms(now)?);
                        let units = if cmd == FastCmd::Ttl {
                            (ms + 500) / 1000
                        } else {
                            ms
                        };
                        let Ok(value) = i64::try_from(units) else {
                            error(out, "-ERR TTL exceeds protocol integer range");
                            return Ok(());
                        };
                        value
                    }
                };
                int(out, result);
                return Ok(());
            }
        }
        FastCmd::Persist => {
            if n == 2 {
                int(
                    out,
                    i64::from(db.expire_if(args.at(1), None, |old| old.is_some())?),
                );
                return Ok(());
            }
        }
        FastCmd::Mset => {
            if n >= 3 && !n.is_multiple_of(2) {
                if n / 2 > nazo_state::MAX_WRITE_KEYS / 2 {
                    wide::set(db, args, out)?;
                    return Ok(());
                }
                let mut pairs = [(&[][..], &[][..]); nazo_state::MAX_WRITE_KEYS / 2];
                let pairs = &mut pairs[..n / 2];
                for (i, pair) in pairs.iter_mut().enumerate() {
                    *pair = (args.at(1 + i * 2), args.at(2 + i * 2));
                }
                nazo_state::native::Native::new(crate::commands::Adapter(db)).mset(pairs)?;
                out.extend_from_slice(OK);
                return Ok(());
            }
        }
        FastCmd::Strlen => {
            if n == 2 {
                db.get(args.at(1), |value| {
                    match value.map(decode_string).transpose() {
                        Ok(v) => int(out, v.map_or(0, |v| v.len() as i64)),
                        Err(_) => error(out, WRONGTYPE),
                    }
                })?;
                return Ok(());
            }
        }
        FastCmd::Echo => {
            if n == 2 {
                bulk(out, Some(args.at(1)));
                return Ok(());
            }
        }
    }
    crate::resp::wrong_arity(out, args.at(0));
    Ok(())
}
