//! One isolated, statically dispatched dictionary trial per process.
//! See scripts/run.py for randomized repeated execution and result validation.
#![forbid(unsafe_code)]

use hashbrown::{HashTable, hash_table::Entry};
use nazo_layout_research::{PageMap, RankMap, WordPageMap, mix};
use std::collections::BTreeMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::hint::black_box;
use std::time::Instant;

trait Map: Sized {
    const TIER: &'static str = "dictionary";
    fn with_capacity(n: usize) -> Self;
    fn insert(&mut self, key: u64, value: u64) -> Option<u64>;
    fn get(&self, key: &u64) -> Option<u64>;
    fn remove(&mut self, key: &u64) -> Option<u64>;
    fn len(&self) -> usize;
    /// Inline header plus owned reserved allocation bytes; None means unavailable.
    fn reserved_bytes(&self) -> Option<usize> {
        None
    }
    fn overflow_len(&self) -> Option<usize> {
        None
    }
    fn borrowed_len(&self) -> Option<usize> {
        None
    }
    fn primary_slots(&self) -> Option<usize> {
        None
    }
}

macro_rules! page_backend {
    ($wrapper:ident, $map:ty) => {
        struct $wrapper<const PAIRED: bool>($map);
        impl<const PAIRED: bool> Map for $wrapper<PAIRED> {
            fn with_capacity(n: usize) -> Self {
                Self(<$map>::with_capacity(n, PAIRED))
            }
            #[inline]
            fn insert(&mut self, key: u64, value: u64) -> Option<u64> {
                self.0.insert(key, value)
            }
            #[inline]
            fn get(&self, key: &u64) -> Option<u64> {
                self.0.get(key).copied()
            }
            #[inline]
            fn remove(&mut self, key: &u64) -> Option<u64> {
                self.0.remove(key)
            }
            fn len(&self) -> usize {
                self.0.len()
            }
            fn reserved_bytes(&self) -> Option<usize> {
                Some(self.0.reserved_bytes())
            }
            fn overflow_len(&self) -> Option<usize> {
                Some(self.0.overflow_len())
            }
            fn borrowed_len(&self) -> Option<usize> {
                Some(self.0.borrowed_len())
            }
            fn primary_slots(&self) -> Option<usize> {
                Some(self.0.primary_slots())
            }
        }
    };
}

page_backend!(Pages, PageMap);
page_backend!(WordPages, WordPageMap);

