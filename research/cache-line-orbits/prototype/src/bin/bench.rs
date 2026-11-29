//! Exact-key sequential comparison. See ../../measurement/METHOD.md.
//! All percentile columns describe batches, never individual request tails.
#![forbid(unsafe_code)]

use hashbrown::HashMap;
use line_orbits::{ExplicitMap, OrbitMap, ResidueMap, WriteWork};
use nazo_state::Store;
use std::borrow::Borrow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{BuildHasherDefault, Hash};
use std::hint::black_box;
use std::time::Instant;

type HashBuilder = BuildHasherDefault<DefaultHasher>;

// Intentionally neither Clone nor Copy. Directory movement must not clone V.
struct Payload {
    next: u64,
    id: u64,
    pad: [u8; 16],
}

impl Payload {
    fn new(id: usize, n: usize, step: usize) -> Self {
        Self {
            next: ((id + step) % n) as u64,
            id: id as u64,
            pad: [0xa5; 16],
        }
    }

    #[inline]
    fn checked_word(&self) -> u64 {
        // Reads live native storage, not an address-only directory hit.
        self.next
            .wrapping_add(self.id)
            .wrapping_add(self.pad[0] as u64)
    }
}

trait BenchKey: Clone + Eq + Hash + Borrow<Self::Query> {
    type Query: Eq + Hash + ?Sized;
    const KIND: &'static str;
    fn make(index: usize, length: usize) -> Self;
    fn query(&self) -> &Self::Query;
}

impl BenchKey for u64 {
    type Query = u64;
    const KIND: &'static str = "u64";
    fn make(index: usize, _length: usize) -> Self {
        index as u64
    }
    fn query(&self) -> &Self::Query {
        self
    }
}

impl BenchKey for Box<[u8]> {
    type Query = [u8];
    const KIND: &'static str = "shared_prefix_bytes";
    fn make(index: usize, length: usize) -> Self {
        let mut bytes = vec![0x5a; length];
        bytes[length - 8..].copy_from_slice(&(index as u64).to_le_bytes());
        bytes.into_boxed_slice()
    }
    fn query(&self) -> &Self::Query {
        self
    }
}

trait MapOps<K: BenchKey>: Sized {
    const NAME: &'static str;
    const STABLE_NATIVE_VALUE: bool;
    fn new(capacity: usize) -> Self;
    fn read(&self, key: &K) -> Option<(u64, u64)>;
    fn insert(&mut self, key: K, value: Payload) -> Option<Payload>;
    fn remove(&mut self, key: &K) -> Option<Payload>;
    fn address(&self, key: &K) -> Option<usize>;
    fn len(&self) -> usize;
    fn capacity(&self) -> Option<usize>;
    fn physical(&self) -> Physical {
        Physical::default()
    }
}

#[derive(Default)]
struct Physical {
    directory_bytes: Option<usize>,
    auxiliary_bytes: Option<usize>,
    node_payload_bytes: Option<usize>,
    work: Option<WriteWork>,
}

macro_rules! line_map {
    ($wrapper:ident, $inner:ident, $name:literal) => {
        struct $wrapper<K: BenchKey>($inner<K, Payload, HashBuilder>);
        impl<K: BenchKey> MapOps<K> for $wrapper<K> {
            const NAME: &'static str = $name;
            const STABLE_NATIVE_VALUE: bool = true;
            fn new(capacity: usize) -> Self {
                Self($inner::with_capacity_and_hasher(
                    capacity,
                    HashBuilder::default(),
                ))
            }
            #[inline]
            fn read(&self, key: &K) -> Option<(u64, u64)> {
                self.0
                    .get(key.query())
                    .map(|value| (value.next, value.checked_word()))
            }
            #[inline]
            fn insert(&mut self, key: K, value: Payload) -> Option<Payload> {
                self.0.insert(key, value)
            }
            #[inline]
            fn remove(&mut self, key: &K) -> Option<Payload> {
                self.0.remove(key.query())
            }
            fn address(&self, key: &K) -> Option<usize> {
                self.0
                    .get(key.query())
                    .map(|value| value as *const Payload as usize)
            }
            fn len(&self) -> usize {
                self.0.len()
            }
            fn capacity(&self) -> Option<usize> {
                Some(self.0.capacity())
            }
            fn physical(&self) -> Physical {
                let footprint = self.0.footprint();
                Physical {
                    directory_bytes: Some(footprint.directory_bytes),
                    auxiliary_bytes: Some(footprint.overflow_bytes),
                    node_payload_bytes: Some(footprint.node_bytes),
                    work: Some(self.0.write_work()),
                }
            }
        }
    };
}

