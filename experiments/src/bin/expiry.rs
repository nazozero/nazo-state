//! Trace-driven expiration-index experiment, not a complete engine benchmark.
//! Usage: expiry [keys=65536] [updates=500000] [rounds=3] [shards=256,1]
//! Every strategy receives the same logical timestamps and native u64 values.

use std::cmp::Reverse;
use std::collections::{
    BTreeSet, BinaryHeap, HashMap,
    hash_map::{DefaultHasher, Entry},
};
use std::hash::BuildHasherDefault;
use std::hint::black_box;
use std::time::Instant;

const BATCH: usize = 512;
type Map = HashMap<u64, Record, BuildHasherDefault<DefaultHasher>>;
type Timer = Reverse<(u64, u64, u64)>; // deadline, generation, key

#[derive(Clone, Copy)]
struct Record {
    value: u64,
    deadline: u64,
    generation: u64,
}

#[derive(Clone, Copy)]
struct Renewal {
    key: u64,
    value: u64,
    deadline: u64,
}

#[derive(Clone, Copy)]
enum Kind {
    LowerBound,
    Heap,
    Tree,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::LowerBound => "lower_bound_scan",
            Self::Heap => "generation_heap_rebuild4",
            Self::Tree => "exact_btree",
        }
    }
}

enum Index {
    LowerBound(Option<u64>),
    Heap(BinaryHeap<Timer>),
    Tree(BTreeSet<(u64, u64)>),
}

struct Shard {
    values: Map,
    index: Index,
}

impl Shard {
    fn auxiliary_entries(&self) -> usize {
        match &self.index {
            Index::LowerBound(deadline) => usize::from(deadline.is_some()),
            Index::Heap(heap) => heap.len(),
            Index::Tree(tree) => tree.len(),
        }
    }
}

#[derive(Default)]
struct Stats {
    renew_ns: u128,
    sweep_ns: u128,
    renew_rebuild_ns: u128,
    max_maintenance_ns: u128,
    rebuilds: usize,
    scan_runs: usize,
    examined: usize,
    removed: usize,
    auxiliary_entries: usize,
    auxiliary_peak: usize,
    heap_capacity_peak: usize,
    same_deadline_updates: usize,
}

struct Model {
    shards: Vec<Shard>,
    stats: Stats,
}

impl Model {
    fn new(kind: Kind, keys: usize, shards: usize, scenario: &str) -> Self {
        let shards = (0..shards)
            .map(|_| Shard {
                values: Map::with_capacity_and_hasher(keys.div_ceil(shards), Default::default()),
                index: match kind {
                    Kind::LowerBound => Index::LowerBound(None),
                    Kind::Heap => Index::Heap(BinaryHeap::with_capacity(keys.div_ceil(shards))),
                    Kind::Tree => Index::Tree(BTreeSet::new()),
                },
            })
            .collect();
        let mut model = Self {
            shards,
            stats: Stats::default(),
        };
        for key in 0..keys as u64 {
            model.renew(
                Renewal {
                    key,
                    value: key,
                    deadline: initial_deadline(scenario, key),
                },
                key + 1,
            );
        }
        model.stats = Stats::default();
        model.stats.auxiliary_entries = model.shards.iter().map(Shard::auxiliary_entries).sum();
        model.stats.auxiliary_peak = model.stats.auxiliary_entries;
        model
    }

