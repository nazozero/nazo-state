//! Backend operations used by command handlers. Optional capabilities stay with the backend.

use super::{Change, Duration, EntryRef, FixedClock, Instant, RespVersion, bulk, io, string_bulk};

mod dyn_engine;
pub(crate) use dyn_engine::DynEngineRef;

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
        nazo_state::native::Native::new(crate::commands::Adapter::new(self))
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
                    let now = crate::engine::clock()
                        .sample_at(read.command_time())
                        .and_then(|(wall, _)| wall.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |elapsed| elapsed.as_millis() as u64);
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
    fn commit_port(&self) -> Option<&nazo_state::CommitPort> {
        None
    }
    const MAY_BLOCK: bool = false;
    const NEEDS_SYNC: bool = false;
    #[cfg(target_os = "linux")]
    const SYNC_EACH_WRITE: bool = false;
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
    /// Scope owned by search projection after the index and its ACL are
    /// resolved. It may update private postings and scan indexed documents.
    #[doc(hidden)]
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
    /// A borrowed projection whose consumer bounds its actual work/output.
    /// Unlike an unrestricted value operation it need not admit the entire
    /// stored representation into a script's working set.
    fn get_projected<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.get(key, f)
    }
    /// Private reads made by the already-authorized search projection. The
    /// query supplies its index/prefix ACL and storage scope; this is not
    /// an entry point for client-selected arbitrary keys.
    #[doc(hidden)]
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
    fn getex(
        &self,
        key: &[u8],
        at: Option<Instant>,
        out: &mut Vec<u8>,
        reply: impl FnOnce(&mut Vec<u8>, Option<&[u8]>) -> bool,
    ) -> io::Result<()> {
        self.update(key, |entry| {
            if !reply(out, entry.map(|entry| entry.value)) {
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
    fn getdel<const TYPED: bool>(
        &self,
        key: &[u8],
        out: &mut Vec<u8>,
        emit: impl FnOnce(&mut Vec<u8>, Option<&[u8]>),
    ) -> io::Result<()> {
        self.update(key, |old| {
            let raw = old.map(|entry| entry.value);
            let emitted = if TYPED {
                super::strings::project_string(out, raw, |out, bytes| {
                    if bytes.is_some_and(|value| value.len() > crate::resp::MAX_BULK) {
                        crate::resp::error(out, "-ERR value exceeds service limit");
                        return false;
                    }
                    let start = out.len();
                    emit(out, bytes);
                    out.len() == start
                })
            } else {
                string_bulk(out, raw)
            };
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

impl ReadReply<'_> {
    #[inline(always)]
    pub(crate) fn append(self, out: &mut Vec<u8>, version: RespVersion) {
        match self {
            Self::Value { bytes, .. } => {
                bulk(out, bytes);
            }
            Self::Array(values) => crate::resp::bulk_array_version(out, values, version),
            #[cfg(feature = "lua")]
            Self::Set(values) => {
                crate::resp::aggregate_header(
                    out,
                    if version == RespVersion::Resp3 {
                        b'~'
                    } else {
                        b'*'
                    },
                    values.len(),
                );
                for value in values {
                    bulk(out, *value);
                }
            }
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::SearchIds(page) => page.append(out, version),
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::SearchProjection(page) => page.as_ref().expect("reply present").append(out),
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::SearchProfile(page) => page.append(out, version),
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::SearchFields(page) => page.append(out, version),
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::SearchStatusNames(names) => {
                crate::search::wire_status_names(out, version, names.iter().copied())
            }
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::SearchPlan(text, lines) => crate::search::query::wire_explain(text, lines, out),
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::SearchSynonyms(terms) => {
                crate::search::language::wire_synonyms(terms, version, out)
            }
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::Spell(page) => crate::search::language::wire_spell(
                page.rows,
                page.full,
                page.documents,
                version,
                out,
            )
            .expect("bounded reply"),
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::LegacyDocuments(page) => page
                .as_ref()
                .expect("reply present")
                .append(out, version)
                .expect("bounded reply"),
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::Hybrid(page) => page
                .as_ref()
                .expect("reply present")
                .append(out, version)
                .expect("bounded reply"),
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::SearchAggregate(page) => page
                .as_ref()
                .expect("reply present")
                .append(out, version)
                .expect("bounded reply"),
            #[cfg(all(feature = "lua", feature = "json"))]
            Self::JsonRead(page) => page.append(out, version),
            #[cfg(all(feature = "lua", feature = "json"))]
            Self::JsonDocument(page) => {
                let start = out.len();
                if page.append(out, version).is_err() {
                    out.truncate(start);
                    crate::resp::error(out, "-ERR command reply exceeds budget");
                }
            }
            #[cfg(all(feature = "lua", feature = "json"))]
            Self::JsonValues(page) => {
                let start = out.len();
                if crate::commands::json_edit::append_values(
                    out,
                    &page.values,
                    page.array,
                    page.expanded,
                    version,
                )
                .is_err()
                {
                    out.truncate(start);
                    crate::resp::error(out, "-ERR command reply exceeds budget");
                }
            }
            #[cfg(all(feature = "lua", feature = "timeseries"))]
            Self::IntegerDouble(pair) => crate::commands::timeseries::sample(
                out,
                Some((pair.integer as u64, pair.double)),
                version,
            ),
            #[cfg(all(feature = "lua", feature = "timeseries"))]
            Self::SeriesRows(rows) => {
                let start = out.len();
                if crate::commands::timeseries::emit_rows(out, rows, version).is_err() {
                    out.truncate(start);
                    crate::resp::error(out, "-ERR command reply exceeds budget");
                }
            }
            #[cfg(all(feature = "lua", feature = "timeseries"))]
            Self::SeriesAligned(page) => {
                let start = out.len();
                if page.wire(out, version).is_err() {
                    out.truncate(start);
                    crate::resp::error(out, "-ERR command reply exceeds budget");
                }
            }
            #[cfg(all(feature = "lua", feature = "timeseries"))]
            Self::SeriesInfo(page) => crate::commands::timeseries::wire_series_info(
                out,
                page.as_ref().expect("reply present"),
                version,
            ),
            #[cfg(all(feature = "lua", feature = "timeseries"))]
            Self::SeriesQuery(page) => {
                let start = out.len();
                if page.wire(out, version).is_err() {
                    out.truncate(start);
                    crate::resp::error(out, "-ERR command reply exceeds budget");
                }
            }
            #[cfg(feature = "lua")]
            Self::Integer(n) => crate::resp::int(out, n),
            #[cfg(feature = "lua")]
            Self::Score(n) => crate::commands::float(out, n, version),
            #[cfg(feature = "lua")]
            Self::Scores(scores) => {
                crate::resp::array(out, scores.len());
                for score in scores {
                    match score {
                        Some(score) => crate::commands::float(out, *score, version),
                        None => out.extend_from_slice(crate::resp::nil(version)),
                    }
                }
            }
            #[cfg(feature = "lua")]
            Self::RankScore(rank, score) => {
                crate::resp::array(out, 2);
                crate::resp::int(out, rank);
                crate::commands::float(out, score, version);
            }
            #[cfg(feature = "lua")]
            Self::Unsigned(n) => crate::commands::wire_unsigned(out, n, version),
            #[cfg(all(feature = "lua", any(feature = "probabilistic", feature = "vector")))]
            Self::Boolean(b) => crate::commands::wire_boolean(out, b, version),
            #[cfg(all(feature = "lua", feature = "vector"))]
            Self::VectorHits(page) => crate::commands::vector::wire_vector_hits(out, page, version),
            #[cfg(all(feature = "lua", feature = "vector"))]
            Self::VectorInfo(info) => crate::commands::vector::wire_vector_info(out, info, version),
            #[cfg(all(feature = "lua", feature = "vector"))]
            Self::VectorEmbedding(values) => {
                crate::commands::vector::wire_vector_embedding(out, values, version)
            }
            #[cfg(all(feature = "lua", feature = "vector"))]
            Self::VectorRaw(raw) => crate::commands::vector::wire_vector_raw(out, raw, version),
            #[cfg(all(feature = "lua", feature = "vector"))]
            Self::VectorLinks(page) => {
                crate::commands::vector::wire_vector_links(out, page, version)
            }
            #[cfg(all(feature = "lua", feature = "probabilistic"))]
            Self::SketchFlags { values, kind } => {
                crate::commands::probabilistic::wire_flags(out, values, true, kind, version)
            }
            #[cfg(all(
                feature = "lua",
                any(feature = "probabilistic", feature = "timeseries")
            ))]
            Self::IntegerResults { values, module } => {
                crate::commands::wire_integer_results(out, values, module)
            }
            #[cfg(all(feature = "lua", feature = "probabilistic"))]
            Self::SketchItems(rows) => {
                crate::commands::probabilistic::wire_sketch_items(out, rows, version)
            }
            #[cfg(all(feature = "lua", feature = "probabilistic"))]
            Self::SketchList { rows, with_count } => {
                crate::commands::probabilistic::wire_sketch_list(out, rows, with_count)
            }
            #[cfg(all(feature = "lua", feature = "probabilistic"))]
            Self::SketchChunk(chunk) => {
                crate::commands::probabilistic::wire_sketch_chunk(out, chunk, version)
            }
            #[cfg(all(feature = "lua", feature = "probabilistic"))]
            Self::SketchDouble(n) => crate::commands::probabilistic::decimal(out, n, version),
            #[cfg(all(feature = "lua", feature = "probabilistic"))]
            Self::SketchDoubles(values) => {
                crate::commands::probabilistic::wire_decimals(out, values, version)
            }
            #[cfg(all(feature = "lua", feature = "probabilistic"))]
            Self::SketchInfo { fields, single } => {
                crate::commands::probabilistic::wire_info(out, fields, single, version)
            }
            #[cfg(feature = "lua")]
            Self::StreamRange(page) => page.append(out),
            #[cfg(feature = "lua")]
            Self::StreamBatch(page) => page.append(out, version),
            #[cfg(feature = "lua")]
            Self::GroupRead(page) => page.as_ref().expect("reply present").append(out, version),
            #[cfg(feature = "lua")]
            Self::ClaimRead(page) => page.as_ref().expect("reply present").append(out, version),
            #[cfg(feature = "lua")]
            Self::StreamInfo(page) => page.as_ref().expect("reply present").append(out, version),
            #[cfg(all(feature = "lua", feature = "search"))]
            Self::Suggestion(page) => crate::commands::suggest::wire_suggestions(
                out,
                page.hits,
                page.scores,
                page.payloads,
                version,
            )
            .expect("bounded reply"),
            #[cfg(feature = "lua")]
            Self::HashPairs(page) => {
                let nested = version == RespVersion::Resp3;
                crate::resp::array(out, page.rows.len() * if nested { 1 } else { 2 });
                for (field, value) in page.rows {
                    if nested {
                        crate::resp::array(out, 2);
                    }
                    bulk(out, Some(field));
                    bulk(out, Some(value));
                }
            }
            #[cfg(feature = "lua")]
            Self::Collection(page) => page.as_ref().expect("reply present").append(out),
            #[cfg(feature = "lua")]
            Self::Scan(page) => {
                crate::resp::array(out, 2);
                bulk(out, Some(page.cursor.as_bytes()));
                let items = page.items();
                crate::resp::array(out, items.len());
                for item in items {
                    bulk(out, Some(item));
                }
            }
            #[cfg(feature = "lua")]
            Self::DecimalPair(values) => {
                crate::commands::strings::wire_decimal_pair(out, values, version)
            }
            #[cfg(feature = "lua")]
            Self::Lcs(page, with_length) => crate::commands::strings::wire_lcs(
                out,
                page.as_ref().expect("reply present"),
                with_length,
                version,
            ),
            #[cfg(feature = "lua")]
            Self::PendingSummary(page, _) => crate::commands::groups::wire_pending_summary(
                out,
                page.as_ref().expect("reply present"),
                version,
            )
            .expect("bounded reply"),
            #[cfg(feature = "lua")]
            Self::PendingRows(rows, _) => {
                crate::commands::groups::wire_pending_rows(out, rows).expect("bounded reply")
            }
            #[cfg(feature = "lua")]
            Self::Numbers { values, boolean } => {
                crate::commands::wire_numbers(out, values.iter().copied(), boolean, version)
            }
            #[cfg(feature = "lua")]
            Self::OptionalIntegers(values) => {
                crate::commands::wire_optional_integers(out, values, version)
            }
            #[cfg(feature = "lua")]
            Self::BorrowedScores(page) => page.append(out, version),
            #[cfg(feature = "lua")]
            Self::IndexedValues(page) => {
                super::selection::write_indexed(out, page.rows, page.with_values, version)
            }
            #[cfg(feature = "lua")]
            Self::Coordinates(points) => crate::commands::wire_coordinates(out, points, version),
            #[cfg(feature = "lua")]
            Self::GeoHits(page) => {
                super::selection::write_geo_hits(out, page.rows, page.scale, page.options, version)
            }
            #[cfg(feature = "lua")]
            Self::NumericFields(fields) => {
                super::selection::write_numeric_fields(out, fields, version)
            }
            #[cfg(feature = "lua")]
            Self::Selection(page) => {
                super::selection::write_selection(out, page.key, page.rows.view(), version)
            }
            #[cfg(feature = "lua")]
            Self::Status(s) => {
                out.push(b'+');
                out.extend_from_slice(s);
                out.extend_from_slice(b"\r\n");
            }
            #[cfg(feature = "lua")]
            Self::Null => out.extend_from_slice(crate::resp::nil(version)),
        }
    }
}

#[cfg(feature = "json")]
#[derive(Clone, Copy)]
pub enum JsonScalar {
    Null,
    Integer(i64),
    Text(&'static [u8]),
}

#[cfg(feature = "json")]
pub enum JsonAtom<'a> {
    Scalar(JsonScalar),
    Keys(&'a serde_json::Map<String, serde_json::Value>),
}

#[cfg(feature = "json")]
impl JsonAtom<'_> {
    pub(crate) fn append(&self, out: &mut Vec<u8>, version: RespVersion) {
        match self {
            Self::Scalar(JsonScalar::Null) => out.extend_from_slice(crate::resp::nil(version)),
            Self::Scalar(JsonScalar::Integer(n)) => crate::resp::int(out, *n),
            Self::Scalar(JsonScalar::Text(bytes)) => {
                bulk(out, Some(bytes));
            }
            Self::Keys(map) => {
                crate::resp::array(out, map.len());
                for key in map.keys() {
                    bulk(out, Some(key.as_bytes()));
                }
            }
        }
    }
}

#[cfg(all(feature = "lua", feature = "json"))]
pub struct JsonReadPage<'a> {
    pub(crate) atoms: &'a [JsonAtom<'a>],
    pub(crate) array: bool,
    pub(crate) extra: bool,
    pub(crate) wire_bound: usize,
}

#[cfg(all(feature = "lua", feature = "json"))]
impl JsonReadPage<'_> {
    pub(crate) fn append(&self, out: &mut Vec<u8>, version: RespVersion) {
        if self.extra {
            crate::resp::array(out, 1);
        }
        if self.array {
            crate::resp::array(out, self.atoms.len());
        }
        for atom in self.atoms {
            atom.append(out, version);
        }
    }
}

