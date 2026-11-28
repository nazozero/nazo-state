//! Sequential components for the spacetime research experiment.
//!
//! These structures have the same explicit logical-time semantics. They are
//! not concurrent stores and provide no persistence or transaction protocol.
//! The deterministic hasher is for reproducible experiments, not hostile keys.
#![forbid(unsafe_code)]

pub mod cohort;
pub mod singleton;

use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};

/// Placement adversary shared by the experiments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Partition {
    #[default]
    Uniform,
    /// Every key occupies cell zero, but table hashes remain well distributed.
    Concentrated,
    /// Every key has the same table hash and occupies cell zero.
    Colliding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreConfig {
    pub cells: usize,
    pub partition: Partition,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            cells: 256,
            partition: Partition::Uniform,
        }
    }
}

impl StoreConfig {
    fn validate(self) {
        assert!(
            self.cells.is_power_of_two(),
            "cells must be a nonzero power of two"
        );
    }

    fn hasher(self) -> FixedBuildHasher {
        FixedBuildHasher {
            collide: self.partition == Partition::Colliding,
        }
    }
}

const HASH_SEED: u64 = 0x9e37_79b9_7f4a_7c15;

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// The same deterministic cell mapping used by all cell-based components.
/// `config.cells` must be a nonzero power of two, as required by constructors.
#[inline]
pub fn cell_for(key: u64, config: StoreConfig) -> usize {
    match config.partition {
        Partition::Uniform => ((mix(key ^ HASH_SEED) >> 32) as usize) & (config.cells - 1),
        Partition::Concentrated | Partition::Colliding => 0,
    }
}

#[derive(Clone, Copy)]
struct FixedBuildHasher {
    collide: bool,
}

impl BuildHasher for FixedBuildHasher {
    type Hasher = FixedHasher;

    fn build_hasher(&self) -> Self::Hasher {
        FixedHasher {
            state: HASH_SEED,
            collide: self.collide,
        }
    }
}

struct FixedHasher {
    state: u64,
    collide: bool,
}

impl Hasher for FixedHasher {
    fn finish(&self) -> u64 {
        if self.collide { 0 } else { mix(self.state) }
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.state = (self.state ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.state = value ^ HASH_SEED;
    }
}

type Map<T> = HashMap<u64, T, FixedBuildHasher>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SweepStats {
    /// Resident records visited, not empty buckets or machine memory loads.
    pub examined: usize,
    pub removed: usize,
    /// Flat/scan: cells considered. Tree: due leaf cells actually scanned.
    /// Heap: zero, because it has no spatial cells.
    pub cells: usize,
    /// Logical auxiliary-index slot changes during this sweep, not CPU stores.
    pub summary_writes: usize,
    /// Eligibility probes of certificates/heap roots, not all maintenance loads.
    pub summary_reads: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    /// Cumulative logical auxiliary-index slot changes since reset_metrics.
    pub summary_writes: usize,
    /// Certificate count, or heap entry count for HeapStore.
    pub summary_nodes: usize,
    /// Sum of HashMap::capacity() values; not a byte or raw-bucket measurement.
    pub table_capacity: usize,
    pub resident: usize,
    /// Heap entries; zero for components without per-record timer entries.
    pub timer_nodes: usize,
}

/// Shared volatile semantics. Time is an explicit u64 logical instant.
///
/// `None` means no deadline. `Some(u64::MAX)` is a finite deadline, and is
/// expired at `now == u64::MAX`. Renew only succeeds for a currently live key;
/// the replacement deadline may be earlier than now, causing immediate expiry.
/// Remove is physical and returns even an expired resident value.
pub trait StateStore {
    fn put(&mut self, key: u64, value: u64, deadline: Option<u64>);
    fn renew(&mut self, key: u64, deadline: Option<u64>, now: u64) -> bool;
    fn get(&self, key: u64, now: u64) -> Option<&u64>;
    fn remove(&mut self, key: u64) -> Option<u64>;
    fn sweep(&mut self, now: u64) -> SweepStats;
    fn len(&self) -> usize;
    fn metrics(&self) -> Metrics;
    fn reset_metrics(&mut self);

    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Debug)]
struct Record {
    value: u64,
    deadline: Option<u64>,
}

