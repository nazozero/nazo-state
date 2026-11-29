//! Research-only local publication with callback-scoped native permissions.
//!
//! No global snapshot, escaping guard, helpable installer, or durability API.
//! Callbacks, Hash/Eq and destructors must not reenter this store. As in the
//! production Baseline, Hash/Eq and destructors must not panic. Callback panic
//! before publication applies none of the staged changes.
use hashbrown::HashTable;
use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::borrow::Borrow;
use std::cell::{Cell, UnsafeCell};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash};
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

pub use nazo_state::{Change, DuplicateKey, EntryRef, SweepStats};

const EMPTY: usize = 0;
const LOOKUP: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Lookup permission narrows to the actual immutable native allocation.
    Projected,
    /// Same slots and layout, but permission remains a whole lookup interval.
    Scoped,
    /// Same native allocation/layout/operations under parking_lot RwLock.
    Locked,
}

#[repr(align(64))]
struct Slot(AtomicUsize);

#[repr(align(8))]
struct Node<V> {
    value: V,
    expires_at: Option<Instant>,
}

// This wrapper owns destruction, not exclusive access to a currently borrowed
// pointee. Moving it never reconstructs a Box or a mutable Node reference.
struct Owner<V>(NonNull<Node<V>>);

// SAFETY: Native ownership can move across threads when V can. All shared
// accesses are immutable; the Store protocol separately controls destruction.
unsafe impl<V: Send> Send for Owner<V> {}
// SAFETY: Shared Owner access only gives immutable native access. V must be Sync.
unsafe impl<V: Sync> Sync for Owner<V> {}

impl<V> Owner<V> {
    fn new(value: V, expires_at: Option<Instant>) -> Self {
        Self(NonNull::from(Box::leak(Box::new(Node {
            value,
            expires_at,
        }))))
    }

    fn node(&self) -> &Node<V> {
        // SAFETY: A current table Owner remains alive under its directory permit;
        // a private Owner is not shared, and a Death retains ownership while used.
        unsafe { self.0.as_ref() }
    }

    fn into_value(self) -> V {
        let this = ManuallyDrop::new(self);
        // SAFETY: Called only after exclusive ownership / exact death wait.
        let node = unsafe { Box::from_raw(this.0.as_ptr()) };
        node.value
    }
}

impl<V> Drop for Owner<V> {
    fn drop(&mut self) {
        // SAFETY: Current table destruction is exclusive; retired Owners are
        // wrapped in Death, whose Drop closes every remaining native permission.
        unsafe { drop(Box::from_raw(self.0.as_ptr())) };
    }
}

struct Record<K, V> {
    hash: u64,
    key: K,
    native: Owner<V>,
}

struct Table<K, V> {
    entries: HashTable<Record<K, V>>,
    next_expiry: Option<Instant>,
}

impl<K, V> Table<K, V> {
    fn note_expiry(&mut self, deadline: Option<Instant>) {
        if let Some(deadline) = deadline {
            self.next_expiry = Some(self.next_expiry.map_or(deadline, |d| d.min(deadline)));
        }
    }
}

#[repr(align(128))]
struct Shard<K, V> {
    gate: AtomicBool,
    lock: RwLock<()>,
    table: UnsafeCell<Table<K, V>>,
    slots: Box<[Slot]>,
}

// SAFETY: Table reads hold a read permit; mutation holds the unique closed
// writer gate after every LOOKUP permission has ended, or the control lock.
// Projected readers touch only immutable Nodes, whose Deaths wait on exact slots.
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

struct ReadPermit<'a> {
    slot: Option<&'a Slot>,
    _locked: Option<RwLockReadGuard<'a, ()>>,
}
impl ReadPermit<'_> {
    #[inline]
    fn project(&mut self, address: usize, mode: Mode) {
        if mode == Mode::Projected {
            self.slot.unwrap().0.store(address, Ordering::Release);
            if address == EMPTY {
                self.slot = None;
            }
        }
    }
}
impl Drop for ReadPermit<'_> {
    #[inline]
    fn drop(&mut self) {
        if let Some(slot) = self.slot {
            slot.0.store(EMPTY, Ordering::Release);
        }
    }
}

struct WritePermit<'a, K, V> {
    shard: &'a Shard<K, V>,
    _locked: Option<RwLockWriteGuard<'a, ()>>,
    announced: bool,
    may_projected: bool,
}
impl<'a, K, V> WritePermit<'a, K, V> {
    fn death_slots(&self) -> &'a [Slot] {
        if self.may_projected {
            &self.shard.slots
        } else {
            &[]
        }
    }

    fn table(&mut self) -> &mut Table<K, V> {
        // SAFETY: Unique writer gate/lock is held, all prior directory users
        // have departed, and new users cannot validate until release.
        unsafe { &mut *self.shard.table.get() }
    }
}
impl<K, V> Drop for WritePermit<'_, K, V> {
    fn drop(&mut self) {
        if self.announced {
            self.shard.gate.store(false, Ordering::Release);
        }
    }
}

