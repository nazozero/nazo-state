use crate::map::{RegionMap, decode_coordinate, encode_coordinate};
use parking_lot::{RwLock, RwLockWriteGuard};
use std::borrow::Borrow;
use std::cell::Cell;
use std::collections::hash_map::RandomState;
use std::convert::Infallible;
use std::fmt;
use std::hash::{BuildHasher, Hash};
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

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

pub enum Change<V> {
    Keep,
    Put {
        value: V,
        expires_at: Option<Instant>,
    },
    Delete,
    /// Only the live incarnation observed by this operation can be renewed.
    Renew(Option<Instant>),
}
impl<V> Change<V> {
    pub fn set(value: V) -> Self {
        Self::Put {
            value,
            expires_at: None,
        }
    }
    pub fn until(value: V, expires_at: Instant) -> Self {
        Self::Put {
            value,
            expires_at: Some(expires_at),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuplicateKey;
impl fmt::Display for DuplicateKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("transaction keys must be distinct")
    }
}
impl std::error::Error for DuplicateKey {}

#[derive(Default, Debug, Clone, Copy)]
pub struct SweepStats {
    pub shards: usize,
    pub cells_due: usize,
    pub examined: usize,
    pub removed: usize,
}

#[repr(align(128))]
pub(crate) struct Shard<
    K,
    V,
    const F: bool,
    const C: bool,
    const ONE: bool,
    const PACK: bool,
    const H: u8,
>(pub(crate) RwLock<RegionMap<K, V, F, C, ONE, PACK, H>>);

/// A guarded native store. Callbacks, Hash/Eq and destructors must not
/// re-enter this store. Hash/Eq/destructors must not panic. Callback panic
/// before publication leaves all staged state unapplied. Values need not Clone.
pub struct Store<
    K,
    V,
    S = RandomState,
    const FUSED: bool = true,
    const CACHED: bool = false,
    const SINGLE: bool = false,
    const PACKED: bool = false,
    const HORIZON: u8 = 0,
> {
    pub(crate) shards: Box<[Shard<K, V, FUSED, CACHED, SINGLE, PACKED, HORIZON>]>,
    hash_builder: S,
    sweep_cursor: AtomicUsize,
}

/// A thread-local positive coordinate hint. The coordinate is never trusted:
/// each read holds the current region guard and verifies full exact identity.
/// Misses are not cached. Cell makes this handle !Sync; create one per worker.
/// The query's Hash/Eq identity must remain stable for the handle's lifetime.
pub struct PreparedRead<
    'a,
    K,
    V,
    Q: ?Sized,
    const FUSED: bool = true,
    const CACHED: bool = false,
    const SINGLE: bool = false,
    const PACKED: bool = false,
    const HORIZON: u8 = 0,
> {
    shard: &'a RwLock<RegionMap<K, V, FUSED, CACHED, SINGLE, PACKED, HORIZON>>,
    key: &'a Q,
    hash: u64,
    hint: Cell<Option<(usize, usize)>>,
}

impl<
    K: Eq + Borrow<Q>,
    V,
    Q: Eq + ?Sized,
    const F: bool,
    const C: bool,
    const ONE: bool,
    const PACK: bool,
    const H: u8,
> PreparedRead<'_, K, V, Q, F, C, ONE, PACK, H>
{
    #[inline]
    pub fn read<R>(&self, read: impl FnOnce(Option<&V>) -> R) -> R {
        let table = self.shard.read();
        let at = table.resolve(self.hint.get(), self.hash, self.key);
        self.hint.set(at);
        let record = at.and_then(|p| table.get(p));
        read(
            record
                .filter(|r| r.expires_at.is_none_or(|d| Instant::now() < d))
                .map(|r| &r.value),
        )
    }
}

/// The same current-key contract as PreparedRead, with one-word coordinates.
/// Encoding is only a space optimization; every hit is revalidated under the
/// current guard, including after movement, removal and slot reuse. This is
/// neither an old-incarnation identity nor permission to borrow without a guard.
/// Query Hash/Eq identity must remain stable; Cell makes the handle !Sync.
pub struct NarrowPreparedRead<
    'a,
    K,
    V,
    Q: ?Sized,
    const FUSED: bool = true,
    const CACHED: bool = false,
    const SINGLE: bool = false,
    const PACKED: bool = false,
    const HORIZON: u8 = 0,
> {
    shard: &'a RwLock<RegionMap<K, V, FUSED, CACHED, SINGLE, PACKED, HORIZON>>,
    key: &'a Q,
    hash: u64,
    hint: Cell<Option<NonZeroUsize>>,
}

impl<
    K: Eq + Borrow<Q>,
    V,
    Q: Eq + ?Sized,
    const F: bool,
    const C: bool,
    const ONE: bool,
    const PACK: bool,
    const H: u8,
> NarrowPreparedRead<'_, K, V, Q, F, C, ONE, PACK, H>
{
    #[inline]
    pub fn read<R>(&self, read: impl FnOnce(Option<&V>) -> R) -> R {
        let table = self.shard.read();
        let at = table.resolve(self.hint.get().map(decode_coordinate), self.hash, self.key);
        self.hint.set(at.map(encode_coordinate));
        let record = at.and_then(|p| table.get(p));
        read(
            record
                .filter(|r| r.expires_at.is_none_or(|d| Instant::now() < d))
                .map(|r| &r.value),
        )
    }
}

impl<K: Eq + Hash, V, const F: bool, const C: bool, const ONE: bool, const PACK: bool, const H: u8>
    Store<K, V, RandomState, F, C, ONE, PACK, H>
{
    pub fn new() -> Self {
        Self::with_capacity(0)
    }
    pub fn with_capacity(capacity: usize) -> Self {
        Self::with_shards(capacity, 256)
    }
    pub fn with_shards(capacity: usize, shards: usize) -> Self {
        Self::with_hasher_and_shards(capacity, shards, RandomState::new())
    }
}
impl<K: Eq + Hash, V, const F: bool, const C: bool, const ONE: bool, const PACK: bool, const H: u8>
    Default for Store<K, V, RandomState, F, C, ONE, PACK, H>
{
    fn default() -> Self {
        Self::new()
    }
}

impl<
    K: Eq + Hash,
    V,
    S: BuildHasher,
    const F: bool,
    const C: bool,
    const ONE: bool,
    const PACK: bool,
    const H: u8,
> Store<K, V, S, F, C, ONE, PACK, H>
{
    pub fn with_hasher_and_shards(capacity: usize, shards: usize, hash_builder: S) -> Self {
        assert!(shards.is_power_of_two() && shards <= 65536);
        let per = capacity.div_ceil(shards);
        Self {
            shards: (0..shards)
                .map(|_| Shard(RwLock::new(RegionMap::new(per))))
                .collect(),
            hash_builder,
            sweep_cursor: AtomicUsize::new(0),
        }
    }
    fn shard_for(&self, hash: u64) -> usize {
        ((hash >> 32) as usize) & (self.shards.len() - 1)
    }

    #[inline]
    pub fn prepare_read<'a, Q: Eq + Hash + ?Sized>(
        &'a self,
        key: &'a Q,
    ) -> PreparedRead<'a, K, V, Q, F, C, ONE, PACK, H>
    where
        K: Borrow<Q>,
    {
        let hash = self.hash_builder.hash_one(key);
        PreparedRead {
            shard: &self.shards[self.shard_for(hash)].0,
            key,
            hash,
            hint: Cell::new(None),
        }
    }
    #[inline]
    pub fn read<Q: Eq + Hash + ?Sized, R>(&self, key: &Q, read: impl FnOnce(Option<&V>) -> R) -> R
    where
        K: Borrow<Q>,
    {
        self.prepare_read(key).read(read)
    }
    /// Fresh-key lookup without constructing an ephemeral prepared handle.
    /// Hashing, locking, exact identity and native TTL checks match read().
    #[inline]
    pub fn read_direct<Q: Eq + Hash + ?Sized, R>(
        &self,
        key: &Q,
        read: impl FnOnce(Option<&V>) -> R,
    ) -> R
    where
        K: Borrow<Q>,
    {
        let hash = self.hash_builder.hash_one(key);
        let table = self.shards[self.shard_for(hash)].0.read();
        let record = table.find(hash, key).and_then(|at| table.get(at));
        read(
            record
                .filter(|r| r.expires_at.is_none_or(|d| Instant::now() < d))
                .map(|r| &r.value),
        )
    }

