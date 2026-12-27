//! Route every key-bearing operation through the same physical namespace as embedded clients.
use crate::engine::Engine;

use nazo_state::{Change, DatabaseId, EntryRef, MAX_WRITE_KEYS};
use std::io;
use std::time::{Duration, Instant};

/// The standalone server has one immutable database configuration. Only SELECT
/// and configuration introspection consult it. The storage keyspace stays sparse.
#[derive(Clone, Copy)]
pub(super) enum DatabaseLimit {
    Redis(i32),
    Sparse,
}

pub(super) static DATABASES: std::sync::OnceLock<DatabaseLimit> = std::sync::OnceLock::new();

impl Default for DatabaseLimit {
    fn default() -> Self {
        Self::current()
    }
}

impl DatabaseLimit {
    pub(super) fn from_option(value: &std::ffi::OsStr) -> Result<Self, &'static str> {
        if value == "unlimited" {
            return Ok(Self::Sparse);
        }
        value
            .to_str()
            .and_then(|v| v.parse::<i32>().ok())
            .filter(|n| *n > 0)
            .map(Self::Redis)
            .ok_or("--databases requires 1..=2147483647 or unlimited")
    }

    pub(super) fn select(self, raw: &[u8]) -> Result<u64, &'static str> {
        use nazo_state::{Codec, DecimalI64};
        match self {
            Self::Redis(count) => {
                let number = DecimalI64::decode(raw)
                    .map_err(|_| "-ERR value is not an integer or out of range")?;
                let id = i32::try_from(number).map_err(
                    |_| "-ERR value is out of range, value must between -2147483648 and 2147483647",
                )?;
                if (0..count).contains(&id) {
                    Ok(id as u64)
                } else {
                    Err("-ERR DB index is out of range")
                }
            }
            Self::Sparse => {
                if raw != b"0" && !matches!(raw.first(), Some(b'1'..=b'9')) {
                    return Err("-ERR invalid DB index");
                }
                std::str::from_utf8(raw)
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .ok_or("-ERR invalid DB index")
            }
        }
    }

    pub(super) fn current() -> Self {
        DATABASES.get().copied().unwrap_or(Self::Redis(16))
    }

    pub(super) fn swap(
        self,
        first: &[u8],
        second: &[u8],
    ) -> Result<(DatabaseId, DatabaseId), &'static str> {
        use nazo_state::{Codec, DecimalI64};
        match self {
            Self::Redis(count) => {
                let parse = |raw: &[u8]| {
                    DecimalI64::decode(raw)
                        .ok()
                        .and_then(|id| i32::try_from(id).ok())
                };
                let first = parse(first).ok_or("ERR invalid first DB index")?;
                let second = parse(second).ok_or("ERR invalid second DB index")?;
                if !(0..count).contains(&first) || !(0..count).contains(&second) {
                    return Err("ERR DB index is out of range");
                }
                Ok((DatabaseId(first as u64), DatabaseId(second as u64)))
            }
            Self::Sparse => Ok((
                DatabaseId(
                    self.select(first)
                        .map_err(|_| "ERR invalid first DB index")?,
                ),
                DatabaseId(
                    self.select(second)
                        .map_err(|_| "ERR invalid second DB index")?,
                ),
            )),
        }
    }
}

pub(super) struct Database<'a, E> {
    engine: &'a E,
    id: DatabaseId,
    waiters: Option<&'a crate::session::Waiters>,
}

impl<'a, E> Database<'a, E> {
    pub(super) fn new(engine: &'a E, id: u64) -> Self {
        Self {
            engine,
            id: DatabaseId(id),
            waiters: None,
        }
    }
}

