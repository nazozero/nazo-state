mod batch;
pub use batch::{MAX_WRITE_KEYS, TooManyWriteKeys};

use ahash::RandomState;
use hashbrown::HashTable;
use parking_lot::{RwLock, RwLockWriteGuard};
use std::borrow::Borrow;
use std::convert::Infallible;
use std::fmt;
use std::hash::{BuildHasher, Hash};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

/// An immutable entry observed by an update or transaction.
pub struct EntryRef<'a, V: ?Sized> {
    pub value: &'a V,
    pub expires_at: Option<Instant>,
}
impl<V: ?Sized> Copy for EntryRef<'_, V> {}
impl<V: ?Sized> Clone for EntryRef<'_, V> {
    fn clone(&self) -> Self {
        *self
    }
}

/// A staged change. Constructing a change does not mutate the store.
#[derive(Debug)]
pub enum Change<V> {
    Keep,
    Put {
        value: V,
        expires_at: Option<Instant>,
    },
    Delete,
}
impl<V> Change<V> {
    /// Replace the value and remove any previous expiration.
    pub fn set(value: V) -> Self {
        Self::Put {
            value,
            expires_at: None,
        }
    }
    /// Replace the value with an exclusive monotonic deadline.
    pub fn until(value: V, deadline: Instant) -> Self {
        Self::Put {
            value,
            expires_at: Some(deadline),
        }
    }
}

/// Maximum number of input positions in one dynamic atomic read, including repeats.
pub const MAX_READ_KEYS: usize = 64;

/// The submitted slice exceeds [`MAX_READ_KEYS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyKeys;
impl fmt::Display for TooManyKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "atomic read accepts at most {MAX_READ_KEYS} keys")
    }
}
impl std::error::Error for TooManyKeys {}

/// A transaction declared the same logical key more than once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuplicateKey;
impl fmt::Display for DuplicateKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("transaction keys must be distinct")
    }
}
impl std::error::Error for DuplicateKey {}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SweepStats {
    /// Number of shard positions visited, including shards not yet due.
    pub shards: usize,
    /// Number of table entries examined in due shards.
    pub examined: usize,
    pub removed: usize,
}

/// Default number of in-memory lock domains. Chosen once when opening a store.
/// Explicit shard counts and the on-disk sharded-byte layout are independent.
pub fn default_shard_count() -> usize {
    if std::thread::available_parallelism().is_ok_and(|cpus| cpus.get() == 1) {
        8
    } else {
        256
    }
}

pub(crate) struct Record<K, V> {
    pub(crate) hash: u64,
    pub(crate) key: K,
    pub(crate) value: V,
    pub(crate) expires_at: Option<Instant>,
}
impl<K, V> Record<K, V> {
    #[inline]
    pub(crate) fn live(&self) -> bool {
        self.expires_at
            .is_none_or(|deadline| Instant::now() < deadline)
    }
    #[inline]
    fn at(&self, now: Instant) -> Option<EntryRef<'_, V>> {
        self.expires_at
            .is_none_or(|deadline| now < deadline)
            .then_some(EntryRef {
                value: &self.value,
                expires_at: self.expires_at,
            })
    }
}

pub(crate) struct Table<K, V> {
    pub(crate) entries: HashTable<Record<K, V>>,
}

impl<K, V> Table<K, V> {
    #[inline]
    fn snapshot_value<Q>(&self, hash: u64, key: &Q, now: &mut Option<Instant>) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        self.entries
            .find(hash, |e| e.key.borrow() == key)
            .filter(|e| {
                e.expires_at
                    .is_none_or(|deadline| *now.get_or_insert_with(Instant::now) < deadline)
            })
            .map(|e| &e.value)
    }
}

// Infinity is distinct from the largest finite lower bound. Deadlines before
// the origin and beyond the encoding range conservatively become due early.
const NO_EXPIRY: u64 = u64::MAX;

#[inline]
fn expiry_tick(origin: Instant, instant: Instant) -> u64 {
    instant
        .checked_duration_since(origin)
        .unwrap_or_default()
        .as_nanos()
        .min(u128::from(NO_EXPIRY - 1)) as u64
}

#[repr(align(128))]
pub(crate) struct Shard<K, V>(pub(crate) RwLock<Table<K, V>>, AtomicU64);

impl<K, V> Shard<K, V> {
    // Called only while this shard's write guard is held. There is no competing
    // publisher, so lowering the bound needs no atomic read-modify-write.
    #[inline]
    fn note_expiry(&self, origin: Instant, deadline: Option<Instant>) {
        if let Some(deadline) = deadline {
            let tick = expiry_tick(origin, deadline);
            if tick < self.1.load(Ordering::Relaxed) {
                self.1.store(tick, Ordering::Release);
            }
        }
    }
}

/// A store-bound, prehashed query for a key that will be read repeatedly.
///
/// This caches neither the value nor its location inside the table. Every call
/// observes the current value and deadline under the shard lock. The query's
/// `Hash`/`Eq` identity must remain stable while the handle exists, including
/// through interior mutability. Creating the handle costs one normal key hash.
pub struct PreparedRead<'a, K, V, Q: ?Sized> {
    shard: &'a RwLock<Table<K, V>>,
    query: &'a Q,
    hash: u64,
}
impl<K, V, Q: ?Sized> Copy for PreparedRead<'_, K, V, Q> {}
impl<K, V, Q: ?Sized> Clone for PreparedRead<'_, K, V, Q> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K, V, Q: Eq + ?Sized> PreparedRead<'_, K, V, Q>
where
    K: Borrow<Q>,
{
    /// Read the current value, without rehashing or retaining a lock between calls.
    /// The callback runs under the shard read lock and must not re-enter the
    /// originating store.
    #[inline]
    pub fn read<R>(&self, read: impl FnOnce(Option<&V>) -> R) -> R {
        let table = self.shard.read();
        let entry = table
            .entries
            .find(self.hash, |e| e.key.borrow() == self.query);
        read(entry.filter(|e| e.live()).map(|e| &e.value))
    }
}