impl<K, V> Shard<K, V> {
    #[inline]
    fn read_permit(&self, participant: usize, mode: Mode) -> ReadPermit<'_> {
        if mode == Mode::Locked {
            return ReadPermit {
                slot: None,
                _locked: Some(self.lock.read()),
            };
        }
        let mut spin = Spin(0);
        loop {
            while self.gate.load(Ordering::Acquire) {
                spin.wait();
            }
            let slot = &self.slots[participant];
            slot.0.store(LOOKUP, Ordering::SeqCst);
            let guard = ReadPermit {
                slot: Some(slot),
                _locked: None,
            };
            if !self.gate.load(Ordering::SeqCst) {
                return guard;
            }
            drop(guard);
            spin.wait();
        }
    }

    #[inline]
    fn write_permit(&self, mode: Mode) -> WritePermit<'_, K, V> {
        if mode == Mode::Locked {
            return WritePermit {
                shard: self,
                _locked: Some(self.lock.write()),
                announced: false,
                may_projected: false,
            };
        }
        let mut spin = Spin(0);
        loop {
            // Test before attempting ownership. A known-closed gate does not
            // require another failing read-modify-write/coherence request.
            while self.gate.load(Ordering::Relaxed) {
                spin.wait();
            }
            if self
                .gate
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
                .is_ok()
            {
                break;
            }
            spin.wait();
        }
        let mut guard = WritePermit {
            shard: self,
            _locked: None,
            announced: true,
            may_projected: false,
        };
        for slot in &self.slots {
            let observed = loop {
                let observed = slot.0.load(Ordering::SeqCst);
                if observed != LOOKUP {
                    break observed;
                }
                spin.wait();
            };
            // Reuse the mandatory admission observation. All-empty grants
            // cannot resurrect while this same gate stays continuously closed.
            guard.may_projected |= observed != EMPTY;
        }
        guard
    }
}

// Exact removal is the only transfer from current ownership into this object.
// It contains no historical Root, membership lookup, global retire list or epoch.
struct Death<'a, V> {
    native: Option<Owner<V>>,
    slots: &'a [Slot],
}
impl<V> Death<'_, V> {
    fn wait(&self) {
        if let Some(owner) = &self.native {
            let address = owner.0.as_ptr().addr();
            let mut spin = Spin(0);
            for slot in self.slots {
                while slot.0.load(Ordering::SeqCst) == address {
                    spin.wait();
                }
            }
        }
    }

    fn into_value(mut self) -> V {
        self.wait();
        self.native.take().unwrap().into_value()
    }
}
impl<V> Drop for Death<'_, V> {
    fn drop(&mut self) {
        // After this wait the field's automatic Owner Drop has unique access.
        self.wait();
    }
}

pub struct Store<K, V, S = RandomState> {
    shards: Box<[Shard<K, V>]>,
    participants: Box<[Slot]>,
    hash_builder: S,
    mode: Mode,
    sweep_cursor: AtomicUsize,
}

pub struct Client<'a, K, V, S = RandomState> {
    store: &'a Store<K, V, S>,
    participant: usize,
    // A client can move between threads, but cannot be shared concurrently.
    _not_sync: PhantomData<Cell<()>>,
}

impl<K: Eq + Hash, V, S: BuildHasher> Store<K, V, S> {
    pub fn with_hasher_and_shards(
        capacity: usize,
        shards: usize,
        participants: usize,
        hash_builder: S,
        mode: Mode,
    ) -> Self {
        assert!(shards.is_power_of_two() && shards <= 65536);
        assert!(participants > 0);
        Self {
            shards: (0..shards)
                .map(|_| Shard {
                    gate: AtomicBool::new(false),
                    lock: RwLock::new(()),
                    table: UnsafeCell::new(Table {
                        entries: HashTable::with_capacity(capacity.div_ceil(shards)),
                        next_expiry: None,
                    }),
                    slots: (0..if mode == Mode::Locked {
                        0
                    } else {
                        participants
                    })
                        .map(|_| Slot(AtomicUsize::new(EMPTY)))
                        .collect(),
                })
                .collect(),
            participants: (0..participants)
                .map(|_| Slot(AtomicUsize::new(EMPTY)))
                .collect(),
            hash_builder,
            mode,
            sweep_cursor: AtomicUsize::new(0),
        }
    }

