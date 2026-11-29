//! Exact logical-time expiration controls. Not a concurrent or durable engine.
mod time;

use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, hash_map::DefaultHasher};
use std::hash::BuildHasherDefault;
use std::hint::black_box;
use std::mem::size_of;
use std::time::Instant;
use time::wheel::{Stack, Wheel};

type Key = [u8; 16];
type Map<H> = HashMap<Key, Record<H>, BuildHasherDefault<DefaultHasher>>;
const NONE: usize = usize::MAX;
const FAR: u64 = 1 << 34;

#[derive(Debug)]
struct NativeValue {
    sequence: u64,
    bytes: [u8; 32],
}
impl NativeValue {
    fn new(sequence: u64) -> Self {
        let mut bytes = [0; 32];
        for (i, part) in bytes.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            part.copy_from_slice(&mix(sequence ^ i as u64).to_le_bytes());
        }
        Self { sequence, bytes }
    }
}

struct Record<H> {
    value: NativeValue,
    deadline: Option<u64>,
    handle: H,
}
impl<H> Record<H> {
    fn live(&self, now: u64) -> bool {
        self.deadline.is_none_or(|d| now < d)
    }
}

#[derive(Default)]
struct Reclaim {
    examined: u64,
    removed: u64,
}

trait ExpiryIndex: Default {
    type Handle: Copy;
    fn empty_handle() -> Self::Handle;
    fn replace(&mut self, handle: Self::Handle, key: Key, deadline: Option<u64>) -> Self::Handle;
    fn sweep(&mut self, records: &mut Map<Self::Handle>, now: u64, counts: &mut Reclaim);
    fn metrics(&self) -> Value;
}

#[derive(Default)]
struct Direct {
    lower: Option<u64>,
}
impl ExpiryIndex for Direct {
    type Handle = ();
    fn empty_handle() {}
    fn replace(&mut self, _: (), _: Key, deadline: Option<u64>) {
        if let Some(d) = deadline {
            self.lower = Some(self.lower.map_or(d, |old| old.min(d)));
        }
    }
    fn sweep(&mut self, records: &mut Map<()>, now: u64, counts: &mut Reclaim) {
        if self.lower.is_none_or(|d| now < d) {
            return;
        }
        counts.examined += records.len() as u64;
        let before = records.len();
        let mut next = None;
        records.retain(|_, record| {
            if let Some(d) = record.deadline {
                if d <= now {
                    return false;
                }
                next = Some(next.map_or(d, |old: u64| old.min(d)));
            }
            true
        });
        self.lower = next;
        counts.removed += (before - records.len()) as u64;
    }
    fn metrics(&self) -> Value {
        json!({"lower":self.lower,"auxiliary_active":usize::from(self.lower.is_some()),
            "auxiliary_capacity":0,"index_struct_bytes":size_of::<Self>(),"record_bytes":size_of::<Record<()>>()})
    }
}

#[derive(Debug)]
struct HeapNode {
    key: Key,
    deadline: u64,
    position: usize,
}