/// The existing selected JSON tree and any text intentionally produced by
/// FORMAT EXPAND1 are projected without a protocol frame.
#[cfg(all(feature = "lua", feature = "json"))]
#[derive(Clone, Copy)]
pub enum JsonDocumentLayout {
    Resp { array: bool },
    Expand,
}

#[cfg(all(feature = "lua", feature = "json"))]
pub enum JsonDocumentItem<'a> {
    Borrowed(&'a serde_json::Value),
    Owned(serde_json::Value),
    Text(Vec<u8>),
}

#[cfg(all(feature = "lua", feature = "json"))]
pub struct JsonDocumentPage<'a> {
    pub(crate) groups: smallvec::SmallVec<[smallvec::SmallVec<[JsonDocumentItem<'a>; 2]>; 2]>,
    pub(crate) layout: JsonDocumentLayout,
    pub(crate) wire_bound: usize,
}

#[cfg(all(feature = "lua", feature = "json"))]
impl JsonDocumentPage<'_> {
    pub(crate) fn take_owned(&mut self) -> JsonDocumentPage<'static> {
        let groups = std::mem::take(&mut self.groups)
            .into_iter()
            .map(|group| {
                group
                    .into_iter()
                    .map(|item| match item {
                        JsonDocumentItem::Borrowed(value) => JsonDocumentItem::Owned(value.clone()),
                        JsonDocumentItem::Owned(value) => JsonDocumentItem::Owned(value),
                        JsonDocumentItem::Text(text) => JsonDocumentItem::Text(text),
                    })
                    .collect()
            })
            .collect();
        JsonDocumentPage {
            groups,
            layout: self.layout,
            wire_bound: self.wire_bound,
        }
    }

    pub(crate) fn append(&self, out: &mut Vec<u8>, version: RespVersion) -> io::Result<()> {
        if matches!(self.layout, JsonDocumentLayout::Expand) {
            crate::resp::array(out, self.groups.len());
        }
        for group in &self.groups {
            if !matches!(self.layout, JsonDocumentLayout::Resp { array: false }) {
                crate::resp::array(out, group.len());
            }
            for item in group {
                let value = match item {
                    JsonDocumentItem::Borrowed(value) => *value,
                    JsonDocumentItem::Owned(value) => value,
                    JsonDocumentItem::Text(text) => {
                        bulk(out, Some(text));
                        continue;
                    }
                };
                match self.layout {
                    JsonDocumentLayout::Resp { .. } => {
                        crate::commands::json::render(out, value, version)?
                    }
                    JsonDocumentLayout::Expand => crate::commands::json_get::expanded(out, value)?,
                }
            }
        }
        Ok(())
    }
}