    fn renew(&mut self, renewal: Renewal, generation: u64) {
        let shard_index = renewal.key as usize & (self.shards.len() - 1);
        let shard = &mut self.shards[shard_index];
        let before = shard.auxiliary_entries();
        let record = Record {
            value: renewal.value,
            deadline: renewal.deadline,
            generation,
        };
        let old = match shard.values.entry(renewal.key) {
            Entry::Vacant(entry) => {
                entry.insert(record);
                None
            }
            Entry::Occupied(mut entry) => {
                let old = *entry.get();
                // A timer identifies a deadline, not a value revision. Keeping
                // the deadline keeps its valid timer and needs no index update.
                if old.deadline == renewal.deadline {
                    entry.get_mut().value = renewal.value;
                    self.stats.same_deadline_updates += 1;
                    return;
                }
                entry.insert(record);
                Some(old)
            }
        };
        match &mut shard.index {
            Index::LowerBound(next) => {
                *next = Some(next.map_or(renewal.deadline, |old| old.min(renewal.deadline)));
            }
            Index::Heap(heap) => {
                // Rebuild BEFORE pushing beyond 4x live entries. Reuse capacity;
                // the fresh record is already in values and is included once.
                if heap.len() >= shard.values.len() * 4 {
                    let start = Instant::now();
                    rebuild(heap, &shard.values);
                    let elapsed = start.elapsed().as_nanos();
                    self.stats.renew_rebuild_ns += elapsed;
                    self.stats.max_maintenance_ns = self.stats.max_maintenance_ns.max(elapsed);
                    self.stats.rebuilds += 1;
                } else {
                    heap.push(Reverse((renewal.deadline, generation, renewal.key)));
                }
            }
            Index::Tree(tree) => {
                if let Some(old) = old {
                    let removed = tree.remove(&(old.deadline, renewal.key));
                    debug_assert!(removed);
                }
                let inserted = tree.insert((renewal.deadline, renewal.key));
                debug_assert!(inserted);
            }
        }
        self.stats.auxiliary_entries =
            self.stats.auxiliary_entries + shard.auxiliary_entries() - before;
        self.stats.auxiliary_peak = self.stats.auxiliary_peak.max(self.stats.auxiliary_entries);
    }

    fn sweep(&mut self, now: u64) {
        let start = Instant::now();
        for shard in &mut self.shards {
            let before = shard.auxiliary_entries();
            match &mut shard.index {
                Index::LowerBound(next) => {
                    if next.is_none_or(|deadline| now < deadline) {
                        continue;
                    }
                    self.stats.scan_runs += 1;
                    self.stats.examined += shard.values.len();
                    let before = shard.values.len();
                    let mut upcoming = None;
                    shard.values.retain(|_, record| {
                        if record.deadline <= now {
                            return false;
                        }
                        upcoming = Some(
                            upcoming.map_or(record.deadline, |old: u64| old.min(record.deadline)),
                        );
                        true
                    });
                    self.stats.removed += before - shard.values.len();
                    *next = upcoming;
                }
                Index::Heap(heap) => {
                    while heap
                        .peek()
                        .is_some_and(|Reverse((deadline, _, _))| *deadline <= now)
                    {
                        let Reverse((deadline, generation, key)) = heap.pop().unwrap();
                        self.stats.examined += 1;
                        if shard
                            .values
                            .get(&key)
                            .is_some_and(|r| r.generation == generation && r.deadline == deadline)
                        {
                            shard.values.remove(&key);
                            self.stats.removed += 1;
                        }
                    }
                    if heap.len() > shard.values.len() * 4 {
                        rebuild(heap, &shard.values);
                        self.stats.rebuilds += 1;
                    }
                }
                Index::Tree(tree) => {
                    while tree.first().is_some_and(|(deadline, _)| *deadline <= now) {
                        let (deadline, key) = tree.pop_first().unwrap();
                        let record = shard.values.remove(&key);
                        debug_assert!(record.is_some_and(|r| r.deadline == deadline));
                        self.stats.examined += 1;
                        self.stats.removed += 1;
                    }
                }
            }
            self.stats.auxiliary_entries =
                self.stats.auxiliary_entries + shard.auxiliary_entries() - before;
        }
        let elapsed = start.elapsed().as_nanos();
        self.stats.sweep_ns += elapsed;
        self.stats.max_maintenance_ns = self.stats.max_maintenance_ns.max(elapsed);
        // Capacity is observed outside the timed maintenance interval. Retained
        // heap capacity can exceed live index length after expirations/rebuilds.
        let capacity = self
            .shards
            .iter()
            .map(|shard| match &shard.index {
                Index::Heap(heap) => heap.capacity(),
                _ => 0,
            })
            .sum();
        self.stats.heap_capacity_peak = self.stats.heap_capacity_peak.max(capacity);
    }

