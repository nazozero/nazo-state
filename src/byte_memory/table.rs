use super::{EntryRef, HashTable, Instant, RandomState};

// Small identifiers fit two machine words. Larger keys occupy a single allocation with the payload.
const SHORT_KEY: usize = 16;
// Inline width is local to a shard; larger values keep a separate owned buffer.
mod compact;
use compact::Compact;

trait Storage {
    fn new(key: &[u8], value: &[u8]) -> Self;
    fn key(&self) -> &[u8];
    fn value(&self) -> &[u8];
    fn value_mut(&mut self) -> &mut [u8];
}

struct Packed {
    bytes: Box<[u8]>,
}
// Store the value first so removal can transfer the allocation. Short keys need
// one trailing length byte. The escape stores the native length for other keys.
impl Packed {
    fn value_len(&self) -> usize {
        let n = self.bytes.len();
        let last = self.bytes[n - 1];
        if last < u8::MAX {
            n - 1 - usize::from(last)
        } else {
            let end = n - 1 - size_of::<usize>();
            end - usize::from_ne_bytes(self.bytes[end..n - 1].try_into().unwrap())
        }
    }
}
impl Storage for Packed {
    fn new(key: &[u8], value: &[u8]) -> Self {
        let extended = key.len() >= usize::from(u8::MAX);
        let suffix = if extended { 1 + size_of::<usize>() } else { 1 };
        let mut bytes = Vec::with_capacity(
            value
                .len()
                .checked_add(key.len())
                .and_then(|n| n.checked_add(suffix))
                .expect("byte row exceeds address space"),
        );
        bytes.extend_from_slice(value);
        bytes.extend_from_slice(key);
        if extended {
            bytes.extend_from_slice(&key.len().to_ne_bytes());
        }
        bytes.push(key.len().min(usize::from(u8::MAX)) as u8);
        Self {
            bytes: bytes.into_boxed_slice(),
        }
    }
    fn key(&self) -> &[u8] {
        let len = self.bytes.len();
        let tail = if self.bytes[len - 1] == u8::MAX {
            1 + size_of::<usize>()
        } else {
            1
        };
        &self.bytes[self.value_len()..len - tail]
    }
    fn value(&self) -> &[u8] {
        &self.bytes[..self.value_len()]
    }
    fn value_mut(&mut self) -> &mut [u8] {
        let len = self.value_len();
        &mut self.bytes[..len]
    }
}
struct Row<B> {
    body: B,
    expires_at: Option<Instant>,
}
impl<B: Storage> Row<B> {
    fn new(key: &[u8], value: &[u8], expires_at: Option<Instant>) -> Self {
        Self {
            body: B::new(key, value),
            expires_at,
        }
    }
    fn entry(&self, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        self.expires_at.is_none_or(|d| now() < d).then(|| EntryRef {
            value: self.body.value(),
            expires_at: self.expires_at,
        })
    }
}
struct Rows<B> {
    rows: HashTable<Row<B>>,
}
impl<B: Storage> Rows<B> {
    fn lookup(&self, h: u64, k: &[u8]) -> Option<&[u8]> {
        self.rows
            .find(h, |r| r.body.key() == k)
            .and_then(|r| r.entry(Instant::now))
            .map(|e| e.value)
    }
    fn find(&self, hash: u64, key: &[u8]) -> Option<usize> {
        self.rows
            .find_bucket_index(hash, |row| row.body.key() == key)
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
    ) -> Option<Row<B>> {
        if let Some(i) = bucket {
            let row = self.rows.get_bucket_mut(i).unwrap();
            let payload = row.body.value_mut();
            if payload.len() == value.len() {
                payload.copy_from_slice(value);
                row.expires_at = at;
                return None;
            }
            return Some(std::mem::replace(row, Row::new(key, value, at)));
        }
        self.rows
            .insert_unique(hash, Row::new(key, value, at), |r| {
                hasher.hash_one(r.body.key())
            });
        None
    }

    fn remove(&mut self, bucket: usize) -> Row<B> {
        self.rows
            .get_bucket_entry(bucket)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0
    }
}