#[derive(Default)]
struct IndexedHeap {
    nodes: Vec<Option<HeapNode>>,
    free: Vec<usize>,
    heap: Vec<usize>,
}
impl IndexedHeap {
    fn deadline(&self, position: usize) -> u64 {
        self.nodes[self.heap[position]].as_ref().unwrap().deadline
    }
    fn swap(&mut self, a: usize, b: usize) {
        self.heap.swap(a, b);
        self.nodes[self.heap[a]].as_mut().unwrap().position = a;
        self.nodes[self.heap[b]].as_mut().unwrap().position = b;
    }
    fn repair(&mut self, mut position: usize) {
        if position > 0 && self.deadline(position) < self.deadline((position - 1) / 2) {
            while position > 0 {
                let parent = (position - 1) / 2;
                if self.deadline(parent) <= self.deadline(position) {
                    break;
                }
                self.swap(position, parent);
                position = parent;
            }
        } else {
            loop {
                let left = position * 2 + 1;
                if left >= self.heap.len() {
                    break;
                }
                let right = left + 1;
                let child = if right < self.heap.len() && self.deadline(right) < self.deadline(left)
                {
                    right
                } else {
                    left
                };
                if self.deadline(position) <= self.deadline(child) {
                    break;
                }
                self.swap(position, child);
                position = child;
            }
        }
    }
    fn remove(&mut self, id: usize) -> HeapNode {
        let position = self.nodes[id].as_ref().unwrap().position;
        let removed = self.heap.swap_remove(position);
        debug_assert_eq!(removed, id);
        if position < self.heap.len() {
            self.nodes[self.heap[position]].as_mut().unwrap().position = position;
            self.repair(position);
        }
        let node = self.nodes[id].take().unwrap();
        self.free.push(id);
        node
    }
}
impl ExpiryIndex for IndexedHeap {
    type Handle = usize;
    fn empty_handle() -> usize {
        NONE
    }
    fn replace(&mut self, handle: usize, key: Key, deadline: Option<u64>) -> usize {
        match (handle, deadline) {
            (NONE, None) => NONE,
            (id, None) => {
                self.remove(id);
                NONE
            }
            (NONE, Some(d)) => {
                let node = HeapNode {
                    key,
                    deadline: d,
                    position: self.heap.len(),
                };
                let id = if let Some(id) = self.free.pop() {
                    self.nodes[id] = Some(node);
                    id
                } else {
                    self.nodes.push(Some(node));
                    self.nodes.len() - 1
                };
                self.heap.push(id);
                self.repair(self.heap.len() - 1);
                id
            }
            (id, Some(d)) => {
                let node = self.nodes[id].as_mut().unwrap();
                node.deadline = d;
                let position = node.position;
                self.repair(position);
                id
            }
        }
    }
    fn sweep(&mut self, records: &mut Map<usize>, now: u64, counts: &mut Reclaim) {
        while !self.heap.is_empty() && self.deadline(0) <= now {
            let node = self.remove(self.heap[0]);
            let record = records.remove(&node.key).unwrap();
            debug_assert_eq!(record.deadline, Some(node.deadline));
            counts.examined += 1;
            counts.removed += 1;
        }
    }
    fn metrics(&self) -> Value {
        json!({"auxiliary_active":self.heap.len(),"auxiliary_capacity":self.nodes.capacity(),
            "node_capacity":self.nodes.capacity(),"free_capacity":self.free.capacity(),
            "heap_capacity":self.heap.capacity(),"node_bytes":size_of::<Option<HeapNode>>(),
            "index_struct_bytes":size_of::<Self>(),"record_bytes":size_of::<Record<usize>>(),
            "stale_timers":0})
    }
}

#[derive(Debug)]
struct WheelNode {
    key: Key,
    deadline: u64,
    prev: usize,
    next: usize,
}
#[derive(Debug)]
struct Links {
    head: usize,
}
impl Default for Links {
    fn default() -> Self {
        Self { head: NONE }
    }
}
impl Stack for Links {
    type Owned = usize;
    type Borrowed = usize;
    type Store = Vec<Option<WheelNode>>;
    fn is_empty(&self) -> bool {
        self.head == NONE
    }
    fn push(&mut self, id: usize, store: &mut Self::Store) {
        let node = store[id].as_mut().unwrap();
        node.prev = NONE;
        node.next = self.head;
        if self.head != NONE {
            store[self.head].as_mut().unwrap().prev = id;
        }
        self.head = id;
    }
    fn pop(&mut self, store: &mut Self::Store) -> Option<usize> {
        if self.head == NONE {
            None
        } else {
            let id = self.head;
            self.remove(&id, store);
            Some(id)
        }
    }
    fn peek(&self) -> Option<usize> {
        (self.head != NONE).then_some(self.head)
    }
    fn peek_earliest(&self, store: &Self::Store) -> Option<usize> {
        let mut best = self.peek()?;
        let mut current = store[best].as_ref().unwrap().next;
        while current != NONE {
            let node = store[current].as_ref().unwrap();
            if node.deadline < store[best].as_ref().unwrap().deadline {
                best = current;
            }
            current = node.next;
        }
        Some(best)
    }
    fn remove(&mut self, id: &usize, store: &mut Self::Store) {
        let node = store[*id].as_mut().unwrap();
        let (prev, next) = (node.prev, node.next);
        node.prev = NONE;
        node.next = NONE;
        if prev == NONE {
            debug_assert_eq!(self.head, *id);
            self.head = next;
        } else {
            store[prev].as_mut().unwrap().next = next;
        }
        if next != NONE {
            store[next].as_mut().unwrap().prev = prev;
        }
    }
    fn when(id: &usize, store: &Self::Store) -> u64 {
        store[*id].as_ref().unwrap().deadline
    }
}