/// A typed state store. Its default table hash uses per-instance aHash keys.
/// Hash outputs are process-local and must not serve as persistent identifiers.
///
/// Callbacks must not re-enter this store. They run under the affected shard locks.
/// `Hash`, `Eq`, and destructors must not panic or re-enter the store.
pub struct Store<K, V, S = RandomState> {
    pub(crate) shards: Box<[Shard<K, V>]>,
    hash_builder: S,
    sweep_cursor: AtomicUsize,
    expiry_origin: Instant,
}

impl<K: Eq + Hash, V> Store<K, V> {
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self::with_hasher_and_shards(capacity, default_shard_count(), RandomState::new())
    }

    /// `shards` must be a power of two in `1..=65536`.
    pub fn with_shards(capacity: usize, shards: usize) -> Self {
        Self::with_hasher_and_shards(capacity, shards, RandomState::new())
    }
}
impl<K: Eq + Hash, V> Default for Store<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash, V, S: BuildHasher> Store<K, V, S> {
    /// Use a custom hasher only when its collision-resistance matches the key trust model.
    pub fn with_hasher_and_shards(capacity: usize, shards: usize, hash_builder: S) -> Self {
        assert!(
            shards.is_power_of_two() && shards <= 65536,
            "shards must be a power of two in 1..=65536"
        );
        let per_shard = capacity.div_ceil(shards);
        Self {
            shards: (0..shards)
                .map(|_| {
                    Shard(
                        RwLock::new(Table {
                            entries: HashTable::with_capacity(per_shard),
                        }),
                        AtomicU64::new(NO_EXPIRY),
                    )
                })
                .collect(),
            hash_builder,
            sweep_cursor: AtomicUsize::new(0),
            expiry_origin: Instant::now(),
        }
    }

    #[inline]
    fn shard_for(&self, hash: u64) -> usize {
        // HashTable uses the low bits for bucket selection and the highest seven
        // for SIMD tags. Keep shard selection out of both regions.
        ((hash >> 32) as usize) & (self.shards.len() - 1)
    }