#[cfg(all(feature = "lua", feature = "json"))]
#[derive(Default)]
pub struct JsonValues {
    pub(crate) values: Vec<Option<serde_json::Value>>,
    pub(crate) array: bool,
    pub(crate) expanded: bool,
    pub(crate) wire_bound: usize,
}

#[cfg(all(feature = "lua", feature = "timeseries"))]
#[derive(Clone, Copy)]
pub struct IntegerDouble {
    pub integer: i64,
    pub double: f64,
}

#[cfg(all(feature = "lua", feature = "search"))]
pub struct SearchIds<'a> {
    pub meta: SearchPageMeta,
    pub names: &'a [&'a [u8]],
}

#[cfg(all(feature = "lua", feature = "search"))]
#[derive(Clone, Copy, Default)]
pub struct SearchPageMeta {
    pub total: i64,
    pub expand: bool,
    pub prefix_limited: bool,
    pub timed_out: bool,
}

#[cfg(all(feature = "lua", feature = "search"))]
impl SearchIds<'_> {
    pub(crate) fn bound_names<'a>(
        meta: SearchPageMeta,
        names: impl ExactSizeIterator<Item = &'a [u8]>,
        version: RespVersion,
        limits: crate::commands::ReplyLimits,
    ) -> Option<usize> {
        let count = names.len();
        let nodes = if version == RespVersion::Resp2 {
            count.saturating_add(2)
        } else {
            11usize
                .saturating_add(5usize.saturating_mul(count))
                .saturating_add(usize::from(meta.timed_out))
                .saturating_add(usize::from(meta.prefix_limited))
        };
        if nodes > limits.nodes {
            return None;
        }
        let mut size = if version == RespVersion::Resp2 {
            3 + crate::resp::decimal_digits(count + 1)
                + meta.total.unsigned_abs().checked_ilog10().unwrap_or(0) as usize
                + usize::from(meta.total < 0)
                + 4
        } else {
            192usize.saturating_add(32usize.saturating_mul(count))
        };
        for name in names {
            if name.len() > limits.value_bytes {
                return None;
            }
            size = size.checked_add(name.len() + crate::resp::decimal_digits(name.len()) + 5)?;
            if size > limits.frame_bytes {
                return None;
            }
        }
        (size <= limits.frame_bytes).then_some(size)
    }

    pub(crate) fn wire_bound(
        &self,
        version: RespVersion,
        limits: crate::commands::ReplyLimits,
    ) -> Option<usize> {
        Self::bound_names(self.meta, self.names.iter().copied(), version, limits)
    }

    fn append(&self, out: &mut Vec<u8>, v: RespVersion) {
        use crate::search_cluster::query::Shape;
        let shape = Shape {
            no_content: true,
            with_scores: false,
            with_payloads: false,
            with_sortkeys: false,
            expand: self.meta.expand,
        };
        shape.header(out, v, self.names.len(), self.meta.total as usize);
        for name in self.names {
            if v == RespVersion::Resp3 {
                out.extend_from_slice(b"%2\r\n+id\r\n");
            }
            bulk(out, Some(name));
            if v == RespVersion::Resp3 {
                out.extend_from_slice(b"+values\r\n*0\r\n");
            }
        }
        Shape::footer(
            out,
            v,
            self.meta.total as usize,
            self.meta.prefix_limited,
            self.meta.timed_out,
        );
    }
}

