//! Research protocol: publication predecessor cuts and projected native borrows.
//!
//! One SC root CAS publishes an immutable layout AND transfers its predecessor
//! chain. One exclusive collector cuts that chain below its protected root.
//! New views may only inherit entries from their exact CAS predecessor or own
//! fresh entries. They cannot resurrect objects from an older snapshot.
//!
//! Hazard acquisition is established prior art. The research question is the
//! support-cut ownership rule, not a claim to invent hazard pointers or CAS.
//! The default is all-SC. `release-narrowing` weakens only same-slot permission
//! narrowing/clear to Release; admission and collector scans remain SC.
//! No generation counter is used.

use std::cell::UnsafeCell;
#[cfg(feature = "edge-support")]
use std::collections::HashMap;
use std::collections::{HashSet, hash_map::RandomState};
use std::hash::{BuildHasher, Hash};
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ops::Deref;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering, Ordering::SeqCst};

// The mixed-order proof needs an SC admission floor and an SC collector scan
// (also Acquire) of each observed Release exit. Do not weaken admission/scans.
const NARROW_ORDER: Ordering = if cfg!(feature = "release-narrowing") {
    Ordering::Release
} else {
    SeqCst
};

#[repr(align(8))]
struct Entry<K, V> {
    key: K,
    value: V,
    deadline: Option<u64>,
}

/// Unique destruction responsibility. Published allocations remain raw until
/// destruction: moving this owner does not construct a new unique Box alias.
struct Owner<K, V>(NonNull<Entry<K, V>>);

impl<K, V> Owner<K, V> {
    fn new(key: K, value: V, deadline: Option<u64>) -> Self {
        Self(NonNull::from(Box::leak(Box::new(Entry {
            key,
            value,
            deadline,
        }))))
    }
}

impl<K, V> Drop for Owner<K, V> {
    fn drop(&mut self) {
        // SAFETY: exactly one Owner exists per allocation. A published Owner
        // is dropped only after the support-cut check, or exclusive Domain drop.
        unsafe { drop(Box::from_raw(self.0.as_ptr())) }
    }
}

struct Descriptor<K, V> {
    hash: u64,
    entry: NonNull<Entry<K, V>>,
}

impl<K, V> Copy for Descriptor<K, V> {}
impl<K, V> Clone for Descriptor<K, V> {
    fn clone(&self) -> Self {
        *self
    }
}

struct View<K, V> {
    // Only the sole collector changes this after publication. Readers never
    // traverse it. CAS publication transfers the entire predecessor chain.
    previous: AtomicPtr<View<K, V>>,
    directory: Vec<Descriptor<K, V>>,
    births: Vec<Owner<K, V>>,
    // Exact removed allocation identities on this publication edge. Consume
    // only when its still-owning predecessor edge is cut for the first time.
    #[cfg(feature = "edge-support")]
    removed: Vec<Descriptor<K, V>>,
}

#[repr(align(64))]
struct Slot {
    // Null = idle; low bit 0 = full Root; low bit 1 = one exact Entry.
    certificate: AtomicPtr<()>,
    claimed: AtomicBool,
}

struct Garbage<K, V> {
    // Raw ownership, NOT Box: Root guards may still reference these Views.
    views: Vec<NonNull<View<K, V>>>,
    #[cfg(not(feature = "edge-support"))]
    objects: Vec<Owner<K, V>>,
    #[cfg(feature = "edge-support")]
    objects: HashMap<usize, Owner<K, V>>,
    #[cfg(feature = "edge-support")]
    pending: Vec<Descriptor<K, V>>,
}

/// Immutable exact-key snapshots with native, non-Clone entries. Reader slots
/// are registered once by exclusive capabilities; no hot-path registry lock.
/// Allocation/collection and OS scheduling are not claimed lock-free.
pub struct Domain<K, V> {
    root: AtomicPtr<View<K, V>>,
    hash: RandomState,
    slots: Box<[Slot]>,
    garbage: UnsafeCell<Garbage<K, V>>,
}

