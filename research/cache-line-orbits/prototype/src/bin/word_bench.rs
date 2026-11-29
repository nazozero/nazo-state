//! Exact u64-key specialization. No long-key or full-engine claims follow.
#![forbid(unsafe_code)]

use hashbrown::HashMap;
use line_orbits::word_map::WordMap;
use line_orbits::{CertificateMap, WriteWork};
use std::collections::{BTreeMap, hash_map::DefaultHasher};
use std::hash::BuildHasherDefault;
use std::hint::black_box;
use std::time::Instant;

type Builder = BuildHasherDefault<DefaultHasher>;

struct Value {
    next: u64,
    id: u64,
    padding: [u8; 16],
}
impl Value {
    fn new(id: usize, n: usize) -> Self {
        Self {
            next: ((id + 1) % n) as u64,
            id: id as u64,
            padding: [0xa5; 16],
        }
    }
    fn word(&self) -> u64 {
        self.next + self.id + self.padding[0] as u64
    }
}

#[derive(Default)]
struct Physical {
    directory: Option<usize>,
    auxiliary: Option<usize>,
    nodes: Option<usize>,
    work: Option<WriteWork>,
    moved_survivors_and_swaps: Option<(u64, u64)>,
}

trait Map: Sized {
    const NAME: &'static str;
    const STABLE: bool;
    fn new(n: usize) -> Self;
    fn get(&self, key: &u64) -> Option<&Value>;
    fn insert(&mut self, key: u64, value: Value) -> Option<Value>;
    fn remove(&mut self, key: &u64) -> Option<Value>;
    fn len(&self) -> usize;
    fn capacity(&self) -> Option<usize> {
        None
    }
    fn physical(&self) -> Physical {
        Physical::default()
    }
}

