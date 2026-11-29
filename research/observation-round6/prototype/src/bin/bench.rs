//! Complete sequential dictionary paths. Source-bound guest timing, not PMU evidence.
#![forbid(unsafe_code)]

use hashbrown::{HashMap, HashTable, hash_table::Entry};
use nazo_state::Store;
use observation_map::{FastBuild, Map, mix};
use std::hash::{BuildHasher, Hash, Hasher};
use std::hint::black_box;
use std::mem::{replace, size_of};
use std::time::Instant;

struct Value {
    id: u64,
    next: u64,
    payload: [u8; 16],
}
impl Value {
    fn new(id: usize, next: usize) -> Self {
        let mut payload = [0u8; 16];
        payload[..8].copy_from_slice(&mix(id as u64).to_le_bytes());
        payload[8..].copy_from_slice(&mix(id as u64 ^ 0xa9c3).to_le_bytes());
        Self {
            id: id as u64,
            next: next as u64,
            payload,
        }
    }
    #[inline]
    fn word(&self) -> u64 {
        self.id
            .wrapping_mul(17)
            .wrapping_add(self.next)
            .wrapping_add(u64::from_le_bytes(self.payload[..8].try_into().unwrap()))
            .wrapping_add(u64::from_le_bytes(self.payload[8..].try_into().unwrap()))
    }
}

#[derive(Clone, Copy)]
struct Read {
    next: usize,
    word: u64,
}
impl From<&Value> for Read {
    #[inline]
    fn from(value: &Value) -> Self {
        Self {
            next: value.next as usize,
            word: value.word(),
        }
    }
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
struct Bytes64(Vec<u8>);
impl Key for Bytes64 {
    const LABEL: &'static str = "bytes64";
    const HEAP_BYTES: usize = 64;
    fn from_id(id: usize) -> Self {
        let mut bytes = vec![0x91; 64];
        bytes[56..].copy_from_slice(&mix(id as u64).to_le_bytes());
        Self(bytes)
    }
}
#[derive(Eq, PartialEq)]
struct Collision(u64);
impl Hash for Collision {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(0x8f7a);
    }
}
impl Key for Collision {
    const LABEL: &'static str = "collision";
    const HEAP_BYTES: usize = 0;
    fn from_id(id: usize) -> Self {
        Self(mix(id as u64))
    }
}

#[derive(Clone, Copy, Default)]
struct Footprint {
    stable_address: bool,
    directory_bytes: Option<usize>,
    arena_bytes: Option<usize>,
    live_nodes: usize,
    tile_count: Option<usize>,
    slab_count: Option<usize>,
    stride: Option<usize>,
    color_counts: Option<[usize; 16]>,
}

