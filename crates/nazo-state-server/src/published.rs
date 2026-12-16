//! Service adapter for explicit publication before ordinary-WAL I/O.
use crate::{
    collect,
    engine::{Engine, clock},
    pipeline::Staged,
    resp::Args,
};
use nazo_state::native::NativeBackend;
use nazo_state::{Change, EntryRef, OrderedBatch, PublishFirstStore};
use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

pub(super) struct Published<const SYNC: bool>(PublishFirstStore<SYNC>);

impl<const SYNC: bool> Published<SYNC> {
    #[cold]
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let store = PublishFirstStore::open_with_shards_and_clock(
            path,
            nazo_state::default_shard_count(),
            clock(),
        )?;
        Ok(Self(store))
    }

    fn single<R>(
        &self,
        keys: &[&[u8]],
        edit: impl FnOnce(&Staged<'_, OrderedBatch<'_>>) -> io::Result<R>,
    ) -> io::Result<R> {
        let _capture = nazo_state::AccessSnapshot::enter();
        self.0.ordered_batch(keys, |batch| {
            let result = edit(
                &Staged::new(keys, batch)
                    .with_lazy_expiry(self.0.native_lazy_expiry_enabled())
                    .with_array_config(self.0.array_config())
                    .with_backend_index_state(&self.0)
                    .with_memory_view(self.0.native_memory())
                    .with_stream_config(self.0.stream_config())
                    .with_bitmap_roaring(self.0.bitmap_roaring())
                    .with_bitmap_max_bytes(self.bitmap_max_bytes()),
            )?;
            for (index, key) in keys.iter().enumerate() {
                if batch
                    .entry(index)
                    .is_some_and(|entry| nazo_state::native::has_subexpiry(entry.value))
                {
                    self.0.native_note_subexpiry(key);
                }
            }
            batch.finish_command()?;
            Ok(result)
        })
    }
}