line_map!(Orbit, OrbitMap, "orbit");
line_map!(Explicit, ExplicitMap, "explicit");
line_map!(Residue, ResidueMap, "residue");

struct SwissBox<K: BenchKey>(HashMap<K, Box<Payload>, HashBuilder>);
impl<K: BenchKey> MapOps<K> for SwissBox<K> {
    const NAME: &'static str = "hashbrown_boxed";
    const STABLE_NATIVE_VALUE: bool = true;
    fn new(capacity: usize) -> Self {
        Self(HashMap::with_capacity_and_hasher(
            capacity,
            HashBuilder::default(),
        ))
    }
    #[inline]
    fn read(&self, key: &K) -> Option<(u64, u64)> {
        self.0
            .get(key.query())
            .map(|value| (value.next, value.checked_word()))
    }
    #[inline]
    fn insert(&mut self, key: K, value: Payload) -> Option<Payload> {
        match self.0.entry(key) {
            hashbrown::hash_map::Entry::Occupied(mut entry) => {
                Some(std::mem::replace(entry.get_mut().as_mut(), value))
            }
            hashbrown::hash_map::Entry::Vacant(entry) => {
                entry.insert(Box::new(value));
                None
            }
        }
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Payload> {
        self.0.remove(key.query()).map(|value| *value)
    }
    fn address(&self, key: &K) -> Option<usize> {
        self.0
            .get(key.query())
            .map(|value| value.as_ref() as *const Payload as usize)
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn capacity(&self) -> Option<usize> {
        Some(self.0.capacity())
    }
    fn physical(&self) -> Physical {
        Physical {
            directory_bytes: Some(self.0.allocation_size()),
            auxiliary_bytes: Some(0),
            node_payload_bytes: Some(self.0.len() * std::mem::size_of::<Payload>()),
            work: None,
        }
    }
}

struct SwissInline<K: BenchKey>(HashMap<K, Payload, HashBuilder>);
impl<K: BenchKey> MapOps<K> for SwissInline<K> {
    const NAME: &'static str = "hashbrown_inline";
    const STABLE_NATIVE_VALUE: bool = false;
    fn new(capacity: usize) -> Self {
        Self(HashMap::with_capacity_and_hasher(
            capacity,
            HashBuilder::default(),
        ))
    }
    #[inline]
    fn read(&self, key: &K) -> Option<(u64, u64)> {
        self.0
            .get(key.query())
            .map(|value| (value.next, value.checked_word()))
    }
    #[inline]
    fn insert(&mut self, key: K, value: Payload) -> Option<Payload> {
        self.0.insert(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Payload> {
        self.0.remove(key.query())
    }
    fn address(&self, key: &K) -> Option<usize> {
        self.0
            .get(key.query())
            .map(|value| value as *const Payload as usize)
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn capacity(&self) -> Option<usize> {
        Some(self.0.capacity())
    }
    fn physical(&self) -> Physical {
        Physical {
            directory_bytes: Some(self.0.allocation_size()),
            auxiliary_bytes: Some(0),
            node_payload_bytes: Some(0),
            work: None,
        }
    }
}

struct Nazo<K: BenchKey, const SHARDS: usize>(Store<K, Payload, HashBuilder>);
impl<K: BenchKey, const SHARDS: usize> MapOps<K> for Nazo<K, SHARDS> {
    const NAME: &'static str = if SHARDS == 1 {
        "nazo_single"
    } else {
        "nazo_256"
    };
    const STABLE_NATIVE_VALUE: bool = false;
    fn new(capacity: usize) -> Self {
        Self(Store::with_hasher_and_shards(
            capacity,
            SHARDS,
            HashBuilder::default(),
        ))
    }
    #[inline]
    fn read(&self, key: &K) -> Option<(u64, u64)> {
        self.0.read(key.query(), |value| {
            value.map(|value| (value.next, value.checked_word()))
        })
    }
    #[inline]
    fn insert(&mut self, key: K, value: Payload) -> Option<Payload> {
        self.0.insert(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Payload> {
        self.0.remove(key.query())
    }
    fn address(&self, key: &K) -> Option<usize> {
        self.0.read(key.query(), |value| {
            value.map(|value| value as *const Payload as usize)
        })
    }
    fn len(&self) -> usize {
        self.0.resident_len()
    }
    fn capacity(&self) -> Option<usize> {
        None
    }
}

struct Options {
    sizes: Vec<usize>,
    rounds: usize,
    ops: usize,
    key_len: usize,
    batch: usize,
    filter: String,
    scenarios: String,
}

impl Options {
    fn parse() -> Self {
        let mut options = Self {
            sizes: vec![128, 16_384, 262_144],
            rounds: 3,
            ops: 262_144,
            key_len: 8,
            batch: 256,
            filter: String::new(),
            scenarios: String::new(),
        };
        let mut args = std::env::args().skip(1);
        while let Some(name) = args.next() {
            if name == "--help" {
                eprintln!(
                    "bench --sizes 128,16384,262144 --rounds 3 --ops 262144 --key-len 8 --batch 256 --filter orbit,explicit,hashbrown_boxed --scenarios hit,miss,hot,dependent,replace,churn,grow"
                );
                std::process::exit(0);
            }
            let value = args
                .next()
                .unwrap_or_else(|| panic!("missing value for {name}"));
            match name.as_str() {
                "--sizes" => {
                    options.sizes = value.split(',').map(|x| x.parse().expect("size")).collect()
                }
                "--rounds" => options.rounds = value.parse().expect("round count"),
                "--ops" => options.ops = value.parse().expect("operation count"),
                "--key-len" => options.key_len = value.parse().expect("key length"),
                "--batch" => options.batch = value.parse().expect("batch size"),
                "--filter" => options.filter = value,
                "--scenarios" => options.scenarios = value,
                _ => panic!("unrecognized option {name}"),
            }
        }
        assert!(options.rounds > 0 && options.ops > 0 && options.batch > 0);
        assert!(options.key_len >= 8 && options.sizes.iter().all(|&n| n > 0));
        options
    }

    fn includes(&self, name: &str) -> bool {
        self.filter.is_empty() || self.filter.split(',').any(|value| value == name)
    }

    fn scenario(&self, name: &str) -> bool {
        self.scenarios.is_empty() || self.scenarios.split(',').any(|value| value == name)
    }
}

fn random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    let mut value = *seed;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn gcd(mut left: usize, mut right: usize) -> usize {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left
}

fn cycle_step(n: usize) -> usize {
    if n == 1 {
        return 0;
    }
    let mut step = n / 2 + 1;
    while gcd(step, n) != 1 {
        step += 1;
    }
    step % n
}

struct Trace<K> {
    keys: Vec<K>,
    missing: Vec<K>,
    uniform: Vec<usize>,
    hot: Vec<usize>,
    step: usize,
}

impl<K: BenchKey> Trace<K> {
    fn new(n: usize, key_len: usize) -> Self {
        let mut seed = 0x34a519e628202611 ^ n as u64;
        let mut uniform: Vec<_> = (0..n).collect();
        for index in (1..n).rev() {
            let other = random(&mut seed) as usize % (index + 1);
            uniform.swap(index, other);
        }
        let hot_n = (n / 100).max(1);
        let hot = (0..n.max(256))
            .map(|_| {
                let region = if random(&mut seed) % 10 < 9 { hot_n } else { n };
                random(&mut seed) as usize % region
            })
            .collect();
        Self {
            keys: (0..n).map(|id| K::make(id, key_len)).collect(),
            missing: (0..n).map(|id| K::make(n + id, key_len)).collect(),
            uniform,
            hot,
            step: cycle_step(n),
        }
    }

    fn expected_word(&self, index: usize) -> u64 {
        ((index + self.step) % self.keys.len()) as u64 + index as u64 + 0xa5
    }
}

struct Measurement {
    operations: usize,
    elapsed_ns: u128,
    checksum: u64,
    samples: Vec<f64>,
}

fn measure(
    mut operation: impl FnMut(usize) -> u64,
    operations: usize,
    batch: usize,
) -> Measurement {
    let mut checksum = 0_u64;
    let mut elapsed_ns = 0;
    let mut samples = Vec::with_capacity(operations.div_ceil(batch));
    for start in (0..operations).step_by(batch) {
        let count = (operations - start).min(batch);
        let before = Instant::now();
        for offset in 0..count {
            checksum = checksum.wrapping_add(operation(start + offset));
        }
        let duration = before.elapsed().as_nanos();
        elapsed_ns += duration;
        samples.push(duration as f64 / count as f64);
    }
    black_box(checksum);
    Measurement {
        operations,
        elapsed_ns,
        checksum,
        samples,
    }
}

fn memory_kib() -> (u64, u64) {
    let Ok(text) = std::fs::read_to_string("/proc/self/smaps_rollup") else {
        return (0, 0);
    };
    let mut rss = 0;
    let mut pss = 0;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let name = parts.next().unwrap_or("");
        let value = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        if name == "Rss:" {
            rss = value;
        }
        if name == "Pss:" {
            pss = value;
        }
    }
    (rss, pss)
}

fn quantile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() as f64 * fraction).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1)]
}

#[allow(clippy::too_many_arguments)]
fn output<K: BenchKey, M: MapOps<K>>(
    options: &Options,
    map: &M,
    n: usize,
    scenario: &str,
    round: usize,
    mut measured: Measurement,
    expected: u64,
    logical_ops_per_iteration: usize,
    address_checks: usize,
    address_failures: usize,
) {
    assert_eq!(
        measured.checksum,
        expected,
        "{} {scenario} checksum mismatch",
        M::NAME
    );
    measured.samples.sort_unstable_by(f64::total_cmp);
    let (rss, pss) = memory_kib();
    let factor = logical_ops_per_iteration as f64;
    let count = measured.operations * logical_ops_per_iteration;
    let capacity = map
        .capacity()
        .map_or_else(String::new, |value| value.to_string());
    let physical = map.physical();
    let optional = |value: Option<usize>| value.map_or_else(String::new, |x| x.to_string());
    let work = physical.work.map_or_else(
        || ",,,,".to_string(),
        |work| {
            format!(
                "{},{},{},{},{}",
                work.survivor_transfers,
                work.modeled_descriptor_store_bytes,
                work.overflow_counter_updates,
                work.allocations,
                work.rehashes
            )
        },
    );
    let key_payload_bytes = if K::KIND == "u64" {
        0
    } else {
        map.len() * options.key_len
    };
    println!(
        "{},{},{},{},{},{},{},{},{:.6},{},{},{:.6},{:.6},{:.6},{:.6},{},{},{},{},{},{},{},{},{},{},{},{}",
        M::NAME,
        K::KIND,
        options.key_len,
        n,
        scenario,
        round,
        count,
        measured.elapsed_ns,
        measured.elapsed_ns as f64 / count as f64,
        options.batch * logical_ops_per_iteration,
        measured.samples.len(),
        quantile(&measured.samples, 0.5) / factor,
        quantile(&measured.samples, 0.95) / factor,
        quantile(&measured.samples, 0.99) / factor,
        quantile(&measured.samples, 0.999) / factor,
        measured.checksum,
        expected,
        capacity,
        rss,
        pss,
        address_checks,
        address_failures,
        optional(physical.directory_bytes),
        optional(physical.auxiliary_bytes),
        optional(physical.node_payload_bytes),
        key_payload_bytes,
        work,
    );
}

fn expected_queries<K: BenchKey>(trace: &Trace<K>, queries: &[usize], count: usize) -> u64 {
    (0..count).fold(0_u64, |sum, index| {
        sum.wrapping_add(trace.expected_word(queries[index % queries.len()]))
    })
}

fn run<K: BenchKey, M: MapOps<K>>(options: &Options, trace: &Trace<K>, round: usize) {
    if !options.includes(M::NAME) {
        return;
    }
    let n = trace.keys.len();
    let count = options.ops.max(n); // A full-set trace, including at the largest size.
    let mut map = M::new(n);
    for (index, key) in trace.keys.iter().enumerate() {
        assert!(
            map.insert(key.clone(), Payload::new(index, n, trace.step))
                .is_none()
        );
    }
    assert_eq!(map.len(), n);
    // Bounded warmup. The measured trace still covers the entire key set.
    for &index in trace.uniform.iter().take(65_536) {
        black_box(map.read(&trace.keys[index]));
    }

    for (scenario, queries) in [("hit", &trace.uniform), ("hot", &trace.hot)] {
        if !options.scenario(scenario) {
            continue;
        }
        let expected = expected_queries(trace, queries, count);
        let measured = measure(
            |operation| {
                let index = queries[operation % queries.len()];
                map.read(black_box(&trace.keys[index]))
                    .map_or(0, |value| value.1)
            },
            count,
            options.batch,
        );
        output::<K, M>(
            options, &map, n, scenario, round, measured, expected, 1, 0, 0,
        );
    }

    if options.scenario("miss") {
        let measured = measure(
            |operation| {
                let index = trace.uniform[operation % n];
                map.read(black_box(&trace.missing[index]))
                    .map_or(0, |value| value.1)
            },
            count,
            options.batch,
        );
        output::<K, M>(options, &map, n, "miss", round, measured, 0, 1, 0, 0);
    }

    if options.scenario("dependent") {
        let mut current = 0_usize;
        let mut expected = 0_u64;
        for _ in 0..count {
            expected = expected.wrapping_add(trace.expected_word(current));
            current = (current + trace.step) % n;
        }
        current = 0;
        let measured = measure(
            |_| {
                let result = map.read(black_box(&trace.keys[current])).unwrap();
                current = result.0 as usize;
                result.1
            },
            count,
            options.batch,
        );
        output::<K, M>(
            options,
            &map,
            n,
            "dependent",
            round,
            measured,
            expected,
            1,
            0,
            0,
        );
    }

    if options.scenario("replace") {
        let expected = expected_queries(trace, &trace.uniform, count);
        let measured = measure(
            |operation| {
                let index = trace.uniform[operation % n];
                map.insert(
                    trace.keys[index].clone(),
                    Payload::new(index, n, trace.step),
                )
                .map_or(0, |value| value.checked_word())
            },
            count,
            options.batch,
        );
        assert_eq!(map.len(), n);
        output::<K, M>(
            options, &map, n, "replace", round, measured, expected, 1, 0, 0,
        );
    }

    if options.scenario("churn") {
        // Four logical operations per iteration, maintaining n live objects at
        // pair boundaries. Non-Clone values travel through owned removal results.
        let cycles = count.div_ceil(4);
        let expected = expected_queries(trace, &trace.uniform, cycles);
        let measured = measure(
            |operation| {
                let index = trace.uniform[operation % n];
                let value = map.remove(&trace.keys[index]).unwrap();
                let word = value.checked_word();
                black_box(map.insert(trace.missing[index].clone(), value));
                let value = map.remove(&trace.missing[index]).unwrap();
                black_box(map.insert(trace.keys[index].clone(), value));
                word
            },
            cycles,
            options.batch,
        );
        assert_eq!(map.len(), n);
        output::<K, M>(
            options, &map, n, "churn", round, measured, expected, 4, 0, 0,
        );
    }
    drop(map);

    if options.scenario("grow") {
        let mut growing = M::new(0);
        let witness_n = n.min(8);
        // The prefix is measured separately so the address check does not enter
        // the timed growth loop. All remaining insertions can trigger resizing.
        for index in 0..witness_n {
            growing.insert(
                trace.keys[index].clone(),
                Payload::new(index, n, trace.step),
            );
        }
        let addresses: Vec<_> = (0..witness_n)
            .map(|index| growing.address(&trace.keys[index]).unwrap())
            .collect();
        if n > witness_n {
            let measured = measure(
                |offset| {
                    let index = witness_n + offset;
                    growing
                        .insert(
                            trace.keys[index].clone(),
                            Payload::new(index, n, trace.step),
                        )
                        .map_or(0, |value| value.checked_word())
                },
                n - witness_n,
                options.batch,
            );
            let failures = (0..witness_n)
                .filter(|&index| growing.address(&trace.keys[index]) != Some(addresses[index]))
                .count();
            if M::STABLE_NATIVE_VALUE {
                assert_eq!(failures, 0, "{} moved a surviving native value", M::NAME);
            }
            assert_eq!(growing.len(), n);
            output::<K, M>(
                options,
                &growing,
                n,
                "grow_after_8",
                round,
                measured,
                0,
                1,
                witness_n,
                failures,
            );
        }
    }
}

fn benchmark<K: BenchKey>(options: &Options) {
    for &n in &options.sizes {
        let trace = Trace::<K>::new(n, options.key_len);
        for round in 0..options.rounds {
            for offset in 0..7 {
                match (round + offset) % 7 {
                    0 => run::<K, Orbit<K>>(options, &trace, round),
                    1 => run::<K, Explicit<K>>(options, &trace, round),
                    2 => run::<K, Residue<K>>(options, &trace, round),
                    3 => run::<K, SwissBox<K>>(options, &trace, round),
                    4 => run::<K, SwissInline<K>>(options, &trace, round),
                    5 => run::<K, Nazo<K, 1>>(options, &trace, round),
                    6 => run::<K, Nazo<K, 256>>(options, &trace, round),
                    _ => unreachable!(),
                }
            }
        }
    }
}

fn main() {
    let options = Options::parse();
    eprintln!(
        "hash=std::DefaultHasher (deterministic fixed keys), warmup<=65536, timed_ops=max(--ops,n), quantiles=batch_ns_per_op; RSS/PSS are whole-process readings including traces and allocator retention"
    );
    println!(
        "structure,key_kind,key_bytes,n,scenario,round,operations,elapsed_ns,ns_per_op,batch_logical_operations,batches,batch_p50_ns_per_op,batch_p95_ns_per_op,batch_p99_ns_per_op,batch_p999_ns_per_op,checksum,expected_checksum,reported_capacity,process_rss_kib,process_pss_kib,address_checks,address_changes,directory_allocation_bytes,auxiliary_allocation_bytes,node_allocation_payload_bytes,stored_key_buffer_bytes,cumulative_survivor_transfers,cumulative_modeled_descriptor_store_bytes,cumulative_overflow_updates,cumulative_node_allocations,cumulative_rehashes"
    );
    if options.key_len == 8 {
        benchmark::<u64>(&options);
    } else {
        benchmark::<Box<[u8]>>(&options);
    }
}