trait Dictionary<K>: Sized {
    const STABLE_ADDRESS: bool;
    const RESIZABLE: bool;
    fn new(capacity: usize) -> Self;
    fn read(&self, key: &K) -> Option<Read>;
    fn address(&self, key: &K) -> Option<usize>;
    fn insert(&mut self, key: K, value: Value) -> Option<Value>;
    fn remove(&mut self, key: &K) -> Option<Value>;
    fn reserve_total(&mut self, capacity: usize);
    fn shrink(&mut self);
    fn len(&self) -> usize;
    fn footprint(&self) -> Footprint;
}
impl<K: Hash + Eq, const MODE: u8> Dictionary<K> for Map<K, Value, FastBuild, MODE, false> {
    const STABLE_ADDRESS: bool = true;
    const RESIZABLE: bool = true;
    fn new(capacity: usize) -> Self {
        Self::with_capacity_and_hasher(capacity, FastBuild)
    }
    #[inline]
    fn read(&self, key: &K) -> Option<Read> {
        self.get(key).map(Read::from)
    }
    fn address(&self, key: &K) -> Option<usize> {
        self.get(key).map(|v| v as *const Value as usize)
    }
    #[inline]
    fn insert(&mut self, key: K, value: Value) -> Option<Value> {
        self.insert(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Value> {
        self.remove(key).map(|(_, value)| value)
    }
    fn reserve_total(&mut self, capacity: usize) {
        self.reserve(capacity);
    }
    fn shrink(&mut self) {
        self.shrink_to_fit();
    }
    fn len(&self) -> usize {
        self.len()
    }
    fn footprint(&self) -> Footprint {
        let f = self.footprint();
        Footprint {
            stable_address: true,
            directory_bytes: Some(f.directory_bytes),
            arena_bytes: Some(f.arena_bytes),
            live_nodes: f.live_nodes,
            tile_count: Some(f.tile_count),
            slab_count: Some(f.slab_count),
            stride: Some(f.stride),
            color_counts: Some(f.color_counts),
        }
    }
}

// The extra word in PAD=1 matches the candidate's native next-pointer field.
// PAD=0 remains the stronger lean stable-native control.
#[repr(C)]
struct SwissNode<K, V, const PAD: usize> {
    hash: u64,
    key: K,
    value: V,
    padding: [usize; PAD],
}
struct Swiss<K, V, const PAD: usize> {
    table: HashTable<Box<SwissNode<K, V, PAD>>>,
}
impl<K: Hash + Eq, V, const PAD: usize> Swiss<K, V, PAD> {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            table: HashTable::with_capacity(capacity),
        }
    }
    #[inline]
    fn get(&self, key: &K) -> Option<&V> {
        let hash = FastBuild.hash_one(key);
        self.table
            .find(hash, |node| node.hash == hash && node.key == *key)
            .map(|node| &node.value)
    }
    #[inline]
    fn put(&mut self, key: K, value: V) -> Option<V> {
        let hash = FastBuild.hash_one(&key);
        match self.table.entry(
            hash,
            |node| node.hash == hash && node.key == key,
            |node| node.hash,
        ) {
            Entry::Occupied(mut entry) => Some(replace(&mut entry.get_mut().value, value)),
            Entry::Vacant(entry) => {
                entry.insert(Box::new(SwissNode {
                    hash,
                    key,
                    value,
                    padding: [0; PAD],
                }));
                None
            }
        }
    }
    #[inline]
    fn take(&mut self, key: &K) -> Option<V> {
        let hash = FastBuild.hash_one(key);
        let (node, _) = self
            .table
            .find_entry(hash, |node| node.hash == hash && node.key == *key)
            .ok()?
            .remove();
        Some(node.value)
    }
    fn reserve_total(&mut self, total: usize) {
        self.table
            .reserve(total.saturating_sub(self.table.len()), |node| node.hash);
    }
    fn shrink(&mut self) {
        self.table.shrink_to_fit(|node| node.hash);
    }
}
impl<K: Hash + Eq, const PAD: usize> Dictionary<K> for Swiss<K, Value, PAD> {
    const STABLE_ADDRESS: bool = true;
    const RESIZABLE: bool = true;
    fn new(capacity: usize) -> Self {
        Self::with_capacity(capacity)
    }
    #[inline]
    fn read(&self, key: &K) -> Option<Read> {
        self.get(key).map(Read::from)
    }
    fn address(&self, key: &K) -> Option<usize> {
        self.get(key).map(|v| v as *const Value as usize)
    }
    #[inline]
    fn insert(&mut self, key: K, value: Value) -> Option<Value> {
        self.put(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Value> {
        self.take(key)
    }
    fn reserve_total(&mut self, capacity: usize) {
        self.reserve_total(capacity);
    }
    fn shrink(&mut self) {
        self.shrink();
    }
    fn len(&self) -> usize {
        self.table.len()
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            stable_address: true,
            directory_bytes: Some(self.table.allocation_size()),
            arena_bytes: Some(self.table.len() * size_of::<SwissNode<K, Value, PAD>>()),
            live_nodes: self.table.len(),
            stride: Some(size_of::<SwissNode<K, Value, PAD>>()),
            ..Footprint::default()
        }
    }
}

struct Baseline<K>(Store<K, Box<Value>, FastBuild>);
impl<K: Hash + Eq> Dictionary<K> for Baseline<K> {
    const STABLE_ADDRESS: bool = true;
    const RESIZABLE: bool = false;
    fn new(capacity: usize) -> Self {
        Self(Store::with_hasher_and_shards(capacity, 1, FastBuild))
    }
    #[inline]
    fn read(&self, key: &K) -> Option<Read> {
        self.0
            .read(key, |value| value.map(|v| Read::from(v.as_ref())))
    }
    fn address(&self, key: &K) -> Option<usize> {
        self.0.read(key, |value| {
            value.map(|v| v.as_ref() as *const Value as usize)
        })
    }
    #[inline]
    fn insert(&mut self, key: K, value: Value) -> Option<Value> {
        self.0.insert(key, Box::new(value)).map(|v| *v)
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Value> {
        self.0.remove(key).map(|v| *v)
    }
    fn reserve_total(&mut self, _: usize) {
        unreachable!("Baseline has no reserve API")
    }
    fn shrink(&mut self) {
        unreachable!("Baseline has no shrink API")
    }
    fn len(&self) -> usize {
        self.0.resident_len()
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            stable_address: true,
            live_nodes: self.len(),
            arena_bytes: Some(self.len() * size_of::<Value>()),
            ..Footprint::default()
        }
    }
}

// Ordinary native values may move between operations. Rust borrowing still
// prevents structural mutation while a value is borrowed; no Box is necessary.
#[repr(C)]
struct InlineNode<K> {
    hash: u64,
    key: K,
    value: Value,
}
struct SwissInline<K>(HashTable<InlineNode<K>>);
impl<K: Hash + Eq> Dictionary<K> for SwissInline<K> {
    const STABLE_ADDRESS: bool = false;
    const RESIZABLE: bool = true;
    fn new(capacity: usize) -> Self {
        Self(HashTable::with_capacity(capacity))
    }
    #[inline]
    fn read(&self, key: &K) -> Option<Read> {
        let hash = FastBuild.hash_one(key);
        self.0
            .find(hash, |n| n.hash == hash && n.key == *key)
            .map(|n| Read::from(&n.value))
    }
    fn address(&self, key: &K) -> Option<usize> {
        let hash = FastBuild.hash_one(key);
        self.0
            .find(hash, |n| n.hash == hash && n.key == *key)
            .map(|n| &n.value as *const Value as usize)
    }
    #[inline]
    fn insert(&mut self, key: K, value: Value) -> Option<Value> {
        let hash = FastBuild.hash_one(&key);
        match self
            .0
            .entry(hash, |n| n.hash == hash && n.key == key, |n| n.hash)
        {
            Entry::Occupied(mut e) => Some(replace(&mut e.get_mut().value, value)),
            Entry::Vacant(e) => {
                e.insert(InlineNode { hash, key, value });
                None
            }
        }
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Value> {
        let hash = FastBuild.hash_one(key);
        let (node, _) = self
            .0
            .find_entry(hash, |n| n.hash == hash && n.key == *key)
            .ok()?
            .remove();
        Some(node.value)
    }
    fn reserve_total(&mut self, total: usize) {
        self.0
            .reserve(total.saturating_sub(self.0.len()), |n| n.hash);
    }
    fn shrink(&mut self) {
        self.0.shrink_to_fit(|n| n.hash);
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            directory_bytes: Some(self.0.allocation_size()),
            arena_bytes: Some(0),
            live_nodes: self.0.len(),
            stride: Some(size_of::<InlineNode<K>>()),
            ..Footprint::default()
        }
    }
}
struct SwissHashMap<K>(HashMap<K, Value, FastBuild>);
impl<K: Hash + Eq> Dictionary<K> for SwissHashMap<K> {
    const STABLE_ADDRESS: bool = false;
    const RESIZABLE: bool = true;
    fn new(capacity: usize) -> Self {
        Self(HashMap::with_capacity_and_hasher(capacity, FastBuild))
    }
    #[inline]
    fn read(&self, key: &K) -> Option<Read> {
        self.0.get(key).map(Read::from)
    }
    fn address(&self, key: &K) -> Option<usize> {
        self.0.get(key).map(|v| v as *const Value as usize)
    }
    #[inline]
    fn insert(&mut self, key: K, value: Value) -> Option<Value> {
        self.0.insert(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Value> {
        self.0.remove(key)
    }
    fn reserve_total(&mut self, total: usize) {
        self.0.reserve(total.saturating_sub(self.0.len()));
    }
    fn shrink(&mut self) {
        self.0.shrink_to_fit();
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            directory_bytes: Some(self.0.allocation_size()),
            arena_bytes: Some(0),
            live_nodes: self.0.len(),
            stride: Some(size_of::<(K, Value)>()),
            ..Footprint::default()
        }
    }
}
struct BaselineInline<K>(Store<K, Value, FastBuild>);
impl<K: Hash + Eq> Dictionary<K> for BaselineInline<K> {
    const STABLE_ADDRESS: bool = false;
    const RESIZABLE: bool = false;
    fn new(capacity: usize) -> Self {
        Self(Store::with_hasher_and_shards(capacity, 1, FastBuild))
    }
    #[inline]
    fn read(&self, key: &K) -> Option<Read> {
        self.0.read(key, |v| v.map(Read::from))
    }
    fn address(&self, key: &K) -> Option<usize> {
        self.0.read(key, |v| v.map(|v| v as *const Value as usize))
    }
    #[inline]
    fn insert(&mut self, key: K, value: Value) -> Option<Value> {
        self.0.insert(key, value)
    }
    #[inline]
    fn remove(&mut self, key: &K) -> Option<Value> {
        self.0.remove(key)
    }
    fn reserve_total(&mut self, _: usize) {
        unreachable!("Baseline has no reserve API")
    }
    fn shrink(&mut self) {
        unreachable!("Baseline has no shrink API")
    }
    fn len(&self) -> usize {
        self.0.resident_len()
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            live_nodes: self.len(),
            arena_bytes: Some(0),
            ..Footprint::default()
        }
    }
}

struct Options {
    map: String,
    key: String,
    n: usize,
    ops: usize,
    seed: u64,
}
impl Options {
    fn parse() -> Self {
        let mut result = Self {
            map: String::new(),
            key: "u64".to_owned(),
            n: 16384,
            ops: 65536,
            seed: 7,
        };
        let mut args = std::env::args().skip(1);
        while let Some(name) = args.next() {
            let value = args
                .next()
                .unwrap_or_else(|| panic!("missing argument for {name}"));
            match name.as_str() {
                "--map" => result.map = value,
                "--key" => result.key = value,
                "--n" => result.n = value.parse().unwrap(),
                "--ops" => result.ops = value.parse().unwrap(),
                "--seed" => result.seed = value.parse().unwrap(),
                _ => panic!("unknown argument {name}"),
            }
        }
        assert!(result.n >= 2 && result.ops > 0);
        assert!(result.n <= usize::MAX / 8);
        result
    }
}

fn permutation(n: usize, seed: u64) -> Vec<usize> {
    let mut order: Vec<_> = (0..n).collect();
    let mut state = seed;
    for i in (1..n).rev() {
        state = mix(state ^ i as u64);
        order.swap(i, state as usize % (i + 1));
    }
    order
}
fn successors(order: &[usize]) -> Vec<usize> {
    let mut next = vec![0; order.len()];
    for i in 0..order.len() {
        next[order[i]] = order[(i + 1) % order.len()];
    }
    next
}
fn nullable(value: Option<usize>) -> String {
    value.map_or_else(|| "null".to_owned(), |n| n.to_string())
}
// Flat output record; called only after the measured interval.
#[allow(clippy::too_many_arguments)]
fn report<K: Key>(
    options: &Options,
    phase: &str,
    unit: &str,
    operations: usize,
    elapsed: u128,
    checksum: u64,
    expected: u64,
    footprint: Footprint,
) {
    assert_eq!(checksum, expected, "{phase} semantic checksum");
    let colors = footprint
        .color_counts
        .map_or_else(|| "null".to_owned(), |v| format!("{v:?}"));
    println!(
        concat!(
            "{{\"kind\":\"timing\",\"map\":\"{}\",\"key\":\"{}\",\"n\":{},",
            "\"scenario\":\"{}\",\"unit\":\"{}\",\"ops\":{},\"elapsed_ns\":{},",
            "\"checksum\":{},\"expected\":{},\"len\":{},\"directory_bytes\":{},",
            "\"arena_bytes\":{},\"tile_count\":{},\"slab_count\":{},\"stride\":{},",
            "\"key_heap_bytes\":{},\"color_counts\":{},\"stable_address\":{}}}"
        ),
        options.map,
        K::LABEL,
        options.n,
        phase,
        unit,
        operations,
        elapsed,
        checksum,
        expected,
        footprint.live_nodes,
        nullable(footprint.directory_bytes),
        nullable(footprint.arena_bytes),
        nullable(footprint.tile_count),
        nullable(footprint.slab_count),
        nullable(footprint.stride),
        footprint.live_nodes * K::HEAP_BYTES,
        colors,
        footprint.stable_address
    );
}

fn verify_set<K: Key, M: Dictionary<K>>(map: &M, base: usize, next: &[usize]) {
    assert_eq!(map.len(), next.len());
    for (index, &successor) in next.iter().enumerate() {
        let observed = map
            .read(&K::from_id(base + index))
            .expect("missing resident");
        assert_eq!(observed.word, Value::new(base + index, successor).word());
        assert_eq!(observed.next, successor);
    }
}
fn prepare<K: Key>(base: usize, next: &[usize]) -> Vec<(K, Value)> {
    next.iter()
        .enumerate()
        .map(|(i, &next)| (K::from_id(base + i), Value::new(base + i, next)))
        .collect()
}
fn build<K: Key, M: Dictionary<K>>(options: &Options, next: &[usize], reserved: bool) -> M {
    let mut staged = prepare::<K>(0, next).into_iter();
    let expected = next
        .iter()
        .enumerate()
        .fold(0u64, |s, (i, &n)| s.wrapping_add(Value::new(i, n).word()));
    let mut checksum = 0u64;
    let start = Instant::now();
    let mut map = M::new(if reserved { options.n } else { 0 });
    for (key, value) in staged.by_ref() {
        checksum = checksum.wrapping_add(value.word());
        assert!(map.insert(key, value).is_none());
    }
    let elapsed = start.elapsed().as_nanos();
    let f = map.footprint();
    assert_eq!(map.len(), options.n);
    report::<K>(
        options,
        if reserved { "reserved_build" } else { "grow" },
        if reserved {
            "insert_including_reservation"
        } else {
            "insert"
        },
        options.n,
        elapsed,
        checksum,
        expected,
        f,
    );
    verify_set::<K, M>(&map, 0, next);
    map
}

fn reads<K: Key, M: Dictionary<K>>(
    options: &Options,
    map: &M,
    order: &[usize],
    next: &[usize],
    prefix: &str,
) {
    let n = order.len();
    let passes = options.ops.div_ceil(n);
    let operations = passes * n;
    let keys: Vec<_> = (0..n).map(K::from_id).collect();
    let misses: Vec<_> = (n..2 * n).map(K::from_id).collect();
    let expected = next
        .iter()
        .enumerate()
        .fold(0u64, |s, (i, &n)| s.wrapping_add(Value::new(i, n).word()))
        .wrapping_mul(passes as u64);
    let f = map.footprint();
    let warm = order.iter().fold(0u64, |s, &i| {
        s.wrapping_add(map.read(black_box(&keys[i])).unwrap().word)
    });
    black_box(warm);
    let mut checksum = 0u64;
    let start = Instant::now();
    for _ in 0..passes {
        for &i in order {
            checksum =
                checksum.wrapping_add(map.read(black_box(&keys[i])).expect("hit absent").word);
        }
    }
    let elapsed = start.elapsed().as_nanos();
    report::<K>(
        options,
        &format!("{prefix}hit"),
        "lookup",
        operations,
        elapsed,
        checksum,
        expected,
        f,
    );
    let mut found = 0u64;
    let start = Instant::now();
    for _ in 0..passes {
        for &i in order {
            found += u64::from(map.read(black_box(&misses[i])).is_some());
        }
    }
    let elapsed = start.elapsed().as_nanos();
    report::<K>(
        options,
        &format!("{prefix}miss"),
        "lookup",
        operations,
        elapsed,
        found,
        0,
        f,
    );
    let mut checksum = 0u64;
    let mut index = black_box(order[0]);
    let start = Instant::now();
    for _ in 0..operations {
        let value = map
            .read(black_box(&keys[index]))
            .expect("dependent hit absent");
        checksum = checksum.wrapping_add(value.word);
        index = value.next;
    }
    let elapsed = start.elapsed().as_nanos();
    assert_eq!(index, order[0]);
    report::<K>(
        options,
        &format!("{prefix}dependent"),
        "lookup",
        operations,
        elapsed,
        checksum,
        expected,
        f,
    );
}

fn churn<K: Key, M: Dictionary<K>>(
    options: &Options,
    map: &mut M,
    order: &[usize],
    next: &[usize],
) {
    let n = options.n;
    let passes = options.ops.div_ceil(n).max(2);
    let operations = passes * n;
    let mut incoming = Vec::with_capacity(operations);
    let mut queries = Vec::with_capacity(operations);
    let mut expected = 0u64;
    for pass in 0..passes {
        for &index in order {
            let old_id = if pass == 0 {
                index
            } else {
                (pass + 1) * n + index
            };
            let new_id = (pass + 2) * n + index;
            queries.push(K::from_id(old_id));
            let value = Value::new(new_id, next[index]);
            expected = expected
                .wrapping_add(Value::new(old_id, next[index]).word())
                .wrapping_add(value.word());
            incoming.push((K::from_id(new_id), value));
        }
    }
    let mut incoming = incoming.into_iter();
    let mut checksum = 0u64;
    let start = Instant::now();
    for query in &queries {
        let removed = map
            .remove(black_box(query))
            .expect("churn lost prior identity");
        checksum = checksum.wrapping_add(removed.word());
        let (key, value) = incoming.next().unwrap();
        checksum = checksum.wrapping_add(value.word());
        assert!(map.insert(key, value).is_none());
    }
    let elapsed = start.elapsed().as_nanos();
    let f = map.footprint();
    report::<K>(
        options,
        "churn",
        "delete_insert_pair",
        operations,
        elapsed,
        checksum,
        expected,
        f,
    );
    verify_set::<K, M>(map, (passes + 1) * n, next);
    for index in 0..n {
        assert!(map.read(&K::from_id(index)).is_none());
    }
}

fn resize_and_shrink<K: Key, M: Dictionary<K>>(options: &Options, order: &[usize], next: &[usize]) {
    let mut map = M::new(options.n);
    for (key, value) in prepare::<K>(0, next) {
        assert!(map.insert(key, value).is_none());
    }
    let sample_ids: Vec<_> = (0..options.n).step_by((options.n / 16).max(1)).collect();
    let addresses: Vec<_> = sample_ids
        .iter()
        .map(|&i| map.address(&K::from_id(i)).unwrap())
        .collect();
    for factor in [2, 4] {
        let start = Instant::now();
        map.reserve_total(options.n * factor);
        let elapsed = start.elapsed().as_nanos();
        let f = map.footprint();
        report::<K>(
            options,
            &format!("reserve{factor}"),
            "reserve_call",
            1,
            elapsed,
            map.len() as u64,
            options.n as u64,
            f,
        );
        for (&id, &address) in sample_ids.iter().zip(&addresses) {
            if M::STABLE_ADDRESS {
                assert_eq!(map.address(&K::from_id(id)), Some(address));
            }
        }
        verify_set::<K, M>(&map, 0, next);
        reads::<K, M>(options, &map, order, next, &format!("reserve{factor}_"));
    }
    let removed = options.n / 2;
    let staged: Vec<_> = (0..removed).map(K::from_id).collect();
    let expected = next[..removed]
        .iter()
        .enumerate()
        .fold(0u64, |s, (i, &n)| s.wrapping_add(Value::new(i, n).word()));
    let mut checksum = 0u64;
    let start = Instant::now();
    for key in &staged {
        checksum = checksum.wrapping_add(
            map.remove(black_box(key))
                .expect("remove-half missing")
                .word(),
        );
    }
    let elapsed = start.elapsed().as_nanos();
    let f = map.footprint();
    report::<K>(
        options,
        "remove_half",
        "remove",
        removed,
        elapsed,
        checksum,
        expected,
        f,
    );
    let survivor_addresses: Vec<_> = sample_ids
        .iter()
        .copied()
        .filter(|&i| i >= removed)
        .map(|i| (i, map.address(&K::from_id(i)).unwrap()))
        .collect();
    let start = Instant::now();
    map.shrink();
    let elapsed = start.elapsed().as_nanos();
    let f = map.footprint();
    let live = options.n - removed;
    report::<K>(
        options,
        "shrink",
        "shrink_call",
        1,
        elapsed,
        map.len() as u64,
        live as u64,
        f,
    );
    for (id, address) in survivor_addresses {
        if M::STABLE_ADDRESS {
            assert_eq!(map.address(&K::from_id(id)), Some(address));
        }
    }
    for (id, &successor) in next.iter().enumerate() {
        let value = map.read(&K::from_id(id));
        if id < removed {
            assert!(value.is_none());
        } else {
            assert_eq!(value.unwrap().word, Value::new(id, successor).word());
        }
    }
    let live_order: Vec<_> = order.iter().copied().filter(|&i| i >= removed).collect();
    let missing_order: Vec<_> = order.iter().copied().filter(|&i| i < removed).collect();
    let queries: Vec<_> = (0..options.n).map(K::from_id).collect();
    let passes = options.ops.div_ceil(live);
    let expected = (removed..options.n)
        .fold(0u64, |s, i| s.wrapping_add(Value::new(i, next[i]).word()))
        .wrapping_mul(passes as u64);
    black_box(live_order.iter().fold(0u64, |s, &i| {
        s.wrapping_add(map.read(&queries[i]).unwrap().word)
    }));
    let mut checksum = 0u64;
    let start = Instant::now();
    for _ in 0..passes {
        for &i in &live_order {
            checksum = checksum.wrapping_add(map.read(black_box(&queries[i])).unwrap().word);
        }
    }
    let elapsed = start.elapsed().as_nanos();
    report::<K>(
        options,
        "shrink_hit",
        "lookup",
        passes * live,
        elapsed,
        checksum,
        expected,
        f,
    );
    let passes = options.ops.div_ceil(removed);
    let mut found = 0u64;
    let start = Instant::now();
    for _ in 0..passes {
        for &i in &missing_order {
            found += u64::from(map.read(black_box(&queries[i])).is_some());
        }
    }
    let elapsed = start.elapsed().as_nanos();
    report::<K>(
        options,
        "shrink_miss",
        "lookup",
        passes * removed,
        elapsed,
        found,
        0,
        f,
    );
}

fn run<K: Key, M: Dictionary<K>>(options: &Options) {
    assert_eq!(size_of::<Value>(), 32);
    let order = permutation(options.n, options.seed);
    let next = successors(&order);
    {
        let mut map = build::<K, M>(options, &next, true);
        reads::<K, M>(options, &map, &order, &next, "");
        churn::<K, M>(options, &mut map, &order, &next);
    }
    {
        let map = build::<K, M>(options, &next, false);
        reads::<K, M>(options, &map, &order, &next, "grown_");
    }
    if M::RESIZABLE {
        resize_and_shrink::<K, M>(options, &order, &next);
    }
}
fn select<K: Key>(options: &Options) {
    match options.map.as_str() {
        "color_address" => run::<K, Map<K, Value, FastBuild, 0, false>>(options),
        "color_explicit" => run::<K, Map<K, Value, FastBuild, 1, false>>(options),
        "color_eager" => run::<K, Map<K, Value, FastBuild, 2, false>>(options),
        "uniform_eager" => run::<K, Map<K, Value, FastBuild, 3, false>>(options),
        "swiss_lean" => run::<K, Swiss<K, Value, 0>>(options),
        "swiss_matched" => run::<K, Swiss<K, Value, 1>>(options),
        "baseline_native" => run::<K, Baseline<K>>(options),
        "swiss_inline" => run::<K, SwissInline<K>>(options),
        "swiss_hashmap" => run::<K, SwissHashMap<K>>(options),
        "baseline_inline" => run::<K, BaselineInline<K>>(options),
        _ => panic!("unknown map {}", options.map),
    }
}
fn main() {
    let options = Options::parse();
    match options.key.as_str() {
        "u64" => select::<u64>(&options),
        "bytes64" => select::<Bytes64>(&options),
        "collision" => select::<Collision>(&options),
        _ => panic!("unknown key {}", options.key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    fn control<K: Key, M: Dictionary<K>>() {
        let mut map = M::new(0);
        for i in 0..97 {
            assert!(map.insert(K::from_id(i), Value::new(i, i + 1)).is_none());
        }
        let address = map.address(&K::from_id(67));
        for i in 0..47 {
            assert_eq!(map.remove(&K::from_id(i)).unwrap().id, i as u64);
        }
        if M::RESIZABLE {
            map.reserve_total(1024);
            map.shrink();
        }
        if M::STABLE_ADDRESS {
            assert_eq!(map.address(&K::from_id(67)), address);
        }
        assert_eq!(map.len(), 50);
        for i in 0..47 {
            assert!(map.read(&K::from_id(i)).is_none());
        }
        for i in 47..97 {
            assert_eq!(
                map.read(&K::from_id(i)).unwrap().word,
                Value::new(i, i + 1).word()
            );
        }
        for round in 0..5 {
            for i in 47..97 {
                let old = i + round * 1000;
                assert!(map.remove(&K::from_id(old)).is_some());
                assert!(
                    map.insert(K::from_id(old + 1000), Value::new(old + 1000, i + 1))
                        .is_none()
                );
            }
        }
        for i in 47..97 {
            assert!(map.read(&K::from_id(i + 5000)).is_some());
        }
        assert_eq!(map.len(), 50);
    }
    #[test]
    fn control_exact_collisions_and_capacity() {
        control::<Collision, Swiss<Collision, Value, 0>>();
        control::<Collision, Swiss<Collision, Value, 1>>();
        control::<Collision, Baseline<Collision>>();
        control::<Collision, SwissInline<Collision>>();
        control::<Collision, SwissHashMap<Collision>>();
        control::<Collision, BaselineInline<Collision>>();
    }
    #[test]
    fn control_long_keys_and_capacity() {
        control::<Bytes64, Swiss<Bytes64, Value, 0>>();
        control::<Bytes64, Swiss<Bytes64, Value, 1>>();
        control::<Bytes64, Baseline<Bytes64>>();
        control::<Bytes64, SwissInline<Bytes64>>();
        control::<Bytes64, SwissHashMap<Bytes64>>();
        control::<Bytes64, BaselineInline<Bytes64>>();
    }
    #[test]
    fn selected_map_contract() {
        control::<Collision, Map<Collision, Value, FastBuild, 0, false>>();
        control::<Collision, Map<Collision, Value, FastBuild, 1, false>>();
        control::<Collision, Map<Collision, Value, FastBuild, 2, false>>();
        control::<Collision, Map<Collision, Value, FastBuild, 3, false>>();
    }
    struct Tracked {
        count: Arc<AtomicUsize>,
    }
    impl Drop for Tracked {
        fn drop(&mut self) {
            self.count.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn tracked<const PAD: usize>() {
        let count = Arc::new(AtomicUsize::new(0));
        let mut map = Swiss::<u64, Tracked, PAD>::with_capacity(0);
        for key in 0..71 {
            assert!(
                map.put(
                    key,
                    Tracked {
                        count: count.clone()
                    }
                )
                .is_none()
            );
        }
        let address = map.get(&35).unwrap() as *const Tracked as usize;
        map.reserve_total(2048);
        map.shrink();
        assert_eq!(map.get(&35).unwrap() as *const Tracked as usize, address);
        drop(map.take(&35));
        assert_eq!(count.load(Ordering::Relaxed), 1);
        drop(map.put(
            36,
            Tracked {
                count: count.clone(),
            },
        ));
        assert_eq!(count.load(Ordering::Relaxed), 2);
        drop(map);
        assert_eq!(count.load(Ordering::Relaxed), 72);
    }
    #[test]
    fn swiss_nonclone_ownership_exactly_once() {
        tracked::<0>();
        tracked::<1>();
    }
}
