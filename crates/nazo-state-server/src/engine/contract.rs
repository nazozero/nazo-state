//! Backend operations used by command handlers. Optional capabilities stay with the backend.

use super::{Change, Duration, EntryRef, FixedClock, Instant, RespVersion, bulk, io, string_bulk};

mod dyn_engine;
pub(crate) use dyn_engine::DynEngineRef;

pub fn clock() -> FixedClock {
    FixedClock::shared()
}

/// Keep the full millisecond count until the caller checks its protocol range.
pub(crate) fn epoch_millis(at: Instant) -> Option<u128> {
    let (wall, _) = clock().sample_at(at)?;
    Some(wall.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis())
}

pub type LiveRowVisitor<'a> = dyn FnMut(&[u8], &[u8]) -> io::Result<()> + 'a;

pub trait Engine {
    /// Erase only the first concrete view. Nested extension calls can already
    /// carry a dynamic view through a script host.
    fn erased(&self) -> DynEngineRef<'_>
    where
        Self: Sized,
    {
        DynEngineRef(self)
    }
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
        self.visit_live_keys(&mut |key| {
            if nazo_state::DatabaseId::split(key).is_some() {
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
    /// Some backends retain the type and logical string length in a key index.
    #[cfg(feature = "disk")]
    fn indexed_type(&self, _key: &[u8]) -> io::Result<Option<(&'static str, usize)>> {
        Ok(None)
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

    /// Transfer one native object between database-qualified keys. A private
    /// transaction may resolve the same operation against its staged rows.
    fn transfer(
        &self,
        op: &crate::transfer::Transfer<'_>,
    ) -> io::Result<(crate::transfer::Outcome, bool)> {
        op.physical_keys(|keys| op.commit(self, keys))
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
    fn indexed_copy<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        #[cfg(feature = "search")]
        {
            use nazo_state::native::search::order::{BatchPlan, CATALOG};
            self.command_scope(|read| {
                let plan = BatchPlan::from_catalog(
                    read.entry(CATALOG).map(|entry| entry.value),
                    keys,
                    self.search_indexing_options(),
                )?;
                if let Some(plan) = plan {
                    let plan = plan.copying();
                    let keys = plan.keys();
                    let entries: Vec<_> = keys.iter().map(|key| read.entry(key)).collect();
                    let now =
                        crate::engine::epoch_millis(read.command_time()).map_or(0, |ms| ms as u64);
                    let (edits, result) = plan.apply(&entries, now, &mut Some(run))?;
                    let changes = keys
                        .into_iter()
                        .zip(edits)
                        .filter(|(_, edit)| {
                            !matches!(edit, nazo_state::TransactionEdit::Value(Change::Keep))
                        })
                        .map(|(key, edit)| (key.to_vec(), edit))
                        .collect();
                    Ok((changes, result))
                } else {
                    let entries: Vec<_> = keys.iter().map(|key| read.entry(key)).collect();
                    let (edits, result) = run(&entries)?;
                    if edits.len() != entries.len() {
                        return Err(io::Error::other(
                            "transfer edit count differs from its source set",
                        ));
                    }
                    Ok((
                        keys.iter()
                            .zip(edits)
                            .map(|(key, edit)| (key.to_vec(), edit))
                            .collect(),
                        result,
                    ))
                }
            })
        }
        #[cfg(not(feature = "search"))]
        {
            self.indexed_commit(keys, run)
        }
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

    fn visit_live_keys(&self, visit: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
        self.visit_live_rows(&mut |key, _| visit(key))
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
    #[cfg(feature = "disk")]
    fn submit_checkpoint(
        &self,
        _complete: Box<dyn FnOnce(io::Result<()>) + Send>,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn commit_port(&self) -> Option<&nazo_state::CommitPort> {
        None
    }
    const MAY_BLOCK: bool = false;
    const NEEDS_SYNC: bool = false;
    fn finish_buffered(&self, _reply: impl FnOnce() -> io::Result<bool>) -> io::Result<bool> {
        Ok(false)
    }
    fn finish_local(&self) -> io::Result<()> {
        Ok(())
    }
    fn try_commit_group(&self, _ticket: u64) -> io::Result<bool> {
        Ok(true)
    }
    fn submit_group_async(
        &self,
        _ticket: u64,
        _turns: usize,
        _peers: usize,
        _pipelined: bool,
        _notify: Box<dyn FnOnce(Result<(), io::ErrorKind>) + Send>,
    ) -> bool {
        true
    }
    fn turn_group<T, R>(
        &self,
        context: &mut T,
        run: impl FnOnce(&mut T) -> R,
        _notify: impl FnOnce(&mut T, &R) -> Option<Box<dyn FnOnce(Result<(), io::ErrorKind>) + Send>>,
    ) -> (R, u64, bool) {
        (run(context), 0, false)
    }
    fn drain_no_ack(&self) -> io::Result<()> {
        Ok(())
    }
    fn put_many_borrowed_prefix(&self, _entries: &[(&[u8], &[u8])]) -> io::Result<usize> {
        Ok(0)
    }

    /// A key-only scan can skip the payload. With values requested, the
    /// visitor only needs enough bytes for native::value_type.
    fn scan_keys(
        &self,
        _with_values: bool,
        _cursor: u64,
        _count: usize,
        _visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "SCAN"))
    }

    #[cfg(feature = "disk")]
    const DISK: bool = false;
    const ATOMIC_COMMANDS: bool = false;
    // Replicas also require snapshot replacement and control over local expiry.
    #[cfg(feature = "replication")]
    const REPLICATION: bool = Self::ATOMIC_COMMANDS;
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
    #[cfg(feature = "search")]
    fn index_projection_scope<R>(
        &self,
        run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<ScopeEdits<R>>,
    ) -> io::Result<R> {
        self.command_scope(run)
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
    #[cfg(feature = "search")]
    fn index_projection_get<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<&[u8]>) -> R,
    ) -> io::Result<R> {
        self.get(key, f)
    }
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
            nazo_state::ByteEdit::prepare_change(entry, prepare)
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
            if !super::getex_change(out, entry, at) {
                return (Change::Keep, ());
            }
            let change = match entry {
                None => Change::Keep,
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
    fn count_existing(&self, keys: &[&[u8]]) -> io::Result<usize> {
        self.read_many_dyn(keys, |rows| rows.iter().flatten().count())
    }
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

// The broker guard must be released before taking store guards. Publishing
// a store change can deliver a pulse while holding a shard guard.
pub(crate) fn arm_watches(
    db: &impl Engine,
    keys: &[&[u8]],
    pulses: &[std::sync::Arc<dyn Fn() + Send + Sync>],
) -> io::Result<Vec<nazo_state::KeyWatch>> {
    let watches = db.watch_keys(keys)?;
    for (watch, pulse) in watches.iter().zip(pulses) {
        watch.wake_on_change(pulse);
    }
    Ok(watches)
}

pub(crate) type ScopeEdits<R> = (Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R);

// Disk storage supports transactions but cannot replay a replication stream.
// Keep replay selection and publication in one place without a second backend
// trait or a dynamic callback on the commit path.
macro_rules! store_transactions {
    ($this:ident => $store:expr $(, replay = $replay:ident)?) => {
        const ATOMIC_COMMANDS: bool = true;

        fn command_scope<R>(
            &$this,
            run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<crate::engine::ScopeEdits<R>>,
        ) -> io::Result<R> {
            let store = $store;
            let apply = |read: &dyn nazo_state::TransactionRead| {
                let (edits, result) = run(read)?;
                for (key, edit) in &edits {
                    nazo_state::native::note_subexpiry_edit(store, key, edit);
                }
                Ok((edits, result))
            };
            $(
                if crate::replay::replaying() {
                    return store.$replay(apply, crate::client::tracking::published);
                }
            )?
            store.transaction_scope_with_publish(apply, crate::client::tracking::published)
        }

        fn commit_observed<R>(
            &$this,
            keys: &[&[u8]],
            run: impl FnOnce(
                &[Option<EntryRef<'_, [u8]>>],
                u64,
            ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
        ) -> io::Result<R> {
            let store = $store;
            store.transaction_observed_with_publish(
                keys,
                |entries, expired| {
                    let (edits, result) = run(entries, expired)?;
                    for (key, edit) in keys.iter().zip(&edits) {
                        nazo_state::native::note_subexpiry_edit(store, key, edit);
                    }
                    Ok((edits, result))
                },
                crate::client::tracking::published,
            )
        }

        fn commit_commands<R>(
            &$this,
            keys: &[&[u8]],
            run: impl FnOnce(
                &[Option<EntryRef<'_, [u8]>>],
            ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
        ) -> io::Result<R> {
            $store.native_transaction_with_publish(keys, run, crate::client::tracking::published)
        }
    };
}
pub(crate) use store_transactions;