    /// Borrow a live value. The closure's result cannot borrow from the value.
    ///
    /// ```compile_fail
    /// use nazo_state::Store;
    /// let store = Store::new();
    /// store.insert(1, vec![7u8]);
    /// let escaped = store.read(&1, |value| value.unwrap());
    /// println!("{}", escaped[0]);
    /// ```
    #[inline]
    pub fn read<Q, R>(&self, key: &Q, read: impl FnOnce(Option<&V>) -> R) -> R
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.prepare_read(key).read(read)
    }

    /// Remaining lifetime at one instant under shared protection.
    /// Missing or expired keys return `None`; permanent keys return `Some(None)`.
    pub fn ttl<Q>(&self, key: &Q) -> Option<Option<std::time::Duration>>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let query = self.prepare_read(key);
        let table = query.shard.read();
        let record = table.entries.find(query.hash, |e| e.key.borrow() == key)?;
        match record.expires_at {
            None => Some(None),
            Some(deadline) => deadline
                .checked_duration_since(Instant::now())
                .filter(|remaining| !remaining.is_zero())
                .map(Some),
        }
    }

    /// Borrow one atomic snapshot in input order. Missing and expired positions
    /// yield `None`. Repeated keys retain their positions. An empty input calls
    /// the closure with an empty slice. Over-limit input never calls the closure.
    /// The callback holds shared locks on the touched shards and must not re-enter.
    ///
    /// ```compile_fail
    /// use nazo_state::Store;
    /// let db = Store::<String, String>::new();
    /// let escaped = db.read_many_dyn(&["key"], |values| values[0]).unwrap();
    /// println!("{escaped:?}");
    /// ```
    pub fn read_many_dyn<Q, R>(
        &self,
        keys: &[&Q],
        read: impl FnOnce(&[Option<&V>]) -> R,
    ) -> Result<R, TooManyKeys>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        if keys.len() > MAX_READ_KEYS {
            return Err(TooManyKeys);
        }
        let first = match *keys {
            [] => return Ok(read(&[])),
            [a] => return Ok(self.read(a, |v| read(&[v]))),
            [a, b] => {
                if a == b {
                    return Ok(self.read(a, |v| read(&[v, v])));
                }
                let ha = self.hash_builder.hash_one(a);
                let hb = self.hash_builder.hash_one(b);
                let ia = self.shard_for(ha);
                let ib = self.shard_for(hb);
                let low = self.shards[ia.min(ib)].0.read();
                let high = (ia != ib).then(|| self.shards[ia.max(ib)].0.read());
                let upper = high.as_deref().unwrap_or(&low);
                let (ta, tb) = if ia <= ib {
                    (&*low, upper)
                } else {
                    (upper, &*low)
                };
                let mut now = None;
                return Ok(read(&[
                    ta.snapshot_value(ha, a, &mut now),
                    tb.snapshot_value(hb, b, &mut now),
                ]));
            }
            [first, ..] => first,
        };
        let mut unique = [first; MAX_READ_KEYS];
        let mut positions = [0u8; MAX_READ_KEYS];
        let mut n = 1;
        for (i, &key) in keys.iter().enumerate().skip(1) {
            let position = unique[..n]
                .iter()
                .position(|&seen| key == seen)
                .unwrap_or_else(|| {
                    unique[n] = key;
                    n += 1;
                    n - 1
                });
            positions[i] = position as u8;
        }
        if n == 1 {
            return Ok(self.read(first, |value| read(&[value; MAX_READ_KEYS][..keys.len()])));
        }
        let mut hashes = [0; MAX_READ_KEYS];
        // High bits order shards globally. The low byte identifies a distinct
        // query. At most 65,536 shards and 64 queries fit in a u32.
        let mut routes = [0u32; MAX_READ_KEYS];
        let routes = &mut routes[..n];
        for (i, &key) in unique[..n].iter().enumerate() {
            hashes[i] = self.hash_builder.hash_one(key);
            routes[i] = ((self.shard_for(hashes[i]) as u32) << 8) | i as u32;
        }
        routes.sort_unstable();
        let groups = || routes.chunk_by(|a, b| a >> 8 == b >> 8);
        let mut guards = [const { None }; MAX_READ_KEYS];
        for (slot, group) in guards.iter_mut().zip(groups()) {
            *slot = Some(self.shards[(group[0] >> 8) as usize].0.read());
        }
        let mut values = [None; MAX_READ_KEYS];
        let mut now = None;
        for (slot, group) in guards.iter().zip(groups()) {
            let table = slot.as_ref().unwrap();
            for &route in group {
                let i = (route & 0xff) as usize;
                values[i] = table.snapshot_value(hashes[i], unique[i], &mut now);
            }
        }
        // The first appearance of each logical key is in increasing index order,
        // so positions[i] <= i. Backward expansion cannot clobber a future source.
        if n != keys.len() {
            for i in (1..keys.len()).rev() {
                values[i] = values[usize::from(positions[i])];
            }
        }
        Ok(read(&values[..keys.len()]))
    }

    /// Hash and route a stable query once for repeated reads from this store.
    /// The handle borrows the query and this store; it cannot target another store.
    #[inline]
    pub fn prepare_read<'a, Q>(&'a self, key: &'a Q) -> PreparedRead<'a, K, V, Q>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let hash = self.hash_builder.hash_one(key);
        PreparedRead {
            shard: &self.shards[self.shard_for(hash)].0,
            query: key,
            hash,
        }
    }

    /// Insert without expiration, returning the previous live value.
    #[inline]
    pub fn insert(&self, key: K, value: V) -> Option<V> {
        self.mutate(
            key,
            || Ok(()),
            |_| (Change::set(value), ()),
            |_, _| Ok::<_, Infallible>(()),
        )
        .unwrap()
        .1
    }

    /// Insert with an exclusive monotonic deadline.
    #[inline]
    pub fn insert_until(&self, key: K, value: V, deadline: Instant) -> Option<V> {
        self.mutate(
            key,
            || Ok(()),
            |_| (Change::until(value, deadline), ()),
            |_, _| Ok::<_, Infallible>(()),
        )
        .unwrap()
        .1
    }

    /// Change the deadline of a currently live entry without replacing its value.
    ///
    /// `None` cancels expiration. A deadline at or before the current time makes
    /// the entry immediately invisible. Returns false for absent or expired
    /// entries; an expired resident is never revived. The existing value is
    /// neither cloned nor moved, and no timer record is allocated.
    pub fn set_expiration<Q>(&self, key: &Q, expires_at: Option<Instant>) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.set_expiration_if(key, expires_at, |_| true)
    }

    /// Change a live entry's deadline if its current deadline satisfies the predicate.
    /// The predicate runs under the shard write lock. A false result or a panic
    /// leaves the entry unchanged. The value is neither copied nor moved.
    pub fn set_expiration_if<Q>(
        &self,
        key: &Q,
        expires_at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.change_expiration(key, expires_at, accept, |_, _, _| Ok::<_, Infallible>(()))
            .unwrap()
    }

    /// Observe the live native value and choose its deadline under one write guard.
    /// The callback runs once, including for missing or expired keys. In that
    /// case its result is returned and no entry is created. An error or panic
    /// leaves the deadline unchanged. The callback must not re-enter this store.
    ///
    /// As with [`Self::set_expiration`], an elapsed deadline hides the entry
    /// immediately. Its native owner remains resident until ordinary reclamation.
    pub fn try_update_expiration<Q, R, E>(
        &self,
        key: &Q,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> Result<(Option<Instant>, R), E>,
    ) -> Result<R, E>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let hash = self.hash_builder.hash_one(key);
        let shard = &self.shards[self.shard_for(hash)];
        let mut table = shard.0.write();
        let Some(record) = table
            .entries
            .find_mut(hash, |e| e.key.borrow() == key)
            .filter(|e| e.live())
        else {
            return update(None).map(|(_, result)| result);
        };
        let (expires_at, result) = update(Some(EntryRef {
            value: &record.value,
            expires_at: record.expires_at,
        }))?;
        shard.note_expiry(self.expiry_origin, expires_at);
        record.expires_at = expires_at;
        Ok(result)
    }

    pub(crate) fn change_expiration<Q, E>(
        &self,
        key: &Q,
        expires_at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
        before_publish: impl FnOnce(&K, &V, Option<Instant>) -> Result<(), E>,
    ) -> Result<bool, E>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let hash = self.hash_builder.hash_one(key);
        let shard = &self.shards[self.shard_for(hash)];
        let mut table = shard.0.write();
        let Some(entry) = table.entries.find_mut(hash, |e| e.key.borrow() == key) else {
            return Ok(false);
        };
        if !entry.live() || !accept(entry.expires_at) {
            return Ok(false);
        }
        before_publish(&entry.key, &entry.value, expires_at)?;
        shard.note_expiry(self.expiry_origin, expires_at);
        entry.expires_at = expires_at;
        Ok(true)
    }

    /// Invoke the callback exactly once and atomically publish its change.
    /// A callback panic applies no staged change. Interior mutability and external
    /// aliases are outside this guarantee; logical writes must use the store API.
    #[inline]
    pub fn update<R>(
        &self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> R {
        self.mutate(key, || Ok(()), update, |_, _| Ok::<_, Infallible>(()))
            .unwrap()
            .0
    }

    /// Atomically insert if the key is absent or expired.
    #[inline]
    pub fn insert_if_absent(&self, key: K, value: V, expires_at: Option<Instant>) -> bool {
        // Return an unaccepted value through R so it is dropped after unlock.
        self.update(key, |entry| {
            if entry.is_some() {
                (Change::Keep, Some(value))
            } else {
                (Change::Put { value, expires_at }, None)
            }
        })
        .is_none()
    }

    /// Atomically take the live value. Exactly one competing remover can obtain it.
    #[inline]
    pub fn remove<Q>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let hash = self.hash_builder.hash_one(key);
        let mut table = self.shards[self.shard_for(hash)].0.write();
        let removed = table
            .entries
            .find_entry(hash, |e| e.key.borrow() == key)
            .ok()
            .map(|e| e.remove().0);
        let live = removed.as_ref().is_some_and(Record::live);
        drop(table);
        removed.and_then(|e| live.then_some(e.value))
    }

    #[inline]
    pub(crate) fn mutate<R, E>(
        &self,
        key: K,
        admit: impl FnOnce() -> Result<(), E>,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
        before_publish: impl FnOnce(&K, &Change<V>) -> Result<(), E>,
    ) -> Result<(R, Option<V>), E> {
        let hash = self.hash_builder.hash_one(&key);
        let shard = &self.shards[self.shard_for(hash)];
        self.mutate_locked(key, hash, shard.0.write(), admit, update, before_publish)
    }

    #[inline]
    pub(crate) fn mutate_locked<R, E>(
        &self,
        key: K,
        hash: u64,
        table: RwLockWriteGuard<'_, Table<K, V>>,
        admit: impl FnOnce() -> Result<(), E>,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
        before_publish: impl FnOnce(&K, &Change<V>) -> Result<(), E>,
    ) -> Result<(R, Option<V>), E> {
        let shard = &self.shards[self.shard_for(hash)];
        // Before any user-produced staged value or result is dropped, release
        // the table guard, including on early return or unwinding.
        let (change, result);
        let mut table = table;
        let index = table.entries.find_bucket_index(hash, |e| e.key == key);
        let current = index.map(|i| table.entries.get_bucket(i).unwrap());
        let live = current.is_some_and(Record::live);
        admit()?;
        (change, result) = update(current.filter(|_| live).map(|e| EntryRef {
            value: &e.value,
            expires_at: e.expires_at,
        }));
        if matches!(change, Change::Keep) {
            return Ok((result, None));
        }
        before_publish(&key, &change)?;
        let mut retired_key = None;
        let previous = match change {
            Change::Keep => unreachable!(),
            Change::Put { value, expires_at } => {
                shard.note_expiry(self.expiry_origin, expires_at);
                if let Some(index) = index {
                    let entry = table.entries.get_bucket_mut(index).unwrap();
                    entry.expires_at = expires_at;
                    Some(std::mem::replace(&mut entry.value, value))
                } else {
                    table.entries.insert_unique(
                        hash,
                        Record {
                            hash,
                            key,
                            value,
                            expires_at,
                        },
                        |e| e.hash,
                    );
                    drop(table);
                    return Ok((result, None));
                }
            }
            Change::Delete => index.map(|i| {
                let (removed, _) = table.entries.get_bucket_entry(i).ok().unwrap().remove();
                retired_key = Some(removed.key);
                removed.value
            }),
        };
        drop(table);
        drop(retired_key);
        if live {
            Ok((result, previous))
        } else {
            drop(previous);
            Ok((result, None))
        }
    }

    /// Atomically read and change a fixed set of distinct keys.
    ///
    /// `Change::Keep` can abort any or all staged writes. A callback panic applies
    /// none of the staged changes; interior mutability is outside this guarantee.
    /// Keys are locked in a global shard order; unrelated shards remain available.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [K; N],
        update: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
    ) -> Result<R, DuplicateKey> {
        match self.transact(keys, || Ok(()), update, |_, _| Ok::<_, Infallible>(())) {
            Ok(r) => Ok(r),
            Err(TxError::Duplicate) => Err(DuplicateKey),
            Err(TxError::Commit(e)) => match e {},
        }
    }

    pub(crate) fn transact<const N: usize, R, E>(
        &self,
        keys: [K; N],
        admit: impl FnOnce() -> Result<(), E>,
        update: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
        before_publish: impl FnOnce(&[K; N], &[Change<V>; N]) -> Result<(), E>,
    ) -> Result<R, TxError<E>> {
        let (mut changes, result);
        let hashes = keys.each_ref().map(|k| self.hash_builder.hash_one(k));
        for i in 0..N {
            for j in 0..i {
                if hashes[i] == hashes[j] && keys[i] == keys[j] {
                    return Err(TxError::Duplicate);
                }
            }
        }
        let shard_ids = hashes.map(|h| self.shard_for(h));
        let mut order = shard_ids;
        order.sort_unstable();
        let mut locked: Vec<(usize, RwLockWriteGuard<'_, Table<K, V>>)> = Vec::with_capacity(N);
        for id in order {
            if locked.last().is_none_or(|(last, _)| *last != id) {
                locked.push((id, self.shards[id].0.write()));
            }
        }
        let positions =
            shard_ids.map(|id| locked.binary_search_by_key(&id, |(id, _)| *id).unwrap());
        let now = Instant::now();
        let indices: [_; N] = std::array::from_fn(|i| {
            locked[positions[i]]
                .1
                .entries
                .find_bucket_index(hashes[i], |e| e.key == keys[i])
        });
        let entries = std::array::from_fn(|i| {
            indices[i].and_then(|index| {
                locked[positions[i]]
                    .1
                    .entries
                    .get_bucket(index)
                    .unwrap()
                    .at(now)
            })
        });
        admit().map_err(TxError::Commit)?;
        (changes, result) = update(entries);
        if changes.iter().all(|c| matches!(c, Change::Keep)) {
            return Ok(result);
        }
        if let Err(error) = before_publish(&keys, &changes) {
            drop(locked);
            return Err(TxError::Commit(error));
        }
        // Reuse the staged changes to hold replaced values until every change
        // has published and all locks have been released. Only actual deletions
        // need separate storage for their removed records.
        let mut retired_records = Vec::new();
        let mut keys = keys.map(Some);
        // Bucket indices remain valid while only values/deadlines change. Any
        // insertion or removal invalidates this shard's saved indices, even if
        // the current HashTable implementation happens not to relocate entries.
        let mut stable = [true; N];
        for (i, change) in changes.iter_mut().enumerate() {
            if matches!(change, Change::Keep) {
                continue;
            }
            let position = positions[i];
            let table = &mut locked[position].1;
            let index = if stable[position] {
                indices[i]
            } else {
                table
                    .entries
                    .find_bucket_index(hashes[i], |e| &e.key == keys[i].as_ref().unwrap())
            };
            match change {
                Change::Keep => unreachable!(),
                Change::Delete => {
                    if let Some(index) = index {
                        let entry = table.entries.get_bucket_entry(index).ok().unwrap();
                        if retired_records.capacity() == 0 {
                            retired_records.reserve_exact(N);
                        }
                        retired_records.push(entry.remove().0);
                        stable[position] = false;
                    }
                }
                Change::Put { value, expires_at } => {
                    self.shards[shard_ids[i]].note_expiry(self.expiry_origin, *expires_at);
                    if let Some(index) = index {
                        let entry = table.entries.get_bucket_mut(index).unwrap();
                        entry.expires_at = *expires_at;
                        std::mem::swap(&mut entry.value, value);
                    } else {
                        let Change::Put { value, expires_at } =
                            std::mem::replace(change, Change::Keep)
                        else {
                            unreachable!()
                        };
                        table.entries.insert_unique(
                            hashes[i],
                            Record {
                                hash: hashes[i],
                                key: keys[i].take().unwrap(),
                                value,
                                expires_at,
                            },
                            |e| e.hash,
                        );
                        stable[position] = false;
                    }
                }
            }
        }
        drop(locked);
        drop(changes);
        drop(retired_records);
        Ok(result)
    }

    /// Reclaim due entries from at most `shard_budget` shard positions.
    ///
    /// Work is O(shard positions + capacity of due shards), not a fixed time
    /// budget. Unready shards need only a scalar observation, not lock admission.
    /// No stale timer records accumulate when keys are renewed. Reads expire
    /// entries independently.
    pub fn sweep(&self, shard_budget: usize) -> SweepStats {
        let count = shard_budget.min(self.shards.len());
        let start = self.sweep_cursor.fetch_add(count, Ordering::Relaxed);
        let now = Instant::now();
        let tick = expiry_tick(self.expiry_origin, now);
        let mut stats = SweepStats {
            shards: count,
            ..SweepStats::default()
        };
        for offset in 0..count {
            let shard = &self.shards[start.wrapping_add(offset) & (self.shards.len() - 1)];
            if shard.1.load(Ordering::Acquire) > tick {
                continue;
            }
            let mut table = shard.0.write();
            if shard.1.load(Ordering::Relaxed) > tick {
                continue;
            }
            stats.examined += table.entries.len();
            let before = table.entries.len();
            let mut next = None;
            let mut is_expired = |e: &Record<K, V>| {
                if let Some(deadline) = e.expires_at {
                    if deadline <= now {
                        return true;
                    }
                    next = Some(next.map_or(deadline, |old: Instant| old.min(deadline)));
                }
                false
            };
            let expired: Vec<_> = if std::mem::needs_drop::<Record<K, V>>() {
                table.entries.extract_if(|e| is_expired(e)).collect()
            } else {
                // No native owner needs destruction after releasing the guard.
                table.entries.retain(|e| !is_expired(e));
                Vec::new()
            };
            shard.1.store(
                next.map_or(NO_EXPIRY, |deadline| {
                    expiry_tick(self.expiry_origin, deadline)
                }),
                Ordering::Release,
            );
            stats.removed += before - table.entries.len();
            drop(table);
            drop(expired);
        }
        stats
    }

    /// Release spare table capacity after a sustained reduction in resident entries.
    ///
    /// This is explicit maintenance: each shard is locked separately while its
    /// resident records may move. It can allocate and take time proportional to
    /// table capacity. Later growth must pay for allocation again. It neither
    /// removes expired entries nor changes deadlines, and is not an atomic
    /// operation across all shards. Ordinary operations never shrink tables.
    pub fn shrink_to_fit(&self) {
        for shard in &self.shards {
            shard.0.write().entries.shrink_to_fit(|entry| entry.hash);
        }
    }

    #[cfg(all(feature = "persistence", target_os = "linux"))]
    pub(crate) fn write_route(&self, key: &K) -> (u64, usize) {
        let hash = self.hash_builder.hash_one(key);
        (hash, self.shard_for(hash))
    }

    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    /// Physical resident entries, including expired entries awaiting cleanup.
    /// This is an observation across shards, not an atomic global snapshot.
    pub fn resident_len(&self) -> usize {
        self.shards.iter().map(|s| s.0.read().entries.len()).sum()
    }
}