// SAFETY: published entries/views are immutable except atomic `previous`.
// Slots enforce exclusive participants; the last slot enforces one collector.
// `garbage` is accessed only through that exclusive Collector or &mut Domain.
unsafe impl<K: Send + Sync, V: Send + Sync> Send for Domain<K, V> {}
// SAFETY: same invariant as Send; shared methods publish only initialized raw
// owners, and native destruction waits for all admitted support certificates.
unsafe impl<K: Send + Sync, V: Send + Sync> Sync for Domain<K, V> {}

pub struct Participant<'d, K, V> {
    domain: &'d Domain<K, V>,
    index: usize,
}

pub struct SnapshotGuard<'a, K, V> {
    domain: &'a Domain<K, V>,
    index: usize,
    view: NonNull<View<K, V>>,
    active: bool,
    exclusive: PhantomData<&'a mut ()>,
}

pub struct ValueGuard<'a, K, V> {
    domain: &'a Domain<K, V>,
    index: usize,
    entry: NonNull<Entry<K, V>>,
    exclusive: PhantomData<&'a mut ()>,
}

pub struct Collector<'d, K, V> {
    participant: Participant<'d, K, V>,
}

/// A successful logical removal plus a continuing borrow, not yet owned T.
/// It cannot resurrect the removed Entry. Only the matching collector can
/// transfer its unique owner after all other permissions have ended.
pub struct Removal<'a, K, V>(ValueGuard<'a, K, V>);

impl<K, V> std::fmt::Debug for Removal<'_, K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Removal").finish_non_exhaustive()
    }
}

impl<K, V> Deref for Removal<'_, K, V> {
    type Target = V;
    fn deref(&self) -> &V {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveError {
    Missing,
    Conflict,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Collection {
    pub detached_views: usize,
    pub reclaimed_views: usize,
    pub reclaimed_objects: usize,
    pub retained_views: usize,
    pub retained_objects: usize,
    pub marked_objects: usize,
    pub scanned_slots: usize,
    pub examined_deaths: usize,
    pub indexed_births: usize,
    pub historical_queries: usize,
    pub retained_deaths: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conflict;

/// A transaction's private inputs are consumed on success or conflict. The
/// implementation never retries a user callback and never clones K or V.
pub enum Change<K, V> {
    Put(K, V),
    PutUntil(K, V, u64),
    Remove(K),
}

impl<K: Eq + Hash, V> Domain<K, V> {
    pub fn new(initial: Vec<(K, V)>, participants: usize) -> Self {
        assert!(participants > 0);
        let hash = RandomState::new();
        let mut directory = Vec::with_capacity(initial.len());
        let mut births = Vec::with_capacity(initial.len());
        for (key, value) in initial {
            assert!(
                directory.iter().all(|d: &Descriptor<K, V>| {
                    // SAFETY: these owners are private and still in births.
                    unsafe { d.entry.as_ref().key != key }
                }),
                "duplicate initial key"
            );
            let fingerprint = hash.hash_one(&key);
            let owner = Owner::new(key, value, None);
            directory.push(Descriptor {
                hash: fingerprint,
                entry: owner.0,
            });
            births.push(owner);
        }
        directory.sort_unstable_by_key(|d| d.hash);
        let root = Box::into_raw(Box::new(View {
            previous: AtomicPtr::new(ptr::null_mut()),
            directory,
            births,
            #[cfg(feature = "edge-support")]
            removed: Vec::new(),
        }));
        Self {
            root: AtomicPtr::new(root),
            hash,
            slots: (0..=participants)
                .map(|_| Slot {
                    certificate: AtomicPtr::new(ptr::null_mut()),
                    claimed: AtomicBool::new(false),
                })
                .collect(),
            garbage: UnsafeCell::new(Garbage {
                views: Vec::new(),
                #[cfg(not(feature = "edge-support"))]
                objects: Vec::new(),
                #[cfg(feature = "edge-support")]
                objects: HashMap::new(),
                #[cfg(feature = "edge-support")]
                pending: Vec::new(),
            }),
        }
    }
}

impl<K, V> Domain<K, V> {
    pub fn participant(&self, index: usize) -> Participant<'_, K, V> {
        assert!(index + 1 < self.slots.len(), "reserved collector slot");
        self.claim(index)
    }

    pub fn collector(&self) -> Collector<'_, K, V> {
        Collector {
            participant: self.claim(self.slots.len() - 1),
        }
    }

    fn claim(&self, index: usize) -> Participant<'_, K, V> {
        assert!(
            self.slots[index]
                .claimed
                .compare_exchange(false, true, SeqCst, SeqCst)
                .is_ok(),
            "participant slot already claimed"
        );
        Participant {
            domain: self,
            index,
        }
    }
}

