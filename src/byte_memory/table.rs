use super::{EntryRef, HashTable, Instant, RandomState};

// Small identifiers fit two machine words. Larger keys occupy a single allocation with the payload.
const SHORT_KEY: usize = 16;
// Inline width is local to a shard; larger values keep a separate owned buffer.
mod compact;
use compact::Compact;

#[inline]
fn key_eq(a: &[u8], b: &[u8]) -> bool {
    match (
        <&[u8; SHORT_KEY]>::try_from(a),
        <&[u8; SHORT_KEY]>::try_from(b),
    ) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}
trait Storage {
    fn new(key: &[u8], value: &[u8]) -> Self;
    fn key(&self) -> &[u8];
    fn value(&self) -> &[u8];
    fn value_mut(&mut self) -> &mut [u8];
}

struct Packed {
    bytes: Box<[u8]>,
    value_len: usize,
}
impl Storage for Packed {
    fn new(key: &[u8], value: &[u8]) -> Self {
        let mut data = Vec::with_capacity(
            value
                .len()
                .checked_add(key.len())
                .expect("byte row exceeds address space"),
        );
        data.extend_from_slice(value);
        data.extend_from_slice(key);
        Self {
            bytes: data.into_boxed_slice(),
            value_len: value.len(),
        }
    }
    fn key(&self) -> &[u8] {
        &self.bytes[self.value_len..]
    }
    fn value(&self) -> &[u8] {
        &self.bytes[..self.value_len]
    }
    fn value_mut(&mut self) -> &mut [u8] {
        &mut self.bytes[..self.value_len]
    }
}
struct Heap {
    spare: u16,
    key_len: u8,
    key: [u8; SHORT_KEY],
    data: Box<[u8]>,
}
impl Storage for Heap {
    fn new(key: &[u8], value: &[u8]) -> Self {
        Self::owned(key, value.into())
    }
    fn key(&self) -> &[u8] {
        &self.key[..self.key_len as usize]
    }
    fn value(&self) -> &[u8] {
        &self.data[..self.data.len() - usize::from(self.spare)]
    }
    fn value_mut(&mut self) -> &mut [u8] {
        let len = self.data.len() - usize::from(self.spare);
        &mut self.data[..len]
    }
}
impl Heap {
    fn owned(key: &[u8], data: Box<[u8]>) -> Self {
        let mut stored = [0; SHORT_KEY];
        stored[..key.len()].copy_from_slice(key);
        Self {
            key_len: key.len() as u8,
            spare: 0,
            key: stored,
            data,
        }
    }
    fn exchange(&mut self, value: Box<[u8]>) -> Vec<u8> {
        let len = self.value().len();
        let mut old = std::mem::replace(&mut self.data, value).into_vec();
        self.spare = 0;
        old.truncate(len);
        old
    }
    fn replace_value(&mut self, value: &[u8]) -> Option<Box<[u8]>> {
        let capacity = self.data.len();
        let len = value.len();
        let slack = (len / 4).min(4096);
        if len <= capacity && capacity - len <= slack {
            self.data[..len].copy_from_slice(value);
            self.spare = (capacity - len) as u16;
            return None;
        }
        let extra = if len > capacity && len - capacity <= slack {
            slack.min(usize::MAX - len)
        } else {
            0
        };
        let mut next = Vec::with_capacity(len + extra);
        next.extend_from_slice(value);
        next.resize(len + extra, 0);
        self.spare = extra as u16;
        Some(std::mem::replace(&mut self.data, next.into_boxed_slice()))
    }
}
impl Rows<Heap> {
    fn set_heap(
        &mut self,
        hasher: &RandomState,
        h: u64,
        i: Option<usize>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<Box<[u8]>> {
        if let Some(i) = i {
            let row = self.rows.get_bucket_mut(i).unwrap();
            row.expires_at = at;
            row.body.replace_value(v)
        } else {
            self.rows
                .insert_unique(h, Row::new(k, v, at), |r| hasher.hash_one(r.body.key()));
            None
        }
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
    fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        key: &[u8],
        at: Option<Instant>,
        accept: F,
    ) -> bool {
        let Some(row) = self.rows.find_mut(h, |row| row.body.key() == key) else {
            return false;
        };
        if row.expires_at.is_some_and(|d| Instant::now() >= d) || !accept(row.expires_at) {
            return false;
        }
        row.expires_at = at;
        true
    }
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
    Long(usize),
}
#[derive(Default)]
#[repr(align(64))]
pub(super) struct Table {
    short: Compact,
    heap: Rows<Heap>,
    long: Rows<Packed>,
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
            self.long.find(h, k).map(Bucket::Long)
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
            Bucket::Long(i) => self.long.entry(i, now),
        }
    }
    pub(super) fn contains(&self, h: u64, k: &[u8], permanent: bool) -> bool {
        if k.len() > SHORT_KEY {
            return self.long.lookup(h, k).is_some();
        }
        if self.heap.rows.is_empty() {
            return self.short.contains(h, k, permanent);
        }
        (!self.short.is_empty() && self.short.contains(h, k, permanent))
            || self.heap.lookup(h, k).is_some()
    }
    pub(super) fn replace_if_present(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
    ) -> (bool, Option<Box<[u8]>>) {
        let i = if k.len() <= SHORT_KEY && self.short.fits(k, v) {
            if let Some(changed) = self.short.replace_if_present(h, k, v) {
                return (changed, None);
            }
            self.heap.find(h, k).map(Bucket::Heap)
        } else {
            self.find(h, k)
        };
        let Some(i) = i else { return (false, None) };
        if self.entry(i, Instant::now).is_none() {
            return (false, None);
        }
        (true, self.put(hash, h, Some(i), k, v, None))
    }
    pub(super) fn needs_heap(k: &[u8], len: usize) -> bool {
        k.len() <= SHORT_KEY && len > compact::MAX_VALUE
    }

    // The caller already holds the shard write guard. Install the new allocation
    // before retiring a possible compact row; both representations use this lock.
    fn install_heap(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: Box<[u8]>,
        at: Option<Instant>,
    ) {
        self.heap.rows.insert_unique(
            h,
            Row {
                body: Heap::owned(k, v),
                expires_at: at,
            },
            |row| hash.hash_one(row.body.key()),
        );
    }
    pub(super) fn exchange_heap(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: Box<[u8]>,
    ) -> (Option<Vec<u8>>, bool) {
        if let Some(row) = self.heap.rows.find_mut(h, |r| key_eq(r.body.key(), k)) {
            let live = row.expires_at.take().is_none_or(|at| Instant::now() < at);
            return (Some(row.body.exchange(v)), live);
        }
        let old = self.short.find(h, k);
        self.install_heap(hash, h, k, v, None);
        (old.and_then(|i| self.short.take(i)), true)
    }
    pub(super) fn put_owned(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) -> Option<Box<[u8]>> {
        if !Self::needs_heap(k, v.len()) {
            return self.put(hash, h, b, k, &v, at);
        }
        let v = v.into_boxed_slice();
        if let Some(Bucket::Heap(i)) = b {
            let row = self.heap.rows.get_bucket_mut(i).unwrap();
            row.expires_at = at;
            row.body.spare = 0;
            return Some(std::mem::replace(&mut row.body.data, v));
        }
        self.install_heap(hash, h, k, v, at);
        b.and_then(|pos| self.remove(pos))
    }
    pub(super) fn exchange(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
    ) -> Option<Vec<u8>> {
        let pos = if k.len() <= SHORT_KEY && self.short.fits(k, v) {
            if let Some(old) = self.short.exchange(h, k, v) {
                return old;
            }
            self.heap.find(h, k).map(Bucket::Heap)
        } else {
            self.find(h, k)
        };
        match pos {
            Some(Bucket::Heap(i)) => {
                let row = self.heap.rows.get_bucket_mut(i).unwrap();
                let live = row.expires_at.take().is_none_or(|at| Instant::now() < at);
                live.then_some(row.body.exchange(v.into()))
            }
            Some(Bucket::Long(i)) => {
                let row = self.long.rows.get_bucket_mut(i).unwrap();
                let live = row.expires_at.take().is_none_or(|at| Instant::now() < at);
                let old = std::mem::replace(&mut row.body, Packed::new(k, v));
                live.then(|| {
                    let mut bytes = old.bytes.into_vec();
                    bytes.truncate(old.value_len);
                    bytes
                })
            }
            Some(Bucket::Short(i)) => {
                self.heap.put(hash, h, None, k, v, None);
                self.short.take(i)
            }
            None => {
                self.put(hash, h, None, k, v, None);
                None
            }
        }
    }
    pub(super) fn read(&self, h: u64, k: &[u8]) -> Option<&[u8]> {
        if k.len() > SHORT_KEY {
            return self.long.lookup(h, k);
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
        if k.len() > SHORT_KEY {
            let idx = match b {
                Some(Bucket::Long(i)) => Some(i),
                None => None,
                _ => unreachable!(),
            };
            return self.long.put(hash, h, idx, k, v, at).map(|r| r.body.bytes);
        }
        // Insert into the destination before retiring the old row. Both tables share this shard lock.
        // A new, out-of-line value with an expiry can keep its timestamp in
        // the existing heap row instead of allocating an indirect deadline.
        let direct_expiry =
            at.is_some() && b.is_none() && v.len() > compact::INLINE_CAPACITY - k.len();
        let short = !direct_expiry
            && !matches!(b, Some(Bucket::Heap(_)))
            && self.short.admit(hash, k, v, b.is_none());
        match (short, b) {
            (true, Some(Bucket::Short(i))) => {
                self.short.put(hash, h, Some(i), k, v, at);
                None
            }
            (false, Some(Bucket::Heap(i))) => self.heap.set_heap(hash, h, Some(i), k, v, at),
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
            Bucket::Heap(i) => Some(self.heap.remove(i).body.data),
            Bucket::Long(i) => Some(self.long.remove(i).body.bytes),
        }
    }
    pub(super) fn take(&mut self, h: u64, key: &[u8]) -> (Option<Vec<u8>>, Option<Box<[u8]>>) {
        let Some(bucket) = self.find(h, key) else {
            return (None, None);
        };
        let (bytes, len) = match bucket {
            Bucket::Short(i) => {
                let out = self.short.take(i);
                return (out, None);
            }
            Bucket::Heap(i) => {
                let stored = self.heap.remove(i);
                let row = stored.body;
                if stored.expires_at.is_some_and(|d| Instant::now() >= d) {
                    return (None, Some(row.data));
                }
                let len = row.value().len();
                (row.data, len)
            }
            Bucket::Long(i) => {
                let stored = self.long.remove(i);
                let row = stored.body;
                if stored.expires_at.is_some_and(|d| Instant::now() >= d) {
                    return (None, Some(row.bytes));
                }
                if row.value_len < key.len() {
                    return (Some(row.value().to_vec()), Some(row.bytes));
                }
                (row.bytes, row.value_len)
            }
        };
        let mut value = bytes.into_vec();
        value.truncate(len);
        (Some(value), None)
    }
    pub(super) fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        key: &[u8],
        at: Option<Instant>,
        accept: F,
    ) -> bool {
        if key.len() > SHORT_KEY {
            return self.long.expire_if(h, key, at, accept);
        }
        let accept = if !self.short.is_empty() {
            match self.short.expire_if(h, key, at, accept) {
                Ok(changed) => return changed,
                Err(f) => f,
            }
        } else {
            accept
        };
        self.heap.expire_if(h, key, at, accept)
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
            .sweep(now, &mut note, |row| expired.push(row.body.data));
        self.long
            .sweep(now, &mut note, |row| expired.push(row.body.bytes));
        expired
    }
}
