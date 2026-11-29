//! Fixed slots with a dirty-bit inbox and one indexed-heap node per slot.
//!
//! This is a control assembled from established techniques, not a novelty claim.
//! A writer publishes an earlier certificate while holding the slot write lock,
//! then sets that slot's dirty bit. The sole cleaner clears a bit only while
//! holding the same slot lock. A writer after that repair sets the bit again,
//! including in the interval before the cleaner updates its private heap.
//!
//! A delayed-mode sweep is not a global snapshot: overlapping earlier updates may
//! require the next sweep. Every due slot whose state was completed before sweep
//! entry and remains unchanged is discovered by its heap certificate or inbox.
//!
//! `new_eager` is an exact indexed-heap control: writes take maintenance before
//! their leaf, keep the heap accurate, and allocate/scan no dirty bitmap. This
//! deliberately pays a global writer serialization cost, including callbacks.
//! The adaptive constructors switch dense repair to an ordinary full refresh
//! and bottom-up heapify; this is an established priority-queue control.

#![forbid(unsafe_code)]

use crate::{Change, NEVER, Record, SweepStats, encode_deadline, unpoison};
use std::mem::size_of;
use std::sync::atomic::{
    AtomicU64,
    Ordering::{Relaxed, SeqCst},
};
use std::sync::{Mutex, RwLock};

struct Slot<V> {
    record: RwLock<Option<Record<V>>>,
    bound: AtomicU64,
}

#[derive(Clone, Copy)]
struct Node {
    slot: usize,
    deadline: u64,
}

/// A fixed-size heap. There is exactly one node for every stable slot, including
/// empty/nonexpiring slots at `NEVER`; replacements do not accumulate events.
struct Heap {
    nodes: Vec<Node>,
    position: Vec<usize>,
}

impl Heap {
    fn new(n: usize) -> Self {
        Self {
            nodes: (0..n)
                .map(|slot| Node {
                    slot,
                    deadline: NEVER,
                })
                .collect(),
            position: (0..n).collect(),
        }
    }

    fn swap(&mut self, a: usize, b: usize) {
        self.nodes.swap(a, b);
        self.position[self.nodes[a].slot] = a;
        self.position[self.nodes[b].slot] = b;
    }

    fn set(&mut self, slot: usize, deadline: u64, stats: &mut SweepStats) {
        let mut index = self.position[slot];
        stats.index_probes += 2; // inverse position and old node deadline
        let old = self.nodes[index].deadline;
        self.nodes[index].deadline = deadline;
        if deadline < old {
            while index > 0 {
                let parent = (index - 1) / 2;
                stats.index_probes += 1;
                if self.nodes[parent].deadline <= deadline {
                    break;
                }
                self.swap(index, parent);
                index = parent;
            }
        } else if deadline > old {
            self.sift_down(index, deadline, stats);
        }
    }

    fn sift_down(&mut self, mut index: usize, deadline: u64, stats: &mut SweepStats) {
        // A node has children iff index < len/2. This also avoids unchecked
        // multiplication at a leaf near usize's representable limit.
        while index < self.nodes.len() / 2 {
            let left = index * 2 + 1;
            let right = left + 1;
            stats.index_probes += 1;
            let mut child = left;
            if right < self.nodes.len() {
                stats.index_probes += 1;
                if self.nodes[right].deadline < self.nodes[left].deadline {
                    child = right;
                }
            }
            if self.nodes[child].deadline >= deadline {
                break;
            }
            self.swap(index, child);
            index = child;
        }
    }

    /// Restore heap order after an arbitrary batch of node-key replacements.
    /// Swaps retain the slot/inverse bijection. Equal keys require no swapping.
    fn heapify(&mut self, stats: &mut SweepStats) {
        for index in (0..self.nodes.len() / 2).rev() {
            stats.index_probes += 1;
            let deadline = self.nodes[index].deadline;
            self.sift_down(index, deadline, stats);
        }
    }
}

/// Native values in fixed stable slots. The slot number is the lookup key.
///
/// Callbacks borrow protected values and must not re-enter the same store. Their
/// user-visible clock is supplied explicitly; the caller owns the time model.
pub struct InboxSlots<V> {
    slots: Vec<Slot<V>>,
    dirty: Vec<AtomicU64>,
    maintenance: Mutex<Heap>,
    eager: bool,
    rebuild_after: usize,
}