pub(crate) enum TxError<E> {
    Duplicate,
    Commit(E),
}

#[cfg(test)]
mod tests {
    use super::{Change, NO_EXPIRY, Store, TxError, expiry_tick};
    use std::cell::Cell;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    #[test]
    fn unused_deadline_predicate_retires_after_unlock() {
        struct Probe<'a>(&'a Store<u8, u8>, &'a Cell<Option<bool>>);
        impl Drop for Probe<'_> {
            fn drop(&mut self) {
                self.1.set(Some(self.0.shards[0].0.try_read().is_some()));
            }
        }

        let store = Store::with_shards(0, 1);
        store.insert_until(1, 1, Instant::now());
        for key in [1, 2] {
            let unlocked = Cell::new(None);
            let probe = Probe(&store, &unlocked);
            assert!(!store.set_expiration_if(&key, None, move |_| {
                drop(probe);
                panic!("predicate called for a missing or expired entry")
            }));
            assert_eq!(unlocked.get(), Some(true));
        }
    }

    #[test]
    fn failed_expiration_commit_preserves_value_deadline_and_gate() {
        let store = Store::with_shards(0, 1);
        store.insert(1, vec![7]);
        let past = Instant::now() - Duration::from_secs(1);
        let result = store.change_expiration(
            &1,
            Some(past),
            |_| true,
            |key, value, deadline| {
                assert_eq!(*key, 1);
                assert_eq!(value, &[7]);
                assert_eq!(deadline, Some(past));
                Err(())
            },
        );
        assert_eq!(result, Err(()));
        assert_eq!(store.shards[0].1.load(Ordering::Relaxed), NO_EXPIRY);
        assert_eq!(store.read(&1, |v| v.cloned()), Some(vec![7]));
        assert_eq!(store.sweep(1).examined, 0);
    }

    #[test]
    fn expiry_encoding_is_conservative_and_keeps_infinity_distinct() {
        let origin = Instant::now();
        assert_eq!(expiry_tick(origin, origin - Duration::from_nanos(1)), 0);
        assert_eq!(expiry_tick(origin, origin), 0);
        for nanos in [1, 999_999_999, NO_EXPIRY - 2, NO_EXPIRY - 1, NO_EXPIRY] {
            let instant = origin + Duration::from_nanos(nanos);
            assert_eq!(expiry_tick(origin, instant), nanos.min(NO_EXPIRY - 1));
        }
        let distant = origin + Duration::from_nanos(NO_EXPIRY) + Duration::from_secs(1);
        assert_eq!(expiry_tick(origin, distant), NO_EXPIRY - 1);
        let store = Store::with_shards(0, 1);
        store.insert_until(1, 7, distant);
        assert_ne!(store.shards[0].1.load(Ordering::Relaxed), NO_EXPIRY);
        assert_eq!(store.sweep(1).removed, 0);
        assert_eq!(store.read(&1, |v| v.copied()), Some(7));
    }

    #[test]
    fn a_failed_commit_cannot_lower_the_expiry_gate() {
        let store = Store::with_shards(0, 1);
        store.insert(1, 7);
        let past = Instant::now() - Duration::from_secs(1);
        assert_eq!(
            store.mutate(
                1,
                || Ok(()),
                |_| (Change::until(8, past), ()),
                |_, _| Err(())
            ),
            Err(())
        );
        assert!(matches!(
            store.transact(
                [1, 2],
                || Ok(()),
                |_| ([Change::until(8, past), Change::until(9, past)], ()),
                |_, _| Err(())
            ),
            Err(TxError::Commit(()))
        ));
        assert_eq!(store.shards[0].1.load(Ordering::Relaxed), NO_EXPIRY);
        assert_eq!(store.sweep(1).examined, 0);
        assert_eq!(store.read(&1, |v| v.copied()), Some(7));
        assert_eq!(store.read(&2, |v| v.copied()), None);
    }

    #[test]
    fn rejected_single_write_unlocks_before_dropping_changes_and_result() {
        struct Probe<'a>(Box<dyn Fn() + 'a>);
        impl Drop for Probe<'_> {
            fn drop(&mut self) {
                (self.0)();
            }
        }
        let store = std::rc::Rc::new(Store::<u64, Probe>::with_shards(0, 1));
        let drops = std::rc::Rc::new(Cell::new(0));
        let probe = || {
            let store = std::rc::Rc::downgrade(&store);
            let drops = drops.clone();
            Probe(Box::new(move || {
                assert!(store.upgrade().unwrap().shards[0].0.try_read().is_some());
                drops.set(drops.get() + 1);
            }))
        };
        let result = store.mutate(
            1,
            || Ok(()),
            |_| (Change::set(probe()), probe()),
            |_, _| Err(()),
        );
        assert!(result.is_err());
        assert_eq!(drops.get(), 2);
    }

    #[test]
    fn persistence_unwind_unlocks_before_dropping_staged_objects() {
        struct Probe(Box<dyn Fn()>);
        impl Drop for Probe {
            fn drop(&mut self) {
                (self.0)();
            }
        }
        let store = std::rc::Rc::new(Store::<u64, Probe>::with_shards(0, 1));
        let unlocked = std::rc::Rc::new(Cell::new(0));
        let probe = || {
            let store = std::rc::Rc::downgrade(&store);
            let unlocked = unlocked.clone();
            Probe(Box::new(move || {
                if store.upgrade().unwrap().shards[0].0.try_read().is_some() {
                    unlocked.set(unlocked.get() + 1);
                }
            }))
        };
        for multi in [false, true] {
            let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if multi {
                    let _ = store.transact(
                        [1, 2],
                        || Ok::<_, ()>(()),
                        |_| ([Change::set(probe()), Change::Keep], probe()),
                        |_, _| panic!("codec"),
                    );
                } else {
                    let _ = store.mutate(
                        1,
                        || Ok::<_, ()>(()),
                        |_| (Change::set(probe()), probe()),
                        |_, _| panic!("codec"),
                    );
                }
            }));
            assert!(panic.is_err());
        }
        assert_eq!(unlocked.get(), 4);
        assert_eq!(store.resident_len(), 0);
    }

    #[test]
    fn rejected_transaction_unlocks_before_dropping_changes_and_result() {
        use std::rc::Rc;

        struct Probe(Box<dyn Fn()>);
        impl Drop for Probe {
            fn drop(&mut self) {
                (self.0)();
            }
        }

        let store = Rc::new(Store::<u64, Probe>::with_shards(0, 1));
        let unlocked_drops = Rc::new(Cell::new(0));
        let probe = || {
            let store = Rc::downgrade(&store);
            let unlocked_drops = Rc::clone(&unlocked_drops);
            Probe(Box::new(move || {
                if store.upgrade().unwrap().shards[0].0.try_read().is_some() {
                    unlocked_drops.set(unlocked_drops.get() + 1);
                }
            }))
        };
        let rejected = store.transact(
            [1, 2],
            || Ok(()),
            |_| ([Change::set(probe()), Change::Delete], probe()),
            |_, _| Err(()),
        );
        assert!(matches!(rejected, Err(TxError::Commit(()))));
        assert_eq!(unlocked_drops.get(), 2);
    }

    #[test]
    fn failed_before_publish_leaves_transaction_state_unchanged() {
        let store = Store::with_shards(0, 1);
        store.insert(1, 10);
        store.insert(2, 20);
        let callbacks = Cell::new(0);
        let commits = Cell::new(0);
        let result = store.transact(
            [1, 2, 3],
            || Ok(()),
            |entries| {
                callbacks.set(callbacks.get() + 1);
                assert_eq!(
                    entries.map(|entry| entry.map(|e| *e.value)),
                    [Some(10), Some(20), None]
                );
                ([Change::set(11), Change::Delete, Change::set(30)], ())
            },
            |_, _| {
                commits.set(commits.get() + 1);
                Err(())
            },
        );
        assert!(matches!(result, Err(TxError::Commit(()))));
        assert_eq!((callbacks.get(), commits.get()), (1, 1));
        assert_eq!(store.read(&1, |v| v.copied()), Some(10));
        assert_eq!(store.read(&2, |v| v.copied()), Some(20));
        assert_eq!(store.read(&3, |v| v.copied()), None);
        assert_eq!(store.resident_len(), 2);
    }
}