    pub fn participant(&self, index: usize) -> Client<'_, K, V, S> {
        self.participants[index]
            .0
            .compare_exchange(EMPTY, 1, Ordering::Acquire, Ordering::Relaxed)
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
        (self.shards.iter().map(|s| s.slots.len()).sum::<usize>() + self.participants.len())
            * std::mem::size_of::<Slot>()
    }
}

impl<K, V, S> Drop for Client<'_, K, V, S> {
    fn drop(&mut self) {
        debug_assert!(
            self.store.mode == Mode::Locked
                || self
                    .store
                    .shards
                    .iter()
                    .all(|s| s.slots[self.participant].0.load(Ordering::Relaxed) == EMPTY)
        );
        self.store.participants[self.participant]
            .0
            .store(EMPTY, Ordering::Release);
    }
}

impl<K: Eq + Hash, V, S: BuildHasher> Client<'_, K, V, S> {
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
        let shard = &self.store.shards[self.store.shard_for(hash)];
        let mut permit = shard.read_permit(self.participant, self.store.mode);
        // SAFETY: Until projection the permit protects the complete table lookup.
        let table = unsafe { &*shard.table.get() };
        // TTL observation belongs to the protected directory observation, not
        // to a later projected interval in which this key may be replaced.
        let native = table
            .entries
            .find(hash, |e| e.key.borrow() == key)
            .and_then(|e| {
                e.native
                    .node()
                    .expires_at
                    .is_none_or(|d| Instant::now() < d)
                    .then_some(e.native.0)
            });
        permit.project(native.map_or(EMPTY, |p| p.as_ptr().addr()), self.store.mode);
        // No table/key access is permitted after this transition.
        let value = native.map(|p| {
            // SAFETY: The exact slot or full read permit remains active through
            // callback completion; an exact death cannot reclaim this Node.
            let node = unsafe { p.as_ref() };
            &node.value
        });
        read(value)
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

    pub fn insert_until(&mut self, key: K, value: V, deadline: Instant) -> Option<V> {
        self.mutate(key, |_| (Change::until(value, deadline), ())).1
    }

    pub fn insert_if_absent(&mut self, key: K, value: V, expires_at: Option<Instant>) -> bool {
        self.update(key, |entry| {
            if entry.is_some() {
                (Change::Keep, false)
            } else {
                (Change::Put { value, expires_at }, true)
            }
        })
    }

    fn mutate<R>(
        &mut self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> (R, Option<V>) {
        let hash = self.store.hash_builder.hash_one(&key);
        let shard = &self.store.shards[self.store.shard_for(hash)];
        let mut permit = shard.write_permit(self.store.mode);
        let table = permit.table();
        let index = table.entries.find_bucket_index(hash, |e| e.key == key);
        let node = index.map(|i| table.entries.get_bucket(i).unwrap().native.node());
        let live = node.is_some_and(|n| n.expires_at.is_none_or(|d| Instant::now() < d));
        let (change, result) = update(node.filter(|_| live).map(|n| EntryRef {
            value: &n.value,
            expires_at: n.expires_at,
        }));
        let mut retired_key = None;
        let old = match change {
            Change::Keep => return (result, None),
            Change::Put { value, expires_at } => {
                let native = Owner::new(value, expires_at);
                table.note_expiry(expires_at);
                if let Some(index) = index {
                    Some(std::mem::replace(
                        &mut table.entries.get_bucket_mut(index).unwrap().native,
                        native,
                    ))
                } else {
                    table
                        .entries
                        .insert_unique(hash, Record { hash, key, native }, |e| e.hash);
                    drop(permit);
                    return (result, None);
                }
            }
            Change::Delete => index.map(|i| {
                let (record, _) = table.entries.get_bucket_entry(i).ok().unwrap().remove();
                retired_key = Some(record.key);
                record.native
            }),
        };
        let death = old.map(|native| Death {
            native: Some(native),
            slots: permit.death_slots(),
        });
        drop(permit);
        drop(retired_key);
        let previous = death.and_then(|d| {
            if live {
                Some(d.into_value())
            } else {
                drop(d);
                None
            }
        });
        (result, previous)
    }

    pub fn remove<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let hash = self.store.hash_builder.hash_one(key);
        let shard = &self.store.shards[self.store.shard_for(hash)];
        let mut permit = shard.write_permit(self.store.mode);
        let removed = permit
            .table()
            .entries
            .find_entry(hash, |e| e.key.borrow() == key)
            .ok()
            .map(|e| e.remove().0);
        let live = removed.as_ref().is_some_and(|e| {
            e.native
                .node()
                .expires_at
                .is_none_or(|d| Instant::now() < d)
        });
        let removed = removed.map(|record| {
            (
                record.key,
                Death {
                    native: Some(record.native),
                    slots: permit.death_slots(),
                },
            )
        });
        drop(permit);
        removed.and_then(|(key, death)| {
            drop(key);
            if live {
                Some(death.into_value())
            } else {
                drop(death);
                None
            }
        })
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
        let mut permits = Vec::with_capacity(N);
        for id in order {
            if permits.last().is_none_or(|(last, _)| *last != id) {
                permits.push((id, self.store.shards[id].write_permit(self.store.mode)));
            }
        }
        let positions = shard_ids.map(|id| permits.binary_search_by_key(&id, |(i, _)| *i).unwrap());
        let now = Instant::now();
        let entries = std::array::from_fn(|i| {
            let shard = &self.store.shards[shard_ids[i]];
            // SAFETY: All footprint write permits are held and drained. Shared
            // native references remain valid; no changes occur before callback.
            let table = unsafe { &*shard.table.get() };
            table
                .entries
                .find(hashes[i], |e| e.key == keys[i])
                .and_then(|e| {
                    let node = e.native.node();
                    node.expires_at.is_none_or(|d| now < d).then_some(EntryRef {
                        value: &node.value,
                        expires_at: node.expires_at,
                    })
                })
        });
        let (changes, result) = update(entries);
        if changes.iter().all(|change| matches!(change, Change::Keep)) {
            return Ok(result);
        }
        // Stage all native births before any logical change. Like Baseline,
        // ordinary allocator failure aborts; user Hash/Eq must not panic.
        let staged = changes.map(|change| match change {
            Change::Keep => Staged::Keep,
            Change::Delete => Staged::Delete,
            Change::Put { value, expires_at } => Staged::Put(Owner::new(value, expires_at)),
        });
        let mut deaths = Vec::with_capacity(N);
        let mut retired_keys = Vec::with_capacity(N);
        let mut keys = keys.map(Some);
        for (i, change) in staged.into_iter().enumerate() {
            let table = permits[positions[i]].1.table();
            let old = match change {
                Staged::Keep => None,
                Staged::Delete => table
                    .entries
                    .find_entry(hashes[i], |e| &e.key == keys[i].as_ref().unwrap())
                    .ok()
                    .map(|entry| {
                        let record = entry.remove().0;
                        retired_keys.push(record.key);
                        record.native
                    }),
                Staged::Put(native) => {
                    table.note_expiry(native.node().expires_at);
                    if let Some(record) = table
                        .entries
                        .find_mut(hashes[i], |e| &e.key == keys[i].as_ref().unwrap())
                    {
                        Some(std::mem::replace(&mut record.native, native))
                    } else {
                        table.entries.insert_unique(
                            hashes[i],
                            Record {
                                hash: hashes[i],
                                key: keys[i].take().unwrap(),
                                native,
                            },
                            |e| e.hash,
                        );
                        None
                    }
                }
            };
            if let Some(native) = old {
                deaths.push(Death {
                    native: Some(native),
                    slots: permits[positions[i]].1.death_slots(),
                });
            }
        }
        // No directory mutation remains after ANY footprint gate reopens.
        drop(permits);
        drop(retired_keys);
        drop(deaths);
        Ok(result)
    }

    pub fn resident_len(&mut self) -> usize {
        self.store
            .shards
            .iter()
            .map(|shard| {
                let _permit = shard.read_permit(self.participant, self.store.mode);
                // SAFETY: A complete lookup permit spans this directory observation.
                unsafe { (&*shard.table.get()).entries.len() }
            })
            .sum()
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
            let mut permit = shard.write_permit(self.store.mode);
            let death_slots = permit.death_slots();
            let table = permit.table();
            if table.next_expiry.is_none_or(|d| now < d) {
                continue;
            }
            stats.examined += table.entries.len();
            let mut next = None;
            let expired: Vec<_> = table
                .entries
                .extract_if(|entry| {
                    if let Some(deadline) = entry.native.node().expires_at {
                        if deadline <= now {
                            return true;
                        }
                        next = Some(next.map_or(deadline, |old: Instant| old.min(deadline)));
                    }
                    false
                })
                .map(|record| {
                    (
                        record.key,
                        Death {
                            native: Some(record.native),
                            slots: death_slots,
                        },
                    )
                })
                .collect();
            table.next_expiry = next;
            stats.removed += expired.len();
            drop(permit);
            drop(expired);
        }
        stats
    }
}

enum Staged<V> {
    Keep,
    Delete,
    Put(Owner<V>),
}