impl<B> Default for Rows<B> {
    fn default() -> Self {
        Self {
            rows: HashTable::new(),
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Bucket {
    Short(usize),
    Heap(usize),
}
#[derive(Default)]
#[repr(align(64))]
pub(super) struct Table {
    short: Compact,
    heap: Rows<Packed>,
}
impl Table {
    pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<Bucket> {
        if k.len() <= SHORT_KEY {
            if self.short.is_empty() {
                self.heap.find(h, k).map(Bucket::Heap)
            } else {
                self.short
                    .find(h, k)
                    .map(Bucket::Short)
                    .or_else(|| self.heap.find(h, k).map(Bucket::Heap))
            }
        } else {
            self.heap.find(h, k).map(Bucket::Heap)
        }
    }
    pub(super) fn entry(
        &self,
        b: Bucket,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        match b {
            Bucket::Short(i) => self.short.entry(i, now),
            Bucket::Heap(i) => self.heap.entry(i, now),
        }
    }
    pub(super) fn read(&self, h: u64, k: &[u8]) -> Option<&[u8]> {
        if k.len() > SHORT_KEY {
            return self.heap.lookup(h, k);
        }
        if self.heap.rows.is_empty() {
            return self.short.lookup(h, k);
        }
        if self.short.is_empty() {
            return self.heap.lookup(h, k);
        }
        self.short.lookup(h, k).or_else(|| self.heap.lookup(h, k))
    }
    pub(super) fn upsert(
        &mut self,
        hasher: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<Box<[u8]>> {
        if k.len() <= SHORT_KEY && self.short.fits(k, v) {
            if self.short.overwrite(h, k, v, at) {
                return None;
            }
            let old = self.heap.find(h, k).map(Bucket::Heap);
            return self.put(hasher, h, old, k, v, at);
        }
        let old = self.find(h, k);
        self.put(hasher, h, old, k, v, at)
    }
    pub(super) fn put(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<Box<[u8]>> {
        // Insert into the destination before retiring the old row. Both tables share this shard lock.
        let short = k.len() <= SHORT_KEY
            && !matches!(b, Some(Bucket::Heap(_)))
            && self.short.admit(hash, k, v, b.is_none());
        match (short, b) {
            (true, Some(Bucket::Short(i))) => {
                self.short.put(hash, h, Some(i), k, v, at);
                None
            }
            (false, Some(Bucket::Heap(i))) => self
                .heap
                .put(hash, h, Some(i), k, v, at)
                .map(|row| row.body.bytes),
            (true, old) => {
                self.short.put(hash, h, None, k, v, at);
                old.and_then(|b| self.remove(b))
            }
            (false, old) => {
                self.heap.put(hash, h, None, k, v, at);
                old.and_then(|b| self.remove(b))
            }
        }
    }
    pub(super) fn remove(&mut self, b: Bucket) -> Option<Box<[u8]>> {
        match b {
            Bucket::Short(i) => {
                self.short.remove(i);
                None
            }
            Bucket::Heap(i) => Some(self.heap.remove(i).body.bytes),
        }
    }
    pub(super) fn take(&mut self, h: u64, key: &[u8]) -> (Option<Vec<u8>>, Option<Box<[u8]>>) {
        match self.find(h, key) {
            None => (None, None),
            Some(Bucket::Short(i)) => {
                let value = self.short.entry(i, Instant::now).map(|e| e.value.to_vec());
                self.short.remove(i);
                (value, None)
            }
            Some(Bucket::Heap(i)) => {
                let row = self.heap.remove(i);
                if row.expires_at.is_some_and(|at| Instant::now() >= at) {
                    return (None, Some(row.body.bytes));
                }
                let len = row.body.value_len();
                let mut value = row.body.bytes.into_vec();
                value.truncate(len);
                (Some(value), None)
            }
        }
    }
    pub(super) fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        key: &[u8],
        at: Option<Instant>,
        accept: F,
    ) -> bool {
        let accept = if key.len() <= SHORT_KEY && !self.short.is_empty() {
            match self.short.expire_if(h, key, at, accept) {
                Ok(changed) => return changed,
                Err(accept) => accept,
            }
        } else {
            accept
        };
        let Some(row) = self.heap.rows.find_mut(h, |row| row.body.key() == key) else {
            return false;
        };
        if row.expires_at.is_some_and(|d| Instant::now() >= d) || !accept(row.expires_at) {
            return false;
        }
        row.expires_at = at;
        true
    }
}

impl<B: Storage> Rows<B> {
    fn sweep(&mut self, now: Instant, note: &mut impl FnMut(Instant), retire: impl FnMut(Row<B>)) {
        self.rows
            .extract_if(|row| {
                if let Some(at) = row.expires_at {
                    if at <= now {
                        return true;
                    }
                    note(at);
                }
                false
            })
            .for_each(retire)
    }
}
impl Table {
    pub(super) fn reap(&mut self, now: Instant, mut note: impl FnMut(Instant)) -> Vec<Box<[u8]>> {
        let mut expired = Vec::new();
        self.short.sweep(now, &mut note);
        self.heap
            .sweep(now, &mut note, |row| expired.push(row.body.bytes));
        expired
    }
}
