//! Route every key-bearing operation through the same physical namespace as embedded clients.
use crate::engine::Engine;
use nazo_state::{Change, DatabaseId, EntryRef, MAX_WRITE_KEYS};
use std::io;
use std::time::{Duration, Instant};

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
impl<E: Engine> Engine for Database<'_, E> {
    fn list_pushed(&self, key: &[u8]) {
        if let Some(waiters) = self.waiters {
            waiters.lists.pushed(self.id, key);
        }
    }
    fn stream_ready(&self, key: &[u8], group: Option<&[u8]>) {
        if let Some(waiters) = self.waiters {
            waiters.streams.changed(self.id, key, group);
        }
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
    const ATOMIC_COMMANDS: bool = E::ATOMIC_COMMANDS;

    fn commit_commands<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&[Option<EntryRef<'_, [u8]>>]) -> io::Result<(Vec<Change<Vec<u8>>>, R)>,
    ) -> io::Result<R> {
        self.id
            .with_keys(keys, |keys| self.engine.commit_commands(keys, run))
    }

    #[cfg(target_os = "linux")]
    const SYNC_EACH_WRITE: bool = E::SYNC_EACH_WRITE;

    fn barrier(&self) -> io::Result<bool> {
        self.engine.barrier()
    }
    fn checkpoint(&self) -> io::Result<bool> {
        self.engine.checkpoint()
    }
    fn sweep(&self) -> io::Result<()> {
        self.engine.sweep()
    }
    fn grouped_input(&self) -> bool {
        self.engine.grouped_input()
    }
    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.id.with_key(key, |k| self.engine.get(k, read))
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
    fn contains_key(&self, key: &[u8]) -> io::Result<bool> {
        self.id.with_key(key, |k| self.engine.contains_key(k))
    }
    fn put(&self, key: &[u8], val: &[u8], at: Option<Instant>) -> io::Result<()> {
        self.id.with_key(key, |k| self.engine.put(k, val, at))
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.id.with_key(key, |k| self.engine.delete(k))
    }
    fn replace_if_present(&self, key: &[u8], value: &[u8]) -> io::Result<bool> {
        self.id
            .with_key(key, |k| self.engine.replace_if_present(k, value))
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