#[cfg(test)]
mod capacity_tests {
    use super::Store;
    use std::cell::Cell;
    use std::hash::{Hash, Hasher};
    use std::rc::Rc;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    fn allocated_bytes<K, V, S>(store: &Store<K, V, S>) -> usize {
        store
            .shards
            .iter()
            .map(|shard| shard.0.read().entries.allocation_size())
            .sum()
    }

    #[test]
    fn explicit_shrink_releases_spare_and_empty_table_allocations() {
        let store = Store::with_shards(4096, 16);
        for key in 0_u64..256 {
            store.insert(key, key * 3);
        }
        for key in 16..256 {
            assert_eq!(store.remove(&key), Some(key * 3));
        }
        let retained = allocated_bytes(&store);
        store.shrink_to_fit();
        let compacted = allocated_bytes(&store);
        assert!(compacted > 0 && compacted < retained);
        assert_eq!(store.resident_len(), 16);
        for key in 0..16 {
            assert_eq!(store.read(&key, |value| value.copied()), Some(key * 3));
        }
        store.shrink_to_fit();
        assert_eq!(allocated_bytes(&store), compacted);
        for key in 0..16 {
            assert_eq!(store.remove(&key), Some(key * 3));
        }
        assert_eq!(allocated_bytes(&store), compacted);
        store.shrink_to_fit();
        assert_eq!(allocated_bytes(&store), 0);
        assert_eq!(store.resident_len(), 0);
        store.insert(1000, 3000);
        assert_eq!(store.read(&1000, |value| value.copied()), Some(3000));
    }