impl<'a, E> Database<'a, E> {
    pub(super) fn with_waiters(mut self, waiters: &'a crate::session::Waiters) -> Self {
        self.waiters = Some(waiters);
        self
    }
}
struct DatabaseRead<'a> {
    inner: &'a dyn nazo_state::TransactionRead,
    id: DatabaseId,
}
impl DatabaseRead<'_> {
    fn apply<R>(
        &self,
        run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<crate::engine::ScopeEdits<R>>,
    ) -> io::Result<crate::engine::ScopeEdits<R>> {
        let (edits, result) = run(self)?;
        let edits = edits
            .into_iter()
            .map(|(key, edit)| (self.id.with_key(&key, <[u8]>::to_vec), edit))
            .collect();
        Ok((edits, result))
    }
}
impl nazo_state::TransactionRead for DatabaseRead<'_> {
    fn entry(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>> {
        self.id.with_key(key, |key| self.inner.entry(key))
    }
    fn observed_entry(&self, key: &[u8]) -> (Option<EntryRef<'_, [u8]>>, bool) {
        self.id.with_key(key, |key| self.inner.observed_entry(key))
    }
    fn command_time(&self) -> Instant {
        self.inner.command_time()
    }
    fn visit_stored_keys(
        &self,
        visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.inner.visit_stored_keys(&mut |physical| {
            if let Some(key) = self.id.logical_key(physical) {
                visitor(key)?;
            }
            Ok(())
        })
    }
    fn visit(&self, visitor: &mut nazo_state::TransactionVisitor<'_>) -> io::Result<()> {
        self.inner.visit(&mut |physical, entry| {
            if let Some(key) = self.id.logical_key(physical) {
                visitor(key, entry)?;
            }
            Ok(())
        })
    }
}

#[cfg(feature = "vector")]
impl<E: Engine> nazo_state::native::vector::DiskAnnBackend for Database<'_, E> {
    fn vec_vadd(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: nazo_state::native::VectorAdd<'_>,
    ) -> io::Result<Option<bool>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id
            .with_key(key, |k| vb.vec_vadd(k, member, vector, opt))
    }
    fn vec_vrem(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vrem(k, member))
    }
    fn vec_vsetattr(&self, key: &[u8], member: &[u8], attr: &[u8]) -> io::Result<Option<bool>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vsetattr(k, member, attr))
    }
    fn vec_vgetattr(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<u8>>>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vgetattr(k, member))
    }
    fn vec_vemb(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<f32>>>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vemb(k, member))
    }
    fn vec_vemb_raw(
        &self,
        key: &[u8],
        member: &[u8],
    ) -> io::Result<Option<Option<nazo_state::native::VectorRaw>>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vemb_raw(k, member))
    }
    fn vec_vlinks(
        &self,
        key: &[u8],
        member: &[u8],
    ) -> io::Result<Option<Option<nazo_state::native::VectorNeighbors>>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vlinks(k, member))
    }
    fn vec_vrange(
        &self,
        key: &[u8],
        start: &[u8],
        end: &[u8],
        count: i64,
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id
            .with_key(key, |k| vb.vec_vrange(k, start, end, count))
    }
    fn vec_vrandmember(&self, key: &[u8], count: i64) -> io::Result<Option<Vec<Vec<u8>>>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vrandmember(k, count))
    }
    fn vec_vismember(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vismember(k, member))
    }
    fn vec_vinfo(&self, key: &[u8]) -> io::Result<Option<nazo_state::native::VectorInfo>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vinfo(k))
    }
    fn vec_vcard(&self, key: &[u8]) -> io::Result<Option<usize>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vcard(k))
    }
    fn vec_vdim(&self, key: &[u8]) -> io::Result<Option<usize>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vdim(k))
    }
    fn vec_vsearch(
        &self,
        key: &[u8],
        query: nazo_state::native::VectorQuery<'_>,
        opt: &nazo_state::native::VectorSearch<'_>,
    ) -> io::Result<Option<Option<Vec<nazo_state::native::VectorHit>>>> {
        let Some(vb) = self.engine.set_backend().and_then(|b| b.vector_backend()) else {
            return Ok(None);
        };
        self.id.with_key(key, |k| vb.vec_vsearch(k, query, opt))
    }
}