impl<K, V> Drop for Domain<K, V> {
    fn drop(&mut self) {
        let mut root = *self.root.get_mut();
        while let Some(view) = NonNull::new(root) {
            // SAFETY: &mut self at destruction excludes all usable participant
            // and guard borrows. The current predecessor chain is exclusively ours.
            let owned = unsafe { Box::from_raw(view.as_ptr()) };
            root = owned.previous.load(SeqCst);
            drop(owned);
        }
        for view in self.garbage.get_mut().views.drain(..) {
            // SAFETY: detached views are disjoint from the current chain and
            // Domain destruction excludes every remaining guard.
            unsafe { drop(Box::from_raw(view.as_ptr())) }
        }
        // Orphan Owners in garbage.objects are dropped with the fields.
    }
}

impl<K, V> Participant<'_, K, V> {
    pub fn snapshot(&mut self) -> SnapshotGuard<'_, K, V> {
        let slot = &self.domain.slots[self.index].certificate;
        loop {
            let sample = self.domain.root.load(SeqCst);
            slot.store(sample.cast(), SeqCst);
            let confirmed = self.domain.root.load(SeqCst);
            if sample == confirmed {
                return SnapshotGuard {
                    domain: self.domain,
                    index: self.index,
                    // The confirming load supplies provenance after address ABA.
                    view: NonNull::new(confirmed).expect("non-null domain root"),
                    active: true,
                    exclusive: PhantomData,
                };
            }
        }
    }
}

impl<K: Eq + Hash, V> Participant<'_, K, V> {
    pub fn get(&mut self, key: &K) -> Option<ValueGuard<'_, K, V>> {
        self.snapshot().project(key, None)
    }

    /// Deadline is expired exactly when now >= deadline. `now` is provided by
    /// the caller; this prototype has lazy visibility, no active expiry worker.
    pub fn get_at(&mut self, key: &K, now: u64) -> Option<ValueGuard<'_, K, V>> {
        self.snapshot().project(key, Some(now))
    }
}

impl<K, V> Drop for Participant<'_, K, V> {
    fn drop(&mut self) {
        self.domain.slots[self.index]
            .certificate
            .store(ptr::null_mut(), NARROW_ORDER);
        self.domain.slots[self.index].claimed.store(false, SeqCst);
    }
}

impl<K, V> SnapshotGuard<'_, K, V> {
    fn view(&self) -> &View<K, V> {
        // SAFETY: a validated full-Root certificate remains installed for this
        // guard. The collector preserves its descriptor and entire native support.
        unsafe { self.view.as_ref() }
    }

    pub fn len(&self) -> usize {
        self.view().directory.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Includes physically present expired entries. Use get_at for TTL visibility.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.view().directory.iter().map(|d| {
            // SAFETY: full-Root protection covers every entry in this view.
            let entry = unsafe { d.entry.as_ref() };
            (&entry.key, &entry.value)
        })
    }
}

impl<'a, K: Eq + Hash, V> SnapshotGuard<'a, K, V> {
    fn locate(&self, key: &K, now: Option<u64>) -> Option<NonNull<Entry<K, V>>> {
        let hash = self.domain.hash.hash_one(key);
        let directory = &self.view().directory;
        let begin = directory.partition_point(|d| d.hash < hash);
        for descriptor in directory[begin..].iter().take_while(|d| d.hash == hash) {
            // SAFETY: the protected immutable view covers all collision candidates.
            let entry = unsafe { descriptor.entry.as_ref() };
            if &entry.key == key {
                if let (Some(now), Some(deadline)) = (now, entry.deadline)
                    && now >= deadline
                {
                    return None;
                }
                return Some(descriptor.entry);
            }
        }
        None
    }

    pub fn get(&self, key: &K) -> Option<&V> {
        self.locate(key, None).map(|p| {
            // SAFETY: the full-Root guard protects p until this borrow ends.
            unsafe { &p.as_ref().value }
        })
    }