/// Owned page storage is needed only for field projections that outlive
/// each loaded document. One payload and range tables cross the Function
/// worker boundary unchanged; an EVAL borrows the same page.
#[cfg(all(feature = "lua", feature = "search"))]
#[derive(Default)]
pub struct SearchFields {
    pub meta: SearchPageMeta,
    bytes: Vec<u8>,
    rows: Vec<SearchFieldRow>,
    fields: Vec<(std::ops::Range<usize>, Option<std::ops::Range<usize>>)>,
}

#[cfg(all(feature = "lua", feature = "search"))]
struct SearchFieldRow {
    name: std::ops::Range<usize>,
    fields: std::ops::Range<usize>,
}

#[cfg(all(feature = "lua", feature = "search"))]
type SearchFieldView<'a> = (&'a [u8], Option<&'a [u8]>);
#[cfg(all(feature = "lua", feature = "search"))]
type SearchRowView<'a, I> = (&'a [u8], I);

#[cfg(all(feature = "lua", feature = "search"))]
impl SearchFields {
    pub(crate) fn rows(
        &self,
    ) -> impl ExactSizeIterator<
        Item = SearchRowView<'_, impl ExactSizeIterator<Item = SearchFieldView<'_>>>,
    > {
        self.rows.iter().map(|row| {
            (
                &self.bytes[row.name.clone()],
                self.fields[row.fields.clone()].iter().map(|(name, value)| {
                    (
                        &self.bytes[name.clone()],
                        value.as_ref().map(|span| &self.bytes[span.clone()]),
                    )
                }),
            )
        })
    }