    #[derive(Default)]
    struct Calls {
        forbidden: Cell<bool>,
        hashes: Cell<usize>,
        equalities: Cell<usize>,
    }

    struct CollidingKey {
        id: usize,
        calls: Rc<Calls>,
    }

    impl Hash for CollidingKey {
        fn hash<H: Hasher>(&self, state: &mut H) {
            assert!(!self.calls.forbidden.get(), "maintenance called user Hash");
            self.calls.hashes.set(self.calls.hashes.get() + 1);
            0_u64.hash(state);
        }
    }

    impl PartialEq for CollidingKey {
        fn eq(&self, other: &Self) -> bool {
            assert!(!self.calls.forbidden.get(), "maintenance called user Eq");
            self.calls.equalities.set(self.calls.equalities.get() + 1);
            self.id == other.id
        }
    }

    impl Eq for CollidingKey {}

    #[repr(align(256))]
    struct Native {
        id: usize,
        bytes: [u8; 4096],
        drops: Rc<Vec<Cell<usize>>>,
    }

    impl Native {
        fn check(&self, id: usize) {
            assert_eq!(self.id, id);
            assert!(self.bytes.iter().all(|&byte| byte == id as u8));
            assert_eq!(
                self as *const Self as usize % std::mem::align_of::<Self>(),
                0
            );
        }
    }