    fn checksum(&self, now: u64) -> (usize, u64) {
        let mut checksum = 0u64;
        let mut live = 0;
        for shard in &self.shards {
            for (&key, record) in &shard.values {
                if record.deadline > now {
                    checksum = checksum.wrapping_add(record_checksum(key, *record));
                    live += 1;
                }
            }
        }
        (live, checksum)
    }
}

fn rebuild(heap: &mut BinaryHeap<Timer>, values: &Map) {
    heap.clear();
    heap.extend(
        values
            .iter()
            .map(|(&key, record)| Reverse((record.deadline, record.generation, key))),
    );
}

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn record_checksum(key: u64, record: Record) -> u64 {
    mix(key ^ mix(record.value) ^ mix(record.deadline))
}

fn short_lived(key: u64) -> bool {
    // Keep TTL classification independent of the low key bits used for shards.
    mix(key ^ 0xd1b5_4a32_d192_ed03).is_multiple_of(100)
}

fn initial_deadline(scenario: &str, key: u64) -> u64 {
    match scenario {
        "long_renewal" => 1_000_000 + key % 1024,
        "sparse_short" if short_lived(key) => 1 + key % 31,
        "sparse_short" => 1_000_000,
        "concentrated" => 400,
        _ => unreachable!(),
    }
}

fn trace(scenario: &str, keys: usize, updates: usize) -> Vec<Renewal> {
    let mut random = 0x6a09_e667_f3bc_c909u64;
    (0..updates)
        .map(|i| {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let key = random % keys as u64;
            let now = (i / BATCH + 1) as u64;
            let deadline = match scenario {
                "long_renewal" => 1_000_000 + now + key % 1024,
                "sparse_short" if short_lived(key) => now + 1 + (random >> 32) % 31,
                "sparse_short" => 1_000_000 + now,
                "concentrated" if now < 400 => 400,
                "concentrated" => 2000,
                _ => unreachable!(),
            };
            Renewal {
                key,
                deadline,
                value: i as u64 ^ random.rotate_left(17),
            }
        })
        .collect()
}

fn oracle(scenario: &str, keys: usize, trace: &[Renewal]) -> Vec<(usize, u64)> {
    let mut values: Vec<_> = (0..keys as u64)
        .map(|key| Record {
            value: key,
            deadline: initial_deadline(scenario, key),
            generation: 0,
        })
        .collect();
    let mut checks = Vec::new();
    for (batch, updates) in trace.chunks(BATCH).enumerate() {
        for update in updates {
            values[update.key as usize] = Record {
                value: update.value,
                deadline: update.deadline,
                generation: 0,
            };
        }
        let now = batch as u64 + 1;
        if batch.is_multiple_of(32) || (batch + 1) * BATCH >= trace.len() {
            checks.push(oracle_checksum(&values, now));
        }
    }
    checks.push(oracle_checksum(
        &values,
        trace.len().div_ceil(BATCH) as u64 + 1,
    ));
    checks
}

fn oracle_checksum(values: &[Record], now: u64) -> (usize, u64) {
    values
        .iter()
        .enumerate()
        .filter(|(_, value)| value.deadline > now)
        .fold((0, 0u64), |(count, checksum), (key, record)| {
            (
                count + 1,
                checksum.wrapping_add(record_checksum(key as u64, *record)),
            )
        })
}

