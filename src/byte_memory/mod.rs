//! Volatile embedded storage for binary keys and values.
//! Callbacks borrow live bytes under the affected shard locks and must not re-enter the store.
//! Use the generic Store for Rust values with ownership or destructor requirements.

use crate::{Change, EntryRef, MAX_READ_KEYS, MAX_WRITE_KEYS};
use ahash::RandomState;
use hashbrown::HashTable;
use parking_lot::RwLock;

use std::io;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

const NEVER: u64 = u64::MAX;

mod table;
#[cfg(test)]
mod tests;
use table::Table;

#[repr(C, align(128))]
struct Shard {
    next: AtomicU64,
    table: RwLock<Table>,
}

struct Routes {
    keys: Vec<(usize, u64)>,
    shards: Vec<usize>,
}

/// Embedded binary state. Key length selects a representation within the same locked shard.
pub struct ByteStore {
    shards: Box<[Shard]>,
    hash: RandomState,
    origin: Instant,
    cursor: AtomicUsize,
}
impl crate::Store<Vec<u8>, Vec<u8>> {
    /// Create a volatile store for binary keys and values with default sharding.
    /// Use [`Store::new`](crate::Store::new) when the original owned objects must be retained.
    pub fn bytes() -> ByteStore {
        ByteStore::default()
    }
}

