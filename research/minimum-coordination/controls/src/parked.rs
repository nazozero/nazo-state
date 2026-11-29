// Derived by scripts/derive_controls.py; source and changes are independently audited.
//! Research control: Baseline inline records with distributed reader indicators.
//!
//! This uses the already reviewed Scoped admission protocol, a known reader-writer
//! locking technique, without projected permissions or per-value allocations.
//! Readers retain directory permission for the entire callback. Writers close the
//! local gate, drain those readers, and use the ordinary mutable HashTable.
//!
//! Callbacks must not reenter this store. Hash, Eq and destructors must not panic
//! or reenter. Native addresses may change between calls, as in the Baseline.
//! This is blocking and has fixed exclusive participants; no fairness, snapshots,
//! escaping borrows, helping or durability are provided.

use hashbrown::HashTable;
use parking_lot::{Mutex, MutexGuard};
use std::borrow::Borrow;
use std::cell::{Cell, UnsafeCell};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash};
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

pub use nazo_state::{Change, DuplicateKey, EntryRef, SweepStats};

struct Record<K, V> {
    hash: u64,
    key: K,
    value: V,
    expires_at: Option<Instant>,
}

impl<K, V> Record<K, V> {
    #[inline]
    fn live(&self) -> bool {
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

struct Table<K, V> {
    entries: HashTable<Record<K, V>>,
    // Conservative lower bound, identical to the Baseline expiry bookkeeping.
    next_expiry: Option<Instant>,
}

impl<K, V> Table<K, V> {
    fn note_expiry(&mut self, deadline: Option<Instant>) {
        if let Some(deadline) = deadline {
            self.next_expiry = Some(self.next_expiry.map_or(deadline, |old| old.min(deadline)));
        }
    }
}

#[repr(align(64))]
struct Slot(AtomicBool);

#[repr(align(128))]
struct Shard<K, V> {
    gate: AtomicBool,
    writers: Mutex<()>,
    slots: Box<[Slot]>,
    table: UnsafeCell<Table<K, V>>,
}

// SAFETY: Readers access Table only after their SC announcement and confirming
// SC gate load, retaining their slot until last use. A writer's SC gate store and
// SC scan exclude every such reader before mutable access. Release exits and
// reopening synchronize with the next admitted access. Slots are exclusive.
unsafe impl<K: Send + Sync, V: Send + Sync> Sync for Shard<K, V> {}

struct Spin(u32);

impl Spin {
    #[inline]
    fn wait(&mut self) {
        if self.0 < 32 {
            self.0 += 1;
            std::hint::spin_loop();
        } else {
            std::thread::yield_now();
        }
    }
}

struct ReadPermit<'a, K, V> {
    shard: &'a Shard<K, V>,
    slot: &'a Slot,
}

impl<K, V> Deref for ReadPermit<'_, K, V> {
    type Target = Table<K, V>;

    fn deref(&self) -> &Self::Target {
        // SAFETY: The valid permit retains its reader announcement until Drop.
        unsafe { &*self.shard.table.get() }
    }
}

impl<K, V> Drop for ReadPermit<'_, K, V> {
    #[inline]
    fn drop(&mut self) {
        self.slot.0.store(false, Ordering::Release);
    }
}

struct WritePermit<'a, K, V> {
    shard: &'a Shard<K, V>,
    _writer: MutexGuard<'a, ()>,
}

impl<K, V> Deref for WritePermit<'_, K, V> {
    type Target = Table<K, V>;

    fn deref(&self) -> &Self::Target {
        // SAFETY: This writer exclusively owns the closed and drained gate.
        unsafe { &*self.shard.table.get() }
    }
}

impl<K, V> DerefMut for WritePermit<'_, K, V> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // SAFETY: The held writer mutex excludes writers; the closed gate and SC reader
        // drain excludes every admitted reader for this entire permit.
        unsafe { &mut *self.shard.table.get() }
    }
}

impl<K, V> Drop for WritePermit<'_, K, V> {
    #[inline]
    fn drop(&mut self) {
        self.shard.gate.store(false, Ordering::Release);
    }
}

impl<K, V> Shard<K, V> {
    #[inline]
    fn read(&self, participant: usize) -> ReadPermit<'_, K, V> {
        let mut spin = Spin(0);
        loop {
            while self.gate.load(Ordering::Acquire) {
                spin.wait();
            }
            let slot = &self.slots[participant];
            slot.0.store(true, Ordering::SeqCst);
            let permit = ReadPermit { shard: self, slot };
            if !self.gate.load(Ordering::SeqCst) {
                return permit;
            }
            drop(permit);
            spin.wait();
        }
    }

    #[inline]
    fn write(&self) -> WritePermit<'_, K, V> {
        // Sleeping writer admission is a diagnostic control, not a free
        // replacement: it adds a writer mutex while preserving reader code.
        let writer = self.writers.lock();
        self.gate.store(true, Ordering::SeqCst);
        let permit = WritePermit {
            shard: self,
            _writer: writer,
        };
        let mut spin = Spin(0);
        for slot in &self.slots {
            while slot.0.load(Ordering::SeqCst) {
                spin.wait();
            }
        }
        permit
    }
}

