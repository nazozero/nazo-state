use hashbrown::HashTable;
use parking_lot::{RwLock, RwLockWriteGuard};
use std::borrow::Borrow;
use std::collections::hash_map::RandomState;
use std::convert::Infallible;
use std::fmt;
use std::hash::{BuildHasher, Hash};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

/// An immutable entry observed by an update or transaction.
pub struct EntryRef<'a, V> {
    pub value: &'a V,
    pub expires_at: Option<Instant>,
}
impl<V> Copy for EntryRef<'_, V> {}
impl<V> Clone for EntryRef<'_, V> {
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

pub(crate) struct Record<K, V> {
    pub(crate) hash: u64,
    pub(crate) key: K,
    pub(crate) value: V,
    pub(crate) expires_at: Option<Instant>,
}
impl<K, V> Record<K, V> {
    #[inline]
    fn live(&self) -> bool {
        self.expires_at
            .is_none_or(|deadline| Instant::now() < deadline)
    }
    #[inline]
    fn at(&self, now: &mut Option<Instant>) -> Option<EntryRef<'_, V>> {
        self.expires_at
            .is_none_or(|deadline| *now.get_or_insert_with(Instant::now) < deadline)
            .then_some(EntryRef {
                value: &self.value,
                expires_at: self.expires_at,
            })
    }
}

