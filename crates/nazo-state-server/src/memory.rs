//! Sharded binary rows for the loopback Memory service. Keys and values share storage.
use crate::engine::Engine;
use ahash::RandomState;
use hashbrown::HashTable;
use nazo_state::{Change, EntryRef, MAX_READ_KEYS, MAX_WRITE_KEYS};
use parking_lot::RwLock;

use std::io;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

const NEVER: u64 = u64::MAX;

struct Row {
    bytes: Box<[u8]>,
    expires_at: Option<Instant>,
}
impl Row {
    fn new(key: &[u8], value: &[u8], expires_at: Option<Instant>) -> Self {
        let len = u32::try_from(key.len()).expect("bounded RESP key");
        let mut bytes = Vec::with_capacity(4 + key.len() + value.len());
        bytes.extend_from_slice(&len.to_ne_bytes());
        bytes.extend_from_slice(key);
        bytes.extend_from_slice(value);
        Self {
            bytes: bytes.into_boxed_slice(),
            expires_at,
        }
    }

    fn end_of_key(&self) -> usize {
        4 + u32::from_ne_bytes(self.bytes[..4].try_into().unwrap()) as usize
    }

    fn key(&self) -> &[u8] {
        &self.bytes[4..self.end_of_key()]
    }

    fn entry(&self, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        self.expires_at
            .is_none_or(|at| now() < at)
            .then(|| EntryRef {
                value: &self.bytes[self.end_of_key()..],
                expires_at: self.expires_at,
            })
    }
}

#[derive(Default)]
struct Table {
    rows: HashTable<Row>,
}
impl Table {
    fn find(&self, hash: u64, key: &[u8]) -> Option<usize> {
        self.rows.find_bucket_index(hash, |row| row.key() == key)
    }

    fn entry(&self, bucket: usize, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        self.rows.get_bucket(bucket).unwrap().entry(now)
    }

    fn put(
        &mut self,
        hasher: &RandomState,
        hash: u64,
        bucket: Option<usize>,
        key: &[u8],
        value: &[u8],
        at: Option<Instant>,
    ) -> Option<Row> {
        if let Some(i) = bucket {
            let row = self.rows.get_bucket_mut(i).unwrap();
            let payload = &mut row.bytes[4 + key.len()..];
            if payload.len() == value.len() {
                payload.copy_from_slice(value);
                row.expires_at = at;
                return None;
            }
            return Some(std::mem::replace(row, Row::new(key, value, at)));
        }
        self.rows
            .insert_unique(hash, Row::new(key, value, at), |r| hasher.hash_one(r.key()));
        None
    }

    fn remove(&mut self, bucket: usize) -> Row {
        self.rows
            .get_bucket_entry(bucket)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0
    }
}
#[repr(align(128))]
struct Shard {
    table: RwLock<Table>,
    next: AtomicU64,
}

struct Routes {
    keys: Vec<(usize, u64)>,
    shards: Vec<usize>,
}

pub struct Memory {
    shards: Box<[Shard]>,
    hash: RandomState,
    origin: Instant,
    cursor: AtomicUsize,
}
impl Memory {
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
impl Engine for Memory {
    type Bytes = [u8];
    #[inline]
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        let h = self.hash.hash_one(key);
        let table = self.shards[self.shard_id(h)].table.read();
        let value = table
            .rows
            .find(h, |row| row.key() == key)
            .and_then(|row| row.entry(Instant::now))
            .map(|entry| entry.value);
        Ok(f(value))
    }
    fn put(&self, key: &[u8], val: &[u8], at: Option<Instant>) -> io::Result<()> {
        let h = self.hash.hash_one(key);
        let s = &self.shards[self.shard_id(h)];
        let retired = {
            let mut t = s.table.write();
            let i = t.find(h, key);
            let old = t.put(&self.hash, h, i, key, val, at);
            self.note(s, at);
            old
        };
        drop(retired);
        Ok(())
    }
    fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        let h = self.hash.hash_one(key);
        let s = &self.shards[self.shard_id(h)];
        let mut t = s.table.write();
        let i = t.find(h, key);
        let (change, out) = f(i.and_then(|i| t.entry(i, Instant::now)));
        let retired = match change {
            Change::Keep => None,
            Change::Delete => i.map(|i| t.remove(i)),
            Change::Put { value, expires_at } => {
                let old = t.put(&self.hash, h, i, key, &value, expires_at);
                self.note(s, expires_at);
                old
            }
        };
        drop(t);
        drop(retired);
        Ok(out)
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        self.update(key, |v| (Change::Delete, v.is_some()))
    }
    fn expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.expire_if(key, at, |_| true)
    }
    fn expire_if(
        &self,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        let hash = self.hash.hash_one(key);
        let shard = &self.shards[self.shard_id(hash)];
        let mut t = shard.table.write();
        let Some(i) = t.find(hash, key) else {
            return Ok(false);
        };
        let Some(old) = t.entry(i, Instant::now) else {
            return Ok(false);
        };
        if !accept(old.expires_at) {
            return Ok(false);
        }
        t.rows.get_bucket_mut(i).unwrap().expires_at = at;
        self.note(shard, at);
        Ok(true)
    }
    fn replace_many<'a>(
        &self,
        entries: impl Iterator<Item = (&'a [u8], &'a [u8])>,
    ) -> io::Result<()> {
        let entries: Vec<_> = entries.collect();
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
            let i = t.find(h, key);
            retired.extend(t.put(&self.hash, h, i, key, value, None));
        }
        drop(tables);
        drop(retired);
        Ok(())
    }
    fn remove_many(&self, keys: Vec<Vec<u8>>) -> io::Result<usize> {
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
                retired.push(t.remove(i));
            }
        }
        drop(tables);
        drop(retired);
        Ok(count)
    }
    fn read_many_dyn<R>(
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
                .find(h, key)
                .and_then(|i| t.entry(i, || *now.get_or_insert_with(Instant::now)))
                .map(|v| v.value);
        }
        Ok(read(&views[..keys.len()]))
    }
    fn sweep(&self) -> io::Result<()> {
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
            let rows = &mut t.rows;
            let mut next = NEVER;
            let expired: Vec<_> = rows
                .extract_if(|row| {
                    if let Some(end) = row.expires_at {
                        if end <= now {
                            return true;
                        }
                        next = next.min(self.tick(end));
                    }
                    false
                })
                .collect();
            s.next.store(next, Ordering::Release);
            drop(t);
            drop(expired);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