impl<V> InboxSlots<V> {
    pub fn new(n: usize) -> Self {
        Self::with_mode(n, false, false)
    }

    /// An ordinary exact indexed-heap control with globally serialized writes.
    /// Every potentially mutating callback takes maintenance before its leaf;
    /// reads still acquire only their leaf read lock. No dirty bitmap is allocated.
    pub fn new_eager(n: usize) -> Self {
        Self::with_mode(n, true, false)
    }

    /// Deferred inbox control with an O(n) dense-refresh fallback. After T
    /// individual repairs, the next required repair triggers a full scan and
    /// heapify, where T=max(1, ceil(n/(floor(log2(n))+1))) for n>0, and T=1 at n=0.
    /// The threshold is a work-balancing heuristic, not a measured optimum.
    pub fn new_adaptive(n: usize) -> Self {
        Self::with_mode(n, false, true)
    }

    /// Exact eager heap with the same dense-refresh fallback. Eager writers remain
    /// excluded for the entire sweep, including the full scan and heapify.
    pub fn new_eager_adaptive(n: usize) -> Self {
        Self::with_mode(n, true, true)
    }

    fn with_mode(n: usize, eager: bool, adaptive: bool) -> Self {
        Self {
            slots: (0..n)
                .map(|_| Slot {
                    record: RwLock::new(None),
                    bound: AtomicU64::new(NEVER),
                })
                .collect(),
            dirty: if eager {
                Vec::new()
            } else {
                (0..n.div_ceil(64)).map(|_| AtomicU64::new(0)).collect()
            },
            maintenance: Mutex::new(Heap::new(n)),
            eager,
            rebuild_after: if adaptive {
                if n == 0 {
                    1
                } else {
                    n.div_ceil(n.ilog2() as usize + 1)
                }
            } else {
                usize::MAX
            },
        }
    }