impl Default for ByteStore {
    fn default() -> Self {
        Self::new(crate::default_shard_count())
    }
}
impl ByteStore {
    /// Create a store with an explicit power-of-two shard count, from 1 through 65,536.
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n <= 65536);
        Self {
            shards: (0..n)
                .map(|_| Shard {
                    table: RwLock::default(),
                    next: AtomicU64::new(NEVER),
                })
                .collect(),
            hash: RandomState::new(),
            origin: Instant::now(),
            cursor: AtomicUsize::new(0),
        }
    }
    fn shard_id(&self, h: u64) -> usize {
        (h >> 32) as usize & (self.shards.len() - 1)
    }
    fn tick(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.origin)
            .as_nanos()
            .min(u128::from(NEVER - 1)) as u64
    }
    // All updates to this shard's deadline summary happen under its write lock.
    fn note(&self, s: &Shard, at: Option<Instant>) {
        if let Some(t) = at.map(|t| self.tick(t))
            && t < s.next.load(Ordering::Relaxed)
        {
            s.next.store(t, Ordering::Release);
        }
    }
    fn routes(
        &self,
        keys: impl Iterator<Item = impl AsRef<[u8]>>,
        limit: usize,
    ) -> io::Result<Routes> {
        let mut routes = Vec::new();
        for key in keys {
            if routes.len() == limit {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "too many keys"));
            }
            let h = self.hash.hash_one(key.as_ref());
            routes.push((self.shard_id(h), h));
        }
        let mut ids: Vec<_> = routes.iter().map(|x| x.0).collect();
        ids.sort_unstable();
        ids.dedup();
        for r in &mut routes {
            r.0 = ids.binary_search(&r.0).unwrap();
        }
        Ok(Routes {
            keys: routes,
            shards: ids,
        })
    }
}
impl ByteStore {
    #[inline]
    /// Read a live value under shared protection. To obtain independent bytes, copy inside the callback.
    pub fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Ok(self.with_value(key, f))
    }
    fn with_value<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        let h = self.hash.hash_one(key);
        let table = self.shards[self.shard_id(h)].table.read();
        let value = table.read(h, key);
        f(value)
    }
    /// Insert or replace a permanent value, returning the previous live bytes.
    pub fn insert(&self, key: &[u8], value: &[u8]) -> Option<Vec<u8>> {
        self.insert_bytes(key, value)
    }
    pub(crate) fn insert_bytes<V: AsRef<[u8]> + Into<Vec<u8>>>(
        &self,
        key: &[u8],
        value: V,
    ) -> Option<Vec<u8>> {
        let h = self.hash.hash_one(key);
        let table = &self.shards[self.shard_id(h)].table;
        if Table::needs_heap(key, value.as_ref().len()) {
            let owned = value.into();
            let (old, live) = table.write().exchange_heap(&self.hash, h, key, owned);
            return if live { old } else { None };
        }
        table.write().exchange(&self.hash, h, key, value.as_ref())
    }
    /// Replace a live value, clearing its deadline. Missing or expired keys are unchanged.
    pub fn replace_if_present(&self, key: &[u8], value: &[u8]) -> bool {
        let h = self.hash.hash_one(key);
        let (changed, retired) = self.shards[self.shard_id(h)]
            .table
            .write()
            .replace_if_present(&self.hash, h, key, value);
        drop(retired);
        changed
    }
    /// Test whether a key has a live value without acquiring ownership.
    pub fn contains_key(&self, key: &[u8]) -> bool {
        let h = self.hash.hash_one(key);
        let shard = &self.shards[self.shard_id(h)];
        let table = shard.table.read();
        table.contains(h, key, shard.next.load(Ordering::Relaxed) == NEVER)
    }
    /// Borrow the live value for the duration of the callback.
    pub fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        self.with_value(key, f)
    }
    /// Remove a live value and return owned bytes.
    pub fn remove(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.take(key)
    }
    /// Return an independent copy of a live value.
    pub fn get_owned(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.with_value(key, |v| v.map(<[u8]>::to_vec))
    }
    /// Remove and return a live value. Large payloads transfer their existing buffer.
    pub fn take(&self, key: &[u8]) -> Option<Vec<u8>> {
        let h = self.hash.hash_one(key);
        let (value, retired) = self.shards[self.shard_id(h)].table.write().take(h, key);
        drop(retired);
        value
    }
    /// Set a permanent byte value.
    pub fn set(&self, key: &[u8], val: &[u8]) {
        self.store_bytes(key, val, None)
    }
    pub fn put(&self, key: &[u8], val: &[u8], at: Option<Instant>) -> io::Result<()> {
        self.store_bytes(key, val, at);
        Ok(())
    }
    fn store_bytes(&self, key: &[u8], val: &[u8], at: Option<Instant>) {
        let h = self.hash.hash_one(key);
        let s = &self.shards[self.shard_id(h)];
        let retired = {
            let mut t = s.table.write();
            let old = t.upsert(&self.hash, h, key, val, at);
            self.note(s, at);
            old
        };
        drop(retired);
    }
    pub fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        self.update_using(key, f, Table::put_owned)
    }
    /// Apply a conditional update using bytes borrowed from the caller.
    /// The callback runs once under the shard write lock. A stored value is independent of the input.
    pub fn update_borrowed<'a, R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<&'a [u8]>, R),
    ) -> io::Result<R> {
        self.update_using(key, f, Table::put)
    }
    fn update_using<R, V>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<V>, R),
        put: impl FnOnce(
            &mut Table,
            &RandomState,
            u64,
            Option<table::Bucket>,
            &[u8],
            V,
            Option<Instant>,
        ) -> Option<Vec<u8>>,
    ) -> io::Result<R> {
        let h = self.hash.hash_one(key);
        let s = &self.shards[self.shard_id(h)];
        let mut t = s.table.write();
        let located = t.locate(h, key, Instant::now);
        let i = located.map(|(i, _)| i);
        let (change, out) = f(located.and_then(|(_, entry)| entry));
        let retired = match change {
            Change::Keep => None,
            Change::Delete => i.and_then(|i| t.remove(i)),
            Change::Put { value, expires_at } => {
                let old = put(&mut t, &self.hash, h, i, key, value, expires_at);
                self.note(s, expires_at);
                old
            }
        };
        drop(t);
        drop(retired);
        Ok(out)
    }
    pub fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.update(key, |v| (Change::Delete, v.is_some()))
    }
    pub fn expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.expire_if(key, at, |_| true)
    }
    pub fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        let hash = self.hash.hash_one(key);
        let shard = &self.shards[self.shard_id(hash)];
        let mut t = shard.table.write();
        if !t.expire_if(hash, key, at, accept) {
            return Ok(false);
        }
        self.note(shard, at);
        Ok(true)
    }
    pub fn replace_many<'a>(
        &self,
        entries: impl Iterator<Item = (&'a [u8], &'a [u8])>,
    ) -> io::Result<()> {
        let entries: Vec<_> = entries.take(MAX_WRITE_KEYS + 1).collect();
        let Routes {
            keys: routes,
            shards: ids,
        } = self.routes(entries.iter().map(|x| &x.0), MAX_WRITE_KEYS)?;
        let mut retired = Vec::new();
        let mut tables: Vec<_> = ids
            .iter()
            .map(|id| self.shards[*id].table.write())
            .collect();
        for ((key, value), (id, h)) in entries.iter().zip(routes) {
            let t = &mut tables[id];
            retired.extend(t.upsert(&self.hash, h, key, value, None));
        }
        drop(tables);
        drop(retired);
        Ok(())
    }
    pub fn remove_many(&self, keys: Vec<Vec<u8>>) -> io::Result<usize> {
        let Routes {
            keys: routes,
            shards: ids,
        } = self.routes(keys.iter(), MAX_WRITE_KEYS)?;
        let mut retired = Vec::new();
        let mut count = 0;
        let mut tables: Vec<_> = ids
            .iter()
            .map(|id| self.shards[*id].table.write())
            .collect();
        let now = Instant::now();
        for (key, (id, h)) in keys.iter().zip(routes) {
            let t = &mut tables[id];
            if let Some(i) = t.find(h, key) {
                count += usize::from(t.entry(i, || now).is_some());
                retired.extend(t.remove(i));
            }
        }
        drop(tables);
        drop(retired);
        Ok(count)
    }
    pub fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        let Routes {
            keys: routes,
            shards: ids,
        } = self.routes(keys.iter(), MAX_READ_KEYS)?;
        let tables: Vec<_> = ids.iter().map(|id| self.shards[*id].table.read()).collect();
        let mut now = None;
        let mut views = [None; MAX_READ_KEYS];
        for ((key, (id, h)), out) in keys.iter().zip(routes).zip(&mut views) {
            let t = &tables[id];
            *out = t
                .locate(h, key, || *now.get_or_insert_with(Instant::now))
                .and_then(|(_, entry)| entry)
                .map(|entry| entry.value);
        }
        Ok(read(&views[..keys.len()]))
    }
    pub fn sweep(&self) -> io::Result<()> {
        let n = self.shards.len().min(8);
        let start = self.cursor.fetch_add(n, Ordering::Relaxed);
        let now = Instant::now();
        let tick = self.tick(now);
        for off in 0..n {
            let s = &self.shards[start.wrapping_add(off) & (self.shards.len() - 1)];
            if s.next.load(Ordering::Acquire) > tick {
                continue;
            }
            let mut t = s.table.write();
            if s.next.load(Ordering::Relaxed) > tick {
                continue;
            }
            let mut next = NEVER;
            let expired = t.reap(now, |at| next = next.min(self.tick(at)));
            s.next.store(next, Ordering::Release);
            drop(t);
            drop(expired);
        }
        Ok(())
    }
}