    pub fn get_at(&self, key: &K, now: u64) -> Option<&V> {
        self.locate(key, Some(now)).map(|p| {
            // SAFETY: the full-Root guard protects p until this borrow ends.
            unsafe { &p.as_ref().value }
        })
    }

    pub fn project(self, key: &K, now: Option<u64>) -> Option<ValueGuard<'a, K, V>> {
        let entry = self.locate(key, now)?;
        Some(self.narrow(entry))
    }

    fn narrow(mut self, entry: NonNull<Entry<K, V>>) -> ValueGuard<'a, K, V> {
        let tagged = entry.as_ptr().cast::<()>().map_addr(|a| a | 1);
        // Same atomic slot, with no idle gap. After this store neither this
        // function nor ValueGuard may read the old View, even if it still exists.
        self.domain.slots[self.index]
            .certificate
            .store(tagged, NARROW_ORDER);
        self.active = false;
        ValueGuard {
            domain: self.domain,
            index: self.index,
            entry,
            exclusive: PhantomData,
        }
    }

    /// Remove one exact physical entry, returning a delayed ownership claim.
    /// Old readers may continue using it. Failed CAS never grants a claim.
    pub fn remove_owned(self, key: &K) -> Result<Removal<'a, K, V>, RemoveError> {
        let entry = self.locate(key, None).ok_or(RemoveError::Missing)?;
        let directory = self
            .view()
            .directory
            .iter()
            .copied()
            .filter(|d| d.entry != entry)
            .collect();
        let proposed = Box::into_raw(Box::new(View {
            previous: AtomicPtr::new(self.view.as_ptr()),
            directory,
            births: Vec::new(),
            #[cfg(feature = "edge-support")]
            removed: self
                .view()
                .directory
                .iter()
                .copied()
                .filter(|d| d.entry == entry)
                .collect(),
        }));
        if self
            .domain
            .root
            .compare_exchange(self.view.as_ptr(), proposed, SeqCst, SeqCst)
            .is_ok()
        {
            // Root still protects entry from the successful CAS until this
            // same-slot narrowing. There is no unprotected ownership gap.
            Ok(Removal(self.narrow(entry)))
        } else {
            // SAFETY: this unpublished proposal owns no inherited allocation.
            unsafe { drop(Box::from_raw(proposed)) }
            Err(RemoveError::Conflict)
        }
    }

    pub fn try_replace(self, key: K, value: V) -> Result<(), Conflict> {
        self.commit(vec![Change::Put(key, value)])
    }

    pub fn try_remove(self, key: K) -> Result<(), Conflict> {
        self.commit(vec![Change::Remove(key)])
    }

    /// Atomic conditional multi-key update. Exact-key comparisons, hashing,
    /// native allocation and all fallible staging precede the CAS. Conflicts
    /// consume/drop private inputs; no callback is silently re-executed.
    pub fn commit(self, changes: Vec<Change<K, V>>) -> Result<(), Conflict> {
        let mut directory = self.view().directory.clone();
        let mut births: Vec<Owner<K, V>> = Vec::new();
        #[cfg(feature = "edge-support")]
        let mut removed = Vec::new();
        for change in changes {
            let (key, payload) = match change {
                Change::Put(k, v) => (k, Some((v, None))),
                Change::PutUntil(k, v, t) => (k, Some((v, Some(t)))),
                Change::Remove(k) => (k, None),
            };
            let hash = self.domain.hash.hash_one(&key);
            directory.retain(|d| {
                // SAFETY: inherited entries remain protected by self; private
                // entries remain owned in births until staging finishes.
                let keep = d.hash != hash || unsafe { d.entry.as_ref().key != key };
                #[cfg(feature = "edge-support")]
                if !keep && births.iter().all(|o| o.0 != d.entry) {
                    // Only inherited identities can die on this publication
                    // edge. Superseded private births have never been visible.
                    removed.push(*d);
                }
                keep
            });
            if let Some((value, deadline)) = payload {
                let owner = Owner::new(key, value, deadline);
                directory.push(Descriptor {
                    hash,
                    entry: owner.0,
                });
                births.push(owner);
            }
        }
        // Duplicate-key changes may supersede a private birth. No shared pointer
        // can refer to it, so its destructor may run before publication.
        births.retain(|owner| directory.iter().any(|d| d.entry == owner.0));
        directory.sort_unstable_by_key(|d| d.hash);
        let proposed = Box::into_raw(Box::new(View {
            previous: AtomicPtr::new(self.view.as_ptr()),
            directory,
            births,
            #[cfg(feature = "edge-support")]
            removed,
        }));
        if self
            .domain
            .root
            .compare_exchange(self.view.as_ptr(), proposed, SeqCst, SeqCst)
            .is_ok()
        {
            // The new root owns the old chain at the successful CAS. No separate
            // enqueue, postcommit retirement flag, generation or registry entry.
            Ok(())
        } else {
            // SAFETY: the proposal was never published. Its previous pointer is
            // non-owning on failure; only its private births are destroyed.
            unsafe { drop(Box::from_raw(proposed)) }
            Err(Conflict)
        }
    }
}