pub struct Store<K, V, S = RandomState> {
    shards: Box<[Shard<K, V>]>,
    participants: Box<[Slot]>,
    hash_builder: S,
    sweep_cursor: AtomicUsize,
}

/// One exclusive participant slot, movable between threads but not shareable.
pub struct Client<'a, K, V, S = RandomState> {
    store: &'a Store<K, V, S>,
    participant: usize,
    _not_sync: PhantomData<Cell<()>>,
}

impl<K: Eq + Hash, V, S: BuildHasher> Store<K, V, S> {
    pub fn with_hasher_and_shards(
        capacity: usize,
        shards: usize,
        participants: usize,
        hash_builder: S,
    ) -> Self {
        assert!(shards.is_power_of_two() && shards <= 65536);
        assert!(participants > 0);
        let per_shard = capacity.div_ceil(shards);
        Self {
            shards: (0..shards)
                .map(|_| Shard {
                    gate: AtomicBool::new(false),
                    writers: Mutex::new(()),
                    slots: (0..participants)
                        .map(|_| Slot(AtomicBool::new(false)))
                        .collect(),
                    table: UnsafeCell::new(Table {
                        entries: HashTable::with_capacity(per_shard),
                        next_expiry: None,
                    }),
                })
                .collect(),
            participants: (0..participants)
                .map(|_| Slot(AtomicBool::new(false)))
                .collect(),
            hash_builder,
            sweep_cursor: AtomicUsize::new(0),
        }
    }

    pub fn participant(&self, index: usize) -> Client<'_, K, V, S> {
        self.participants[index]
            .0
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .expect("participant already claimed");
        Client {
            store: self,
            participant: index,
            _not_sync: PhantomData,
        }
    }

    #[inline]
    fn shard_for(&self, hash: u64) -> usize {
        ((hash >> 32) as usize) & (self.shards.len() - 1)
    }

    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    pub fn permission_bytes(&self) -> usize {
        (self.shards.len() + 1) * self.participants.len() * std::mem::size_of::<Slot>()
    }
}

impl<K, V, S> Drop for Client<'_, K, V, S> {
    fn drop(&mut self) {
        debug_assert!(
            self.store
                .shards
                .iter()
                .all(|s| !s.slots[self.participant].0.load(Ordering::Relaxed))
        );
        self.store.participants[self.participant]
            .0
            .store(false, Ordering::Release);
    }
}