impl Record {
    fn live(&self, now: u64) -> bool {
        self.deadline.is_none_or(|deadline| now < deadline)
    }
}

/// Minimum with None interpreted as positive infinity, not as u64::MAX.
fn minimum(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

fn due(bound: Option<u64>, now: u64) -> bool {
    bound.is_some_and(|deadline| deadline <= now)
}

struct Cells {
    maps: Vec<Map<Record>>,
    config: StoreConfig,
    resident: usize,
}

impl Cells {
    fn new(config: StoreConfig) -> Self {
        config.validate();
        Self {
            maps: (0..config.cells)
                .map(|_| HashMap::with_hasher(config.hasher()))
                .collect(),
            config,
            resident: 0,
        }
    }

    fn put(&mut self, key: u64, value: u64, deadline: Option<u64>) -> usize {
        let cell = cell_for(key, self.config);
        if self.maps[cell]
            .insert(key, Record { value, deadline })
            .is_none()
        {
            self.resident += 1;
        }
        cell
    }

    fn renew(&mut self, key: u64, deadline: Option<u64>, now: u64) -> Option<usize> {
        let cell = cell_for(key, self.config);
        let record = self.maps[cell].get_mut(&key)?;
        if !record.live(now) {
            return None;
        }
        record.deadline = deadline;
        Some(cell)
    }

    fn get(&self, key: u64, now: u64) -> Option<&u64> {
        self.maps[cell_for(key, self.config)]
            .get(&key)
            .filter(|record| record.live(now))
            .map(|record| &record.value)
    }

    fn remove(&mut self, key: u64) -> Option<u64> {
        let record = self.maps[cell_for(key, self.config)].remove(&key)?;
        self.resident -= 1;
        Some(record.value)
    }

    fn scan(&mut self, cell: usize, now: u64, stats: &mut SweepStats) -> Option<u64> {
        let table = &mut self.maps[cell];
        let before = table.len();
        stats.examined += before;
        let mut next = None;
        table.retain(|_, record| {
            if record.live(now) {
                next = minimum(next, record.deadline);
                true
            } else {
                false
            }
        });
        let removed = before - table.len();
        stats.removed += removed;
        self.resident -= removed;
        next
    }

    fn metrics(&self) -> Metrics {
        Metrics {
            resident: self.resident,
            table_capacity: self.maps.iter().map(HashMap::capacity).sum(),
            ..Metrics::default()
        }
    }
}

/// Reference scan: same cell/key placement, no expiration index.
pub struct ScanStore {
    cells: Cells,
}

impl ScanStore {
    pub fn new(config: StoreConfig) -> Self {
        Self {
            cells: Cells::new(config),
        }
    }
}

impl StateStore for ScanStore {
    fn put(&mut self, key: u64, value: u64, deadline: Option<u64>) {
        self.cells.put(key, value, deadline);
    }

    fn renew(&mut self, key: u64, deadline: Option<u64>, now: u64) -> bool {
        self.cells.renew(key, deadline, now).is_some()
    }

    fn get(&self, key: u64, now: u64) -> Option<&u64> {
        self.cells.get(key, now)
    }

    fn remove(&mut self, key: u64) -> Option<u64> {
        self.cells.remove(key)
    }

    fn sweep(&mut self, now: u64) -> SweepStats {
        let mut stats = SweepStats::default();
        for cell in 0..self.cells.config.cells {
            stats.cells += 1;
            self.cells.scan(cell, now, &mut stats);
        }
        stats
    }

    fn len(&self) -> usize {
        self.cells.resident
    }

    fn metrics(&self) -> Metrics {
        self.cells.metrics()
    }

    fn reset_metrics(&mut self) {}
}

/// Baseline shape: one conservative lower-bound deadline per spatial cell.
pub struct FlatStore {
    cells: Cells,
    minima: Vec<Option<u64>>,
    writes: usize,
}

impl FlatStore {
    pub fn new(config: StoreConfig) -> Self {
        Self {
            cells: Cells::new(config),
            minima: vec![None; config.cells],
            writes: 0,
        }
    }

    fn set_bound(&mut self, cell: usize, next: Option<u64>) {
        if self.minima[cell] != next {
            self.minima[cell] = next;
            self.writes += 1;
        }
    }

    fn lower(&mut self, cell: usize, deadline: Option<u64>) {
        self.set_bound(cell, minimum(self.minima[cell], deadline));
    }
}

impl StateStore for FlatStore {
    fn put(&mut self, key: u64, value: u64, deadline: Option<u64>) {
        let cell = self.cells.put(key, value, deadline);
        self.lower(cell, deadline);
    }

    fn renew(&mut self, key: u64, deadline: Option<u64>, now: u64) -> bool {
        if let Some(cell) = self.cells.renew(key, deadline, now) {
            self.lower(cell, deadline);
            true
        } else {
            false
        }
    }

    fn get(&self, key: u64, now: u64) -> Option<&u64> {
        self.cells.get(key, now)
    }

    fn remove(&mut self, key: u64) -> Option<u64> {
        // Leaving an early certificate is safe; no stale per-key timer remains.
        self.cells.remove(key)
    }

    fn sweep(&mut self, now: u64) -> SweepStats {
        let before = self.writes;
        let mut stats = SweepStats::default();
        for cell in 0..self.cells.config.cells {
            stats.cells += 1;
            stats.summary_reads += 1;
            if due(self.minima[cell], now) {
                let next = self.cells.scan(cell, now, &mut stats);
                self.set_bound(cell, next);
            }
        }
        stats.summary_writes = self.writes - before;
        stats
    }

    fn len(&self) -> usize {
        self.cells.resident
    }

    fn metrics(&self) -> Metrics {
        Metrics {
            summary_writes: self.writes,
            summary_nodes: self.minima.len(),
            ..self.cells.metrics()
        }
    }

    fn reset_metrics(&mut self) {
        self.writes = 0;
    }
}

/// The flat-cell component plus one global minimum certificate.
///
/// The global value is the minimum of the conservative leaf certificates.
/// Renewal/deletion may leave both levels early. A non-due global certificate
/// skips every cell; a due one uses the ordinary flat scan and rebuilds the
/// global minimum in the same leaf pass. This comparator tests whether a
/// no-due speedup needs a tree or only one extra aggregate field.
pub struct GlobalFlatStore {
    flat: FlatStore,
    global: Option<u64>,
    global_writes: usize,
}

impl GlobalFlatStore {
    pub fn new(config: StoreConfig) -> Self {
        Self {
            flat: FlatStore::new(config),
            global: None,
            global_writes: 0,
        }
    }

    fn set_global(&mut self, next: Option<u64>) {
        if self.global != next {
            self.global = next;
            self.global_writes += 1;
        }
    }

    fn lower_global(&mut self, deadline: Option<u64>) {
        self.set_global(minimum(self.global, deadline));
    }
}

impl StateStore for GlobalFlatStore {
    fn put(&mut self, key: u64, value: u64, deadline: Option<u64>) {
        self.flat.put(key, value, deadline);
        self.lower_global(deadline);
    }

    fn renew(&mut self, key: u64, deadline: Option<u64>, now: u64) -> bool {
        if self.flat.renew(key, deadline, now) {
            self.lower_global(deadline);
            true
        } else {
            false
        }
    }

    fn get(&self, key: u64, now: u64) -> Option<&u64> {
        self.flat.get(key, now)
    }

    fn remove(&mut self, key: u64) -> Option<u64> {
        self.flat.remove(key)
    }

    fn sweep(&mut self, now: u64) -> SweepStats {
        let mut stats = SweepStats {
            summary_reads: 1,
            ..SweepStats::default()
        };
        if !due(self.global, now) {
            return stats;
        }
        let before = self.flat.writes + self.global_writes;
        let mut next_global = None;
        for cell in 0..self.flat.cells.config.cells {
            stats.cells += 1;
            stats.summary_reads += 1;
            if due(self.flat.minima[cell], now) {
                let next = self.flat.cells.scan(cell, now, &mut stats);
                self.flat.set_bound(cell, next);
            }
            next_global = minimum(next_global, self.flat.minima[cell]);
        }
        self.set_global(next_global);
        stats.summary_writes = self.flat.writes + self.global_writes - before;
        stats
    }

    fn len(&self) -> usize {
        self.flat.len()
    }

    fn metrics(&self) -> Metrics {
        let mut metrics = self.flat.metrics();
        metrics.summary_nodes += 1;
        metrics.summary_writes += self.global_writes;
        metrics
    }

    fn reset_metrics(&mut self) {
        self.flat.reset_metrics();
        self.global_writes = 0;
    }
}

/// A binary minimum hierarchy over the same conservative cell certificates.
/// Internal bounds are exact minima of child bounds, not exact key deadlines.
pub struct TreeStore {
    cells: Cells,
    bounds: Vec<Option<u64>>,
    leaf_start: usize,
    writes: usize,
}

impl TreeStore {
    pub fn new(config: StoreConfig) -> Self {
        Self {
            cells: Cells::new(config),
            bounds: vec![None; config.cells * 2 - 1],
            leaf_start: config.cells - 1,
            writes: 0,
        }
    }

    fn set_node(&mut self, node: usize, next: Option<u64>) -> bool {
        if self.bounds[node] == next {
            false
        } else {
            self.bounds[node] = next;
            self.writes += 1;
            true
        }
    }

    fn lower(&mut self, cell: usize, deadline: Option<u64>) {
        let mut node = self.leaf_start + cell;
        let next = minimum(self.bounds[node], deadline);
        if !self.set_node(node, next) {
            return;
        }
        while node != 0 {
            node = (node - 1) / 2;
            let next = minimum(self.bounds[node * 2 + 1], self.bounds[node * 2 + 2]);
            if !self.set_node(node, next) {
                break;
            }
        }
    }

    fn visit(&mut self, node: usize, now: u64, stats: &mut SweepStats) {
        stats.summary_reads += 1;
        if !due(self.bounds[node], now) {
            return;
        }
        if node >= self.leaf_start {
            stats.cells += 1;
            let next = self.cells.scan(node - self.leaf_start, now, stats);
            self.set_node(node, next);
        } else {
            let left = node * 2 + 1;
            let right = left + 1;
            self.visit(left, now, stats);
            self.visit(right, now, stats);
            self.set_node(node, minimum(self.bounds[left], self.bounds[right]));
        }
    }
}

impl StateStore for TreeStore {
    fn put(&mut self, key: u64, value: u64, deadline: Option<u64>) {
        let cell = self.cells.put(key, value, deadline);
        self.lower(cell, deadline);
    }

    fn renew(&mut self, key: u64, deadline: Option<u64>, now: u64) -> bool {
        if let Some(cell) = self.cells.renew(key, deadline, now) {
            self.lower(cell, deadline);
            true
        } else {
            false
        }
    }

    fn get(&self, key: u64, now: u64) -> Option<&u64> {
        self.cells.get(key, now)
    }

    fn remove(&mut self, key: u64) -> Option<u64> {
        self.cells.remove(key)
    }

    fn sweep(&mut self, now: u64) -> SweepStats {
        let before = self.writes;
        let mut stats = SweepStats::default();
        self.visit(0, now, &mut stats);
        stats.summary_writes = self.writes - before;
        stats
    }

    fn len(&self) -> usize {
        self.cells.resident
    }

    fn metrics(&self) -> Metrics {
        Metrics {
            summary_writes: self.writes,
            summary_nodes: self.bounds.len(),
            ..self.cells.metrics()
        }
    }

    fn reset_metrics(&mut self) {
        self.writes = 0;
    }
}

struct HeapRecord {
    key: u64,
    value: u64,
    deadline: Option<u64>,
    heap_position: Option<usize>,
}

/// Indexed binary heap with exactly one timer per finite resident deadline.
/// Keys map to arena slots; heap moves update slot back-pointers directly.
/// Deleted slots are reused and no old timer can survive removal/replacement.
pub struct HeapStore {
    index: Map<usize>,
    slots: Vec<Option<HeapRecord>>,
    free: Vec<usize>,
    heap: Vec<usize>,
    writes: usize,
}

impl HeapStore {
    pub fn new(config: StoreConfig) -> Self {
        config.validate();
        Self {
            index: HashMap::with_hasher(config.hasher()),
            slots: Vec::new(),
            free: Vec::new(),
            heap: Vec::new(),
            writes: 0,
        }
    }

    fn record(&self, slot: usize) -> &HeapRecord {
        self.slots[slot].as_ref().unwrap()
    }

    fn record_mut(&mut self, slot: usize) -> &mut HeapRecord {
        self.slots[slot].as_mut().unwrap()
    }

    fn earlier(&self, left: usize, right: usize) -> bool {
        let left = self.record(self.heap[left]);
        let right = self.record(self.heap[right]);
        // The API does not order keys with the same expiration. Breaking ties
        // by key would impose unnecessary heap repair on equal-deadline bursts.
        left.deadline.unwrap() < right.deadline.unwrap()
    }

    fn swap(&mut self, left: usize, right: usize) {
        self.heap.swap(left, right);
        let left_slot = self.heap[left];
        let right_slot = self.heap[right];
        self.record_mut(left_slot).heap_position = Some(left);
        self.record_mut(right_slot).heap_position = Some(right);
        // Two heap slots and two arena back-pointers, not CPU-store counts.
        self.writes += 4;
    }

    fn sift_up(&mut self, mut position: usize) {
        while position != 0 {
            let parent = (position - 1) / 2;
            if !self.earlier(position, parent) {
                break;
            }
            self.swap(position, parent);
            position = parent;
        }
    }

    fn sift_down(&mut self, mut position: usize) {
        loop {
            let left = position * 2 + 1;
            if left >= self.heap.len() {
                return;
            }
            let right = left + 1;
            let child = if right < self.heap.len() && self.earlier(right, left) {
                right
            } else {
                left
            };
            if !self.earlier(child, position) {
                return;
            }
            self.swap(child, position);
            position = child;
        }
    }

    fn repair(&mut self, position: usize) {
        if position != 0 && self.earlier(position, (position - 1) / 2) {
            self.sift_up(position);
        } else {
            self.sift_down(position);
        }
    }

    fn add_timer(&mut self, slot: usize) {
        let position = self.heap.len();
        self.heap.push(slot);
        self.record_mut(slot).heap_position = Some(position);
        self.writes += 2;
        self.sift_up(position);
    }

    fn remove_timer(&mut self, position: usize) {
        let removed = self.heap[position];
        let last = self.heap.pop().unwrap();
        self.record_mut(removed).heap_position = None;
        self.writes += 2; // Remove one heap slot and clear one back-pointer.
        if position < self.heap.len() {
            self.heap[position] = last;
            self.record_mut(last).heap_position = Some(position);
            self.writes += 2;
            self.repair(position);
        }
    }

    fn set_deadline(&mut self, slot: usize, deadline: Option<u64>) {
        let position = self.record(slot).heap_position;
        self.record_mut(slot).deadline = deadline;
        match (position, deadline) {
            (None, None) => {}
            (None, Some(_)) => self.add_timer(slot),
            (Some(position), None) => self.remove_timer(position),
            (Some(position), Some(_)) => self.repair(position),
        }
    }

    fn retire(&mut self, slot: usize) -> u64 {
        if let Some(position) = self.record(slot).heap_position {
            self.remove_timer(position);
        }
        let record = self.slots[slot].take().unwrap();
        self.free.push(slot);
        record.value
    }
}

impl StateStore for HeapStore {
    fn put(&mut self, key: u64, value: u64, deadline: Option<u64>) {
        if let Some(&slot) = self.index.get(&key) {
            self.record_mut(slot).value = value;
            self.set_deadline(slot, deadline);
        } else {
            let slot = if let Some(slot) = self.free.pop() {
                slot
            } else {
                self.slots.push(None);
                self.slots.len() - 1
            };
            self.slots[slot] = Some(HeapRecord {
                key,
                value,
                deadline,
                heap_position: None,
            });
            self.index.insert(key, slot);
            if deadline.is_some() {
                self.add_timer(slot);
            }
        }
    }

    fn renew(&mut self, key: u64, deadline: Option<u64>, now: u64) -> bool {
        let Some(&slot) = self.index.get(&key) else {
            return false;
        };
        if self
            .record(slot)
            .deadline
            .is_some_and(|deadline| now >= deadline)
        {
            return false;
        }
        self.set_deadline(slot, deadline);
        true
    }

    fn get(&self, key: u64, now: u64) -> Option<&u64> {
        let slot = *self.index.get(&key)?;
        let record = self.record(slot);
        record
            .deadline
            .is_none_or(|deadline| now < deadline)
            .then_some(&record.value)
    }

    fn remove(&mut self, key: u64) -> Option<u64> {
        let slot = self.index.remove(&key)?;
        Some(self.retire(slot))
    }

    fn sweep(&mut self, now: u64) -> SweepStats {
        let before = self.writes;
        let mut stats = SweepStats::default();
        while let Some(&slot) = self.heap.first() {
            stats.summary_reads += 1;
            if self.record(slot).deadline.unwrap() > now {
                break;
            }
            let key = self.record(slot).key;
            self.index.remove(&key);
            self.retire(slot);
            stats.examined += 1;
            stats.removed += 1;
        }
        stats.summary_writes = self.writes - before;
        stats
    }

    fn len(&self) -> usize {
        self.index.len()
    }

    fn metrics(&self) -> Metrics {
        Metrics {
            summary_writes: self.writes,
            summary_nodes: self.heap.len(),
            table_capacity: self.index.capacity(),
            resident: self.index.len(),
            timer_nodes: self.heap.len(),
        }
    }

    fn reset_metrics(&mut self) {
        self.writes = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stores(config: StoreConfig) -> Vec<Box<dyn StateStore>> {
        vec![
            Box::new(ScanStore::new(config)),
            Box::new(FlatStore::new(config)),
            Box::new(GlobalFlatStore::new(config)),
            Box::new(TreeStore::new(config)),
            Box::new(HeapStore::new(config)),
        ]
    }

    #[test]
    fn maximum_deadline_is_finite_and_none_is_infinite() {
        for mut store in stores(StoreConfig::default()) {
            store.put(1, 7, Some(u64::MAX));
            store.put(2, 9, None);
            assert_eq!(store.get(1, u64::MAX - 1), Some(&7));
            assert_eq!(store.get(1, u64::MAX), None);
            assert_eq!(store.get(2, u64::MAX), Some(&9));
            assert_eq!(store.sweep(u64::MAX).removed, 1);
            assert_eq!(store.len(), 1);
        }
    }

    #[test]
    fn renewal_shortening_boundary_and_physical_removal_agree() {
        for mut store in stores(StoreConfig {
            cells: 1,
            partition: Partition::Uniform,
        }) {
            store.put(1, 7, Some(10));
            assert!(!store.renew(1, Some(20), 10));
            assert_eq!(store.remove(1), Some(7));
            store.put(1, 8, None);
            assert!(store.renew(1, Some(3), 4));
            assert_eq!(store.get(1, 4), None);
            assert_eq!(store.sweep(4).removed, 1);
            store.put(1, 9, Some(100));
            assert!(store.renew(1, None, 5));
            assert_eq!(store.sweep(u64::MAX).removed, 0);
            assert_eq!(store.get(1, u64::MAX), Some(&9));
        }
    }

    #[test]
    fn stale_minima_do_not_remove_renewed_or_reinserted_values() {
        for mut store in stores(StoreConfig {
            cells: 8,
            partition: Partition::Concentrated,
        }) {
            store.put(1, 7, Some(10));
            assert!(store.renew(1, Some(20), 9));
            assert_eq!(store.sweep(10).removed, 0);
            assert_eq!(store.get(1, 19), Some(&7));
            assert_eq!(store.remove(1), Some(7));
            store.put(1, 11, None);
            assert_eq!(store.sweep(20).removed, 0);
            assert_eq!(store.get(1, u64::MAX), Some(&11));
        }
    }

    #[test]
    fn full_hash_collisions_preserve_key_identity() {
        let config = StoreConfig {
            cells: 16,
            partition: Partition::Colliding,
        };
        for mut store in stores(config) {
            for key in 0..128 {
                store.put(key, key * 3, Some(100 + key));
            }
            for key in 0..128 {
                assert_eq!(store.get(key, 0), Some(&(key * 3)));
            }
            for key in (0..128).step_by(3) {
                assert!(store.renew(key, None, 0));
            }
            for key in (0..128).step_by(7) {
                assert_eq!(store.remove(key), Some(key * 3));
                store.put(key, key * 5, Some(u64::MAX));
            }
            store.sweep(500);
            for key in 0..128 {
                let expected = if key % 7 == 0 {
                    Some(key * 5)
                } else if key % 3 == 0 {
                    Some(key * 3)
                } else {
                    None
                };
                assert_eq!(store.get(key, 500).copied(), expected);
            }
        }
    }

    #[test]
    fn empty_cells_are_skipped_by_one_tree_root_probe() {
        let config = StoreConfig {
            cells: 1024,
            partition: Partition::Uniform,
        };
        let flat = FlatStore::new(config).sweep(10);
        let tree = TreeStore::new(config).sweep(10);
        assert_eq!(flat.summary_reads, 1024);
        assert_eq!(tree.summary_reads, 1);
        assert_eq!(tree.cells, 0);
        assert_eq!(tree.examined, 0);
    }

    #[test]
    fn a_global_certificate_skips_empty_and_not_yet_due_cells_with_one_probe() {
        let config = StoreConfig {
            cells: 1024,
            partition: Partition::Uniform,
        };
        let mut store = GlobalFlatStore::new(config);
        assert_eq!(store.metrics().summary_nodes, 1025);
        for now in [0, u64::MAX] {
            let stats = store.sweep(now);
            assert_eq!(stats.summary_reads, 1);
            assert_eq!(stats.cells, 0);
            assert_eq!(stats.examined, 0);
            assert_eq!(stats.summary_writes, 0);
        }
        store.put(1, 7, Some(u64::MAX));
        store.put(2, 9, None);
        let stats = store.sweep(u64::MAX - 1);
        assert_eq!(stats.summary_reads, 1);
        assert_eq!(stats.cells, 0);
        assert_eq!(stats.examined, 0);
        assert_eq!(store.get(1, u64::MAX), None);
        assert_eq!(store.sweep(u64::MAX).removed, 1);
        assert_eq!(store.get(2, u64::MAX), Some(&9));
        assert_eq!(store.global, None);
        assert_eq!(store.sweep(u64::MAX).summary_reads, 1);
    }

    #[test]
    fn stale_global_and_leaf_minima_repair_without_removing_renewed_values() {
        let config = StoreConfig {
            cells: 4,
            partition: Partition::Concentrated,
        };
        let mut store = GlobalFlatStore::new(config);
        store.put(1, 7, Some(10));
        store.put(2, 9, Some(30));
        assert!(store.renew(1, Some(20), 9));
        assert_eq!(store.remove(2), Some(9));
        assert_eq!(store.global, Some(10));
        store.reset_metrics();
        let stats = store.sweep(10);
        assert_eq!(stats.removed, 0);
        assert_eq!(stats.examined, 1);
        assert_eq!(stats.cells, 4);
        assert_eq!(stats.summary_reads, 5);
        assert_eq!(stats.summary_writes, 2); // One leaf and the global field.
        assert_eq!(store.metrics().summary_writes, 2);
        assert_eq!(store.global, Some(20));
        assert_eq!(store.sweep(19).summary_reads, 1);
        assert_eq!(store.remove(1), Some(7));
        store.put(1, 11, None);
        assert_eq!(store.sweep(20).removed, 0);
        assert_eq!(store.global, None);
        assert_eq!(store.get(1, u64::MAX), Some(&11));
    }

    #[test]
    fn shorter_deadlines_lower_both_certificates_and_failed_renewal_changes_neither() {
        let mut store = GlobalFlatStore::new(StoreConfig {
            cells: 8,
            partition: Partition::Uniform,
        });
        store.put(1, 7, Some(100));
        store.reset_metrics();
        assert!(store.renew(1, Some(5), 0));
        assert_eq!(store.global, Some(5));
        assert_eq!(store.metrics().summary_writes, 2);
        assert_eq!(store.get(1, 4), Some(&7));
        assert_eq!(store.get(1, 5), None);
        store.reset_metrics();
        assert!(!store.renew(1, Some(0), 5));
        assert_eq!(store.global, Some(5));
        assert_eq!(store.metrics().summary_writes, 0);
        assert_eq!(store.sweep(5).removed, 1);
        assert_eq!(store.global, None);
        store.put(2, 9, Some(50));
        store.put(3, 11, Some(0));
        assert_eq!(store.global, Some(0));
        assert_eq!(store.sweep(0).removed, 1);
        assert_eq!(store.global, Some(50));
        assert_eq!(store.get(2, 0), Some(&9));
    }

    #[test]
    fn concentrated_renewal_still_forces_a_full_cell_scan() {
        let config = StoreConfig {
            cells: 256,
            partition: Partition::Concentrated,
        };
        let mut flat = FlatStore::new(config);
        let mut tree = TreeStore::new(config);
        for store in [&mut flat as &mut dyn StateStore, &mut tree] {
            for key in 0..256 {
                store.put(key, key, None);
            }
            assert!(store.renew(0, Some(10), 0));
            assert!(store.renew(0, Some(20), 9));
            let stats = store.sweep(10);
            assert_eq!(stats.removed, 0);
            assert_eq!(stats.examined, 256);
        }
    }

    fn validate_heap(store: &HeapStore) {
        let mut timers = 0;
        for (&key, &slot) in &store.index {
            let record = store.record(slot);
            assert_eq!(record.key, key);
            if record.deadline.is_some() {
                timers += 1;
                let position = record.heap_position.unwrap();
                assert_eq!(store.heap[position], slot);
            } else {
                assert_eq!(record.heap_position, None);
            }
        }
        assert_eq!(timers, store.heap.len());
        for position in 1..store.heap.len() {
            assert!(!store.earlier(position, (position - 1) / 2));
        }
        for &slot in &store.free {
            assert!(store.slots[slot].is_none());
        }
        assert_eq!(store.slots.len(), store.index.len() + store.free.len());
    }

    #[test]
    fn heap_reuses_slots_and_repairs_both_directions_without_stale_timers() {
        let config = StoreConfig {
            cells: 16,
            partition: Partition::Uniform,
        };
        let mut heap = HeapStore::new(config);
        let mut oracle = ScanStore::new(config);
        let mut random = 0xa54f_f53a_5f1d_36f1u64;
        let mut now = 0;
        for step in 0..10_000 {
            random = mix(random.wrapping_add(HASH_SEED));
            let key = random % 64;
            let deadline = match (random >> 8) % 5 {
                0 => None,
                1 => Some(u64::MAX),
                _ => Some(now + (random >> 16) % 50),
            };
            match (random >> 32) % 5 {
                0 | 1 => {
                    heap.put(key, random, deadline);
                    oracle.put(key, random, deadline);
                }
                2 => assert_eq!(
                    heap.renew(key, deadline, now),
                    oracle.renew(key, deadline, now)
                ),
                3 => assert_eq!(heap.remove(key), oracle.remove(key)),
                _ => {
                    now += 1;
                    assert_eq!(heap.sweep(now).removed, oracle.sweep(now).removed);
                }
            }
            validate_heap(&heap);
            assert_eq!(heap.len(), oracle.len());
            if step % 100 == 0 {
                for key in 0..64 {
                    assert_eq!(heap.get(key, now), oracle.get(key, now));
                }
            }
        }
        assert_eq!(heap.sweep(u64::MAX).removed, oracle.sweep(u64::MAX).removed);
        validate_heap(&heap);
    }

    #[test]
    fn equal_deadlines_need_no_key_order_or_heap_swaps() {
        let count = 128usize;
        let mut heap = HeapStore::new(StoreConfig::default());
        // Descending keys would force needless sift-up with a key tie-break.
        for key in (0..count as u64).rev() {
            heap.put(key, key * 3, Some(100));
        }
        validate_heap(&heap);
        assert_eq!(heap.metrics().timer_nodes, count);
        assert_eq!(heap.metrics().summary_writes, count * 2);
        heap.reset_metrics();
        for key in 0..count as u64 {
            assert!(heap.renew(key, Some(100), 0));
            assert_eq!(heap.get(key, 99), Some(&(key * 3)));
        }
        assert_eq!(heap.metrics().summary_writes, 0);
        assert_eq!(heap.sweep(99).removed, 0);
        let stats = heap.sweep(100);
        assert_eq!(stats.removed, count);
        assert_eq!(stats.examined, count);
        // Root replacement and its back-pointer require constant work per
        // removal; equal priorities cause no additional sift swaps.
        assert_eq!(stats.summary_writes, count * 4 - 2);
        assert!(heap.is_empty());
        assert_eq!(heap.metrics().timer_nodes, 0);
        validate_heap(&heap);
    }
}