impl Map for RankMap<u64> {
    fn with_capacity(n: usize) -> Self {
        Self::with_capacity(n)
    }
    #[inline]
    fn insert(&mut self, key: u64, value: u64) -> Option<u64> {
        self.insert(key, value)
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<u64> {
        self.get(key).copied()
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<u64> {
        self.remove(key)
    }
    fn len(&self) -> usize {
        self.len()
    }
    fn reserved_bytes(&self) -> Option<usize> {
        Some(self.reserved_bytes())
    }
}

struct Swiss(HashTable<(u64, u64)>);

impl Map for Swiss {
    fn with_capacity(n: usize) -> Self {
        Self(HashTable::with_capacity(n))
    }
    #[inline]
    fn insert(&mut self, key: u64, value: u64) -> Option<u64> {
        match self
            .0
            .entry(mix(key), |entry| entry.0 == key, |entry| mix(entry.0))
        {
            Entry::Occupied(mut entry) => Some(std::mem::replace(&mut entry.get_mut().1, value)),
            Entry::Vacant(entry) => {
                entry.insert((key, value));
                None
            }
        }
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<u64> {
        self.0
            .find(mix(*key), |entry| entry.0 == *key)
            .map(|entry| entry.1)
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<u64> {
        self.0
            .find_entry(mix(*key), |entry| entry.0 == *key)
            .ok()
            .map(|entry| entry.remove().0.1)
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn reserved_bytes(&self) -> Option<usize> {
        Some(std::mem::size_of::<Self>() + self.0.allocation_size())
    }
}

impl Map for BTreeMap<u64, u64> {
    fn with_capacity(_: usize) -> Self {
        Self::new()
    }
    #[inline]
    fn insert(&mut self, key: u64, value: u64) -> Option<u64> {
        self.insert(key, value)
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<u64> {
        self.get(key).copied()
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<u64> {
        self.remove(key)
    }
    fn len(&self) -> usize {
        self.len()
    }
}

/// Deterministic exact-u64 test hasher, deliberately not an adversarial-key defense.
#[derive(Default)]
struct MixHasher(u64);

impl Hasher for MixHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        self.write_u64(u64::from_ne_bytes(
            bytes.try_into().expect("u64-only test hasher"),
        ));
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = mix(value);
    }
}

type MixBuild = BuildHasherDefault<MixHasher>;

struct Baseline(nazo_state::Store<u64, u64, MixBuild>);

impl Map for Baseline {
    const TIER: &'static str = "engine-context";
    fn with_capacity(n: usize) -> Self {
        Self(nazo_state::Store::with_hasher_and_shards(
            n,
            256,
            MixBuild::default(),
        ))
    }
    #[inline]
    fn insert(&mut self, key: u64, value: u64) -> Option<u64> {
        self.0.insert(key, value)
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<u64> {
        self.0.read(key, |value| value.copied())
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<u64> {
        self.0.remove(key)
    }
    fn len(&self) -> usize {
        self.0.resident_len()
    }
}

struct Papaya(papaya::HashMap<u64, u64, MixBuild>);

impl Map for Papaya {
    const TIER: &'static str = "concurrent-map-context";
    fn with_capacity(n: usize) -> Self {
        Self(papaya::HashMap::with_capacity_and_hasher(
            n,
            MixBuild::default(),
        ))
    }
    #[inline]
    fn insert(&mut self, key: u64, value: u64) -> Option<u64> {
        self.0.pin().insert(key, value).copied()
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<u64> {
        self.0.pin().get(key).copied()
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<u64> {
        self.0.pin().remove(key).copied()
    }
    fn len(&self) -> usize {
        self.0.len()
    }
}

struct Scc(scc::HashMap<u64, u64, MixBuild>);

impl Map for Scc {
    const TIER: &'static str = "concurrent-map-context";
    fn with_capacity(n: usize) -> Self {
        Self(scc::HashMap::with_capacity_and_hasher(
            n,
            MixBuild::default(),
        ))
    }
    #[inline]
    fn insert(&mut self, key: u64, value: u64) -> Option<u64> {
        match self.0.entry_sync(key) {
            scc::hash_map::Entry::Occupied(mut entry) => Some(entry.insert(value)),
            scc::hash_map::Entry::Vacant(entry) => {
                entry.insert_entry(value);
                None
            }
        }
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<u64> {
        self.0.read_sync(key, |_, value| *value)
    }
    #[inline]
    fn remove(&mut self, key: &u64) -> Option<u64> {
        self.0.remove_sync(key).map(|(_, value)| value)
    }
    fn len(&self) -> usize {
        self.0.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scenario {
    Hit,
    Miss,
    Churn,
    Rotate,
    Growth,
    DependentHit,
}

impl Scenario {
    fn parse(value: &str) -> Self {
        match value {
            "hit" => Self::Hit,
            "miss" => Self::Miss,
            "churn" => Self::Churn,
            "rotate" => Self::Rotate,
            "growth" => Self::Growth,
            "dependent-hit" => Self::DependentHit,
            _ => panic!("unknown scenario {value}"),
        }
    }
}

struct Workload {
    keys: Vec<u64>,
    pairs: Vec<(u64, u64)>,
    queries: Vec<u64>,
    expected_values: Vec<u64>,
    misses: Vec<u64>,
    rotate_pairs: Vec<(u64, u64)>,
}

fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut state = seed;
    for i in (1..items.len()).rev() {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let j = (mix(state) % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

impl Workload {
    fn new(n: usize, seed: u64) -> Self {
        assert!(n > 0 && n <= usize::MAX / 2);
        // Distant seed-derived translations avoid nearly identical key sets for
        // adjacent small seeds. These are seeded layouts, not an IID guarantee.
        let base = mix(seed ^ 0x6a09_e667_f3bc_c909);
        // Translation and mix are bijective. [0,n) and [n,2n) are disjoint
        // before and after mapping, including seeds close to u64::MAX.
        let mut keys: Vec<_> = (0..n).map(|i| mix(base.wrapping_add(i as u64))).collect();
        shuffle(&mut keys, seed ^ 0xa81c_d23e_4976_b05f);
        let mut pairs: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(i, &key)| (key, keys[(i + 1) % n]))
            .collect();
        shuffle(&mut pairs, seed ^ 0xd1b5_4a32_d192_ed03);
        let mut query_indices: Vec<_> = (0..n).collect();
        shuffle(&mut query_indices, seed ^ 0x94d0_49bb_1331_11eb);
        let queries = query_indices.iter().map(|&i| keys[i]).collect();
        let expected_values = query_indices.iter().map(|&i| keys[(i + 1) % n]).collect();
        let misses: Vec<_> = (n..2 * n)
            .map(|i| mix(base.wrapping_add(i as u64)))
            .collect();
        let rotate_pairs = query_indices
            .iter()
            .map(|&i| (keys[i], misses[i]))
            .collect();
        Self {
            keys,
            pairs,
            queries,
            expected_values,
            misses,
            rotate_pairs,
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Digest {
    sum: u64,
    present: u64,
    absent: u64,
}

impl Digest {
    #[inline]
    fn add(&mut self, value: Option<u64>) {
        match value {
            Some(value) => {
                self.sum = self.sum.wrapping_add(value);
                self.present += 1;
            }
            None => self.absent += 1,
        }
    }
}

#[inline]
fn repeated<T>(items: &[T], iterations: usize, mut visit: impl FnMut(&T)) {
    for _ in 0..iterations / items.len() {
        for item in items {
            visit(item);
        }
    }
    for item in &items[..iterations % items.len()] {
        visit(item);
    }
}

fn execute<M: Map>(map: &mut M, work: &Workload, scenario: Scenario, iterations: usize) -> Digest {
    let mut digest = Digest::default();
    match scenario {
        Scenario::Hit => repeated(&work.queries, iterations, |key| {
            digest.add(black_box(map.get(black_box(key))));
        }),
        Scenario::Miss => repeated(&work.misses, iterations, |key| {
            digest.add(black_box(map.get(black_box(key))));
        }),
        Scenario::Churn => repeated(&work.queries, iterations, |key| {
            let removed = black_box(map.remove(black_box(key)));
            digest.add(removed);
            // The returned payload is loaded and used; no precomputed value replaces it.
            digest.add(black_box(map.insert(
                black_box(*key),
                black_box(removed.expect("churn lost a key")),
            )));
        }),
        Scenario::Rotate => {
            let n = work.rotate_pairs.len();
            let mut replace = |&(original, twin): &(u64, u64), odd: bool| {
                let (old, new) = if odd {
                    (twin, original)
                } else {
                    (original, twin)
                };
                let removed = black_box(map.remove(black_box(&old)));
                digest.add(removed);
                digest.add(black_box(map.insert(
                    black_box(new),
                    black_box(removed.expect("rotation lost a key")),
                )));
            };
            for pass in 0..iterations / n {
                for pair in &work.rotate_pairs {
                    replace(pair, !pass.is_multiple_of(2));
                }
            }
            for pair in &work.rotate_pairs[..iterations % n] {
                replace(pair, !(iterations / n).is_multiple_of(2));
            }
        }
        Scenario::Growth => {
            for &(key, value) in work.pairs.iter().take(iterations) {
                digest.add(black_box(map.insert(black_box(key), black_box(value))));
            }
        }
        Scenario::DependentHit => {
            let mut key = work.keys[0];
            for _ in 0..iterations {
                // The next address depends on the actual preceding payload load.
                let next = black_box(map.get(black_box(&key)));
                digest.add(next);
                key = next.expect("dependent chain lost a key");
            }
            black_box(key);
        }
    }
    digest
}

fn expected(work: &Workload, scenario: Scenario, iterations: usize) -> Digest {
    let mut result = Digest::default();
    match scenario {
        Scenario::Hit | Scenario::Churn | Scenario::Rotate => {
            repeated(&work.expected_values, iterations, |&value| {
                result.add(Some(value))
            });
            if matches!(scenario, Scenario::Churn | Scenario::Rotate) {
                result.absent = iterations as u64;
            }
        }
        Scenario::Miss | Scenario::Growth => result.absent = iterations as u64,
        Scenario::DependentHit => {
            for i in 0..iterations {
                result.add(Some(work.keys[(i + 1) % work.keys.len()]));
            }
        }
    }
    result
}

fn populate<M: Map>(map: &mut M, work: &Workload) {
    for &(key, value) in &work.pairs {
        assert_eq!(map.insert(key, value), None);
    }
}

fn verify_contents<M: Map>(map: &M, work: &Workload, scenario: Scenario, iterations: usize) {
    assert_eq!(map.len(), work.keys.len(), "incorrect final length");
    if scenario == Scenario::Rotate {
        let n = work.rotate_pairs.len();
        for (i, &(original, twin)) in work.rotate_pairs.iter().enumerate() {
            let odd = !(iterations / n + usize::from(i < iterations % n)).is_multiple_of(2);
            let (present, absent) = if odd {
                (twin, original)
            } else {
                (original, twin)
            };
            assert_eq!(
                map.get(&present),
                Some(work.expected_values[i]),
                "incorrect rotated payload"
            );
            assert_eq!(map.get(&absent), None, "rotated-away key remains");
        }
        return;
    }
    for (i, key) in work.keys.iter().enumerate() {
        assert_eq!(
            map.get(key),
            Some(work.keys[(i + 1) % work.keys.len()]),
            "incorrect final payload"
        );
    }
    for key in &work.misses {
        assert_eq!(map.get(key), None, "absent key unexpectedly exists");
    }
}

fn trial<M: Map>(
    backend: &str,
    scenario_name: &str,
    n: usize,
    seed: u64,
    iterations: usize,
    warmup: usize,
) {
    let scenario = Scenario::parse(scenario_name);
    let work = Workload::new(n, seed);
    let actual_iterations = if scenario == Scenario::Growth {
        n
    } else {
        iterations
    };
    let expected = expected(&work, scenario, actual_iterations);
    let mut map = M::with_capacity(if scenario == Scenario::Growth { 0 } else { n });
    // Construction is outside the timer even for growth. Expose its allocation
    // floor instead of presenting post-construction insertion as cold creation.
    let initial_reserved = map
        .reserved_bytes()
        .map_or_else(String::new, |value| value.to_string());
    let warmup_iterations;
    if scenario == Scenario::Growth {
        warmup_iterations = warmup.min(n);
        if warmup_iterations != 0 {
            let mut scratch = M::with_capacity(0);
            black_box(execute(&mut scratch, &work, scenario, warmup_iterations));
        }
    } else if scenario == Scenario::Rotate {
        warmup_iterations = warmup;
        if warmup_iterations != 0 {
            // Warm up on separate state so the timed operation sequence always
            // starts with original keys, independent of the warmup length.
            let mut scratch = M::with_capacity(n);
            populate(&mut scratch, &work);
            black_box(execute(&mut scratch, &work, scenario, warmup_iterations));
        }
        populate(&mut map, &work);
    } else {
        populate(&mut map, &work);
        warmup_iterations = warmup;
        black_box(execute(&mut map, &work, scenario, warmup_iterations));
    }
    let start = Instant::now();
    let digest = black_box(execute(&mut map, &work, scenario, actual_iterations));
    let elapsed_ns = start.elapsed().as_nanos();
    assert_eq!(
        digest, expected,
        "workload result differs from independent expected values"
    );
    verify_contents(&map, &work, scenario, actual_iterations);
    let operations = actual_iterations
        * if matches!(scenario, Scenario::Churn | Scenario::Rotate) {
            2
        } else {
            1
        };
    let reserved = map
        .reserved_bytes()
        .map_or_else(String::new, |value| value.to_string());
    let overflow = map
        .overflow_len()
        .map_or_else(String::new, |value| value.to_string());
    let borrowed = map
        .borrowed_len()
        .map_or_else(String::new, |value| value.to_string());
    let slots = map
        .primary_slots()
        .map_or_else(String::new, |value| value.to_string());
    println!(
        "backend,tier,scenario,n,seed,iterations,warmup_iterations,operations,elapsed_ns,ns_per_op,checksum,present,absent,expected_checksum,initial_reserved_bytes,reserved_bytes,final_len,overflow_len,borrowed_len,primary_slots"
    );
    println!(
        "{backend},{},{scenario_name},{n},{seed},{actual_iterations},{warmup_iterations},{operations},{elapsed_ns},{:.6},{},{},{},{},{initial_reserved},{reserved},{},{overflow},{borrowed},{slots}",
        M::TIER,
        elapsed_ns as f64 / operations as f64,
        digest.sum,
        digest.present,
        digest.absent,
        expected.sum,
        map.len()
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(
        (6..=7).contains(&args.len()),
        "usage: nazo-layout-research BACKEND SCENARIO SIZE SEED ITERATIONS [WARMUP_ITERATIONS]\nbackends: page paired word word-paired rank hashbrown btree baseline papaya scc\nscenarios: hit miss churn rotate growth dependent-hit"
    );
    let n: usize = args[3].parse().expect("SIZE must be an integer");
    let seed: u64 = args[4].parse().expect("SEED must be an integer");
    let iterations: usize = args[5].parse().expect("ITERATIONS must be an integer");
    assert!(n > 0 && iterations > 0 && iterations <= usize::MAX / 2);
    let warmup = args
        .get(6)
        .map(|value| value.parse().expect("WARMUP_ITERATIONS must be an integer"))
        .unwrap_or(n);
    match args[1].as_str() {
        "page" => trial::<Pages<false>>(&args[1], &args[2], n, seed, iterations, warmup),
        "paired" => trial::<Pages<true>>(&args[1], &args[2], n, seed, iterations, warmup),
        "word" => trial::<WordPages<false>>(&args[1], &args[2], n, seed, iterations, warmup),
        "word-paired" => trial::<WordPages<true>>(&args[1], &args[2], n, seed, iterations, warmup),
        "rank" => trial::<RankMap<u64>>(&args[1], &args[2], n, seed, iterations, warmup),
        "hashbrown" => trial::<Swiss>(&args[1], &args[2], n, seed, iterations, warmup),
        "btree" => trial::<BTreeMap<u64, u64>>(&args[1], &args[2], n, seed, iterations, warmup),
        "baseline" => trial::<Baseline>(&args[1], &args[2], n, seed, iterations, warmup),
        "papaya" => trial::<Papaya>(&args[1], &args[2], n, seed, iterations, warmup),
        "scc" => trial::<Scc>(&args[1], &args[2], n, seed, iterations, warmup),
        other => panic!("unknown backend {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate_backend<M: Map>() {
        for seed in [0, 1, u64::MAX - 3] {
            let work = Workload::new(37, seed);
            for scenario in [
                Scenario::Hit,
                Scenario::Miss,
                Scenario::Churn,
                Scenario::Rotate,
                Scenario::DependentHit,
            ] {
                let mut map = M::with_capacity(37);
                populate(&mut map, &work);
                assert_eq!(
                    execute(&mut map, &work, scenario, 113),
                    expected(&work, scenario, 113)
                );
                verify_contents(&map, &work, scenario, 113);
            }
            let mut map = M::with_capacity(0);
            assert_eq!(
                execute(&mut map, &work, Scenario::Growth, 37),
                expected(&work, Scenario::Growth, 37)
            );
            verify_contents(&map, &work, Scenario::Growth, 37);
        }
    }

    #[test]
    fn contract_oracle_agrees_with_reference_and_all_controls() {
        validate_backend::<BTreeMap<u64, u64>>();
        validate_backend::<Swiss>();
        validate_backend::<Baseline>();
        validate_backend::<Papaya>();
        validate_backend::<Scc>();
        validate_backend::<Pages<false>>();
        validate_backend::<Pages<true>>();
        validate_backend::<WordPages<false>>();
        validate_backend::<WordPages<true>>();
        validate_backend::<RankMap<u64>>();
    }
}
