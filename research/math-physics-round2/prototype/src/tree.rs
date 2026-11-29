//! A staged conservative tournament. This adapts established minimum-tree
//! techniques; see PRIOR_ART.md. It is blocking, not a novel lock-free object.

use crate::{Change, NEVER, Record, SweepStats, encode_deadline, unpoison};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, RwLock};

pub struct TreeSlots<V> {
    cells: Vec<RwLock<Option<Record<V>>>>,
    bounds: Vec<AtomicU64>,
    gates: Vec<Mutex<()>>,
    base: usize,
    flat: bool,
}

impl<V> TreeSlots<V> {
    pub fn new(n: usize) -> Self {
        let base = n.max(1).next_power_of_two();
        Self {
            cells: (0..n).map(|_| RwLock::new(None)).collect(),
            bounds: (0..2 * base).map(|_| AtomicU64::new(NEVER)).collect(),
            gates: (0..base).map(|_| Mutex::new(())).collect(),
            base,
            flat: false,
        }
    }

    /// Strong global-minimum/flat-leaf control: one root gate, no hierarchy.
    /// A quiet sweep is also constant-work here, so that shortcut alone cannot
    /// be credited to the binary tree. A due-root repair reads all leaf bounds.
    pub fn new_flat(n: usize) -> Self {
        if n <= 1 {
            return Self::new(n);
        }
        Self {
            cells: (0..n).map(|_| RwLock::new(None)).collect(),
            bounds: (0..n + 2).map(|_| AtomicU64::new(NEVER)).collect(),
            gates: (0..2).map(|_| Mutex::new(())).collect(),
            base: 2,
            flat: true,
        }
    }

    fn parent(&self, node: usize) -> usize {
        if self.flat {
            usize::from(node > 1)
        } else {
            node / 2
        }
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Called with the leaf write guard held. A lowered certificate is staged
    /// before publication and must traverse every ancestor, even if a numeric
    /// minimum there does not change. An unchanged value alone is not evidence
    /// that a competing pending propagation has reached the root.
    fn prepare(&self, slot: usize, deadline: u64) {
        let leaf = self.base + slot;
        if deadline >= self.bounds[leaf].load(SeqCst) {
            return;
        }
        self.bounds[leaf].store(deadline, SeqCst);
        let mut parent = self.parent(leaf);
        while parent != 0 {
            let gate = unpoison(self.gates[parent].lock());
            if deadline < self.bounds[parent].load(SeqCst) {
                self.bounds[parent].store(deadline, SeqCst);
            }
            drop(gate);
            parent = self.parent(parent);
        }
    }

    pub fn read_at<R>(&self, slot: usize, now: u64, f: impl FnOnce(Option<&V>) -> R) -> R {
        let guard = unpoison(self.cells[slot].read());
        f(guard.as_ref().filter(|r| r.is_live(now)).map(|r| &r.value))
    }

    pub fn set_at(&self, slot: usize, now: u64, value: V, deadline: Option<u64>) -> Option<V> {
        let bound = encode_deadline(deadline);
        let mut guard = unpoison(self.cells[slot].write());
        self.prepare(slot, bound);
        let old = guard.replace(Record { value, deadline });
        drop(guard);
        old.filter(|r| r.is_live(now)).map(|r| r.value)
    }

    pub fn take_at(&self, slot: usize, now: u64) -> Option<V> {
        let mut guard = unpoison(self.cells[slot].write());
        let old = guard.take();
        drop(guard);
        old.filter(|r| r.is_live(now)).map(|r| r.value)
    }

    pub fn renew_at(&self, slot: usize, now: u64, deadline: Option<u64>) -> bool {
        let bound = encode_deadline(deadline);
        let mut guard = unpoison(self.cells[slot].write());
        let Some(record) = guard.as_mut().filter(|r| r.is_live(now)) else {
            return false;
        };
        self.prepare(slot, bound);
        record.deadline = deadline;
        true
    }

    pub fn update_at<R>(
        &self,
        slot: usize,
        now: u64,
        f: impl FnOnce(Option<&Record<V>>) -> (Change<V>, R),
    ) -> R {
        let mut guard = unpoison(self.cells[slot].write());
        let (change, result) = f(guard.as_ref().filter(|r| r.is_live(now)));
        let retired = match change {
            Change::Keep => None,
            Change::Delete => guard.take(),
            Change::Put(value, deadline) => {
                self.prepare(slot, encode_deadline(deadline));
                guard.replace(Record { value, deadline })
            }
        };
        drop(guard);
        drop(retired);
        result
    }

    fn visit(&self, node: usize, now: u64, stats: &mut SweepStats, retired: &mut Vec<Record<V>>) {
        stats.index_probes += 1;
        let lower = self.bounds[node].load(SeqCst);
        if lower == NEVER || lower > now {
            return;
        }
        if node >= self.base {
            let slot = node - self.base;
            if slot >= self.cells.len() {
                return;
            }
            let mut guard = unpoison(self.cells[slot].write());
            stats.examined += 1;
            let old = if guard.as_ref().is_some_and(|r| !r.is_live(now)) {
                stats.removed += 1;
                guard.take()
            } else {
                None
            };
            let exact = guard
                .as_ref()
                .map_or(NEVER, |r| encode_deadline(r.deadline));
            self.bounds[node].store(exact, SeqCst);
            stats.repaired += 1;
            drop(guard);
            if let Some(old) = old {
                retired.push(old);
            }
        } else {
            let children = if self.flat {
                2..self.bounds.len()
            } else {
                2 * node..2 * node + 2
            };
            for child in children.clone() {
                self.visit(child, now, stats, retired);
            }
            // Never acquire a child lock while holding this gate: writers
            // retain a leaf lock while gating ancestors in the other direction.
            let gate = unpoison(self.gates[node].lock());
            let mut bound = NEVER;
            for child in children {
                bound = bound.min(self.bounds[child].load(SeqCst));
                stats.index_probes += 1;
            }
            self.bounds[node].store(bound, SeqCst);
            drop(gate);
        }
    }

    /// A weak maintenance traversal, not a multi-record snapshot. Concurrent
    /// mutations may defer work to another call. Each deletion rechecks the
    /// current record under its lock at the supplied cutoff.
    pub fn sweep_at(&self, now: u64) -> SweepStats {
        let mut stats = SweepStats::default();
        let mut retired = Vec::new();
        self.visit(1, now, &mut stats, &mut retired);
        drop(retired);
        stats
    }

    /// Exact allocated capacities for explicit index arrays, excluding cells,
    /// allocator overhead, native value allocations and thread/kernel resources.
    pub fn metadata_bytes(&self) -> usize {
        self.bounds.capacity() * size_of::<AtomicU64>()
            + self.gates.capacity() * size_of::<Mutex<()>>()
    }

    pub fn layout_bytes(&self) -> usize {
        size_of::<Self>()
            + self.metadata_bytes()
            + self.cells.capacity() * size_of::<RwLock<Option<Record<V>>>>()
    }

    /// Diagnostic requiring externally established quiescence. This is not an
    /// atomic snapshot, and is intentionally excluded from measured hot paths.
    pub fn assert_quiescent_bounds(&self) {
        for (slot, cell) in self.cells.iter().enumerate() {
            let guard = unpoison(cell.read());
            let deadline = guard
                .as_ref()
                .map_or(NEVER, |r| encode_deadline(r.deadline));
            let mut node = self.base + slot;
            while node != 0 {
                assert!(self.bounds[node].load(SeqCst) <= deadline);
                node = self.parent(node);
            }
        }
    }
}