impl<K: Eq + Hash, V, S: BuildHasher> Client<'_, K, V, S> {
    /// Borrow only inside the callback; inline records may move afterward.
    ///
    /// ```compile_fail
    /// use minimum_coordination_controls::parked::Store;
    /// use std::collections::hash_map::RandomState;
    /// let store = Store::with_hasher_and_shards(1, 1, 1, RandomState::new());
    /// let mut client = store.participant(0);
    /// client.insert(1u64, vec![7u8]);
    /// let escaped = client.read(&1, |value| value.unwrap());
    /// println!("{escaped:?}");
    /// ```
    #[inline]
    pub fn read<Q: Eq + Hash + ?Sized, R>(
        &mut self,
        key: &Q,
        read: impl FnOnce(Option<&V>) -> R,
    ) -> R
    where
        K: Borrow<Q>,
    {
        let hash = self.store.hash_builder.hash_one(key);
        let table = self.store.shards[self.store.shard_for(hash)].read(self.participant);
        let entry = table.entries.find(hash, |e| e.key.borrow() == key);
        read(entry.filter(|e| e.live()).map(|e| &e.value))
    }

    #[inline]
    pub fn update<R>(
        &mut self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> R {
        self.mutate(key, update).0
    }

    #[inline]
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.mutate(key, |_| (Change::set(value), ())).1
    }

    #[inline]
    pub fn insert_until(&mut self, key: K, value: V, deadline: Instant) -> Option<V> {
        self.mutate(key, |_| (Change::until(value, deadline), ())).1
    }

    #[inline]
    pub fn insert_if_absent(&mut self, key: K, value: V, expires_at: Option<Instant>) -> bool {
        self.update(key, |entry| {
            if entry.is_some() {
                (Change::Keep, false)
            } else {
                (Change::Put { value, expires_at }, true)
            }
        })
    }

    #[inline]
    fn mutate<R>(
        &mut self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> (R, Option<V>) {
        let hash = self.store.hash_builder.hash_one(&key);
        let mut table = self.store.shards[self.store.shard_for(hash)].write();
        let index = table.entries.find_bucket_index(hash, |e| e.key == key);
        let current = index.map(|i| table.entries.get_bucket(i).unwrap());
        let live = current.is_some_and(Record::live);
        let (change, result) = update(current.filter(|_| live).map(|e| EntryRef {
            value: &e.value,
            expires_at: e.expires_at,
        }));
        let mut retired_key = None;
        let previous = match change {
            Change::Keep => return (result, None),
            Change::Put { value, expires_at } => {
                table.note_expiry(expires_at);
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
                    return (result, None);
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
            (result, previous)
        } else {
            drop(previous);
            (result, None)
        }
    }

    #[inline]
    pub fn remove<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let hash = self.store.hash_builder.hash_one(key);
        let mut table = self.store.shards[self.store.shard_for(hash)].write();
        let removed = table
            .entries
            .find_entry(hash, |e| e.key.borrow() == key)
            .ok()
            .map(|e| e.remove().0);
        let live = removed.as_ref().is_some_and(Record::live);
        drop(table);
        removed.and_then(|e| live.then_some(e.value))
    }

    pub fn transaction<const N: usize, R>(
        &mut self,
        keys: [K; N],
        update: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
    ) -> Result<R, DuplicateKey> {
        let hashes = keys.each_ref().map(|k| self.store.hash_builder.hash_one(k));
        for i in 0..N {
            for j in 0..i {
                if hashes[i] == hashes[j] && keys[i] == keys[j] {
                    return Err(DuplicateKey);
                }
            }
        }
        let shard_ids = hashes.map(|h| self.store.shard_for(h));
        let mut order = shard_ids;
        order.sort_unstable();
        let mut locked = Vec::with_capacity(N);
        for id in order {
            if locked.last().is_none_or(|(last, _)| *last != id) {
                locked.push((id, self.store.shards[id].write()));
            }
        }
        let positions = shard_ids.map(|id| locked.binary_search_by_key(&id, |(i, _)| *i).unwrap());
        let now = Instant::now();
        let entries = std::array::from_fn(|i| {
            locked[positions[i]]
                .1
                .entries
                .find(hashes[i], |e| e.key == keys[i])
                .and_then(|e| e.at(now))
        });
        let (changes, result) = update(entries);
        if changes.iter().all(|change| matches!(change, Change::Keep)) {
            return Ok(result);
        }
        let mut retired_values = Vec::with_capacity(N);
        let mut retired_records = Vec::with_capacity(N);
        let mut keys = keys.map(Some);
        for (i, change) in changes.into_iter().enumerate() {
            let table = &mut locked[positions[i]].1;
            match change {
                Change::Keep => {}
                Change::Delete => {
                    if let Ok(entry) = table
                        .entries
                        .find_entry(hashes[i], |e| &e.key == keys[i].as_ref().unwrap())
                    {
                        retired_records.push(entry.remove().0);
                    }
                }
                Change::Put { value, expires_at } => {
                    table.note_expiry(expires_at);
                    if let Some(entry) = table
                        .entries
                        .find_mut(hashes[i], |e| &e.key == keys[i].as_ref().unwrap())
                    {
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
                    }
                }
            }
        }
        // All changes precede any gate reopening; native Drop is outside gates.
        drop(locked);
        drop(retired_values);
        drop(retired_records);
        Ok(result)
    }

    pub fn sweep(&mut self, shard_budget: usize) -> SweepStats {
        let count = shard_budget.min(self.store.shards.len());
        let start = self.store.sweep_cursor.fetch_add(count, Ordering::Relaxed);
        let now = Instant::now();
        let mut stats = SweepStats {
            shards: count,
            ..SweepStats::default()
        };
        for offset in 0..count {
            let shard =
                &self.store.shards[start.wrapping_add(offset) & (self.store.shards.len() - 1)];
            if shard
                .read(self.participant)
                .next_expiry
                .is_none_or(|deadline| now < deadline)
            {
                continue;
            }
            let mut table = shard.write();
            if table.next_expiry.is_none_or(|deadline| now < deadline) {
                continue;
            }
            stats.examined += table.entries.len();
            let before = table.entries.len();
            let mut next = None;
            let expired: Vec<_> = table
                .entries
                .extract_if(|entry| {
                    if let Some(deadline) = entry.expires_at {
                        if deadline <= now {
                            return true;
                        }
                        next = Some(next.map_or(deadline, |old: Instant| old.min(deadline)));
                    }
                    false
                })
                .collect();
            table.next_expiry = next;
            stats.removed += before - table.entries.len();
            drop(table);
            drop(expired);
        }
        stats
    }

    /// Physical resident entries; this is not an atomic cross-shard snapshot.
    pub fn resident_len(&mut self) -> usize {
        self.store
            .shards
            .iter()
            .map(|shard| shard.read(self.participant).entries.len())
            .sum()
    }
}