impl<E: Engine> nazo_state::native::SetBackend for Database<'_, E> {
    #[cfg(feature = "vector")]
    fn vector_backend(&self) -> Option<&dyn nazo_state::native::vector::DiskAnnBackend> {
        self.engine.set_backend()?.vector_backend()?;
        Some(self)
    }
    fn put_hash_field(&self, key: &[u8], field: &[u8], value: &[u8]) -> Option<io::Result<usize>> {
        let backend = self.engine.set_backend()?;
        self.id
            .with_key(key, |k| backend.put_hash_field(k, field, value))
    }
    fn store_score(&self, key: &[u8], m: &[u8], s: Option<f64>) -> Option<io::Result<usize>> {
        let b = self.engine.set_backend()?;
        self.id.with_key(key, |k| b.store_score(k, m, s))
    }
    fn edit_sequence(
        &self,
        key: &[u8],
        edit: nazo_state::native::SequenceEdit<'_, '_>,
    ) -> Option<io::Result<()>> {
        let backend = self.engine.set_backend()?;
        self.id.with_key(key, |k| backend.edit_sequence(k, edit))
    }
    fn edit_scores(
        &self,
        key: &[u8],
        edit: &mut nazo_state::native::ScoreEdit<'_>,
    ) -> Option<io::Result<()>> {
        let backend = self.engine.set_backend()?;
        self.id.with_key(key, |k| backend.edit_scores(k, edit))
    }
    fn read_hash(
        &self,
        key: &[u8],
        read: &mut dyn FnMut(nazo_state::native::HashSource<'_>),
    ) -> Option<io::Result<()>> {
        let backend = self.engine.set_backend()?;
        self.id.with_key(key, |k| backend.read_hash(k, read))
    }
    fn edit_hash(
        &self,
        key: &[u8],
        edit: &mut nazo_state::native::HashEdit<'_>,
    ) -> Option<io::Result<()>> {
        let backend = self.engine.set_backend()?;
        self.id.with_key(key, |k| backend.edit_hash(k, edit))
    }

    fn staged_members(&self, key: &[u8]) -> Option<&dyn nazo_state::native::StagedMembers> {
        self.id
            .with_key(key, |k| self.engine.set_backend()?.staged_members(k))
    }
    fn staged_set(&self, key: &[u8]) -> Option<(usize, Option<std::time::Instant>)> {
        self.id
            .with_key(key, |k| self.engine.set_backend()?.staged_set(k))
    }
    fn change_staged_deadline(
        &self,
        key: &[u8],
        at: Option<std::time::Instant>,
        accept: &mut dyn FnMut(Option<std::time::Instant>) -> bool,
    ) -> Option<bool> {
        self.id.with_key(key, |k| {
            self.engine
                .set_backend()?
                .change_staged_deadline(k, at, accept)
        })
    }
    fn pop_staged(
        &self,
        key: &[u8],
        count: usize,
        random: &mut dyn FnMut(usize) -> usize,
    ) -> Option<io::Result<Vec<Vec<u8>>>> {
        self.id.with_key(key, |k| {
            self.engine.set_backend()?.pop_staged(k, count, random)
        })
    }
    fn stage_set(
        &self,
        plan: nazo_state::native::SetPlan<'_>,
        run: &mut nazo_state::native::SetRun<'_>,
    ) -> Option<io::Result<()>> {
        let backend = self.engine.set_backend()?;
        self.id.with_keys(plan.physical, |physical| {
            backend.stage_set(nazo_state::native::SetPlan { physical, ..plan }, run)
        })
    }
    fn pop_resident(
        &self,
        key: &[u8],
        random: &mut dyn FnMut(usize) -> usize,
        out: &mut Vec<u8>,
    ) -> Option<io::Result<usize>> {
        let backend = self.engine.set_backend()?;
        self.id
            .with_key(key, |k| backend.pop_resident(k, random, out))
    }
    fn intersection(
        &self,
        keys: &[&[u8]],
        limit: usize,
        visit: Option<nazo_state::native::SetMemberVisit<'_>>,
    ) -> io::Result<Option<usize>> {
        let Some(backend) = self.engine.set_backend() else {
            return Ok(None);
        };
        self.id
            .with_keys(keys, |ks| backend.intersection(ks, limit, visit))
    }
    fn visit_resident(
        &self,
        key: &[u8],
        visit: &mut dyn FnMut(nazo_state::native::SetView),
    ) -> io::Result<()> {
        let Some(backend) = self.engine.set_backend() else {
            return Ok(());
        };
        self.id.with_key(key, |k| backend.visit_resident(k, visit))
    }
    fn change_set_index(&self, key: &[u8], xs: &[&[u8]], add: bool) -> Option<io::Result<usize>> {
        let backend = self.engine.set_backend()?;
        self.id
            .with_key(key, |k| backend.change_set_index(k, xs, add))
    }
}