impl<const SYNC: bool> Engine for Published<SYNC> {
    fn opaque_search_catalog(&self) -> bool {
        self.0.native_opaque_search_catalog()
    }
    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        Some(&self.0)
    }
    #[cfg(feature = "search")]
    fn search_cache(&self) -> Option<&nazo_state::native::search::order::Cache> {
        self.0.native_search_cache()
    }
    fn native_durable(&self) -> bool {
        true
    }
    fn bitmap_default_roaring(&self) -> bool {
        self.0.bitmap_default_roaring()
    }
    fn bitmap_roaring(&self) -> bool {
        self.0.bitmap_roaring()
    }
    fn set_bitmap_default_roaring(&self, enabled: bool) -> io::Result<()> {
        self.0.set_bitmap_default_roaring(enabled);
        Ok(())
    }
    fn array_config(&self) -> nazo_state::native::ArrayConfig {
        self.0.native_array_config()
    }
    fn stream_config(&self) -> nazo_state::native::StreamConfig {
        self.0.native_stream_config()
    }
    fn set_array_config(&self, config: nazo_state::native::ArrayConfig) -> io::Result<()> {
        self.0.set_array_config(config)
    }
    fn set_stream_config(&self, config: nazo_state::native::StreamConfig) -> io::Result<()> {
        self.0.set_stream_config(config)
    }

    fn indexed_move<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        crate::indexing::move_between(&self.0, keys, run)
    }
    fn indexed_rename<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        crate::indexing::rename(&self.0, keys, run)
    }
    fn indexed_commit<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        crate::indexing::transaction(&self.0, keys, run)
    }
    #[cfg(feature = "search")]
    fn search_matches(&self, key: &[u8]) -> bool {
        self.0.search_cache().matches(key)
    }
    fn indexed_update<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        crate::indexing::update(&self.0, key, intent, edit)
    }
    fn command_scope<R>(
        &self,
        run: impl FnOnce(
            &dyn nazo_state::TransactionRead,
        ) -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        let apply = |read: &dyn nazo_state::TransactionRead| {
            let (edits, result) = run(read)?;
            for (key, edit) in &edits {
                nazo_state::native::note_subexpiry_edit(&self.0, key, edit);
            }
            Ok((edits, result))
        };
        if crate::replay::replaying() {
            self.0
                .transaction_replay_scope_with_publish(apply, crate::client::tracking::published)
        } else {
            self.0
                .transaction_scope_with_publish(apply, crate::client::tracking::published)
        }
    }
    fn set_active_expiry(&self, enabled: bool) {
        self.0.native_set_active_expiry(enabled);
    }
    #[cfg(feature = "replication")]
    fn set_replica_mode(&self, replica: bool) {
        self.0.native_set_replica_mode(replica);
    }
    fn observe_keys(&self, observer: &std::sync::Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        self.0.native_observe_keys(observer)
    }
    fn set_expiry_pause(&self, until: u64) {
        self.0.native_set_expiry_pause(until);
    }
    fn lazy_expiry_enabled(&self) -> bool {
        self.0.native_lazy_expiry_enabled()
    }
    #[cfg(feature = "search")]
    fn index_snapshot(
        &self,
        previous: &[nazo_state::native::search::ShardStamp],
        visit: &mut nazo_state::native::search::ShardVisit<'_>,
    ) -> io::Result<Vec<nazo_state::native::search::ShardStamp>> {
        self.0.index_snapshot(previous, visit)
    }

    fn visit_live_rows(&self, visit: &mut crate::engine::LiveRowVisitor<'_>) -> io::Result<()> {
        self.0.visit_live_rows(visit)
    }
    fn scan_keys(
        &self,
        _id: u64,
        cursor: u64,
        count: usize,
        visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.0.scan_keys(cursor, count, visit)
    }

    const MAY_BLOCK: bool = true;
    fn grouped_input(&self) -> bool {
        true
    }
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
        collect::execute(&self.0, id, version, first, input, remaining, out, record)
    }
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.0.read(key, f)
    }
    fn routing_entry<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.0.read_entry_no_expire_at(key, at, read)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.0.read_many_all(keys, read)
    }
    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        self.0.expiration(key)
    }
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.0.ttl(key)
    }
    fn byte_edit<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(nazo_state::ByteEdit, R)>,
    ) -> io::Result<R> {
        crate::indexing::byte_edit(&self.0, key, intent, prepare)
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        crate::indexing::update(&self.0, key, nazo_state::native::WriteIntent::All, f)
    }
    fn put(&self, key: &[u8], value: &[u8], at: Option<Instant>) -> io::Result<()> {
        crate::indexing::borrowed_update(&self.0, key, |_| {
            (
                Change::Put {
                    value,
                    expires_at: at,
                },
                (),
            )
        })
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.update(key, |old| {
            (
                if old.is_some() {
                    Change::Delete
                } else {
                    Change::Keep
                },
                old.is_some(),
            )
        })
    }
    fn expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.expire_if(key, at, |_| true)
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        f: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.single(&[key], |view| view.expire_if(key, at, f))
    }
    fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>) -> io::Result<()> {
        self.single(&[key], |view| view.getex(key, at, out))
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        #[cfg(feature = "search")]
        {
            self.0.native_put_many(entries)
        }
        #[cfg(not(feature = "search"))]
        {
            crate::indexing::replace_many(&self.0, entries)
        }
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        #[cfg(feature = "search")]
        {
            let mut keys: Vec<_> = keys.collect();
            keys.sort_unstable();
            keys.dedup();
            let direct = self.single(&keys, |view| {
                if self.0.search_cache().generation() != 0
                    && keys.iter().any(|key| self.0.search_cache().matches(key))
                {
                    return Ok(None);
                }
                view.remove_many(keys.iter().copied()).map(Some)
            })?;
            direct.map_or_else(
                || nazo_state::native::search::order::remove_many(&self.0, &keys),
                Ok,
            )
        }
        #[cfg(not(feature = "search"))]
        {
            crate::indexing::remove_many(&self.0, &keys.collect::<Vec<_>>())
        }
    }
    fn sweep(&self) -> io::Result<()> {
        self.0.native_sweep_expired(128)
    }
    fn barrier(&self) -> io::Result<bool> {
        self.0.durability_barrier().map(|()| true)
    }
    fn checkpoint(&self) -> io::Result<bool> {
        self.0.checkpoint().map(|()| true)
    }
}
