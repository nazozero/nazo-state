use super::{
    Change, Duration, Engine, EngineSource, EntryRef, Instant, NativeBackend, PersistentStore,
    clock, io, string_bulk,
};

pub(crate) struct Persisted<const SYNC: bool> {
    port: Option<nazo_state::CommitPort>,
    store: std::sync::Arc<PersistentStore<SYNC>>,
}
impl<const SYNC: bool> Persisted<SYNC> {
    #[cold]
    pub(crate) fn open(path: std::path::PathBuf) -> io::Result<Self> {
        let store = PersistentStore::open_with_shards_and_clock(
            path,
            nazo_state::default_shard_count(),
            clock(),
        )?;
        let store = std::sync::Arc::new(store);
        let options = crate::persistence::INITIAL.get();
        let port = nazo_state::CommitPort::buffered(
            store.clone(),
            options.and_then(|o| o.appendfsync) == Some(crate::persistence::Fsync::Everysec),
            options.and_then(|o| o.ack_after_write).unwrap_or(true),
        )?;
        Ok(Self { port, store })
    }
}

impl<const SYNC: bool> EngineSource for Persisted<SYNC> {
    type View<'a>
        = PersistedView<'a, SYNC>
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        run(&PersistedView {
            port: self.port.as_ref(),
            store: &self.store,
        })
    }
}

/// TCP owners and embedded borrowers share this one command implementation.
pub(crate) struct PersistedView<'a, const SYNC: bool> {
    port: Option<&'a nazo_state::CommitPort>,
    store: &'a PersistentStore<SYNC>,
}

impl<'a, const SYNC: bool> PersistedView<'a, SYNC> {
    pub(crate) fn borrowed(store: &'a PersistentStore<SYNC>) -> Self {
        Self { port: None, store }
    }
}

impl<const SYNC: bool> Engine for PersistedView<'_, SYNC> {
    fn opaque_search_catalog(&self) -> bool {
        self.store.native_opaque_search_catalog()
    }
    fn set_backend(&self) -> Option<&dyn nazo_state::native::SetBackend> {
        Some(self.store)
    }
    fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        nazo_state::native::Native::new(self.store).exists(key)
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
            Ok(crate::engine::scoped_edits(self.store, run(read)?))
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
                Ok(crate::engine::observed_edits(
                    self.store,
                    keys,
                    run(entries, expired)?,
                ))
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
    fn count_existing(&self, keys: &[&[u8]]) -> io::Result<usize> {
        self.store.count_existing(keys)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.store.read_many_all(keys, read)
    }
    fn commit_port(&self) -> Option<&nazo_state::CommitPort> {
        self.port
    }
    const MAY_BLOCK: bool = true;
    const NEEDS_SYNC: bool = SYNC;
    #[cfg(target_os = "linux")]
    const SYNC_EACH_WRITE: bool = SYNC;
    fn finish_buffered(&self, reply: impl FnOnce() -> io::Result<bool>) -> io::Result<bool> {
        self.port
            .map_or(Ok(false), |port| port.finish_buffered(self.store, reply))
    }
    fn finish_local(&self) -> io::Result<()> {
        if let Some(port) = self.port {
            port.finish_local(self.store)?;
        }
        Ok(())
    }
    fn try_commit_group(&self, ticket: u64) -> io::Result<bool> {
        // Only the WAL worker may wait for sync_data on grouped writes.
        if SYNC {
            return Ok(false);
        }
        self.port
            .map_or(Ok(true), |port| port.try_commit_group(self.store, ticket))
    }
    fn submit_group_async(
        &self,
        ticket: u64,
        turns: usize,
        peers: usize,
        notify: Box<dyn FnOnce(Result<(), io::ErrorKind>) + Send>,
    ) -> bool {
        self.port
            .is_none_or(|port| port.submit_turns(self.store, ticket, turns, peers, notify))
    }
    fn turn_group<T, R>(
        &self,
        context: &mut T,
        run: impl FnOnce(&mut T) -> R,
        notify: impl FnOnce(&mut T, &R) -> Option<Box<dyn FnOnce(Result<(), io::ErrorKind>) + Send>>,
    ) -> (R, u64, bool) {
        match self.port {
            Some(port) => port.turn_group(self.store, context, run, notify),
            None => (run(context), 0, false),
        }
    }
    fn drain_no_ack(&self) -> io::Result<()> {
        if let Some(port) = self.port {
            port.drain_no_ack(self.store)?;
        }
        Ok(())
    }
    fn put_many_borrowed_prefix(&self, entries: &[(&[u8], &[u8])]) -> io::Result<usize> {
        self.store.put_many_borrowed_prefix(entries)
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
            self.store.put(key, val, deadline)?;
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
        self.store.expiration(key)
    }
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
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