    impl Drop for Native {
        fn drop(&mut self) {
            self.drops[self.id].set(self.drops[self.id].get() + 1);
        }
    }

    #[test]
    fn cached_hash_shrink_preserves_collision_identity_and_prepared_queries() {
        let calls = Rc::new(Calls::default());
        let drops = Rc::new((0..64).map(|_| Cell::new(0)).collect::<Vec<_>>());
        let key = |id| CollidingKey {
            id,
            calls: calls.clone(),
        };
        let store = Store::with_shards(1024, 4);
        for id in 0..64 {
            assert!(
                store
                    .insert(
                        key(id),
                        Native {
                            id,
                            bytes: [id as u8; 4096],
                            drops: drops.clone(),
                        },
                    )
                    .is_none()
            );
        }
        for id in 16..64 {
            let value = store.remove(&key(id)).unwrap();
            value.check(id);
            drop(value);
        }
        let query = key(7);
        let prepared = store.prepare_read(&query);
        let before_calls = (calls.hashes.get(), calls.equalities.get());
        let before_bytes = allocated_bytes(&store);
        calls.forbidden.set(true);
        store.shrink_to_fit();
        calls.forbidden.set(false);
        assert_eq!((calls.hashes.get(), calls.equalities.get()), before_calls);
        assert!(allocated_bytes(&store) < before_bytes);
        for (id, count) in drops.iter().enumerate() {
            assert_eq!(count.get(), usize::from(id >= 16));
        }
        prepared.read(|value| value.unwrap().check(7));
        assert_eq!(calls.hashes.get(), before_calls.0);
        for id in 0..64 {
            store.read(&key(id), |value| {
                if id < 16 {
                    value.unwrap().check(id);
                } else {
                    assert!(value.is_none());
                }
            });
        }
        drop(store);
        assert!(drops.iter().all(|count| count.get() == 1));
    }