fn run(
    kind: Kind,
    scenario: &str,
    keys: usize,
    shards: usize,
    trace: &[Renewal],
    expected: &[(usize, u64)],
    round: usize,
) {
    // Warm the chosen update/index path, then rebuild the same initial state.
    let mut warm = Model::new(kind, keys, shards, scenario);
    for (i, renewal) in trace.iter().take(4096).copied().enumerate() {
        warm.renew(renewal, keys as u64 + i as u64 + 1);
    }
    drop(warm);
    let mut model = Model::new(kind, keys, shards, scenario);
    let mut check_index = 0;
    let mut trace_checksum = 0u64;
    for (batch, updates) in trace.chunks(BATCH).enumerate() {
        let now = batch as u64 + 1;
        model.sweep(now);
        let start = Instant::now();
        for (offset, renewal) in updates.iter().copied().enumerate() {
            model.renew(renewal, (keys + batch * BATCH + offset + 1) as u64);
        }
        model.stats.renew_ns += start.elapsed().as_nanos();
        if batch.is_multiple_of(32) || (batch + 1) * BATCH >= trace.len() {
            let actual = black_box(model.checksum(now));
            assert_eq!(
                actual,
                expected[check_index],
                "{scenario} {} diverged at batch {batch}",
                kind.name()
            );
            trace_checksum = trace_checksum.rotate_left(7) ^ actual.1;
            check_index += 1;
        }
    }
    let now = trace.len().div_ceil(BATCH) as u64 + 1;
    model.sweep(now);
    let (live, checksum) = black_box(model.checksum(now));
    assert_eq!((live, checksum), expected[check_index]);
    let stats = &model.stats;
    println!(
        concat!(
            "{{\"scenario\":\"{}\",\"strategy\":\"{}\",\"round\":{},\"keys\":{},\"updates\":{},\"shards\":{},",
            "\"renew_ops_s\":{:.3},\"renew_ns\":{},\"sweep_ns\":{},\"renew_rebuild_ns\":{},",
            "\"maintenance_ns\":{},\"maintenance_max_ns\":{},\"total_ns\":{},\"rebuilds\":{},",
            "\"scan_runs\":{},\"examined\":{},\"removed\":{},\"auxiliary_peak_entries\":{},",
            "\"heap_capacity_peak_items\":{},\"same_deadline_updates\":{},\"final_live\":{},\"final_checksum\":\"{:016x}\",",
            "\"trace_checksum\":\"{:016x}\",\"validated_snapshots\":{}}}"
        ),
        scenario,
        kind.name(),
        round,
        keys,
        trace.len(),
        shards,
        trace.len() as f64 * 1e9 / stats.renew_ns as f64,
        stats.renew_ns,
        stats.sweep_ns,
        stats.renew_rebuild_ns,
        stats.sweep_ns + stats.renew_rebuild_ns,
        stats.max_maintenance_ns,
        stats.renew_ns + stats.sweep_ns,
        stats.rebuilds,
        stats.scan_runs,
        stats.examined,
        stats.removed,
        stats.auxiliary_peak,
        stats.heap_capacity_peak,
        stats.same_deadline_updates,
        live,
        checksum,
        trace_checksum,
        check_index + 1
    );
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let keys = args.first().map_or(65_536, |s| s.parse().unwrap());
    let updates = args.get(1).map_or(500_000, |s| s.parse().unwrap());
    let rounds = args.get(2).map_or(3, |s| s.parse().unwrap());
    let shard_counts: Vec<usize> = args
        .get(3)
        .map_or("256,1", String::as_str)
        .split(',')
        .map(|s| s.parse().unwrap())
        .collect();
    assert!(keys > 0 && updates > 0 && rounds > 0);
    assert!(
        shard_counts
            .iter()
            .all(|n| n.is_power_of_two() && *n <= keys)
    );
    let workloads: Vec<_> = ["long_renewal", "sparse_short", "concentrated"]
        .into_iter()
        .map(|scenario| {
            let trace = trace(scenario, keys, updates);
            let expected = oracle(scenario, keys, &trace);
            (scenario, trace, expected)
        })
        .collect();
    let kinds = [Kind::LowerBound, Kind::Heap, Kind::Tree];
    for round in 0..rounds {
        for (scenario, trace, expected) in &workloads {
            for &shards in &shard_counts {
                // Rotate execution order across rounds to reduce warm-order bias.
                for offset in 0..kinds.len() {
                    run(
                        kinds[(round + offset) % kinds.len()],
                        scenario,
                        keys,
                        shards,
                        trace,
                        expected,
                        round + 1,
                    );
                }
            }
        }
    }
}