    /// Number of addressable stable slots, not the resident/live record count.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn read_at<R>(&self, slot: usize, now: u64, f: impl FnOnce(Option<&V>) -> R) -> R {
        let record = unpoison(self.slots[slot].record.read());
        f(record
            .as_ref()
            .filter(|record| record.is_live(now))
            .map(|record| &record.value))
    }

    /// Publish a replacement and return only the previous live owned value.
    /// An expired previous value is destroyed after releasing all store locks.
    pub fn set_at(&self, slot: usize, now: u64, value: V, deadline: Option<u64>) -> Option<V> {
        let bound = encode_deadline(deadline);
        let old = {
            let mut heap = self.eager.then(|| unpoison(self.maintenance.lock()));
            let mut record = unpoison(self.slots[slot].record.write());
            let old = record.replace(Record { value, deadline });
            self.note_deadline(slot, bound, heap.as_deref_mut());
            old
        };
        old.and_then(|record| record.is_live(now).then_some(record.value))
    }

    pub fn take_at(&self, slot: usize, now: u64) -> Option<V> {
        let old = {
            let mut heap = self.eager.then(|| unpoison(self.maintenance.lock()));
            let mut record = unpoison(self.slots[slot].record.write());
            let old = record.take();
            if let Some(heap) = heap.as_deref_mut() {
                self.note_deadline(slot, NEVER, Some(heap));
            }
            old
        };
        old.and_then(|record| record.is_live(now).then_some(record.value))
    }

    /// Change only a live record's deadline, without cloning/replacing its value.
    pub fn renew_at(&self, slot: usize, now: u64, deadline: Option<u64>) -> bool {
        let bound = encode_deadline(deadline);
        let mut heap = self.eager.then(|| unpoison(self.maintenance.lock()));
        let mut record = unpoison(self.slots[slot].record.write());
        let Some(record) = record.as_mut().filter(|record| record.is_live(now)) else {
            return false;
        };
        record.deadline = deadline;
        self.note_deadline(slot, bound, heap.as_deref_mut());
        true
    }

    /// Run the callback once. A callback panic leaves the staged store state
    /// unchanged; arbitrary interior mutation or external side effects are outside
    /// that promise. Poisoning from that panic does not make the store unusable.
    pub fn update_at<R>(
        &self,
        slot: usize,
        now: u64,
        f: impl FnOnce(Option<&Record<V>>) -> (Change<V>, R),
    ) -> R {
        let (result, old) = {
            let mut heap = self.eager.then(|| unpoison(self.maintenance.lock()));
            let mut record = unpoison(self.slots[slot].record.write());
            let (change, result) = f(record.as_ref().filter(|record| record.is_live(now)));
            let old = match change {
                Change::Keep => None,
                Change::Delete => {
                    let old = record.take();
                    if let Some(heap) = heap.as_deref_mut() {
                        self.note_deadline(slot, NEVER, Some(heap));
                    }
                    old
                }
                Change::Put(value, deadline) => {
                    // Validate before replacing state, including when a callback
                    // returns the reserved NEVER value as a finite deadline.
                    let bound = encode_deadline(deadline);
                    let old = record.replace(Record { value, deadline });
                    self.note_deadline(slot, bound, heap.as_deref_mut());
                    old
                }
            };
            (result, old)
        };
        drop(old);
        result
    }

    /// Called with the leaf held, and with maintenance already held in eager mode.
    fn note_deadline(&self, slot: usize, deadline: u64, heap: Option<&mut Heap>) {
        if let Some(heap) = heap {
            // The eager invariant is equality, so a value-only rewrite need not
            // touch its unchanged heap node or perform a redundant atomic store.
            // Eager mode accesses this field only under maintenance and leaf
            // locks. It is not a lock-free publication certificate in this mode.
            if self.slots[slot].bound.load(Relaxed) != deadline {
                self.slots[slot].bound.store(deadline, Relaxed);
                heap.set(slot, deadline, &mut SweepStats::default());
            }
        } else {
            self.note_earlier(slot, deadline);
        }
    }

    /// Called only while this slot's write guard is held.
    fn note_earlier(&self, slot: usize, deadline: u64) {
        let bound = &self.slots[slot].bound;
        if deadline < bound.load(SeqCst) {
            bound.store(deadline, SeqCst);
            let word = &self.dirty[slot / 64];
            let bit = 1_u64 << (slot % 64);
            // The cleaner cannot clear this slot's bit while this writer owns
            // its leaf. Other slots in the same word use atomic bit operations.
            if word.load(SeqCst) & bit == 0 {
                word.fetch_or(bit, SeqCst);
            }
        }
    }

    /// Read current state and, in delayed mode, clear this notification under its
    /// leaf lock.
    /// The returned key may become stale after unlocking; a subsequent earlier
    /// writer leaves a new inbox notification, which is safe for a later sweep.
    fn repair(&self, slot: usize, now: u64) -> (u64, Option<Record<V>>) {
        let mut record = unpoison(self.slots[slot].record.write());
        let expired = if record.as_ref().is_some_and(|record| !record.is_live(now)) {
            record.take()
        } else {
            None
        };
        let bound = record
            .as_ref()
            .map_or(NEVER, |record| encode_deadline(record.deadline));
        self.slots[slot]
            .bound
            .store(bound, if self.eager { Relaxed } else { SeqCst });
        if !self.eager {
            self.dirty[slot / 64].fetch_and(!(1_u64 << (slot % 64)), SeqCst);
        }
        (bound, expired)
    }

    /// One bulk-refresh step. The heap may be unordered until `heapify`; callers
    /// must retain maintenance and make no root decision during this interval.
    fn refresh_for_rebuild(
        &self,
        slot: usize,
        now: u64,
        heap: &mut Heap,
        stats: &mut SweepStats,
        retired: &mut Vec<Record<V>>,
    ) {
        let (deadline, expired) = self.repair(slot, now);
        stats.examined += 1;
        stats.repaired += 1;
        if let Some(record) = expired {
            retired.push(record);
            stats.removed += 1;
        }
        stats.index_probes += 1; // inverse position; the key is overwritten
        heap.nodes[heap.position[slot]].deadline = deadline;
    }

    /// Refresh every leaf exactly once and rebuild in place. No key array or
    /// secondary timer inventory is allocated. Only retired records accumulate.
    ///
    /// For a refreshed slot, its captured key C is >cutoff or NEVER. A subsequent
    /// writer either keeps C conservative or sets its dirty bit again while
    /// holding that leaf. Refreshing other slots cannot clear this bit. The heap
    /// can be unordered temporarily because maintenance has its sole ownership;
    /// heapify permutes node/key pairs and preserves these coverage witnesses.
    /// All captured keys exceed cutoff, so no further root drain is necessary.
    fn rebuild(
        &self,
        now: u64,
        heap: &mut Heap,
        stats: &mut SweepStats,
        retired: &mut Vec<Record<V>>,
    ) {
        for slot in 0..self.slots.len() {
            self.refresh_for_rebuild(slot, now, heap, stats, retired);
        }
        heap.heapify(stats);
    }

    /// Reclaim records due at `now`, allowing overlapping writers as documented.
    ///
    /// `examined` counts leaf-slot inspections, including empty slots; `repaired`
    /// counts completed leaf repairs; `notifications` counts snapshot dirty bits
    /// visited. `index_probes` counts inbox-word reads and the explicit heap node /
    /// inverse-index reads charged below, not hardware loads or cache misses.
    /// Destructors run after both slot and maintenance locks are released.
    /// Each individual heap-root repair changes its key after `now` or NEVER;
    /// writers cannot modify the heap while maintenance is held. Thus at most
    /// `len()` due-root repairs
    /// occur per call even under continuous renewal/shortening. Lock acquisition
    /// can still block/starve; this is not a wait-free elapsed-time bound.
    ///
    /// Adaptive modes perform at most T individual repairs before a required
    /// next repair switches to n leaf refreshes and O(n) bottom-up heapify. Thus
    /// at most n+T leaves are examined, rather than the nonadaptive D+R<=n bound.
    /// A concurrently reinserted slot can be removed twice across those phases.
    /// Local index/record work is O(ceil(n/64)+T*log(n)+n)=O(n) on fallback;
    /// lock waits and native destructors are outside that instruction-work bound.
    /// `notifications` counts only enumerated snapshot bits, not notifications
    /// incidentally cleared by the full refresh. All leaf work is in `repaired`.
    pub fn sweep_at(&self, now: u64) -> SweepStats {
        let mut stats = SweepStats::default();
        let mut retired = Vec::new();
        {
            let mut heap = unpoison(self.maintenance.lock());
            'individual: {
                for (word_index, word) in self.dirty.iter().enumerate() {
                    stats.index_probes += 1;
                    let mut snapshot = word.load(SeqCst);
                    while snapshot != 0 {
                        if stats.repaired >= self.rebuild_after {
                            self.rebuild(now, &mut heap, &mut stats, &mut retired);
                            break 'individual;
                        }
                        let offset = snapshot.trailing_zeros() as usize;
                        snapshot &= snapshot - 1;
                        let slot = word_index * 64 + offset;
                        stats.notifications += 1;
                        let (deadline, expired) = self.repair(slot, now);
                        stats.examined += 1;
                        stats.repaired += 1;
                        if let Some(record) = expired {
                            retired.push(record);
                            stats.removed += 1;
                        }
                        heap.set(slot, deadline, &mut stats);
                    }
                }
                while let Some(root) = heap.nodes.first().copied() {
                    stats.index_probes += 1;
                    // NEVER is a sentinel even when the supplied cutoff is MAX.
                    if root.deadline == NEVER || root.deadline > now {
                        break;
                    }
                    if stats.repaired >= self.rebuild_after {
                        self.rebuild(now, &mut heap, &mut stats, &mut retired);
                        break;
                    }
                    let (deadline, expired) = self.repair(root.slot, now);
                    stats.examined += 1;
                    stats.repaired += 1;
                    if let Some(record) = expired {
                        retired.push(record);
                        stats.removed += 1;
                    }
                    heap.set(root.slot, deadline, &mut stats);
                }
            }
        }
        drop(retired);
        stats
    }

    /// Auxiliary allocated payload-byte lower bound: bound fields, dirty words,
    /// heap nodes and inverse positions. Excludes locks, records/native payloads,
    /// padding of slot storage, allocator headers and allocations owned by V.
    /// This is not RSS/PSS or a complete store-memory measurement.
    pub fn metadata_bytes(&self) -> usize {
        let heap = unpoison(self.maintenance.lock());
        self.slots.capacity() * size_of::<AtomicU64>()
            + self.dirty.capacity() * size_of::<AtomicU64>()
            + heap.nodes.capacity() * size_of::<Node>()
            + heap.position.capacity() * size_of::<usize>()
    }

    /// Known resident struct/array layout, including inline V, per-slot locks,
    /// bounds, dirty words and the indexed heap. Excludes allocations owned by V,
    /// allocator rounding/headers and the transient retired-value vector in sweep.
    pub fn layout_bytes(&self) -> usize {
        let heap = unpoison(self.maintenance.lock());
        size_of::<Self>()
            + self.slots.capacity() * size_of::<Slot<V>>()
            + self.dirty.capacity() * size_of::<AtomicU64>()
            + heap.nodes.capacity() * size_of::<Node>()
            + heap.position.capacity() * size_of::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    #[test]
    fn adaptive_rebuild_keeps_new_notifications_on_already_refreshed_leaves() {
        let store = InboxSlots::new_adaptive(4);
        for slot in 0..4 {
            store.set_at(slot, 0, slot, Some(100));
        }
        let first_refreshed = Barrier::new(2);
        let writes_finished = Barrier::new(2);
        std::thread::scope(|scope| {
            let cleaner = scope.spawn(|| {
                let mut retired = Vec::new();
                let mut stats = SweepStats::default();
                {
                    let mut heap = unpoison(store.maintenance.lock());
                    // The actual bulk helper refreshes slots in this order. Pause
                    // its first completed step before refreshing the other leaves.
                    store.refresh_for_rebuild(0, 5, &mut heap, &mut stats, &mut retired);
                    assert_eq!(store.dirty[0].load(SeqCst) & 1, 0);
                    first_refreshed.wait();
                    writes_finished.wait();
                    for slot in 1..4 {
                        store.refresh_for_rebuild(slot, 5, &mut heap, &mut stats, &mut retired);
                    }
                    heap.heapify(&mut stats);
                    assert!(heap.nodes.iter().all(|node| node.deadline > 5));
                }
                drop(retired);
                stats
            });
            first_refreshed.wait();
            assert!(store.renew_at(0, 0, Some(5))); // already scanned: remains dirty
            assert!(store.renew_at(3, 0, Some(3))); // not scanned: removed this pass
            writes_finished.wait();
            let stats = cleaner.join().unwrap();
            assert_eq!(stats.examined, 4);
            assert_eq!(stats.removed, 1);
        });
        // Clearing slots 1..3 did not erase slot 0's same-word notification.
        assert_eq!(store.dirty[0].load(SeqCst), 1);
        assert_eq!(store.slots[0].bound.load(SeqCst), 5);
        let followup = store.sweep_at(5);
        assert_eq!(followup.notifications, 1);
        assert_eq!(followup.removed, 1);
        assert_eq!(store.sweep_at(100).removed, 2);
    }

    #[test]
    fn bottom_up_heapify_restores_order_and_inverse_after_arbitrary_batch() {
        let mut random = 0xd91a_3e74_5f82_c607_u64;
        for n in [0, 1, 2, 3, 4, 65, 1000] {
            let mut heap = Heap::new(n);
            let mut stats = SweepStats::default();
            for slot in (0..n).rev() {
                heap.set(slot, slot as u64, &mut stats);
            }
            let mut expected = vec![NEVER; n];
            for (slot, deadline) in expected.iter_mut().enumerate() {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                *deadline = if random & 7 == 0 { NEVER } else { random >> 8 };
                heap.nodes[heap.position[slot]].deadline = *deadline;
            }
            stats = SweepStats::default();
            heap.heapify(&mut stats);
            assert!(stats.index_probes <= 4 * n);
            assert_eq!(
                heap.nodes.first().map(|node| node.deadline),
                expected.iter().min().copied()
            );
            for (position, node) in heap.nodes.iter().enumerate() {
                assert_eq!(heap.position[node.slot], position);
                assert_eq!(node.deadline, expected[node.slot]);
                if position > 0 {
                    assert!(heap.nodes[(position - 1) / 2].deadline <= node.deadline);
                }
            }
        }
    }

    #[test]
    fn eager_heap_is_exact_and_has_no_inbox_allocation() {
        let store = InboxSlots::new_eager(65);
        assert_eq!(store.dirty.capacity(), 0);
        store.set_at(0, 0, 7, Some(20));
        store.set_at(64, 0, 8, Some(10));
        assert!(store.renew_at(0, 0, Some(5)));
        assert!(store.renew_at(64, 0, None));
        {
            let heap = unpoison(store.maintenance.lock());
            for (slot, leaf) in store.slots.iter().enumerate() {
                let record = unpoison(leaf.record.read());
                let exact = record
                    .as_ref()
                    .map_or(NEVER, |record| encode_deadline(record.deadline));
                assert_eq!(leaf.bound.load(SeqCst), exact);
                assert_eq!(heap.nodes[heap.position[slot]].deadline, exact);
            }
        }
        let nothing_due = store.sweep_at(0);
        assert_eq!(nothing_due.notifications, 0);
        assert_eq!(nothing_due.index_probes, 1); // one root; no dirty-word scan
        assert_eq!(nothing_due.examined, 0);
        assert_eq!(store.take_at(0, 0), Some(7));
        assert_eq!(store.sweep_at(100).removed, 0);
        store.update_at(64, 0, |_| (Change::Delete, ()));
        assert_eq!(store.slots[64].bound.load(SeqCst), NEVER);
        let heap = unpoison(store.maintenance.lock());
        assert!(heap.nodes.iter().all(|node| node.deadline == NEVER));
    }

    #[test]
    fn writer_after_clear_before_heap_update_remains_notified() {
        let store = InboxSlots::new(1);
        store.set_at(0, 0, 7, Some(100));
        let cleared = Barrier::new(2);
        let lowered = Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut heap = unpoison(store.maintenance.lock());
                assert_eq!(store.dirty[0].load(SeqCst), 1);
                let (deadline, expired) = store.repair(0, 0);
                assert_eq!(deadline, 100);
                assert!(expired.is_none());
                assert_eq!(store.dirty[0].load(SeqCst), 0);
                cleared.wait();
                lowered.wait();
                // This is the real sweep's unlocked-leaf/private-heap window.
                heap.set(0, deadline, &mut SweepStats::default());
            });
            cleared.wait();
            assert!(store.renew_at(0, 0, Some(5)));
            lowered.wait();
        });
        assert_eq!(store.slots[0].bound.load(SeqCst), 5);
        assert_eq!(store.dirty[0].load(SeqCst), 1);
        let stats = store.sweep_at(5);
        assert_eq!(stats.notifications, 1);
        assert_eq!(stats.removed, 1);
        assert_eq!(store.read_at(0, 5, |value| value.copied()), None);
        assert_eq!(store.dirty[0].load(SeqCst), 0);
    }

    #[test]
    fn clearing_one_bit_preserves_same_word_notifications() {
        let store = InboxSlots::new(65);
        for slot in [0, 1, 63, 64] {
            store.set_at(slot, 0, slot, Some(4));
        }
        let (deadline, old) = store.repair(0, 0);
        assert_eq!(deadline, 4);
        assert!(old.is_none());
        assert_eq!(store.dirty[0].load(SeqCst), (1 << 1) | (1 << 63));
        assert_eq!(store.dirty[1].load(SeqCst), 1);
        // Complete the private heap part of the transition before public sweep.
        unpoison(store.maintenance.lock()).set(0, deadline, &mut SweepStats::default());
        assert_eq!(store.sweep_at(4).removed, 4);
    }

    #[test]
    fn heap_order_and_inverse_survive_bidirectional_changes() {
        let mut heap = Heap::new(65);
        let mut stats = SweepStats::default();
        let mut random = 0x8765_4321_1234_5678_u64;
        let mut expected = [NEVER; 65];
        for _ in 0..10_000 {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let slot = (random % 65) as usize;
            let value = if random & 7 == 0 { NEVER } else { random >> 8 };
            expected[slot] = value;
            heap.set(slot, value, &mut stats);
            assert_eq!(heap.nodes[0].deadline, *expected.iter().min().unwrap());
            for (position, node) in heap.nodes.iter().enumerate() {
                assert_eq!(heap.position[node.slot], position);
                assert_eq!(node.deadline, expected[node.slot]);
                if position > 0 {
                    assert!(heap.nodes[(position - 1) / 2].deadline <= node.deadline);
                }
            }
        }
    }
}