    #[test]
    fn shrink_preserves_deadlines_and_keeps_expired_residents() {
        let store = Store::with_shards(4096, 1);
        let past = Instant::now() - Duration::from_secs(1);
        let future = Instant::now() + Duration::from_secs(3600);
        store.insert_until(1_u64, 10, past);
        store.insert_until(2, 20, future);
        store.insert(3, 30);
        let deadlines = || {
            let table = store.shards[0].0.read();
            let mut values: Vec<_> = table
                .entries
                .iter()
                .map(|record| (record.key, record.expires_at))
                .collect();
            values.sort_by_key(|&(key, _)| key);
            values
        };
        let before_deadlines = deadlines();
        let before_gate = store.shards[0].1.load(Ordering::Relaxed);
        let before_bytes = allocated_bytes(&store);
        store.shrink_to_fit();
        assert!(allocated_bytes(&store) < before_bytes);
        assert_eq!(deadlines(), before_deadlines);
        assert_eq!(store.shards[0].1.load(Ordering::Relaxed), before_gate);
        assert_eq!(store.resident_len(), 3);
        assert_eq!(store.read(&1, |value| value.copied()), None);
        assert_eq!(store.read(&2, |value| value.copied()), Some(20));
        assert_eq!(store.read(&3, |value| value.copied()), Some(30));
        assert_eq!(store.sweep(1).removed, 1);
        assert_eq!(store.resident_len(), 2);
    }
}
#[cfg(test)]
mod sweep_retirement_review {
    use super::Store;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Weak};
    use std::time::{Duration, Instant};

    struct Owner {
        db: Weak<Store<u64, Owner>>,
        drops: Arc<Vec<AtomicUsize>>,
        index: usize,
        body: Box<[u8; 64]>,
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            if let Some(db) = self.db.upgrade() {
                assert!(db.shards.iter().all(|s| s.0.try_write().is_some()));
            }
            assert_eq!(self.drops[self.index].fetch_add(1, Ordering::Relaxed), 0);
        }
    }
    #[test]
    fn caller_local_retirement_runs_each_drop_between_locks_and_preserves_live_owners() {
        const N: usize = 4096;
        let db = Arc::new(Store::with_shards(0, 64));
        let drops = Arc::new((0..N).map(|_| AtomicUsize::new(0)).collect::<Vec<_>>());
        let past = Instant::now();
        let future = past + Duration::from_secs(3600);
        let mut ptrs = vec![];
        for k in 0..N {
            let value = Owner {
                db: Arc::downgrade(&db),
                drops: drops.clone(),
                index: k,
                body: Box::new([k as u8; 64]),
            };
            ptrs.push(value.body.as_ptr() as usize);
            db.insert_until(k as u64, value, if k % 3 == 0 { future } else { past });
        }
        for _ in 0..64 {
            db.sweep(1);
        }
        for (k, ptr) in ptrs.iter().enumerate() {
            assert_eq!(drops[k].load(Ordering::Relaxed), usize::from(k % 3 != 0));
            assert_eq!(
                db.read(&(k as u64), |v| v.map(|v| v.body.as_ptr() as usize)),
                (k % 3 == 0).then_some(*ptr)
            );
        }
        assert_eq!(db.sweep(64).examined, 0);
        for k in (0..N).step_by(3) {
            assert!(db.set_expiration(&(k as u64), Some(past)));
        }
        assert_eq!(db.sweep(64).removed, N.div_ceil(3));
        assert_eq!(db.resident_len(), 0);
        for n in &*drops {
            assert_eq!(n.load(Ordering::Relaxed), 1);
        }
    }

    #[test]
    fn plain_overaligned_type_keeps_exact_deadline_and_clean_summary() {
        #[repr(align(128))]
        struct Native([u8; 256]);
        let db = Store::with_shards(0, 32);
        let past = Instant::now();
        let future = past + Duration::from_secs(3600);
        for i in 0..4096 {
            db.insert_until(
                i,
                Native([i as u8; 256]),
                if i % 8 != 0 { past } else { future },
            );
        }
        let stats = db.sweep(32);
        assert_eq!(stats.removed, 3584);
        assert_eq!(stats.examined, 4096);
        for i in 0..4096 {
            assert_eq!(
                db.read(&i, |v| v.map(|v| v.0[0])),
                (i % 8 == 0).then_some(i as u8)
            );
        }
        assert_eq!(db.sweep(32).examined, 0);
    }
}