    pub(crate) fn wire_bound(
        &self,
        version: RespVersion,
        limits: crate::commands::ReplyLimits,
    ) -> Option<usize> {
        self.projected_bound(
            version,
            limits,
            self.rows.len(),
            self.fields.len(),
            self.bytes.len(),
        )
    }

    fn projected_bound(
        &self,
        version: RespVersion,
        limits: crate::commands::ReplyLimits,
        rows: usize,
        fields: usize,
        bytes: usize,
    ) -> Option<usize> {
        let nodes = if version == RespVersion::Resp2 {
            2 + 2 * rows + 2 * fields
        } else {
            11 + 7 * rows
                + 2 * fields
                + usize::from(self.meta.timed_out)
                + usize::from(self.meta.prefix_limited)
        };
        let bound = 192usize
            .saturating_add(48 * rows)
            .saturating_add(32 * fields)
            .saturating_add(bytes);
        (nodes <= limits.nodes && bound <= limits.frame_bytes).then_some(bound)
    }

    pub(crate) fn push<'a>(
        &mut self,
        name: &[u8],
        fields: impl ExactSizeIterator<Item = (&'a [u8], Option<&'a [u8]>)> + Clone,
        version: RespVersion,
        limits: crate::commands::ReplyLimits,
    ) -> io::Result<()> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR command reply exceeds budget",
            )
        };
        // Project the actual row shape and byte lengths before growing any arena.
        let mut bytes = self.bytes.len();
        for value in std::iter::once(name).chain(
            fields
                .clone()
                .flat_map(|(key, value)| std::iter::once(key).chain(value)),
        ) {
            if value.len() > limits.value_bytes {
                return Err(invalid());
            }
            bytes = bytes.checked_add(value.len()).ok_or_else(invalid)?;
        }
        if bytes > limits.value_bytes
            || self
                .projected_bound(
                    version,
                    limits,
                    self.rows.len().saturating_add(1),
                    self.fields.len().saturating_add(fields.len()),
                    bytes,
                )
                .is_none()
        {
            return Err(invalid());
        }
        fn append(bytes: &mut Vec<u8>, value: &[u8]) -> std::ops::Range<usize> {
            let start = bytes.len();
            bytes.extend_from_slice(value);
            start..bytes.len()
        }
        let name = append(&mut self.bytes, name);
        let start = self.fields.len();
        for (key, value) in fields {
            let key = append(&mut self.bytes, key);
            let value = value.map(|value| append(&mut self.bytes, value));
            self.fields.push((key, value));
        }
        self.rows.push(SearchFieldRow {
            name,
            fields: start..self.fields.len(),
        });
        Ok(())
    }

    fn append(&self, out: &mut Vec<u8>, v: RespVersion) {
        use crate::search_cluster::query::Shape;
        let shape = Shape {
            no_content: false,
            with_scores: false,
            with_payloads: false,
            with_sortkeys: false,
            expand: false,
        };
        shape.header(out, v, self.rows.len(), self.meta.total as usize);
        for (name, fields) in self.rows() {
            if v == RespVersion::Resp3 {
                out.extend_from_slice(b"%3\r\n+id\r\n");
            }
            bulk(out, Some(name));
            if v == RespVersion::Resp3 {
                out.extend_from_slice(b"+extra_attributes\r\n");
                crate::resp::aggregate_header(out, b'%', fields.len());
            } else {
                crate::resp::array(out, fields.len() * 2);
            }
            for (key, value) in fields {
                bulk(out, Some(key));
                if value.is_none() {
                    out.extend_from_slice(crate::resp::nil(v));
                } else {
                    bulk(out, value);
                }
            }
            if v == RespVersion::Resp3 {
                out.extend_from_slice(b"+values\r\n*0\r\n");
            }
        }
        Shape::footer(
            out,
            v,
            self.meta.total as usize,
            self.meta.prefix_limited,
            self.meta.timed_out,
        );
    }
}