impl<E: Engine> Engine for Database<'_, E> {
    fn set_backend(&self) -> Option<&dyn nazo_state::native::SetBackend> {
        // Cargo may unify a search-enabled core with a reduced server.
        #[cfg(not(feature = "search"))]
        if self.engine.opaque_search_catalog() {
            return None;
        }
        self.engine
            .set_backend()
            .map(|_| self as &dyn nazo_state::native::SetBackend)
    }

    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        self.engine.memory_view()
    }
    fn configure_access(&self, config: nazo_state::AccessConfig) -> io::Result<()> {
        self.engine.configure_access(config)
    }
    fn reclaim_memory(&self) -> io::Result<()> {
        self.engine.reclaim_memory()
    }
    fn access_config(&self) -> nazo_state::AccessConfig {
        self.engine.access_config()
    }
    fn memory_usage(&self) -> io::Result<nazo_state::MemoryUsage> {
        self.engine.memory_usage()
    }
    fn logical_key_count(&self) -> io::Result<usize> {
        self.engine.logical_key_count()
    }
    fn key_memory(&self, key: &[u8]) -> io::Result<Option<nazo_state::KeyMemory>> {
        self.id
            .with_key(key, |physical| self.engine.key_memory(physical))
    }
    fn eviction_candidates(
        &self,
        cursor: u64,
        count: usize,
    ) -> io::Result<(u64, Vec<nazo_state::EvictionCandidate>)> {
        let (next, rows) = self.engine.eviction_candidates(cursor, count)?;
        Ok((
            next,
            rows.into_iter()
                .filter_map(|mut row| {
                    row.key = self.id.logical_key(&row.key)?.to_vec();
                    Some(row)
                })
                .collect(),
        ))
    }

    #[cfg(feature = "search")]
    fn search_cache(&self) -> Option<&nazo_state::native::search::order::Cache> {
        self.engine.search_cache()
    }
    #[cfg(feature = "replication")]
    fn replication_active(&self) -> bool {
        self.engine.replication_active() || self.waiters.is_some_and(|w| w.primary.active())
    }
    fn replication_database(&self) -> u64 {
        self.id.0
    }
    #[cfg(feature = "replication")]
    fn replicate_effect(&self, frame: Vec<u8>, keys: Vec<Vec<u8>>, owner: u64) {
        if E::STAGED {
            self.engine.replicate_effect(frame, keys, owner);
        } else if let Some(waiters) = self.waiters {
            waiters.primary.effect(frame, keys, owner);
        } else {
            self.engine.replicate_effect(frame, keys, owner);
        }
    }
    #[cfg(feature = "replication")]
    fn replication_failed(&self) {
        if E::STAGED {
            self.engine.replication_failed();
        } else if let Some(waiters) = self.waiters {
            waiters.primary.effect_failed();
        } else {
            self.engine.replication_failed();
        }
    }
    #[cfg(feature = "replication")]
    fn replication_entry<R>(
        &self,
        physical: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.engine.replication_entry(physical, read)
    }

    fn pubsub(&self, shard: bool) -> Option<&nazo_state::pubsub::PubSub> {
        self.engine.pubsub(shard).or_else(|| {
            self.waiters
                .map(|w| if shard { &w.shards } else { &w.channels })
        })
    }
    fn publish(&self, channel: &[u8], payload: &[u8], shard: bool) -> io::Result<usize> {
        if self.engine.pubsub(shard).is_some() {
            self.engine.publish(channel, payload, shard)
        } else if let Some(waiters) = self.waiters {
            crate::pubsub::publish(waiters, channel, payload, shard)
        } else {
            self.engine.publish(channel, payload, shard)
        }
    }
    fn cluster_mode(&self) -> bool {
        self.waiters.is_some_and(|w| w.cluster_mode()) || self.engine.cluster_mode()
    }
    #[cfg(feature = "timeseries")]
    fn time_series_cluster(&self) -> Option<&crate::timeseries_cluster::Coordinator> {
        self.waiters
            .map(|w| w.timeseries.as_ref())
            .or_else(|| self.engine.time_series_cluster())
    }
    fn trim_slots(&self, ranges: &[(u16, u16)]) -> io::Result<()> {
        #[cfg(feature = "cluster")]
        if let Some(cluster) = self.waiters.and_then(|w| w.cluster.as_ref()) {
            return cluster.trim(self.engine, ranges);
        }
        self.engine.trim_slots(ranges)
    }
    fn bitmap_max_bytes(&self) -> usize {
        self.waiters.map_or_else(
            || self.engine.bitmap_max_bytes(),
            |w| w.config.protocol_limits().0,
        )
    }
    fn migration_cache(&self) -> Option<&crate::commands::migrate::Cache> {
        self.waiters
            .map(|w| &w.migrations)
            .or_else(|| self.engine.migration_cache())
    }
    fn bitmap_default_roaring(&self) -> bool {
        self.engine.bitmap_default_roaring()
    }
    fn bitmap_roaring(&self) -> bool {
        self.engine.bitmap_roaring()
    }
    fn set_bitmap_default_roaring(&self, enabled: bool) -> io::Result<()> {
        self.engine.set_bitmap_default_roaring(enabled)
    }
    fn array_config(&self) -> nazo_state::native::ArrayConfig {
        self.engine.array_config()
    }
    fn stream_config(&self) -> nazo_state::native::StreamConfig {
        self.engine.stream_config()
    }
    fn set_array_config(&self, config: nazo_state::native::ArrayConfig) -> io::Result<()> {
        self.engine.set_array_config(config)
    }
    fn set_stream_config(&self, config: nazo_state::native::StreamConfig) -> io::Result<()> {
        self.engine.set_stream_config(config)
    }
    fn transfer(
        &self,
        op: &crate::transfer::Transfer<'_>,
    ) -> io::Result<(crate::transfer::Outcome, bool)> {
        let result = self.engine.transfer(op)?;
        if result.1
            && !self.engine.is_staged()
            && let Some(waiters) = self.waiters
        {
            waiters
                .lists
                .pushed(DatabaseId(op.destination.0), op.destination.1);
        }
        Ok(result)
    }

    fn indexed_move<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.engine.indexed_move(keys, run))
    }
    fn indexed_rename<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.engine.indexed_rename(keys, run))
    }
    fn indexed_copy<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.engine.indexed_copy(keys, run))
    }
    fn flush(&self, selected: Option<DatabaseId>) -> io::Result<()> {
        self.engine.flush(selected.map(|_| self.id))
    }
    fn swap_databases(&self, first: DatabaseId, second: DatabaseId) -> io::Result<()> {
        // The arguments are absolute database identifiers, including when this
        // command is executed after SELECT inside a global transaction scope.
        self.engine.swap_databases(first, second)
    }
    fn parse_swap_databases(
        &self,
        first: &[u8],
        second: &[u8],
    ) -> Result<(DatabaseId, DatabaseId), &'static str> {
        match self.waiters {
            Some(waiters) => waiters.databases.swap(first, second),
            None => self.engine.parse_swap_databases(first, second),
        }
    }
    fn command_scope<R>(
        &self,
        run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<crate::engine::ScopeEdits<R>>,
    ) -> io::Result<R> {
        self.engine.command_scope(|read| {
            DatabaseRead {
                inner: read,
                id: self.id,
            }
            .apply(run)
        })
    }

    fn indexed_commit<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.engine.indexed_commit(keys, run))
    }
    #[cfg(feature = "search")]
    fn index_projection_scope<R>(
        &self,
        run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<crate::engine::ScopeEdits<R>>,
    ) -> io::Result<R> {
        self.engine.index_projection_scope(|read| {
            DatabaseRead {
                inner: read,
                id: self.id,
            }
            .apply(run)
        })
    }
    fn indexed_scope<R>(
        &self,
        now_ms: u64,
        written_keys: &[&[u8]],
        run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<crate::engine::ScopeEdits<R>>,
    ) -> io::Result<R> {
        self.id.with_keys(written_keys, |written_keys| {
            self.engine.indexed_scope(now_ms, written_keys, |read| {
                DatabaseRead {
                    inner: read,
                    id: self.id,
                }
                .apply(run)
            })
        })
    }
    fn opaque_search_catalog(&self) -> bool {
        self.engine.opaque_search_catalog()
    }
    fn search_matches(&self, key: &[u8]) -> bool {
        self.id.with_key(key, |key| self.engine.search_matches(key))
    }
    fn indexed_update<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.id
            .with_key(key, |key| self.engine.indexed_update(key, intent, edit))
    }
    const STAGED: bool = E::STAGED;
    fn is_staged(&self) -> bool {
        self.engine.is_staged()
    }
    fn atomic_commands(&self) -> bool {
        self.engine.atomic_commands()
    }
    fn command_time(&self) -> Instant {
        self.engine.command_time()
    }
    fn list_pushed(&self, key: &[u8]) {
        if E::STAGED {
            self.id
                .with_key(key, |physical| self.engine.list_pushed(physical));
        } else if let Some(waiters) = self.waiters {
            waiters.lists.pushed(self.id, key);
        }
    }
    fn visit_live_rows(&self, visit: &mut crate::engine::LiveRowVisitor<'_>) -> io::Result<()> {
        self.engine.visit_live_rows(&mut |physical, value| {
            if let Some(key) = self.id.logical_key(physical) {
                visit(key, value)
            } else {
                Ok(())
            }
        })
    }
    fn scan_keys(
        &self,
        _id: u64,
        cursor: u64,
        count: usize,
        mut visit: impl FnMut(&[u8], &[u8]) -> io::Result<bool>,
    ) -> io::Result<u64> {
        self.engine
            .scan_keys(self.id.0, cursor, count, |physical, value| {
                match self.id.logical_key(physical) {
                    Some(key) => visit(key, value),
                    None => Ok(true),
                }
            })
    }

    const MAY_BLOCK: bool = E::MAY_BLOCK;
    #[cfg(feature = "disk")]
    const DISK: bool = E::DISK;
    const ATOMIC_COMMANDS: bool = E::ATOMIC_COMMANDS;
    #[cfg(feature = "replication")]
    const REPLICATION: bool = E::REPLICATION;

    fn commit_observed<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            u64,
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.engine.commit_observed(keys, run))
    }

    fn commit_commands<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.engine.commit_commands(keys, run))
    }

    fn commit_lookup<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(
            &[Option<EntryRef<'_, [u8]>>],
            &dyn Fn(usize) -> bool,
        ) -> io::Result<(Vec<nazo_state::TransactionEdit>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.engine.commit_lookup(keys, run))
    }

    #[cfg(target_os = "linux")]
    const SYNC_EACH_WRITE: bool = E::SYNC_EACH_WRITE;

    fn barrier(&self) -> io::Result<bool> {
        self.engine.barrier()
    }
    fn native_durable(&self) -> bool {
        self.engine.native_durable()
    }
    fn checkpoint(&self) -> io::Result<bool> {
        self.engine.checkpoint()
    }
    fn sweep(&self) -> io::Result<()> {
        self.engine.sweep()
    }
    fn set_active_expiry(&self, enabled: bool) {
        self.engine.set_active_expiry(enabled);
    }
    #[cfg(feature = "replication")]
    fn set_replica_mode(&self, replica: bool) {
        self.engine.set_replica_mode(replica);
    }
    fn observe_keys(&self, observer: &std::sync::Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        self.engine.observe_keys(observer)
    }
    fn set_expiry_pause(&self, until: u64) {
        self.engine.set_expiry_pause(until);
    }
    fn lazy_expiry_enabled(&self) -> bool {
        self.engine.lazy_expiry_enabled()
    }
    #[inline]
    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.id.with_key(key, |k| self.engine.get(k, read))
    }
    #[cfg(feature = "search")]
    fn index_projection_get<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<&[u8]>) -> R,
    ) -> io::Result<R> {
        self.id
            .with_key(key, |k| self.engine.index_projection_get(k, read))
    }
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.id.with_key(key, |k| self.engine.entry(k, read))
    }
    fn routing_entry<R>(
        &self,
        key: &[u8],
        at: Instant,
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        self.id
            .with_key(key, |key| self.engine.routing_entry(key, at, read))
    }
    fn byte_edit<R>(
        &self,
        key: &[u8],
        intent: nazo_state::native::WriteIntent<'_>,
        prepare: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> io::Result<(nazo_state::ByteEdit, R)>,
    ) -> io::Result<R> {
        self.id
            .with_key(key, |key| self.engine.byte_edit(key, intent, prepare))
    }
    fn update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.id.with_key(key, |k| self.engine.update(k, edit))
    }
    fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.id
            .with_key(key, |k| self.engine.update_borrowed(k, edit))
    }
    #[inline]
    fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        self.id.with_key(key, |k| self.engine.contains_key(k))
    }
    #[inline]
    fn put(&self, key: &[u8], val: &[u8], at: Option<Instant>) -> io::Result<()> {
        self.id.with_key(key, |k| self.engine.put(k, val, at))
    }
    #[inline]
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.id.with_key(key, |k| self.engine.delete(k))
    }
    fn replace_if_present(&self, key: &[u8], value: &[u8]) -> io::Result<bool> {
        self.id
            .with_key(key, |k| self.engine.replace_if_present(k, value))
    }
    fn expiration(&self, key: &[u8]) -> io::Result<Option<Option<Instant>>> {
        self.id.with_key(key, |k| self.engine.expiration(k))
    }
    fn ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.id.with_key(key, |k| self.engine.ttl(k))
    }
    fn expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.id.with_key(key, |k| self.engine.expire(k, at))
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        self.id
            .with_key(key, |k| self.engine.expire_if(k, at, accept))
    }
    fn getex(&self, key: &[u8], at: Option<Instant>, out: &mut Vec<u8>) -> io::Result<()> {
        self.id.with_key(key, |k| self.engine.getex(k, at, out))
    }
    fn getdel(
        &self,
        key: &[u8],
        out: &mut Vec<u8>,
        emit: impl FnOnce(&mut Vec<u8>, Option<&[u8]>),
    ) -> io::Result<()> {
        self.id.with_key(key, |k| self.engine.getdel(k, out, emit))
    }
    fn count_existing(&self, keys: &[&[u8]]) -> io::Result<usize> {
        self.id
            .with_keys(keys, |keys| self.engine.count_existing(keys))
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.engine.read_many_dyn(keys, read))
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        let mut views = [&[][..]; MAX_WRITE_KEYS];
        let views = views
            .get_mut(..keys.len())
            .ok_or_else(|| io::Error::other("too many keys"))?;
        for (slot, key) in views.iter_mut().zip(keys) {
            *slot = key;
        }
        self.id
            .with_keys(views, |keys| self.engine.remove_many(keys.iter().copied()))
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.id
            .with_pairs(entries, |pairs| self.engine.replace_many(pairs))
    }
}

pub(crate) fn unpack(k: &[u8]) -> io::Result<(u64, &[u8])> {
    if k.first() != Some(&255) {
        return Ok((0, k));
    }
    let (db, key) = k[1..]
        .split_first_chunk::<8>()
        .ok_or_else(|| io::Error::other("unsupported service metadata in replication snapshot"))?;
    Ok((u64::from_be_bytes(*db), key))
}
