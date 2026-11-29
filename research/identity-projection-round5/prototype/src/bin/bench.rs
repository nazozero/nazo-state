//! Source-bound exploratory timing, not service latency or PMU measurement.
#![forbid(unsafe_code)]

use hashbrown::{HashTable, hash_table::Entry};
use joint_projection::{FastBuild, Node, ProjectionMap, QueryCost};
use std::hash::{BuildHasher, Hash};
use std::hint::black_box;
use std::time::Instant;

const NAMES: [&str; 9] = [
    "joint",
    "node_role",
    "free_eager",
    "free_window",
    "pointer_window",
    "pointer_compiled",
    "explicit_window",
    "swiss_node",
    "swiss_lean",
];

struct Value {
    id: u64,
    next: u64,
    payload: [u8; 16],
}

impl Value {
    fn new(id: usize, next: usize) -> Self {
        Self {
            id: id as u64,
            next: next as u64,
            payload: [0xa5; 16],
        }
    }
    #[inline]
    fn word(&self) -> u64 {
        self.id
            .wrapping_mul(17)
            .wrapping_add(self.next)
            .wrapping_add(u64::from(self.payload[0]))
    }
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

trait Key: Eq + Hash {
    const LABEL: &'static str;
    const HEAP_BYTES: usize;
    fn from_id(id: usize) -> Self;
}

impl Key for u64 {
    const LABEL: &'static str = "u64";
    const HEAP_BYTES: usize = 0;
    fn from_id(id: usize) -> Self {
        mix(id as u64)
    }
}

#[derive(Eq, PartialEq, Hash)]
struct Bytes<const N: usize>(Vec<u8>);

impl<const N: usize> Key for Bytes<N> {
    const LABEL: &'static str = if N == 64 { "bytes64" } else { "bytes256" };
    const HEAP_BYTES: usize = N;
    fn from_id(id: usize) -> Self {
        let mut bytes = vec![0xa7; N];
        bytes[N - 8..].copy_from_slice(&mix(id as u64).to_le_bytes());
        Self(bytes)
    }
}

#[derive(Default)]
struct Footprint {
    directory: usize,
    nodes: usize,
    main: usize,
    overflow: usize,
    tiles: usize,
    bits: usize,
    hidden: bool,
}

trait Map<K>: Sized {
    fn new(capacity: usize) -> Self;
    fn get(&self, key: &K) -> Option<&Value>;
    fn insert(&mut self, key: K, value: Value) -> Option<Value>;
    fn remove(&mut self, key: &K) -> Option<Value>;
    fn reserve(&mut self, additional: usize);
    fn len(&self) -> usize;
    fn capacity(&self) -> usize;
    fn footprint(&self) -> Footprint;
    fn probe_cost(&self, key: &K) -> QueryCost;
    fn stats(&self) -> String;
    fn check(&self);
}

impl<K: Eq + Hash, const MODE: u8, const COUNT: bool> Map<K>
    for ProjectionMap<K, Value, FastBuild, MODE, COUNT>
{
    fn new(capacity: usize) -> Self {
        Self::with_capacity_and_hasher(capacity, FastBuild)
    }
    #[inline]
    fn get(&self, key: &K) -> Option<&Value> {
        self.get(key)
    }
    #[inline]
    fn insert(&mut self, key: K, value: Value) -> Option<Value> {
        self.insert(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Value> {
        self.remove(key)
    }
    fn reserve(&mut self, additional: usize) {
        self.reserve(additional);
    }
    fn len(&self) -> usize {
        self.len()
    }
    fn capacity(&self) -> usize {
        self.capacity()
    }
    fn footprint(&self) -> Footprint {
        let f = self.footprint();
        Footprint {
            directory: f.directory_bytes,
            nodes: f.node_bytes,
            main: f.main_records,
            overflow: f.overflow_records,
            tiles: f.tiles,
            bits: f.tag_bits_remaining,
            hidden: f.hidden_active,
        }
    }
    fn stats(&self) -> String {
        format!("{:?}", self.stats())
    }
    fn probe_cost(&self, key: &K) -> QueryCost {
        self.probe_cost(key)
    }
    fn check(&self) {
        self.check();
    }
}

struct Swiss<K> {
    table: HashTable<Box<Node<K, Value>>>,
    hasher: FastBuild,
}

impl<K: Eq + Hash> Map<K> for Swiss<K> {
    fn new(capacity: usize) -> Self {
        Self {
            table: HashTable::with_capacity(capacity),
            hasher: FastBuild,
        }
    }
    #[inline]
    fn get(&self, key: &K) -> Option<&Value> {
        let hash = self.hasher.hash_one(key);
        self.table
            .find(hash, |n| n.hash == hash && n.key == *key)
            .map(|n| &n.value)
    }
    #[inline]
    fn insert(&mut self, key: K, value: Value) -> Option<Value> {
        let hash = self.hasher.hash_one(&key);
        match self
            .table
            .entry(hash, |n| n.hash == hash && n.key == key, |n| n.hash)
        {
            Entry::Occupied(mut e) => Some(std::mem::replace(&mut e.get_mut().value, value)),
            Entry::Vacant(e) => {
                e.insert(Box::new(Node {
                    hash,
                    key,
                    value,
                    next: None,
                }));
                None
            }
        }
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Value> {
        let hash = self.hasher.hash_one(key);
        let (node, _) = self
            .table
            .find_entry(hash, |n| n.hash == hash && n.key == *key)
            .ok()?
            .remove();
        Some(node.value)
    }
    fn reserve(&mut self, additional: usize) {
        self.table.reserve(additional, |n| n.hash);
    }
    fn len(&self) -> usize {
        self.table.len()
    }
    fn capacity(&self) -> usize {
        self.table.capacity()
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            directory: self.table.allocation_size(),
            nodes: self.table.len() * std::mem::size_of::<Node<K, Value>>(),
            main: self.table.len(),
            ..Footprint::default()
        }
    }
    fn stats(&self) -> String {
        "not instrumented".into()
    }
    fn probe_cost(&self, key: &K) -> QueryCost {
        let hash = self.hasher.hash_one(key);
        let mut main_candidates = 0;
        let found = self
            .table
            .find(hash, |n| {
                main_candidates += 1;
                n.hash == hash && n.key == *key
            })
            .is_some();
        QueryCost {
            main_candidates,
            spill_candidates: 0,
            found,
        }
    }
    fn check(&self) {
        for n in self.table.iter() {
            assert!(n.next.is_none());
            assert_eq!(n.hash, self.hasher.hash_one(&n.key));
        }
    }
}

// The optimized semantic Swiss control does not pay for an unused overflow link.
struct LeanNode<K> {
    hash: u64,
    key: K,
    value: Value,
}

struct SwissLean<K> {
    table: HashTable<Box<LeanNode<K>>>,
    hasher: FastBuild,
}

impl<K: Eq + Hash> Map<K> for SwissLean<K> {
    fn new(capacity: usize) -> Self {
        Self {
            table: HashTable::with_capacity(capacity),
            hasher: FastBuild,
        }
    }
    #[inline]
    fn get(&self, key: &K) -> Option<&Value> {
        let hash = self.hasher.hash_one(key);
        self.table
            .find(hash, |n| n.hash == hash && n.key == *key)
            .map(|n| &n.value)
    }
    #[inline]
    fn insert(&mut self, key: K, value: Value) -> Option<Value> {
        let hash = self.hasher.hash_one(&key);
        match self
            .table
            .entry(hash, |n| n.hash == hash && n.key == key, |n| n.hash)
        {
            Entry::Occupied(mut e) => Some(std::mem::replace(&mut e.get_mut().value, value)),
            Entry::Vacant(e) => {
                e.insert(Box::new(LeanNode { hash, key, value }));
                None
            }
        }
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Value> {
        let hash = self.hasher.hash_one(key);
        let (node, _) = self
            .table
            .find_entry(hash, |n| n.hash == hash && n.key == *key)
            .ok()?
            .remove();
        Some(node.value)
    }
    fn reserve(&mut self, additional: usize) {
        self.table.reserve(additional, |n| n.hash);
    }
    fn len(&self) -> usize {
        self.table.len()
    }
    fn capacity(&self) -> usize {
        self.table.capacity()
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            directory: self.table.allocation_size(),
            nodes: self.table.len() * std::mem::size_of::<LeanNode<K>>(),
            main: self.table.len(),
            ..Footprint::default()
        }
    }
    fn stats(&self) -> String {
        "not instrumented".into()
    }
    fn probe_cost(&self, key: &K) -> QueryCost {
        let hash = self.hasher.hash_one(key);
        let mut main_candidates = 0;
        let found = self
            .table
            .find(hash, |n| {
                main_candidates += 1;
                n.hash == hash && n.key == *key
            })
            .is_some();
        QueryCost {
            main_candidates,
            spill_candidates: 0,
            found,
        }
    }
    fn check(&self) {
        for n in self.table.iter() {
            assert_eq!(n.hash, self.hasher.hash_one(&n.key));
        }
    }
}

struct Options {
    sizes: Vec<usize>,
    rounds: usize,
    ops: usize,
    batch: usize,
    filters: Vec<String>,
    scenarios: Vec<String>,
    key: String,
    census: bool,
}

impl Options {
    fn parse() -> Self {
        let mut result = Self {
            sizes: vec![256, 16_384, 262_144],
            rounds: 5,
            ops: 262_144,
            batch: 256,
            filters: NAMES.iter().map(|s| (*s).to_owned()).collect(),
            scenarios: ["hit", "miss", "dependent", "churn", "grow"]
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            key: "u64".into(),
            census: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            if arg == "--census" {
                result.census = true;
                continue;
            }
            let val = args.next().expect("flag requires a value");
            match arg.as_str() {
                "--sizes" => result.sizes = val.split(',').map(|v| v.parse().unwrap()).collect(),
                "--rounds" => result.rounds = val.parse().unwrap(),
                "--ops" => result.ops = val.parse().unwrap(),
                "--batch" => result.batch = val.parse().unwrap(),
                "--filter" => result.filters = val.split(',').map(str::to_owned).collect(),
                "--scenarios" => result.scenarios = val.split(',').map(str::to_owned).collect(),
                "--key" => result.key = val,
                _ => panic!("unknown flag {arg}"),
            }
        }
        assert!(result.rounds > 0 && result.ops > 0 && result.batch > 0);
        assert!(!result.sizes.is_empty() && result.sizes.iter().all(|n| *n > 0));
        assert!(!result.filters.is_empty());
        for name in &result.filters {
            assert!(NAMES.contains(&name.as_str()), "unknown map {name}");
        }
        let mut dedup = result.filters.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(dedup.len(), result.filters.len(), "duplicate maps");
        for s in &result.scenarios {
            assert!(
                [
                    "hit",
                    "miss",
                    "dependent",
                    "churn",
                    "grow",
                    "split",
                    "reserved_build"
                ]
                .contains(&s.as_str()),
                "unknown scenario {s}"
            );
        }
        result
    }
    fn has(&self, scenario: &str) -> bool {
        self.scenarios.iter().any(|s| s == scenario)
    }
}

struct Trace<K> {
    keys: Vec<K>,
    misses: Vec<K>,
    order: Vec<usize>,
    next: Vec<usize>,
    sum: u64,
}

impl<K: Key> Trace<K> {
    fn new(n: usize) -> Self {
        let mut order: Vec<_> = (0..n).collect();
        let mut state = 0x63f2_bac9_180d_4567u64;
        for i in (1..n).rev() {
            state = mix(state.wrapping_add(0x9e37_79b9_7f4a_7c15));
            order.swap(i, state as usize % (i + 1));
        }
        let mut next = vec![0; n];
        for i in 0..n {
            next[order[i]] = order[(i + 1) % n];
        }
        let sum = (0..n)
            .map(|id| Value::new(id, next[id]).word())
            .fold(0u64, u64::wrapping_add);
        Self {
            keys: (0..n).map(K::from_id).collect(),
            misses: (n..2 * n).map(K::from_id).collect(),
            order,
            next,
            sum,
        }
    }
    fn entries(&self) -> Vec<(K, Value)> {
        self.order
            .iter()
            .map(|&id| (K::from_id(id), Value::new(id, self.next[id])))
            .collect()
    }
}

struct Timing {
    total_ns: u128,
    samples: Vec<f64>,
    checksum: u64,
}

fn measure(mut f: impl FnMut(usize, usize) -> u64, ops: usize, batch: usize) -> Timing {
    let mut samples = Vec::with_capacity(ops.div_ceil(batch));
    let mut checksum = 0u64;
    let begin = Instant::now();
    for first in (0..ops).step_by(batch) {
        let end = (first + batch).min(ops);
        let start = Instant::now();
        checksum = checksum.wrapping_add(black_box(f(first, end)));
        samples.push(start.elapsed().as_nanos() as f64 / (end - first) as f64);
    }
    let total_ns = begin.elapsed().as_nanos();
    samples.sort_by(f64::total_cmp);
    Timing {
        total_ns,
        samples,
        checksum,
    }
}

fn quantile(sorted: &[f64], numerator: usize, denominator: usize) -> f64 {
    sorted[(sorted.len() * numerator)
        .div_ceil(denominator)
        .saturating_sub(1)]
}

struct Context<'a> {
    name: &'a str,
    n: usize,
    round: usize,
    position: usize,
    options: &'a Options,
}

#[allow(clippy::too_many_arguments)]
fn row<K: Key, M: Map<K>>(
    ctx: &Context<'_>,
    map: &M,
    f: &Footprint,
    phase: &str,
    unit: &str,
    ops: usize,
    expected: u64,
    t: Timing,
) {
    assert_eq!(t.checksum, expected, "{} {phase} checksum", ctx.name);
    assert_eq!(map.len(), ctx.n);
    println!(
        "{{\"kind\":\"timing\",\"key\":{:?},\"map\":{:?},\"n\":{},\"round\":{},\"position\":{},\"scenario\":{:?},\"unit\":{:?},\"ops\":{},\"elapsed_ns\":{},\"ns_per_op\":{:.6},\"samples\":{},\"batch\":{},\"batch_p50_ns_per_op\":{:.6},\"batch_p95_ns_per_op\":{:.6},\"batch_p99_ns_per_op\":{:.6},\"batch_p999_ns_per_op\":{:.6},\"checksum\":{},\"expected\":{},\"capacity\":{},\"directory_bytes\":{},\"node_bytes\":{},\"key_heap_bytes\":{},\"main_records\":{},\"overflow_records\":{},\"tiles\":{},\"tag_bits_remaining\":{},\"hidden_active\":{}}}",
        K::LABEL,
        ctx.name,
        ctx.n,
        ctx.round,
        ctx.position,
        phase,
        unit,
        ops,
        t.total_ns,
        t.total_ns as f64 / ops as f64,
        t.samples.len(),
        ctx.options.batch,
        quantile(&t.samples, 1, 2),
        quantile(&t.samples, 95, 100),
        quantile(&t.samples, 99, 100),
        quantile(&t.samples, 999, 1000),
        t.checksum,
        expected,
        map.capacity(),
        f.directory,
        f.nodes,
        K::HEAP_BYTES * map.len(),
        f.main,
        f.overflow,
        f.tiles,
        f.bits,
        f.hidden
    );
}

fn snapshot<K: Key, M: Map<K>>(ctx: &Context<'_>, map: &M, phase: &str) {
    map.check();
    assert_eq!(map.len(), ctx.n);
    let f = map.footprint();
    println!(
        "{{\"kind\":\"census\",\"key\":{:?},\"map\":{:?},\"n\":{},\"scenario\":{:?},\"capacity\":{},\"directory_bytes\":{},\"node_bytes\":{},\"main_records\":{},\"overflow_records\":{},\"tiles\":{},\"tag_bits_remaining\":{},\"hidden_active\":{},\"stats_debug\":{:?}}}",
        K::LABEL,
        ctx.name,
        ctx.n,
        phase,
        map.capacity(),
        f.directory,
        f.nodes,
        f.main,
        f.overflow,
        f.tiles,
        f.bits,
        f.hidden,
        map.stats()
    );
}

fn query_census<K: Key, M: Map<K>>(ctx: &Context<'_>, map: &M, trace: &Trace<K>, phase: &str) {
    let mut hit = QueryCost::default();
    let mut miss = QueryCost::default();
    let mut hit_found = 0;
    let mut miss_found = 0;
    for &id in &trace.order {
        let q = map.probe_cost(&trace.keys[id]);
        hit.main_candidates += q.main_candidates;
        hit.spill_candidates += q.spill_candidates;
        hit_found += usize::from(q.found);
        let q = map.probe_cost(&trace.misses[id]);
        miss.main_candidates += q.main_candidates;
        miss.spill_candidates += q.spill_candidates;
        miss_found += usize::from(q.found);
    }
    assert_eq!(hit_found, ctx.n);
    assert_eq!(miss_found, 0);
    let f = map.footprint();
    println!(
        "{{\"kind\":\"query_census\",\"key\":{:?},\"map\":{:?},\"n\":{},\"scenario\":{:?},\"queries_per_kind\":{},\"hit_main_candidates\":{},\"hit_spill_candidates\":{},\"miss_main_candidates\":{},\"miss_spill_candidates\":{},\"hit_found\":{},\"miss_found\":{},\"tag_bits_remaining\":{},\"hidden_active\":{}}}",
        K::LABEL,
        ctx.name,
        ctx.n,
        phase,
        ctx.n,
        hit.main_candidates,
        hit.spill_candidates,
        miss.main_candidates,
        miss.spill_candidates,
        hit_found,
        miss_found,
        f.bits,
        f.hidden
    );
}

fn reads<K: Key, M: Map<K>>(ctx: &Context<'_>, map: &M, trace: &Trace<K>, prefix: Option<&str>) {
    let o = ctx.options;
    if o.census {
        query_census::<K, M>(
            ctx,
            map,
            trace,
            match prefix {
                None => "reserved",
                Some("split") => "after_split",
                Some(p) => p,
            },
        );
    }
    // Capture structural accounting outside timing and before a common warmup.
    // A potentially scanning footprint method must not warm only one variant
    // between the timed hit and miss phases.
    let f = map.footprint();
    let sum = trace
        .keys
        .iter()
        .map(|key| map.get(key).unwrap().word())
        .fold(0u64, u64::wrapping_add);
    assert_eq!(sum, trace.sum);
    let ops = o.ops.div_ceil(ctx.n) * ctx.n;
    let expected = trace.sum.wrapping_mul((ops / ctx.n) as u64);
    if prefix.is_some() || o.has("hit") {
        let t = measure(
            |first, end| {
                let mut sum = 0u64;
                for i in first..end {
                    sum = sum.wrapping_add(
                        map.get(black_box(&trace.keys[trace.order[i % ctx.n]]))
                            .unwrap()
                            .word(),
                    );
                }
                sum
            },
            ops,
            o.batch,
        );
        if !o.census {
            row::<K, M>(
                ctx,
                map,
                &f,
                &prefix.map_or_else(|| "hit".to_owned(), |p| format!("{p}_hit")),
                "lookup",
                ops,
                expected,
                t,
            );
        } else {
            assert_eq!(t.checksum, expected);
        }
    }
    if prefix.is_some() || o.has("miss") {
        let t = measure(
            |first, end| {
                let mut sum = 0u64;
                for i in first..end {
                    sum = sum.wrapping_add(
                        map.get(black_box(&trace.misses[trace.order[i % ctx.n]]))
                            .map_or(0, Value::word),
                    );
                }
                sum
            },
            ops,
            o.batch,
        );
        if !o.census {
            row::<K, M>(
                ctx,
                map,
                &f,
                &prefix.map_or_else(|| "miss".to_owned(), |p| format!("{p}_miss")),
                "lookup",
                ops,
                0,
                t,
            );
        } else {
            assert_eq!(t.checksum, 0);
        }
    }
    if prefix.is_some() || o.has("dependent") {
        let start = trace.order[0];
        let mut index = start;
        let t = measure(
            |first, end| {
                let mut sum = 0u64;
                for _ in first..end {
                    let value = map.get(black_box(&trace.keys[index])).unwrap();
                    sum = sum.wrapping_add(value.word());
                    index = value.next as usize;
                }
                sum
            },
            ops,
            o.batch,
        );
        assert_eq!(index, start);
        if !o.census {
            row::<K, M>(
                ctx,
                map,
                &f,
                &prefix.map_or_else(|| "dependent".to_owned(), |p| format!("{p}_dependent")),
                "lookup",
                ops,
                expected,
                t,
            );
        } else {
            assert_eq!(t.checksum, expected);
        }
    }
}

fn run_one<K: Key, M: Map<K>>(ctx: &Context<'_>, trace: &Trace<K>) {
    let o = ctx.options;
    let mut map = if o.has("reserved_build") {
        // Incoming owned keys/values are prepared before the clock; directory
        // reservation and every native-node allocation remain inside it.
        let mut entries = trace.entries().into_iter();
        let mut built = None;
        let t = measure(
            |first, end| {
                if first == 0 {
                    built = Some(M::new(ctx.n));
                }
                let map = built.as_mut().unwrap();
                let mut replacements = 0;
                for _ in first..end {
                    let (key, value) = entries.next().unwrap();
                    replacements += u64::from(map.insert(key, value).is_some());
                }
                replacements
            },
            ctx.n,
            o.batch,
        );
        assert!(entries.next().is_none());
        let built = built.unwrap();
        if o.census {
            assert_eq!(t.checksum, 0);
        } else {
            row::<K, M>(
                ctx,
                &built,
                &built.footprint(),
                "reserved_build",
                "insert_including_reservation",
                ctx.n,
                0,
                t,
            );
        }
        built
    } else {
        let mut map = M::new(ctx.n);
        for (key, value) in trace.entries() {
            assert!(map.insert(key, value).is_none());
        }
        map
    };
    map.check();
    if o.census {
        snapshot::<K, M>(ctx, &map, "built");
    }
    reads::<K, M>(ctx, &map, trace, None);
    if o.census {
        snapshot::<K, M>(ctx, &map, "after_reads");
    }
    if o.has("churn") {
        let ops = o.ops.div_ceil(ctx.n) * ctx.n;
        let queries: Vec<_> = (0..ctx.n + ops).map(K::from_id).collect();
        let incoming: Vec<_> = (ctx.n..ctx.n + ops)
            .map(|id| (K::from_id(id), Value::new(id, (id + 1) % ctx.n)))
            .collect();
        let mut incoming = incoming.into_iter();
        let expected = (0..ops)
            .map(|i| {
                if i < ctx.n {
                    let id = trace.order[i];
                    Value::new(id, trace.next[id]).word()
                } else {
                    Value::new(i, (i + 1) % ctx.n).word()
                }
            })
            .fold(0u64, u64::wrapping_add);
        let t = measure(
            |first, end| {
                let mut sum = 0u64;
                for (i, query) in queries.iter().enumerate().take(end).skip(first) {
                    let id = if i < ctx.n { trace.order[i] } else { i };
                    let key = if i < ctx.n { &queries[id] } else { query };
                    sum = sum.wrapping_add(map.remove(black_box(key)).unwrap().word());
                    let (key, value) = incoming.next().unwrap();
                    assert!(map.insert(key, value).is_none());
                }
                sum
            },
            ops,
            o.batch,
        );
        assert!(incoming.next().is_none());
        for (id, key) in queries.iter().enumerate().skip(ops) {
            assert_eq!(map.get(key).unwrap().id, id as u64);
        }
        map.check();
        if o.census {
            assert_eq!(t.checksum, expected);
            snapshot::<K, M>(ctx, &map, "after_churn");
        } else {
            row::<K, M>(
                ctx,
                &map,
                &map.footprint(),
                "churn",
                "delete_insert_pair",
                ops,
                expected,
                t,
            );
        }
    }
    drop(map);
    if o.has("grow") {
        let mut grown = M::new(0);
        let mut entries = trace.entries().into_iter();
        let t = measure(
            |first, end| {
                let mut sum = 0u64;
                for _ in first..end {
                    let (key, value) = entries.next().unwrap();
                    sum += u64::from(grown.insert(key, value).is_some());
                }
                sum
            },
            ctx.n,
            o.batch,
        );
        assert!(entries.next().is_none());
        grown.check();
        if o.census {
            assert_eq!(t.checksum, 0);
            snapshot::<K, M>(ctx, &grown, "after_grow");
        } else {
            row::<K, M>(
                ctx,
                &grown,
                &grown.footprint(),
                "grow",
                "insert",
                ctx.n,
                0,
                t,
            );
        }
        reads::<K, M>(ctx, &grown, trace, Some("grown"));
        if o.census {
            snapshot::<K, M>(ctx, &grown, "after_grown_reads");
        }
    }
    if o.has("split") {
        let mut split = M::new(ctx.n);
        for (key, value) in trace.entries() {
            assert!(split.insert(key, value).is_none());
        }
        // Only sixteen addresses are sampled, avoiding an extra full native-node
        // traversal immediately before the reserve timing.
        let addresses: Vec<_> = trace
            .order
            .iter()
            .take(16)
            .map(|&id| {
                (
                    id,
                    split.get(&trace.keys[id]).unwrap() as *const Value as usize,
                )
            })
            .collect();
        let old_capacity = split.capacity();
        if o.census {
            snapshot::<K, M>(ctx, &split, "before_split");
            query_census::<K, M>(ctx, &split, trace, "before_split");
        }
        let t = measure(
            |_, _| {
                split.reserve(ctx.n);
                0
            },
            1,
            o.batch,
        );
        assert!(
            split.capacity() > old_capacity,
            "reserve must expand this trace"
        );
        for (id, address) in addresses {
            assert_eq!(
                split.get(&trace.keys[id]).unwrap() as *const Value as usize,
                address
            );
        }
        split.check();
        if o.census {
            assert_eq!(t.checksum, 0);
            snapshot::<K, M>(ctx, &split, "after_split");
        } else {
            row::<K, M>(
                ctx,
                &split,
                &split.footprint(),
                "split",
                "reserve_call",
                1,
                0,
                t,
            );
        }
        reads::<K, M>(ctx, &split, trace, Some("split"));
        if o.census {
            snapshot::<K, M>(ctx, &split, "after_split_reads");
        }
    }
}

fn dispatch<K: Key, const COUNT: bool>(ctx: &Context<'_>, trace: &Trace<K>) {
    match ctx.name {
        "joint" => run_one::<K, ProjectionMap<K, Value, FastBuild, 0, COUNT>>(ctx, trace),
        "node_role" => run_one::<K, ProjectionMap<K, Value, FastBuild, 1, COUNT>>(ctx, trace),
        "free_eager" => run_one::<K, ProjectionMap<K, Value, FastBuild, 2, COUNT>>(ctx, trace),
        "free_window" => run_one::<K, ProjectionMap<K, Value, FastBuild, 3, COUNT>>(ctx, trace),
        "pointer_window" => run_one::<K, ProjectionMap<K, Value, FastBuild, 4, COUNT>>(ctx, trace),
        "pointer_compiled" => {
            run_one::<K, ProjectionMap<K, Value, FastBuild, 6, COUNT>>(ctx, trace)
        }
        "explicit_window" => run_one::<K, ProjectionMap<K, Value, FastBuild, 5, COUNT>>(ctx, trace),
        "swiss_node" => run_one::<K, Swiss<K>>(ctx, trace),
        "swiss_lean" => run_one::<K, SwissLean<K>>(ctx, trace),
        _ => unreachable!(),
    }
}

fn run<K: Key>(o: &Options) {
    for &n in &o.sizes {
        let trace = Trace::<K>::new(n);
        let rounds = if o.census { 1 } else { o.rounds };
        for round in 0..rounds {
            let mut active: Vec<_> = o.filters.iter().map(String::as_str).collect();
            let count = active.len();
            active.rotate_left(round % count);
            for (position, name) in active.into_iter().enumerate() {
                let ctx = Context {
                    name,
                    n,
                    round,
                    position,
                    options: o,
                };
                if o.census {
                    dispatch::<K, true>(&ctx, &trace);
                } else {
                    dispatch::<K, false>(&ctx, &trace);
                }
            }
        }
    }
}

fn main() {
    let options = Options::parse();
    match options.key.as_str() {
        "u64" => run::<u64>(&options),
        "bytes64" => run::<Bytes<64>>(&options),
        "bytes256" => run::<Bytes<256>>(&options),
        _ => panic!("unknown key kind"),
    }
}