pub enum ReadReply<'a> {
    Value {
        bytes: Option<&'a [u8]>,
        detached: bool,
    },
    Array(&'a [Option<&'a [u8]>]),
    #[cfg(feature = "lua")]
    Set(&'a [Option<&'a [u8]>]),
    #[cfg(all(feature = "lua", feature = "search"))]
    SearchIds(&'a SearchIds<'a>),
    #[cfg(all(feature = "lua", feature = "search"))]
    SearchProjection(&'a mut Option<crate::search::projection::ProjectionPage>),
    #[cfg(all(feature = "lua", feature = "search"))]
    SearchProfile(Box<crate::search::profile::ProfileView<'a>>),
    #[cfg(all(feature = "lua", feature = "search"))]
    SearchFields(&'a mut SearchFields),
    #[cfg(all(feature = "lua", feature = "search"))]
    SearchAggregate(&'a mut Option<crate::search::aggregate::AggregatePage>),
    #[cfg(all(feature = "lua", feature = "search"))]
    Hybrid(&'a mut Option<crate::search::hybrid::HybridPage>),
    #[cfg(all(feature = "lua", feature = "search"))]
    LegacyDocuments(&'a mut Option<crate::search::legacy::LegacyPage>),
    #[cfg(all(feature = "lua", feature = "search"))]
    Spell(&'a crate::search::language::SpellPage<'a>),
    #[cfg(all(feature = "lua", feature = "search"))]
    SearchSynonyms(&'a crate::search::language::SynonymRows<'a>),
    #[cfg(all(feature = "lua", feature = "search"))]
    SearchPlan(&'a mut String, bool),
    #[cfg(all(feature = "lua", feature = "search"))]
    SearchStatusNames(&'a [&'a [u8]]),
    /// A stack-borrowed pair keeps the shared reply envelope at 24 bytes.
    #[cfg(all(feature = "lua", feature = "timeseries"))]
    IntegerDouble(&'a IntegerDouble),
    #[cfg(all(feature = "lua", feature = "timeseries"))]
    SeriesRows(&'a mut Vec<nazo_state::native::timeseries::Sample>),
    #[cfg(all(feature = "lua", feature = "timeseries"))]
    SeriesAligned(&'a mut crate::commands::timeseries::AlignedPage),
    #[cfg(all(feature = "lua", feature = "timeseries"))]
    SeriesQuery(&'a mut crate::commands::timeseries::QueryPage),
    #[cfg(all(feature = "lua", feature = "timeseries"))]
    SeriesInfo(&'a mut Option<crate::commands::timeseries::SeriesInfo<&'a [u8]>>),
    #[cfg(all(feature = "lua", feature = "json"))]
    JsonValues(&'a mut JsonValues),
    #[cfg(all(feature = "lua", feature = "json"))]
    JsonRead(&'a JsonReadPage<'a>),
    #[cfg(all(feature = "lua", feature = "json"))]
    JsonDocument(Box<JsonDocumentPage<'a>>),
    #[cfg(feature = "lua")]
    Integer(i64),
    #[cfg(feature = "lua")]
    Score(f64),
    #[cfg(feature = "lua")]
    Scores(&'a [Option<f64>]),
    #[cfg(feature = "lua")]
    RankScore(i64, f64),
    #[cfg(feature = "lua")]
    Unsigned(u64),
    #[cfg(all(feature = "lua", any(feature = "probabilistic", feature = "vector")))]
    Boolean(bool),
    #[cfg(all(feature = "lua", feature = "vector"))]
    VectorInfo(&'a nazo_state::native::VectorInfo),
    #[cfg(all(feature = "lua", feature = "vector"))]
    VectorHits(&'a crate::commands::vector::VectorHits<'a>),
    #[cfg(all(feature = "lua", feature = "vector"))]
    VectorEmbedding(&'a mut Vec<f32>),
    #[cfg(all(feature = "lua", feature = "vector"))]
    VectorRaw(&'a nazo_state::native::VectorRawRef<'a>),
    #[cfg(all(feature = "lua", feature = "vector"))]
    VectorLinks(&'a crate::commands::vector::VectorLinks<'a>),
    #[cfg(all(feature = "lua", feature = "probabilistic"))]
    SketchFlags {
        values: &'a [io::Result<bool>],
        kind: crate::commands::probabilistic::FlagKind,
    },
    #[cfg(all(
        feature = "lua",
        any(feature = "probabilistic", feature = "timeseries")
    ))]
    IntegerResults {
        values: &'a [io::Result<u64>],
        module: bool,
    },
    #[cfg(all(feature = "lua", feature = "probabilistic"))]
    SketchItems(&'a mut Vec<io::Result<Option<Vec<u8>>>>),
    #[cfg(all(feature = "lua", feature = "probabilistic"))]
    SketchList {
        rows: &'a [(&'a [u8], u32)],
        with_count: bool,
    },
    #[cfg(all(feature = "lua", feature = "probabilistic"))]
    SketchChunk(&'a crate::commands::probabilistic::SketchChunk<'a>),
    #[cfg(all(feature = "lua", feature = "probabilistic"))]
    SketchDouble(f64),
    #[cfg(all(feature = "lua", feature = "probabilistic"))]
    SketchDoubles(&'a [f64]),
    #[cfg(all(feature = "lua", feature = "probabilistic"))]
    SketchInfo {
        fields: &'a [(&'static str, Option<super::selection::NumberValue>)],
        single: bool,
    },
    #[cfg(feature = "lua")]
    StreamRange(&'a crate::commands::stream_range::StreamPageView<'a>),
    #[cfg(feature = "lua")]
    StreamBatch(&'a crate::commands::stream_range::StreamBatchView<'a>),
    #[cfg(feature = "lua")]
    GroupRead(&'a mut Option<crate::commands::groups::projected::GroupPage>),
    #[cfg(feature = "lua")]
    ClaimRead(&'a mut Option<crate::commands::groups::projected::ClaimPage>),
    #[cfg(feature = "lua")]
    StreamInfo(&'a mut Option<crate::commands::groups::info_projected::InfoPage>),
    #[cfg(feature = "lua")]
    DecimalPair(&'a mut [String; 2]),
    #[cfg(feature = "lua")]
    Collection(&'a mut Option<crate::commands::collections::CollectionPage>),
    #[cfg(feature = "lua")]
    Scan(&'a mut crate::commands::iterate::ScanPage),
    #[cfg(feature = "lua")]
    HashPairs(&'a crate::commands::iterate::HashPairs<'a>),
    #[cfg(all(feature = "lua", feature = "search"))]
    Suggestion(&'a crate::commands::suggest::SuggestionPage<'a>),
    #[cfg(feature = "lua")]
    Lcs(&'a mut Option<nazo_state::native::LcsResult>, bool),
    #[cfg(feature = "lua")]
    PendingSummary(&'a mut Option<nazo_state::native::PendingSummary>, usize),
    #[cfg(feature = "lua")]
    PendingRows(&'a mut Vec<nazo_state::native::PendingEntry>, usize),
    #[cfg(feature = "lua")]
    Numbers {
        values: &'a [i64],
        boolean: bool,
    },
    #[cfg(feature = "lua")]
    OptionalIntegers(&'a [Option<i64>]),
    #[cfg(feature = "lua")]
    BorrowedScores(&'a super::selection::BorrowedScores<'a>),
    #[cfg(feature = "lua")]
    IndexedValues(&'a super::selection::IndexedValues<'a>),
    #[cfg(feature = "lua")]
    NumericFields(&'a [(&'static [u8], super::selection::NumberValue)]),
    #[cfg(feature = "lua")]
    Coordinates(&'a [Option<nazo_state::native::GeoPoint>]),
    #[cfg(feature = "lua")]
    GeoHits(&'a super::selection::GeoHits<'a>),
    #[cfg(feature = "lua")]
    Selection(&'a mut super::selection::SelectionPage<'a>),
    #[cfg(feature = "lua")]
    Status(&'static [u8]),
    #[cfg(feature = "lua")]
    Null,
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

pub(crate) fn scoped_edits<R>(
    backend: &impl nazo_state::native::NativeBackend,
    (edits, result): ScopeEdits<R>,
) -> ScopeEdits<R> {
    for (key, edit) in &edits {
        nazo_state::native::note_subexpiry_edit(backend, key, edit);
    }
    (edits, result)
}

pub(crate) fn observed_edits<R>(
    backend: &impl nazo_state::native::NativeBackend,
    keys: &[&[u8]],
    (edits, result): (Vec<nazo_state::TransactionEdit>, R),
) -> (Vec<nazo_state::TransactionEdit>, R) {
    for (key, edit) in keys.iter().zip(&edits) {
        nazo_state::native::note_subexpiry_edit(backend, key, edit);
    }
    (edits, result)
}