struct TokioWheel {
    wheel: Wheel<Links>,
    nodes: Vec<Option<WheelNode>>,
    free: Vec<usize>,
}
impl Default for TokioWheel {
    fn default() -> Self {
        Self {
            wheel: Wheel::new(),
            nodes: Vec::new(),
            free: Vec::new(),
        }
    }
}
impl ExpiryIndex for TokioWheel {
    type Handle = usize;
    fn empty_handle() -> usize {
        NONE
    }
    fn replace(&mut self, handle: usize, key: Key, deadline: Option<u64>) -> usize {
        if handle != NONE {
            self.wheel.remove(&handle, &mut self.nodes);
        }
        if let Some(d) = deadline {
            let id = if handle != NONE {
                handle
            } else if let Some(id) = self.free.pop() {
                id
            } else {
                self.nodes.push(None);
                self.nodes.len() - 1
            };
            self.nodes[id] = Some(WheelNode {
                key,
                deadline: d,
                prev: NONE,
                next: NONE,
            });
            // Caller only schedules future entries. No range clipping or tick rounding.
            self.wheel.insert(d, id, &mut self.nodes).unwrap();
            id
        } else {
            if handle != NONE {
                self.nodes[handle] = None;
                self.free.push(handle);
            }
            NONE
        }
    }
    fn sweep(&mut self, records: &mut Map<usize>, now: u64, counts: &mut Reclaim) {
        while let Some(id) = self.wheel.poll(now, &mut self.nodes) {
            let node = self.nodes[id].take().unwrap();
            self.free.push(id);
            let record = records.remove(&node.key).unwrap();
            debug_assert_eq!(record.deadline, Some(node.deadline));
            debug_assert!(node.deadline <= now);
            counts.examined += 1;
            counts.removed += 1;
        }
    }
    fn metrics(&self) -> Value {
        json!({"auxiliary_active":self.nodes.len()-self.free.len(),"auxiliary_capacity":self.nodes.capacity(),
            "node_capacity":self.nodes.capacity(),"free_capacity":self.free.capacity(),
            "node_bytes":size_of::<Option<WheelNode>>(),"index_struct_bytes":size_of::<Self>(),
            "record_bytes":size_of::<Record<usize>>(),"fixed_levels":6,"slots_per_level":64,
            "elapsed":self.wheel.elapsed(),"stale_timers":0})
    }
}