pub(crate) struct Table<K, V> {
    pub(crate) entries: HashTable<Record<K, V>>,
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

/// A typed state store. Default hashing uses randomly keyed `RandomState`.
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
        Self::with_hasher_and_shards(capacity, 256, RandomState::new())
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
        self.change_expiration(key, expires_at, |_, _, _| Ok::<_, Infallible>(()))
            .unwrap()
    }

    pub(crate) fn change_expiration<Q, E>(
        &self,
        key: &Q,
        expires_at: Option<Instant>,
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
        if !entry.live() {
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
        self.mutate(key, update, |_, _| Ok::<_, Infallible>(()))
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
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
        before_publish: impl FnOnce(&K, &Change<V>) -> Result<(), E>,
    ) -> Result<(R, Option<V>), E> {
        let hash = self.hash_builder.hash_one(&key);
        let shard = &self.shards[self.shard_for(hash)];
        let mut table = shard.0.write();
        let index = table.entries.find_bucket_index(hash, |e| e.key == key);
        let current = index.map(|i| table.entries.get_bucket(i).unwrap());
        let live = current.is_some_and(Record::live);
        let (change, result) = update(current.filter(|_| live).map(|e| EntryRef {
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
        match self.transact(keys, update, |_, _| Ok::<_, Infallible>(())) {
            Ok(r) => Ok(r),
            Err(TxError::Duplicate) => Err(DuplicateKey),
            Err(TxError::Commit(e)) => match e {},
        }
    }

    pub(crate) fn transact<const N: usize, R, E>(
        &self,
        keys: [K; N],
        update: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
        before_publish: impl FnOnce(&[K; N], &[Change<V>; N]) -> Result<(), E>,
    ) -> Result<R, TxError<E>> {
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
        // Untimed and absent entries are time-independent. Sample once, only
        // if a declared resident has a deadline; all TTLs share that observation.
        let mut now = None;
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
                    .at(&mut now)
            })
        });
        let (changes, result) = update(entries);
        if changes.iter().all(|c| matches!(c, Change::Keep)) {
            return Ok(result);
        }
        before_publish(&keys, &changes).map_err(TxError::Commit)?;
        // Drop replaced values/keys only after every change has published and all
        // locks have been released, including when a value has an expensive Drop.
        let mut retired_values = Vec::with_capacity(N);
        let mut retired_records = Vec::with_capacity(N);
        let mut keys = keys.map(Some);
        // Bucket indices remain valid while only values/deadlines change. Any
        // insertion or removal invalidates this shard's saved indices, even if
        // the current HashTable implementation happens not to relocate entries.
        let mut stable = [true; N];
        for (i, change) in changes.into_iter().enumerate() {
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
                        retired_records.push(entry.remove().0);
                        stable[position] = false;
                    }
                }
                Change::Put { value, expires_at } => {
                    self.shards[shard_ids[i]].note_expiry(self.expiry_origin, expires_at);
                    if let Some(index) = index {
                        let entry = table.entries.get_bucket_mut(index).unwrap();
                        entry.expires_at = expires_at;
                        retired_values.push(std::mem::replace(&mut entry.value, value));
                    } else {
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
        drop(retired_values);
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
        if count == 0 {
            return SweepStats::default();
        }
        // A complete pass does not change the cursor modulo the shard count.
        let start = if count == self.shards.len() {
            self.sweep_cursor.load(Ordering::Relaxed)
        } else {
            self.sweep_cursor.fetch_add(count, Ordering::Relaxed)
        };
        let mut observation = None;
        let mut stats = SweepStats {
            shards: count,
            ..SweepStats::default()
        };
        for offset in 0..count {
            let shard = &self.shards[start.wrapping_add(offset) & (self.shards.len() - 1)];
            let bound = shard.1.load(Ordering::Acquire);
            if bound == NO_EXPIRY {
                continue;
            }
            let (now, tick) = *observation.get_or_insert_with(|| {
                let now = Instant::now();
                (now, expiry_tick(self.expiry_origin, now))
            });
            if bound > tick {
                continue;
            }
            let mut table = shard.0.write();
            if shard.1.load(Ordering::Relaxed) > tick {
                continue;
            }
            stats.examined += table.entries.len();
            let before = table.entries.len();
            let mut next = None;
            let expired: Vec<_> = table
                .entries
                .extract_if(|e| {
                    if let Some(deadline) = e.expires_at {
                        if deadline <= now {
                            return true;
                        }
                        next = Some(next.map_or(deadline, |old: Instant| old.min(deadline)));
                    }
                    false
                })
                .collect();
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
    use super::{Change, NO_EXPIRY, Record, Store, TxError, expiry_tick};
    use std::cell::Cell;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    #[test]
    fn transaction_clock_is_absent_without_ttl_and_shared_when_needed() {
        let mut record = Record {
            hash: 0,
            key: 1,
            value: 7,
            expires_at: None,
        };
        let mut observation = None;
        assert_eq!(*record.at(&mut observation).unwrap().value, 7);
        assert_eq!(observation, None);
        record.expires_at = Some(Instant::now() + Duration::from_secs(60));
        assert!(record.at(&mut observation).is_some());
        let first = observation.unwrap();
        record.expires_at = Some(first);
        assert!(record.at(&mut observation).is_none());
        assert_eq!(observation, Some(first));
        record.expires_at = Some(first + Duration::from_nanos(1));
        assert!(record.at(&mut observation).is_some());
        assert_eq!(observation, Some(first));
    }

    #[test]
    fn failed_expiration_commit_preserves_value_deadline_and_gate() {
        let store = Store::with_shards(0, 1);
        store.insert(1, vec![7]);
        let past = Instant::now() - Duration::from_secs(1);
        let result = store.change_expiration(&1, Some(past), |key, value, deadline| {
            assert_eq!(*key, 1);
            assert_eq!(value, &[7]);
            assert_eq!(deadline, Some(past));
            Err(())
        });
        assert_eq!(result, Err(()));
        assert_eq!(store.shards[0].1.load(Ordering::Relaxed), NO_EXPIRY);
        assert_eq!(store.read(&1, |v| v.cloned()), Some(vec![7]));
        assert_eq!(store.sweep(1).examined, 0);
    }

    #[test]
    fn full_and_empty_sweeps_preserve_partial_cursor_progress() {
        let store = Store::<u64, u64>::with_shards(0, 4);
        for expected in [1, 2, 3, 4, 5] {
            assert_eq!(store.sweep(1).shards, 1);
            assert_eq!(store.sweep_cursor.load(Ordering::Relaxed), expected);
            assert_eq!(store.sweep(4).shards, 4);
            assert_eq!(store.sweep(0), super::SweepStats::default());
            assert_eq!(store.sweep_cursor.load(Ordering::Relaxed), expected);
        }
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
            store.mutate(1, |_| (Change::until(8, past), ()), |_, _| Err(())),
            Err(())
        );
        assert!(matches!(
            store.transact(
                [1, 2],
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
    fn failed_before_publish_leaves_transaction_state_unchanged() {
        let store = Store::with_shards(0, 1);
        store.insert(1, 10);
        store.insert(2, 20);
        let callbacks = Cell::new(0);
        let commits = Cell::new(0);
        let result = store.transact(
            [1, 2, 3],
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