impl<K, V> Drop for SnapshotGuard<'_, K, V> {
    fn drop(&mut self) {
        if self.active {
            self.domain.slots[self.index]
                .certificate
                .store(ptr::null_mut(), NARROW_ORDER);
        }
    }
}

impl<K, V> Deref for ValueGuard<'_, K, V> {
    type Target = V;
    fn deref(&self) -> &V {
        // SAFETY: this exact Entry certificate remains installed throughout
        // the guard. Its allocation and native value remain immutable and live.
        unsafe { &self.entry.as_ref().value }
    }
}

impl<K, V> ValueGuard<'_, K, V> {
    pub fn key(&self) -> &K {
        // SAFETY: key and value have the same protected Entry lifetime.
        unsafe { &self.entry.as_ref().key }
    }
}

impl<K, V> Drop for ValueGuard<'_, K, V> {
    fn drop(&mut self) {
        self.domain.slots[self.index]
            .certificate
            .store(ptr::null_mut(), NARROW_ORDER);
    }
}

impl<K, V> Collector<'_, K, V> {
    /// Transfer the removed native (K,V) only after every other permission has
    /// drained. A failed attempt returns the same live ticket. This operation
    /// runs normal collection first; another T's Drop panic is a post-removal
    /// panic, not a successful ownership return or a rollback of removal.
    pub fn try_recover<'a>(
        &mut self,
        ticket: Removal<'a, K, V>,
    ) -> Result<(K, V), Removal<'a, K, V>> {
        let domain = self.participant.domain;
        if !ptr::eq(domain, ticket.0.domain) {
            return Err(ticket);
        }
        // The ticket is included in this ordinary collection, so its entry
        // cannot be classified as ordinary garbage while seeking its owner.
        self.collect();
        // SAFETY: this collector exclusively owns the final slot and garbage.
        let garbage = unsafe { &mut *domain.garbage.get() };
        let target = ticket.0.entry;
        #[cfg(not(feature = "edge-support"))]
        let Some(index) = garbage.objects.iter().position(|o| o.0 == target) else {
            // Its birth View may still have a whole-Root borrower.
            return Err(ticket);
        };
        #[cfg(feature = "edge-support")]
        let Some(death_index) = garbage.pending.iter().position(|d| d.entry == target) else {
            // Recovery requires the removal edge already consumed by collect.
            return Err(ticket);
        };
        #[cfg(feature = "edge-support")]
        if !garbage.objects.contains_key(&target.as_ptr().addr()) {
            return Err(ticket);
        }
        for (slot_index, slot) in domain.slots.iter().enumerate() {
            if slot_index == ticket.0.index {
                continue;
            }
            let address = slot.certificate.load(SeqCst).addr();
            if address & 1 != 0 {
                if address & !1 == target.as_ptr().addr() {
                    return Err(ticket);
                }
            } else if address != 0
                && let Some(view) = garbage.views.iter().find(|v| v.as_ptr().addr() == address)
            {
                // SAFETY: match only collector-owned Views. The fresh cut in
                // collect occurred after successful removal; unknown later
                // roots cannot contain target under the no-resurrection rule.
                if unsafe { view.as_ref().directory.iter().any(|d| d.entry == target) } {
                    return Err(ticket);
                }
            }
        }
        // The scan found no other continuing permission. No future current-root
        // acquisition can introduce target, which has been permanently removed.
        #[cfg(not(feature = "edge-support"))]
        let owner = ManuallyDrop::new(garbage.objects.swap_remove(index));
        #[cfg(feature = "edge-support")]
        let owner = {
            garbage.pending.swap_remove(death_index);
            ManuallyDrop::new(
                garbage
                    .objects
                    .remove(&target.as_ptr().addr())
                    .expect("owner checked by this exclusive collector"),
            )
        };
        drop(ticket); // end the sole remaining borrow before forming a Box
        // SAFETY: the unique raw owner has left garbage; all other native uses
        // precede observed Release/SC exits. Owner's destructor is suppressed.
        let Entry {
            key,
            value,
            deadline: _,
        } = unsafe { *Box::from_raw(owner.0.as_ptr()) };
        Ok((key, value))
    }

    #[cfg(not(feature = "edge-support"))]
    pub fn collect(&mut self) -> Collection {
        let domain = self.participant.domain;
        let guard = self.participant.snapshot();
        // SAFETY: this Collector exclusively claimed the final participant slot.
        // No other Collector can exist. No reference into garbage escapes collect.
        let garbage = unsafe { &mut *domain.garbage.get() };
        let mut chain = guard.view().previous.swap(ptr::null_mut(), SeqCst);
        let mut stats = Collection::default();
        while let Some(view) = NonNull::new(chain) {
            // SAFETY: the atomic cut transferred ownership of the complete
            // ancestor chain. Only this collector mutates predecessor links.
            chain = unsafe { view.as_ref().previous.load(SeqCst) };
            garbage.views.push(view);
            stats.detached_views += 1;
        }

        let mut root_hazards = HashSet::new();
        let mut live = HashSet::new();
        // Unknown later roots need not be dereferenced: under no-resurrection,
        // their support of this cut's old allocations is included in this root.
        live.extend(
            guard
                .view()
                .directory
                .iter()
                .map(|d| d.entry.as_ptr().addr()),
        );
        for slot in &domain.slots {
            let certificate = slot.certificate.load(SeqCst);
            let address = certificate.addr();
            if address & 1 != 0 {
                live.insert(address & !1);
            } else if address != 0 {
                root_hazards.insert(address);
            }
            stats.scanned_slots += 1;
        }
        for view in &garbage.views {
            if root_hazards.contains(&view.as_ptr().addr()) {
                // SAFETY: only dereference a View this collector actually owns.
                // A stale/unvalidated announcement alone never authorizes access.
                let owned = unsafe { view.as_ref() };
                live.extend(owned.directory.iter().map(|d| d.entry.as_ptr().addr()));
            }
        }
        stats.marked_objects = live.len();
        let mut surviving_objects = Vec::new();
        let mut dead_objects = Vec::new();
        for owner in garbage.objects.drain(..) {
            if live.contains(&owner.0.as_ptr().addr()) {
                surviving_objects.push(owner);
            } else {
                dead_objects.push(owner);
            }
        }
        let mut retained_views = Vec::new();
        for view in garbage.views.drain(..) {
            if root_hazards.contains(&view.as_ptr().addr()) {
                retained_views.push(view);
            } else {
                // SAFETY: this removed View has no full-Root protection at the
                // scan. New acquisition cannot validate it; Entry guards never
                // revisit it. Reconstituting its unique Box is now permitted.
                let mut owned = unsafe { Box::from_raw(view.as_ptr()) };
                for owner in owned.births.drain(..) {
                    if live.contains(&owner.0.as_ptr().addr()) {
                        surviving_objects.push(owner);
                    } else {
                        dead_objects.push(owner);
                    }
                }
                drop(owned); // no K or V remains in this descriptor
                stats.reclaimed_views += 1;
            }
        }
        garbage.views = retained_views;
        garbage.objects = surviving_objects;
        stats.retained_views = garbage.views.len();
        stats.retained_objects = garbage.objects.len()
            + garbage
                .views
                .iter()
                .map(|v| {
                    // SAFETY: these raw owners remain allocated in garbage.views.
                    unsafe { v.as_ref().births.len() }
                })
                .sum::<usize>();
        stats.reclaimed_objects = dead_objects.len();
        drop(guard);
        // User Drop code runs only after all retained ownership is back in the
        // Domain. A destructor panic is post-publication, never a rollback.
        drop(dead_objects);
        stats
    }

    /// Candidate-based collection: a consumed publication edge proves its
    /// removed identities absent from the cut root and every future root.
    /// Only exact Entry guards and collector-owned historical Roots can block.
    #[cfg(feature = "edge-support")]
    pub fn collect(&mut self) -> Collection {
        let domain = self.participant.domain;
        let guard = self.participant.snapshot();
        // SAFETY: the reserved participant slot grants exclusive garbage access.
        let garbage = unsafe { &mut *domain.garbage.get() };
        let mut chain = guard.view().previous.swap(ptr::null_mut(), SeqCst);
        let mut stats = Collection::default();
        if !chain.is_null() {
            garbage.pending.extend_from_slice(&guard.view().removed);
        }
        while let Some(view) = NonNull::new(chain) {
            // SAFETY: the cut uniquely transferred this new predecessor suffix.
            let detached = unsafe { view.as_ref() };
            chain = detached.previous.load(SeqCst);
            if !chain.is_null() {
                garbage.pending.extend_from_slice(&detached.removed);
            }
            // A null previous is a prior-cut boundary. Its removed bytes may
            // name freed/reused addresses and MUST NOT be delivered again.
            garbage.views.push(view);
            stats.detached_views += 1;
        }

        let mut root_hazards = HashSet::new();
        let mut entry_hazards = HashSet::new();
        for slot in &domain.slots {
            let address = slot.certificate.load(SeqCst).addr();
            if address & 1 != 0 {
                entry_hazards.insert(address & !1);
            } else if address != 0 {
                root_hazards.insert(address);
            }
            stats.scanned_slots += 1;
        }
        let mut retained_views = Vec::new();
        for view in garbage.views.drain(..) {
            if root_hazards.contains(&view.as_ptr().addr()) {
                retained_views.push(view);
            } else {
                // SAFETY: no admitted Root permission remains. Projected Entry
                // guards never read this View; moving raw Owners creates no Box
                // alias to a still-borrowed native Entry.
                let mut owned = unsafe { Box::from_raw(view.as_ptr()) };
                for owner in owned.births.drain(..) {
                    garbage.objects.insert(owner.0.as_ptr().addr(), owner);
                    stats.indexed_births += 1;
                }
                drop(owned);
                stats.reclaimed_views += 1;
            }
        }
        garbage.views = retained_views;

        let mut pending = Vec::new();
        let mut dead_objects = Vec::new();
        for death in garbage.pending.drain(..) {
            stats.examined_deaths += 1;
            let address = death.entry.as_ptr().addr();
            let blocked = entry_hazards.contains(&address)
                || garbage.views.iter().any(|view| {
                    stats.historical_queries += 1;
                    // SAFETY: these are retained collector-owned Root views,
                    // never pointers taken directly from an unknown hazard.
                    let directory = &unsafe { view.as_ref() }.directory;
                    let begin = directory.partition_point(|d| d.hash < death.hash);
                    // Cached hashes are copied unchanged with each inherited
                    // identity. Hash only locates a fibre; pointer tests are exact.
                    directory[begin..]
                        .iter()
                        .take_while(|d| d.hash == death.hash)
                        .any(|d| d.entry == death.entry)
                });
            if blocked {
                pending.push(death);
            } else if let Some(owner) = garbage.objects.remove(&address) {
                // The death and owner leave their inventories before user Drop.
                // This consumed edge can never deliver the old address again.
                dead_objects.push(owner);
            } else {
                // Birth ownership and death evidence arrive independently.
                // Preserve evidence until its unique Owner is transferable.
                pending.push(death);
            }
        }
        garbage.pending = pending;
        stats.retained_deaths = garbage.pending.len();
        stats.retained_views = garbage.views.len();
        stats.retained_objects = garbage.objects.len()
            + garbage
                .views
                .iter()
                .map(|v| {
                    // SAFETY: these raw View owners remain in garbage.views.
                    unsafe { v.as_ref().births.len() }
                })
                .sum::<usize>();
        stats.reclaimed_objects = dead_objects.len();
        drop(guard);
        // Retained state is restored before arbitrary native destructor code.
        drop(dead_objects);
        stats
    }
}