impl<const ORBIT: bool, const DECODER: u8> Map for WordMap<Value, Builder, ORBIT, DECODER> {
    const NAME: &'static str = if ORBIT {
        match DECODER {
            0 => "word_orbit",
            1 => "word_compact",
            2 => "word_query",
            _ => "word_unsupported_decoder",
        }
    } else {
        "word_explicit"
    };
    const STABLE: bool = true;
    fn new(n: usize) -> Self {
        Self::with_capacity_and_hasher(n, Builder::default())
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<&Value> {
        self.get(key)
    }
    #[inline]
    fn insert(&mut self, key: u64, value: Value) -> Option<Value> {
        self.insert(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<Value> {
        self.remove(key)
    }
    fn len(&self) -> usize {
        self.len()
    }
    fn capacity(&self) -> Option<usize> {
        Some(self.capacity())
    }
    fn physical(&self) -> Physical {
        let f = self.footprint();
        Physical {
            directory: Some(f.directory_bytes),
            auxiliary: Some(f.overflow_bytes),
            nodes: Some(f.node_bytes),
            work: Some(self.write_work()),
            ..Physical::default()
        }
    }
}

impl<const EMBEDDED: bool, const TWO_FIELDS: bool> Map
    for CertificateMap<Value, Builder, EMBEDDED, TWO_FIELDS>
{
    const NAME: &'static str = if EMBEDDED && TWO_FIELDS {
        "word_certificate_two"
    } else if EMBEDDED {
        "word_certificate"
    } else {
        "word_certificate_side"
    };
    const STABLE: bool = true;
    fn new(n: usize) -> Self {
        Self::with_capacity_and_hasher(n, Builder::default())
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<&Value> {
        self.get(key)
    }
    #[inline]
    fn insert(&mut self, key: u64, value: Value) -> Option<Value> {
        self.insert(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<Value> {
        self.remove(key)
    }
    fn len(&self) -> usize {
        self.len()
    }
    fn capacity(&self) -> Option<usize> {
        Some(self.capacity())
    }
    fn physical(&self) -> Physical {
        let f = self.footprint();
        Physical {
            directory: Some(f.directory_bytes),
            auxiliary: Some(f.overflow_bytes),
            nodes: Some(f.node_bytes),
            work: Some(self.write_work()),
            moved_survivors_and_swaps: Some(self.moved_survivors_and_swaps()),
        }
    }
}

struct Boxed(HashMap<u64, Box<Value>, Builder>);
impl Map for Boxed {
    const NAME: &'static str = "hashbrown_boxed";
    const STABLE: bool = true;
    fn new(n: usize) -> Self {
        Self(HashMap::with_capacity_and_hasher(n, Builder::default()))
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<&Value> {
        self.0.get(key).map(Box::as_ref)
    }
    #[inline]
    fn insert(&mut self, key: u64, value: Value) -> Option<Value> {
        match self.0.entry(key) {
            hashbrown::hash_map::Entry::Occupied(mut e) => {
                Some(std::mem::replace(e.get_mut().as_mut(), value))
            }
            hashbrown::hash_map::Entry::Vacant(e) => {
                e.insert(Box::new(value));
                None
            }
        }
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<Value> {
        self.0.remove(key).map(|v| *v)
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn capacity(&self) -> Option<usize> {
        Some(self.0.capacity())
    }
    fn physical(&self) -> Physical {
        Physical {
            directory: Some(self.0.allocation_size()),
            auxiliary: Some(0),
            nodes: Some(self.0.len() * std::mem::size_of::<Value>()),
            work: None,
            ..Physical::default()
        }
    }
}

struct Inline(HashMap<u64, Value, Builder>);
impl Map for Inline {
    const NAME: &'static str = "hashbrown_inline";
    const STABLE: bool = false;
    fn new(n: usize) -> Self {
        Self(HashMap::with_capacity_and_hasher(n, Builder::default()))
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<&Value> {
        self.0.get(key)
    }
    #[inline]
    fn insert(&mut self, key: u64, value: Value) -> Option<Value> {
        self.0.insert(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<Value> {
        self.0.remove(key)
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn capacity(&self) -> Option<usize> {
        Some(self.0.capacity())
    }
    fn physical(&self) -> Physical {
        Physical {
            directory: Some(self.0.allocation_size()),
            auxiliary: Some(0),
            nodes: Some(0),
            work: None,
            ..Physical::default()
        }
    }
}

struct Tree(BTreeMap<u64, Box<Value>>);
impl Map for Tree {
    const NAME: &'static str = "btree_boxed";
    const STABLE: bool = true;
    fn new(_: usize) -> Self {
        Self(BTreeMap::new())
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<&Value> {
        self.0.get(key).map(Box::as_ref)
    }
    #[inline]
    fn insert(&mut self, key: u64, value: Value) -> Option<Value> {
        match self.0.entry(key) {
            std::collections::btree_map::Entry::Occupied(mut e) => {
                Some(std::mem::replace(e.get_mut().as_mut(), value))
            }
            std::collections::btree_map::Entry::Vacant(e) => {
                e.insert(Box::new(value));
                None
            }
        }
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<Value> {
        self.0.remove(key).map(|v| *v)
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn physical(&self) -> Physical {
        Physical {
            nodes: Some(self.0.len() * std::mem::size_of::<Value>()),
            ..Physical::default()
        }
    }
}

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    mix(*seed)
}

struct Input {
    keys: Vec<u64>,
    absent: Vec<u64>,
    order: Vec<usize>,
    hot: Vec<usize>,
}
impl Input {
    fn new(n: usize) -> Self {
        let mut seed = 0x3420261129 ^ n as u64;
        let mut order: Vec<_> = (0..n).collect();
        for i in (1..n).rev() {
            let j = random(&mut seed) as usize % (i + 1);
            order.swap(i, j);
        }
        let hot = (0..n.max(256))
            .map(|_| {
                let range = if random(&mut seed) % 10 < 9 {
                    (n / 100).max(1)
                } else {
                    n
                };
                random(&mut seed) as usize % range
            })
            .collect();
        // mix is bijective on u64: full-width exact keys, disjoint miss set.
        Self {
            keys: (0..n).map(|i| mix(i as u64)).collect(),
            absent: (n..n * 2).map(|i| mix(i as u64)).collect(),
            order,
            hot,
        }
    }
    fn expected(&self, id: usize) -> u64 {
        ((id + 1) % self.keys.len()) as u64 + id as u64 + 0xa5
    }
    fn sum(&self, query: &[usize], count: usize) -> u64 {
        (0..count).fold(0_u64, |s, i| {
            s.wrapping_add(self.expected(query[i % query.len()]))
        })
    }
}

struct Options {
    sizes: Vec<usize>,
    rounds: usize,
    ops: usize,
    batch: usize,
    filter: String,
    scenarios: String,
}
impl Options {
    fn parse() -> Self {
        let mut out = Self {
            sizes: vec![128, 16_384, 262_144],
            rounds: 3,
            ops: 262_144,
            batch: 256,
            filter: String::new(),
            scenarios: String::new(),
        };
        let mut args = std::env::args().skip(1);
        while let Some(name) = args.next() {
            if name == "--help" {
                eprintln!(
                    "word_bench --sizes 128,16384,262144 --rounds 3 --ops 262144 --batch 256 --filter word_orbit,word_compact,word_query,word_certificate,word_certificate_two,word_certificate_side,word_explicit,hashbrown_boxed,hashbrown_inline,btree_boxed --scenarios hit,miss,hot,dependent,replace,churn,grow"
                );
                std::process::exit(0);
            }
            let value = args.next().expect("missing option value");
            match name.as_str() {
                "--sizes" => {
                    out.sizes = value.split(',').map(|x| x.parse().expect("size")).collect()
                }
                "--rounds" => out.rounds = value.parse().expect("round count"),
                "--ops" => out.ops = value.parse().expect("operation count"),
                "--batch" => out.batch = value.parse().expect("batch size"),
                "--filter" => out.filter = value,
                "--scenarios" => out.scenarios = value,
                _ => panic!("unknown option {name}"),
            }
        }
        assert!(out.rounds > 0 && out.ops > 0 && out.batch > 0 && out.sizes.iter().all(|&n| n > 0));
        out
    }
    fn scenario(&self, name: &str) -> bool {
        self.scenarios.is_empty() || self.scenarios.split(',').any(|s| s == name)
    }
}

struct Timing {
    count: usize,
    ns: u128,
    checksum: u64,
    samples: Vec<f64>,
}
fn measure(count: usize, batch: usize, mut operation: impl FnMut(usize) -> u64) -> Timing {
    let mut out = Timing {
        count,
        ns: 0,
        checksum: 0,
        samples: Vec::with_capacity(count.div_ceil(batch)),
    };
    for first in (0..count).step_by(batch) {
        let size = (count - first).min(batch);
        let start = Instant::now();
        for i in first..first + size {
            out.checksum = out.checksum.wrapping_add(operation(i));
        }
        let ns = start.elapsed().as_nanos();
        out.ns += ns;
        out.samples.push(ns as f64 / size as f64);
    }
    black_box(out.checksum);
    out
}
fn quantile(data: &[f64], q: f64) -> f64 {
    data[((data.len() as f64 * q).ceil() as usize)
        .saturating_sub(1)
        .min(data.len() - 1)]
}
fn memory() -> (u64, u64) {
    let mut pair = (0, 0);
    if let Ok(text) = std::fs::read_to_string("/proc/self/smaps_rollup") {
        for line in text.lines() {
            let mut p = line.split_whitespace();
            let name = p.next().unwrap_or("");
            let v = p.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            if name == "Rss:" {
                pair.0 = v;
            }
            if name == "Pss:" {
                pair.1 = v;
            }
        }
    }
    pair
}

#[allow(clippy::too_many_arguments)]
fn row<M: Map>(
    o: &Options,
    map: &M,
    n: usize,
    phase: &str,
    round: usize,
    mut t: Timing,
    expected: u64,
    factor: usize,
    checks: usize,
    changes: usize,
) {
    assert_eq!(t.checksum, expected, "{} {phase}", M::NAME);
    t.samples.sort_unstable_by(f64::total_cmp);
    let f = map.physical();
    let (rss, pss) = memory();
    let text = |v: Option<usize>| v.map_or_else(String::new, |v| v.to_string());
    let work = f.work.map_or_else(
        || ",,,,".into(),
        |w| {
            format!(
                "{},{},{},{},{}",
                w.survivor_transfers,
                w.modeled_descriptor_store_bytes,
                w.overflow_counter_updates,
                w.allocations,
                w.rehashes
            )
        },
    );
    let identity_work = f
        .moved_survivors_and_swaps
        .map_or_else(|| ",".into(), |(moved, swaps)| format!("{moved},{swaps}"));
    println!(
        "{},u64_exact,8,{n},{phase},{round},{},{},{:.6},{},{},{:.6},{:.6},{:.6},{:.6},{},{},{},{rss},{pss},{checks},{changes},{},{},{},0,{},{}",
        M::NAME,
        t.count * factor,
        t.ns,
        t.ns as f64 / (t.count * factor) as f64,
        o.batch * factor,
        t.samples.len(),
        quantile(&t.samples, 0.5) / factor as f64,
        quantile(&t.samples, 0.95) / factor as f64,
        quantile(&t.samples, 0.99) / factor as f64,
        quantile(&t.samples, 0.999) / factor as f64,
        t.checksum,
        expected,
        text(map.capacity()),
        text(f.directory),
        text(f.auxiliary),
        text(f.nodes),
        work,
        identity_work
    );
}

fn run<M: Map>(o: &Options, input: &Input, round: usize) {
    if !o.filter.is_empty() && !o.filter.split(',').any(|s| s == M::NAME) {
        return;
    }
    let n = input.keys.len();
    let count = o.ops.max(n);
    let mut map = M::new(n);
    for (i, &key) in input.keys.iter().enumerate() {
        assert!(map.insert(key, Value::new(i, n)).is_none());
    }
    assert_eq!(map.len(), n);
    for &i in input.order.iter().take(65_536) {
        black_box(map.get(&input.keys[i]));
    }
    for (phase, query) in [("hit", &input.order), ("hot", &input.hot)] {
        if !o.scenario(phase) {
            continue;
        }
        let expected = input.sum(query, count);
        let t = measure(count, o.batch, |i| {
            map.get(black_box(&input.keys[query[i % query.len()]]))
                .map_or(0, Value::word)
        });
        row(o, &map, n, phase, round, t, expected, 1, 0, 0);
    }
    if o.scenario("miss") {
        let t = measure(count, o.batch, |i| {
            map.get(black_box(&input.absent[input.order[i % n]]))
                .map_or(0, Value::word)
        });
        row(o, &map, n, "miss", round, t, 0, 1, 0, 0);
    }
    if o.scenario("dependent") {
        let expected = (0..count).fold(0_u64, |sum, i| sum.wrapping_add(input.expected(i % n)));
        let mut current = 0;
        let t = measure(count, o.batch, |_| {
            let v = map.get(black_box(&input.keys[current])).unwrap();
            current = v.next as usize;
            v.word()
        });
        row(o, &map, n, "dependent", round, t, expected, 1, 0, 0);
    }
    if o.scenario("replace") {
        let expected = input.sum(&input.order, count);
        let t = measure(count, o.batch, |i| {
            let id = input.order[i % n];
            map.insert(input.keys[id], Value::new(id, n))
                .map_or(0, |v| v.word())
        });
        row(o, &map, n, "replace", round, t, expected, 1, 0, 0);
    }
    if o.scenario("churn") {
        let cycles = count.div_ceil(4);
        let expected = input.sum(&input.order, cycles);
        let t = measure(cycles, o.batch, |i| {
            let id = input.order[i % n];
            let v = map.remove(&input.keys[id]).unwrap();
            let word = v.word();
            black_box(map.insert(input.absent[id], v));
            let v = map.remove(&input.absent[id]).unwrap();
            black_box(map.insert(input.keys[id], v));
            word
        });
        assert_eq!(map.len(), n);
        row(o, &map, n, "churn", round, t, expected, 4, 0, 0);
    }
    drop(map);
    if o.scenario("grow") && n > 8 {
        let mut map = M::new(0);
        for (i, &key) in input.keys.iter().take(8).enumerate() {
            map.insert(key, Value::new(i, n));
        }
        let addresses: Vec<_> = (0..8)
            .map(|i| map.get(&input.keys[i]).unwrap() as *const Value as usize)
            .collect();
        let t = measure(n - 8, o.batch, |offset| {
            let i = 8 + offset;
            map.insert(input.keys[i], Value::new(i, n))
                .map_or(0, |v| v.word())
        });
        let changes = (0..8)
            .filter(|&i| {
                map.get(&input.keys[i]).map(|v| v as *const Value as usize) != Some(addresses[i])
            })
            .count();
        if M::STABLE {
            assert_eq!(changes, 0, "{} moved a native survivor", M::NAME);
        }
        assert_eq!(map.len(), n);
        row(o, &map, n, "grow_after_8", round, t, 0, 1, 8, changes);
    }
}

fn main() {
    let o = Options::parse();
    // Rotate the selected controls, not the unfiltered list: otherwise a
    // prefix of excluded variants can leave every filtered round in one order.
    let names = [
        "word_orbit",
        "word_compact",
        "word_query",
        "word_certificate",
        "word_certificate_two",
        "word_certificate_side",
        "word_explicit",
        "hashbrown_boxed",
        "hashbrown_inline",
        "btree_boxed",
    ];
    let active: Vec<_> = names
        .iter()
        .enumerate()
        .filter_map(|(index, name)| {
            (o.filter.is_empty() || o.filter.split(',').any(|s| s == *name)).then_some(index)
        })
        .collect();
    assert!(!active.is_empty(), "filter selects no known structure");
    eprintln!(
        "Exact full-width u64 keys; std::DefaultHasher; stable native non-Clone Value except inline control; quantiles=batch ns/op; all process memory includes traces and allocator retention."
    );
    println!(
        "structure,key_kind,key_bytes,n,scenario,round,operations,elapsed_ns,ns_per_op,batch_logical_operations,batches,batch_p50_ns_per_op,batch_p95_ns_per_op,batch_p99_ns_per_op,batch_p999_ns_per_op,checksum,expected_checksum,reported_capacity,process_rss_kib,process_pss_kib,address_checks,address_changes,directory_allocation_bytes,auxiliary_allocation_bytes,node_allocation_payload_bytes,stored_key_buffer_bytes,cumulative_survivor_transfers,cumulative_modeled_descriptor_store_bytes,cumulative_overflow_updates,cumulative_node_allocations,cumulative_rehashes,cumulative_moved_survivor_events,cumulative_pair_swaps"
    );
    for &n in &o.sizes {
        let input = Input::new(n);
        for round in 0..o.rounds {
            for offset in 0..active.len() {
                match active[(round + offset) % active.len()] {
                    0 => run::<WordMap<Value, Builder, true>>(&o, &input, round),
                    1 => run::<WordMap<Value, Builder, true, 1>>(&o, &input, round),
                    2 => run::<WordMap<Value, Builder, true, 2>>(&o, &input, round),
                    3 => run::<CertificateMap<Value, Builder>>(&o, &input, round),
                    4 => run::<CertificateMap<Value, Builder, true, true>>(&o, &input, round),
                    5 => run::<CertificateMap<Value, Builder, false>>(&o, &input, round),
                    6 => run::<WordMap<Value, Builder, false>>(&o, &input, round),
                    7 => run::<Boxed>(&o, &input, round),
                    8 => run::<Inline>(&o, &input, round),
                    9 => run::<Tree>(&o, &input, round),
                    _ => unreachable!(),
                }
            }
        }
    }
}
