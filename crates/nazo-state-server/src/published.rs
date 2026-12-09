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
        self.0.ordered_batch(keys, |batch| {
            let result = edit(&Staged::new(keys, batch))?;
            batch.finish_command()?;
            Ok(result)
        })
    }
}

impl<const SYNC: bool> Engine for Published<SYNC> {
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

    fn pipeline_in(
        &self,
        id: u64,
        version: crate::resp_codec::RespVersion,
        first: Args<'_>,
        input: &[u8],
        remaining: usize,
        out: &mut Vec<u8>,
    ) -> io::Result<Option<(usize, usize)>> {
        collect::execute(&self.0, id, version, first, input, remaining, out)
    }
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.0.read(key, f)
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
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.0.native_update(key, f)
    }
    fn put(&self, key: &[u8], value: &[u8], at: Option<Instant>) -> io::Result<()> {
        self.single(&[key], |view| view.put(key, value, at))
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.single(&[key], |view| view.delete(key))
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
        self.0.native_put_many(entries)
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        let mut keys: Vec<_> = keys.collect();
        keys.sort_unstable();
        keys.dedup();
        self.single(&keys, |view| view.remove_many(keys.iter().copied()))
    }
    fn sweep(&self) -> io::Result<()> {
        self.0.sweep(8).map(drop)
    }
    fn barrier(&self) -> io::Result<bool> {
        self.0.durability_barrier().map(|()| true)
    }
    fn checkpoint(&self) -> io::Result<bool> {
        self.0.checkpoint().map(|()| true)
    }
}