struct Model<I: ExpiryIndex> {
    records: Map<I::Handle>,
    index: I,
    reclaimed: Reclaim,
}
impl<I: ExpiryIndex> Model<I> {
    fn new(n: usize) -> Self {
        Self {
            records: Map::with_capacity_and_hasher(n, Default::default()),
            index: I::default(),
            reclaimed: Reclaim::default(),
        }
    }
    fn put(&mut self, key: Key, sequence: u64, deadline: Option<u64>, now: u64) {
        // Eagerly materialize an already-expired overwrite in every control.
        if deadline.is_some_and(|d| d <= now) {
            if let Some(old) = self.records.remove(&key) {
                self.index.replace(old.handle, key, None);
            }
            return;
        }
        let new_handle = match self.records.get_mut(&key) {
            Some(record) => {
                if record.deadline != deadline {
                    record.handle = self.index.replace(record.handle, key, deadline);
                }
                record.value = NativeValue::new(sequence);
                record.deadline = deadline;
                return;
            }
            None => self.index.replace(I::empty_handle(), key, deadline),
        };
        self.records.insert(
            key,
            Record {
                value: NativeValue::new(sequence),
                deadline,
                handle: new_handle,
            },
        );
    }
    fn renew(&mut self, key: Key, deadline: Option<u64>, now: u64) -> bool {
        let Some(record) = self.records.get_mut(&key).filter(|r| r.live(now)) else {
            return false;
        };
        if deadline.is_some_and(|d| d <= now) {
            let record = self.records.remove(&key).unwrap();
            self.index.replace(record.handle, key, None);
        } else if record.deadline != deadline {
            record.handle = self.index.replace(record.handle, key, deadline);
            record.deadline = deadline;
        }
        true
    }
    fn execute(&mut self, op: Op) -> u64 {
        match op.kind {
            Kind::Read => self
                .records
                .get(&op.key)
                .filter(|r| r.live(op.now))
                .map_or(0, |r| r.value.sequence.wrapping_add(1)),
            Kind::Renew => u64::from(self.renew(op.key, op.deadline, op.now)),
            Kind::Put => {
                self.put(op.key, op.sequence, op.deadline, op.now);
                0
            }
            Kind::Sweep => {
                let before = self.reclaimed.removed;
                self.index
                    .sweep(&mut self.records, op.now, &mut self.reclaimed);
                self.reclaimed.removed - before
            }
        }
    }
    fn exact_state(&self) -> Vec<(Key, u64, [u8; 32], Option<u64>)> {
        let mut state: Vec<_> = self
            .records
            .iter()
            .map(|(k, r)| (*k, r.value.sequence, r.value.bytes, r.deadline))
            .collect();
        state.sort_unstable_by_key(|r| r.0);
        state
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Read,
    Renew,
    Put,
    Sweep,
}
impl Kind {
    fn index(self) -> usize {
        match self {
            Self::Read => 0,
            Self::Renew => 1,
            Self::Put => 2,
            Self::Sweep => 3,
        }
    }
}
#[derive(Clone, Copy, Debug)]
struct Op {
    kind: Kind,
    key: Key,
    now: u64,
    deadline: Option<u64>,
    sequence: u64,
}
fn key(i: usize) -> Key {
    let mut result = [0; 16];
    result[..8].copy_from_slice(&(i as u64).to_le_bytes());
    result[8..].copy_from_slice(&mix(i as u64).to_le_bytes());
    result
}
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn step(random: &mut u64) -> u64 {
    *random ^= *random << 13;
    *random ^= *random >> 7;
    *random ^= *random << 17;
    *random
}

fn initial_deadline(work: &str, i: usize) -> Option<u64> {
    match work {
        "renew-min" if i == 0 => Some(1),
        "renew-min" | "renew-far" | "cancel" => Some(FAR),
        _ => None,
    }
}

fn trace(work: &str, n: usize, requested: usize) -> Vec<Op> {
    let mut result = Vec::with_capacity(requested + n * 2 + 1);
    let mut now = 0u64;
    let mut random = 0x9368_21e5_47ac_19bdu64;
    let push = |out: &mut Vec<Op>, kind, index, now, deadline, sequence| {
        out.push(Op {
            kind,
            key: key(index),
            now,
            deadline,
            sequence,
        });
    };
    while result.len() < requested {
        let i = step(&mut random) as usize % n;
        match work {
            "no-ttl" => {
                for j in 0..511 {
                    let target = step(&mut random) as usize % n;
                    let kind = if j % 8 == 0 { Kind::Renew } else { Kind::Read };
                    push(&mut result, kind, target, now, None, 0);
                }
                now += 1;
                push(&mut result, Kind::Sweep, 0, now, None, 0);
            }
            "sparse" => {
                push(&mut result, Kind::Renew, i, now, Some(now + 1), 0);
                push(&mut result, Kind::Read, i, now, None, 0);
                now += 1;
                push(&mut result, Kind::Sweep, 0, now, None, 0);
                push(&mut result, Kind::Put, i, now, None, i as u64);
            }
            "burst" => {
                for j in 0..n {
                    push(&mut result, Kind::Renew, j, now, Some(now + 1), 0);
                }
                now += 1;
                push(&mut result, Kind::Sweep, 0, now, None, 0);
                for j in 0..n {
                    push(&mut result, Kind::Put, j, now, None, j as u64);
                }
            }
            "renew-min" => {
                push(&mut result, Kind::Renew, 0, now, Some(now + 2), 0);
                now += 1;
                push(&mut result, Kind::Sweep, 0, now, None, 0);
            }
            "renew-far" => {
                for _ in 0..511 {
                    let target = step(&mut random) as usize % n;
                    let deadline = FAR + result.len() as u64 + 1;
                    push(&mut result, Kind::Renew, target, now, Some(deadline), 0);
                }
                now += 1;
                push(&mut result, Kind::Sweep, 0, now, None, 0);
            }
            "cancel" => {
                for _ in 0..128 {
                    let target = step(&mut random) as usize % n;
                    push(&mut result, Kind::Renew, target, now, None, 0);
                    push(&mut result, Kind::Read, target, now, None, 0);
                    push(&mut result, Kind::Renew, target, now, Some(FAR + now), 0);
                    push(&mut result, Kind::Read, target, now, None, 0);
                }
                now += 1;
                push(&mut result, Kind::Sweep, 0, now, None, 0);
            }
            _ => panic!("work must be no-ttl|sparse|burst|renew-min|renew-far|cancel"),
        }
    }
    // No open expiry obligation is hidden at the end. This sweep is included in
    // both throughput and latency passes, and retains permanent residents.
    let final_now = FAR + result.len() as u64 + 1;
    push(&mut result, Kind::Sweep, 0, final_now, None, 0);
    result
}

type ExpectedState = Vec<(Key, u64, [u8; 32], Option<u64>)>;
fn oracle(n: usize, work: &str, trace: &[Op]) -> (u64, ExpectedState) {
    let mut map: BTreeMap<Key, (u64, Option<u64>)> = (0..n)
        .map(|i| (key(i), (i as u64, initial_deadline(work, i))))
        .collect();
    let mut checksum = 0u64;
    for op in trace {
        let value = match op.kind {
            Kind::Read => map
                .get(&op.key)
                .filter(|(_, d)| d.is_none_or(|d| op.now < d))
                .map_or(0, |(v, _)| v.wrapping_add(1)),
            Kind::Renew => {
                if let Some((_, d)) = map
                    .get_mut(&op.key)
                    .filter(|(_, d)| d.is_none_or(|d| op.now < d))
                {
                    *d = op.deadline;
                    if op.deadline.is_some_and(|d| d <= op.now) {
                        map.remove(&op.key);
                    }
                    1
                } else {
                    0
                }
            }
            Kind::Put => {
                if op.deadline.is_some_and(|d| d <= op.now) {
                    map.remove(&op.key);
                } else {
                    map.insert(op.key, (op.sequence, op.deadline));
                }
                0
            }
            Kind::Sweep => {
                let before = map.len();
                map.retain(|_, (_, d)| d.is_none_or(|d| op.now < d));
                (before - map.len()) as u64
            }
        };
        checksum = checksum.rotate_left(7).wrapping_add(value);
    }
    let state = map
        .into_iter()
        .map(|(k, (v, d))| (k, v, NativeValue::new(v).bytes, d))
        .collect();
    (checksum, state)
}

fn cpu_ns() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Initialized writable output; measures this entire single-threaded process.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) },
        0
    );
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
fn memory() -> Value {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let field = |s: &str, name: &str| -> Option<u64> {
        s.lines().find_map(|line| {
            line.strip_prefix(name)?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
    };
    json!({"rss_kib":field(&status,"VmRSS:"),"pss_kib":field(&rollup,"Pss:"),
        "lifetime_rss_peak_kib":field(&status,"VmHWM:")})
}
fn quantiles(samples: &[u64]) -> Value {
    if samples.is_empty() {
        return Value::Null;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let n = sorted.len();
    let q = |a: usize, b: usize| sorted[(n * a).div_ceil(b) - 1];
    json!({"samples":n,"p50_ns":q(1,2),"p95_ns":q(95,100),"p99_ns":q(99,100),
        "p999_ns":(n>=100_000).then(||q(999,1000)),"max_ns":sorted[n-1],
        "method":"nearest rank, no timer subtraction; closed-loop component service time"})
}

fn histogram(samples: &[u64]) -> Vec<(u64, usize)> {
    let mut counts = BTreeMap::new();
    for &ns in samples {
        *counts.entry(ns).or_insert(0usize) += 1;
    }
    counts.into_iter().collect()
}

fn run<I: ExpiryIndex>(engine: &str, work: &str, n: usize, requested: usize, latency: bool) {
    let ops = trace(work, n, requested);
    let (expected_checksum, expected_state) = oracle(n, work, &ops);
    let baseline_memory = memory();
    let mut store = Model::<I>::new(n);
    let setup_start = Instant::now();
    for i in 0..n {
        store.put(key(i), i as u64, initial_deadline(work, i), 0);
    }
    let setup_ns = setup_start.elapsed().as_nanos() as u64;
    let initial_index = store.index.metrics();
    let populated_memory = memory();
    let mut samples = Vec::with_capacity(if latency { ops.len() } else { 0 });
    let mut checksum = 0u64;
    let cpu_start = cpu_ns();
    let start = Instant::now();
    for &op in &ops {
        let stamp = latency.then(Instant::now);
        let output = black_box(store.execute(black_box(op)));
        if let Some(stamp) = stamp {
            samples.push(stamp.elapsed().as_nanos() as u64);
        }
        checksum = checksum.rotate_left(7).wrapping_add(output);
    }
    let elapsed_ns = start.elapsed().as_nanos() as u64;
    let process_cpu_ns = cpu_ns() - cpu_start;
    let completed_memory = memory();
    let final_index = store.index.metrics();
    let final_map_capacity = store.records.capacity();
    assert_eq!(checksum, expected_checksum, "complete trace return oracle");
    assert_eq!(
        store.exact_state(),
        expected_state,
        "exact final resident and native payload oracle"
    );
    let final_residents = store.records.len();
    let reclaim = json!({"examined":store.reclaimed.examined,"removed":store.reclaimed.removed});
    let drop_start = Instant::now();
    drop(store);
    let drop_ns = drop_start.elapsed().as_nanos() as u64;
    let post_drop_memory = memory();
    let mut counts = [0usize; 4];
    let mut per_kind: [Vec<u64>; 4] = std::array::from_fn(|_| Vec::new());
    for (i, op) in ops.iter().enumerate() {
        counts[op.kind.index()] += 1;
        if latency {
            per_kind[op.kind.index()].push(samples[i]);
        }
    }
    println!(
        "{}",
        json!({"engine":engine,"work":work,"keys":n,"requested_operations":requested,
        "operations":ops.len(),"phase":if latency{"latency"}else{"throughput"},
        "operation_counts":{"read":counts[0],"renew":counts[1],"put":counts[2],"sweep":counts[3]},
        "elapsed_ns":elapsed_ns,"ns_per_operation":elapsed_ns as f64/ops.len() as f64,
        "operations_per_second":ops.len() as f64*1e9/elapsed_ns as f64,
        "process_cpu_ns":process_cpu_ns,"cpu_ns_per_operation":process_cpu_ns as f64/ops.len() as f64,
        "latency":quantiles(&samples),"latency_by_kind":{"read":quantiles(&per_kind[0]),
            "renew":quantiles(&per_kind[1]),"put":quantiles(&per_kind[2]),"sweep":quantiles(&per_kind[3])},
        "histograms_ns":{"read":histogram(&per_kind[0]),"renew":histogram(&per_kind[1]),
            "put":histogram(&per_kind[2]),"sweep":histogram(&per_kind[3])},
        "setup_ns":setup_ns,"drop_ns":drop_ns,"checksum":checksum,"oracle":"passed: trace return checksum plus exact final key/value bytes/deadline/residency",
        "initial_index":initial_index,"final_index":final_index,"final_map_capacity":final_map_capacity,
        "final_residents":final_residents,"reclaim":reclaim,
        "memory":{"baseline":baseline_memory,"populated":populated_memory,"completed":completed_memory,"post_drop":post_drop_memory},
        "logical_tick":"integer nanosecond, no rounding or wall-clock reads; scheduled horizon <2^36 ticks",
        "scope":"single-thread native TTL/index component, not full Store/transaction/durability performance"})
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        6,
        "direct|heap|wheel work keys requested_ops throughput|latency"
    );
    let n: usize = args[3].parse().unwrap();
    let requested: usize = args[4].parse().unwrap();
    assert!(n > 0 && requested > 0 && requested < (1 << 30));
    let latency = match args[5].as_str() {
        "throughput" => false,
        "latency" => true,
        _ => panic!("invalid phase"),
    };
    match args[1].as_str() {
        "direct" => run::<Direct>(&args[1], &args[2], n, requested, latency),
        "heap" => run::<IndexedHeap>(&args[1], &args[2], n, requested, latency),
        "wheel" => run::<TokioWheel>(&args[1], &args[2], n, requested, latency),
        _ => panic!("invalid engine"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check<I: ExpiryIndex>(n: usize, work: &str, ops: &[Op]) {
        let mut model = Model::<I>::new(n);
        for i in 0..n {
            model.put(key(i), i as u64, initial_deadline(work, i), 0);
        }
        let mut checksum = 0u64;
        for (j, op) in ops.iter().enumerate() {
            checksum = checksum.rotate_left(7).wrapping_add(model.execute(*op));
            let (expected, state) = oracle(n, work, &ops[..=j]);
            assert_eq!(checksum, expected, "prefix {j}, {work}, {op:?}");
            assert_eq!(model.exact_state(), state, "prefix {j}, {work}, {op:?}");
        }
    }
    #[test]
    fn all_controls_match_every_prefix_of_adverse_traces() {
        for work in [
            "no-ttl",
            "sparse",
            "burst",
            "renew-min",
            "renew-far",
            "cancel",
        ] {
            let ops = trace(work, 17, 600);
            check::<Direct>(17, work, &ops);
            check::<IndexedHeap>(17, work, &ops);
            check::<TokioWheel>(17, work, &ops);
        }
    }
    #[test]
    fn boundaries_cancellation_reuse_and_dead_residents() {
        let mut ops = Vec::new();
        for (i, deadline) in [1u64, 63, 64, 65, 4095, 4096, 4097, 262143, 262144, 1 << 30]
            .into_iter()
            .enumerate()
        {
            ops.push(Op {
                kind: Kind::Renew,
                key: key(i),
                now: 0,
                deadline: Some(deadline),
                sequence: 0,
            });
        }
        for now in [1, 63, 64, 65, 4095, 4096, 4097, 262143, 262144, 1 << 30] {
            for i in 0..10 {
                ops.push(Op {
                    kind: Kind::Read,
                    key: key(i),
                    now,
                    deadline: None,
                    sequence: 0,
                });
            }
            // Reads at exact deadlines are absent even before physical cleanup.
            ops.push(Op {
                kind: Kind::Renew,
                key: key(0),
                now,
                deadline: None,
                sequence: 0,
            });
            ops.push(Op {
                kind: Kind::Sweep,
                key: key(0),
                now,
                deadline: None,
                sequence: 0,
            });
            // Reuse a freed timer slot; shorten and cancel it without stale links.
            ops.push(Op {
                kind: Kind::Put,
                key: key(0),
                now,
                deadline: Some(now + 2),
                sequence: now,
            });
            ops.push(Op {
                kind: Kind::Renew,
                key: key(0),
                now,
                deadline: Some(now + 1),
                sequence: 0,
            });
            ops.push(Op {
                kind: Kind::Renew,
                key: key(0),
                now,
                deadline: None,
                sequence: 0,
            });
        }
        ops.push(Op {
            kind: Kind::Renew,
            key: key(0),
            now: 1 << 30,
            deadline: Some(0),
            sequence: 0,
        });
        ops.push(Op {
            kind: Kind::Sweep,
            key: key(0),
            now: (1 << 30) + 10,
            deadline: None,
            sequence: 0,
        });
        check::<Direct>(17, "no-ttl", &ops);
        check::<IndexedHeap>(17, "no-ttl", &ops);
        check::<TokioWheel>(17, "no-ttl", &ops);
    }
}