    #[inline]
    pub fn prepare_narrow_read<'a, Q: Eq + Hash + ?Sized>(
        &'a self,
        key: &'a Q,
    ) -> NarrowPreparedRead<'a, K, V, Q, F, C, ONE, PACK, H>
    where
        K: Borrow<Q>,
    {
        let hash = self.hash_builder.hash_one(key);
        NarrowPreparedRead {
            shard: &self.shards[self.shard_for(hash)].0,
            key,
            hash,
            hint: Cell::new(None),
        }
    }
    pub fn insert(&self, key: K, value: V) -> Option<V> {
        self.mutate(
            key,
            |_| (Change::set(value), ()),
            |_, _| Ok::<_, Infallible>(()),
        )
        .unwrap()
        .1
    }
    pub fn insert_until(&self, key: K, value: V, deadline: Instant) -> Option<V> {
        self.mutate(
            key,
            |_| (Change::until(value, deadline), ()),
            |_, _| Ok::<_, Infallible>(()),
        )
        .unwrap()
        .1
    }
    pub fn update<R>(
        &self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> R {
        self.mutate(key, update, |_, _| Ok::<_, Infallible>(()))
            .unwrap()
            .0
    }
    pub fn insert_if_absent(&self, key: K, value: V, expires_at: Option<Instant>) -> bool {
        self.update(key, |entry| {
            if entry.is_some() {
                (Change::Keep, false)
            } else {
                (Change::Put { value, expires_at }, true)
            }
        })
    }
    pub fn renew(&self, key: K, expires_at: Option<Instant>) -> bool {
        self.update(key, |entry| (Change::Renew(expires_at), entry.is_some()))
    }
    pub fn remove<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let hash = self.hash_builder.hash_one(key);
        let mut table = self.shards[self.shard_for(hash)].0.write();
        let old = table.find(hash, key).map(|at| table.remove(at));
        let live = old
            .as_ref()
            .is_some_and(|r| r.expires_at.is_none_or(|d| Instant::now() < d));
        drop(table);
        old.and_then(|r| live.then_some(r.value))
    }

    pub(crate) fn mutate<R, E>(
        &self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
        before: impl FnOnce(&K, &mut Change<V>) -> Result<(), E>,
    ) -> Result<(R, Option<V>), E> {
        let hash = self.hash_builder.hash_one(&key);
        let mut table = self.shards[self.shard_for(hash)].0.write();
        let at = table.find(hash, &key);
        let current = at.and_then(|p| table.get(p));
        let live = current.is_some_and(|r| r.expires_at.is_none_or(|d| Instant::now() < d));
        let (mut change, result) = update(current.filter(|_| live).map(|r| EntryRef {
            value: &r.value,
            expires_at: r.expires_at,
        }));
        if matches!(change, Change::Keep) || matches!(change, Change::Renew(_)) && !live {
            return Ok((result, None));
        }
        before(&key, &mut change)?;
        let mut retired = None;
        let previous = match change {
            Change::Keep => None,
            Change::Put { value, expires_at } => match at {
                Some(at) => Some(table.replace(at, value, expires_at)),
                None => {
                    table.insert_absent(key, hash, value, expires_at);
                    drop(table);
                    return Ok((result, None));
                }
            },
            Change::Delete => at.map(|p| {
                let old = table.remove(p);
                retired = Some(old.key);
                old.value
            }),
            Change::Renew(deadline) => {
                table.renew(at.unwrap(), deadline);
                None
            }
        };
        drop(table);
        drop(retired);
        Ok((
            result,
            if live {
                previous
            } else {
                drop(previous);
                None
            },
        ))
    }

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
        before: impl FnOnce(&[K; N], &mut [Change<V>; N]) -> Result<(), E>,
    ) -> Result<R, TxError<E>> {
        let hashes = keys.each_ref().map(|k| self.hash_builder.hash_one(k));
        for i in 0..N {
            for j in 0..i {
                if hashes[i] == hashes[j] && keys[i] == keys[j] {
                    return Err(TxError::Duplicate);
                }
            }
        }
        let ids = hashes.map(|h| self.shard_for(h));
        let mut order = ids;
        order.sort_unstable();
        let mut locked: Vec<(
            usize,
            RwLockWriteGuard<'_, RegionMap<K, V, F, C, ONE, PACK, H>>,
        )> = Vec::with_capacity(N);
        for id in order {
            if locked.last().is_none_or(|(last, _)| *last != id) {
                locked.push((id, self.shards[id].0.write()));
            }
        }
        let positions = ids.map(|id| locked.binary_search_by_key(&id, |(i, _)| *i).unwrap());
        let locations =
            std::array::from_fn::<_, N, _>(|i| locked[positions[i]].1.find(hashes[i], &keys[i]));
        let now = Instant::now();
        let entries = std::array::from_fn(|i| {
            locations[i]
                .and_then(|at| locked[positions[i]].1.get(at))
                .filter(|r| r.expires_at.is_none_or(|d| now < d))
                .map(|r| EntryRef {
                    value: &r.value,
                    expires_at: r.expires_at,
                })
        });
        let live = entries.map(|entry| entry.is_some());
        let (mut changes, result) = update(entries);
        for i in 0..N {
            if !live[i] && matches!(changes[i], Change::Renew(_)) {
                changes[i] = Change::Keep;
            }
        }
        if changes.iter().all(|c| matches!(c, Change::Keep)) {
            return Ok(result);
        }
        // Reserve all potential inserts before durability; this may move
        // descriptors, never native pointees. Hints are still revalidated.
        for (j, (_, map)) in locked.iter_mut().enumerate() {
            let count = (0..N)
                .filter(|&i| {
                    positions[i] == j
                        && locations[i].is_none()
                        && matches!(changes[i], Change::Put { .. })
                })
                .count();
            map.reserve(count);
        }
        before(&keys, &mut changes).map_err(TxError::Commit)?;
        let mut retired_values = Vec::with_capacity(N);
        let mut retired_records = Vec::with_capacity(N);
        let mut keys = keys.map(Some);
        for (i, change) in changes.into_iter().enumerate() {
            if matches!(change, Change::Keep) {
                continue;
            }
            let map = &mut locked[positions[i]].1;
            let at = map.resolve(locations[i], hashes[i], keys[i].as_ref().unwrap());
            match change {
                Change::Keep => {}
                Change::Put { value, expires_at } => match at {
                    Some(at) => retired_values.push(map.replace(at, value, expires_at)),
                    None => {
                        map.insert_absent(keys[i].take().unwrap(), hashes[i], value, expires_at)
                    }
                },
                Change::Delete => {
                    if let Some(at) = at {
                        retired_records.push(map.remove(at));
                    }
                }
                Change::Renew(deadline) => map.renew(at.unwrap(), deadline),
            }
        }
        drop(locked);
        drop(retired_values);
        drop(retired_records);
        Ok(result)
    }

    pub fn sweep(&self, shard_budget: usize) -> SweepStats {
        let count = shard_budget.min(self.shards.len());
        let start = self.sweep_cursor.fetch_add(count, Ordering::Relaxed);
        let now = Instant::now();
        let mut stats = SweepStats {
            shards: count,
            ..SweepStats::default()
        };
        for offset in 0..count {
            let shard = &self.shards[start.wrapping_add(offset) & (self.shards.len() - 1)];
            if shard.0.read().next_expiry.is_none_or(|d| now < d) {
                continue;
            }
            let mut map = shard.0.write();
            if map.next_expiry.is_none_or(|d| now < d) {
                continue;
            }
            let (examined, cells_due, retired) = map.sweep(now);
            stats.examined += examined;
            stats.cells_due += cells_due;
            stats.removed += retired.len();
            drop(map);
            drop(retired);
        }
        stats
    }
    pub fn resident_len(&self) -> usize {
        self.shards.iter().map(|s| s.0.read().len()).sum()
    }
    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }
}

pub(crate) enum TxError<E> {
    Duplicate,
    Commit(E),
}
