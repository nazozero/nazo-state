mod count;

use count::{Build, Counts, Key};
use minimum_storage_controls::{Cached, Dictionary, Direct, LazyCached, Lean};
use serde::Serialize;
use std::hash::Hash;
use std::io::{Write, stdout};

#[global_allocator]
static ALLOCATOR: count::CountingSystem = count::CountingSystem;

trait KeyData: Eq + Hash {
    fn make(id: u64) -> Self;
}
// Same reversible 64-bit mixing and content generation as the timing harness.
fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}
impl KeyData for u64 {
    fn make(id: u64) -> Self {
        mix(id)
    }
}
#[derive(Eq, PartialEq, Hash)]
#[repr(transparent)]
struct Bytes<const N: usize>(Vec<u8>);
impl<const N: usize> KeyData for Bytes<N> {
    fn make(id: u64) -> Self {
        let mut bytes = vec![0x91; N];
        bytes[N - 8..].copy_from_slice(&mix(id).to_le_bytes());
        Self(bytes)
    }
}

trait Native {
    fn make(id: u64) -> Self;
    fn checked_id(&self) -> u64;
}
#[repr(C)]
struct Inline<const N: usize> {
    id: u64,
    bytes: [u8; N],
}
impl<const N: usize> Native for Inline<N> {
    fn make(id: u64) -> Self {
        count::created();
        Self {
            id,
            bytes: [id as u8; N],
        }
    }
    fn checked_id(&self) -> u64 {
        assert!(self.bytes.iter().all(|byte| *byte == self.id as u8));
        self.id
    }
}
impl<const N: usize> Drop for Inline<N> {
    fn drop(&mut self) {
        count::destroyed();
    }
}
struct Owned64 {
    id: u64,
    bytes: Vec<u8>,
}
impl Native for Owned64 {
    fn make(id: u64) -> Self {
        count::created();
        let mut bytes = vec![id as u8; 64];
        bytes[56..].copy_from_slice(&mix(id).to_le_bytes());
        Self { id, bytes }
    }
    fn checked_id(&self) -> u64 {
        assert_eq!(self.bytes.len(), 64);
        assert!(self.bytes[..56].iter().all(|byte| *byte == self.id as u8));
        assert_eq!(
            u64::from_le_bytes(self.bytes[56..].try_into().unwrap()),
            mix(self.id)
        );
        self.id
    }
}
impl Drop for Owned64 {
    fn drop(&mut self) {
        count::destroyed();
    }
}
impl Native for Box<Inline<248>> {
    fn make(id: u64) -> Self {
        Box::new(Inline::make(id))
    }
    fn checked_id(&self) -> u64 {
        self.as_ref().checked_id()
    }
}

trait Observed<K, V>: Sized {
    fn new(capacity: usize, hasher: Build) -> Self;
    fn read(&self, key: &K) -> Option<u64>;
    fn insert(&mut self, key: K, value: V) -> Option<V>;
    fn remove(&mut self, key: &K) -> Option<V>;
    fn reserve(&mut self, additional: usize) -> bool;
    fn shrink(&mut self) -> bool;
    fn len(&self) -> usize;
    fn capacity(&self) -> Option<usize>;
    fn table_bytes(&self) -> Option<usize>;
    fn record_bytes() -> Option<usize>;
}
struct Control<D>(D);
impl<K: Eq + Hash, V: Native, D: Dictionary<K, V, Build>> Observed<K, V> for Control<D> {
    fn new(capacity: usize, hasher: Build) -> Self {
        Self(D::new(capacity, hasher))
    }
    fn read(&self, key: &K) -> Option<u64> {
        self.0.read(key, |v| v.map(Native::checked_id))
    }
    fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.0.insert(key, value)
    }
    fn remove(&mut self, key: &K) -> Option<V> {
        self.0.remove(key)
    }
    fn reserve(&mut self, additional: usize) -> bool {
        self.0.reserve(additional);
        true
    }
    fn shrink(&mut self) -> bool {
        self.0.shrink_to_fit();
        true
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn capacity(&self) -> Option<usize> {
        Some(self.0.capacity())
    }
    fn table_bytes(&self) -> Option<usize> {
        Some(self.0.allocation_size())
    }
    fn record_bytes() -> Option<usize> {
        Some(D::record_size())
    }
}

macro_rules! baseline {
    ($name:ident, $module:ident) => {
        struct $name<K, V>($module::Store<K, V, Build>);
        impl<K: Eq + Hash, V: Native> Observed<K, V> for $name<K, V> {
            fn new(capacity: usize, hasher: Build) -> Self {
                Self($module::Store::with_hasher_and_shards(capacity, 1, hasher))
            }
            fn read(&self, key: &K) -> Option<u64> {
                self.0.read(key, |v| v.map(Native::checked_id))
            }
            fn insert(&mut self, key: K, value: V) -> Option<V> {
                self.0.insert(key, value)
            }
            fn remove(&mut self, key: &K) -> Option<V> {
                self.0.remove(key)
            }
            fn reserve(&mut self, _: usize) -> bool {
                false
            }
            fn shrink(&mut self) -> bool {
                false
            }
            fn len(&self) -> usize {
                self.0.resident_len()
            }
            fn capacity(&self) -> Option<usize> {
                None
            }
            fn table_bytes(&self) -> Option<usize> {
                None
            }
            fn record_bytes() -> Option<usize> {
                None
            }
        }
    };
}
baseline!(Baseline, nazo_state);
baseline!(Filtered, baseline_hash_filter);

#[derive(Serialize)]
struct Row {
    phase: &'static str,
    supported: bool,
    operations: usize,
    resident: usize,
    capacity: Option<usize>,
    table_requested_bytes: Option<usize>,
    record_bytes: Option<usize>,
    counts: Counts,
}
fn capture<K, V, M: Observed<K, V>>(
    rows: &mut Vec<Row>,
    map: &M,
    phase: &'static str,
    operations: usize,
    supported: bool,
) {
    assert!(
        rows.len() < rows.capacity(),
        "output storage allocated before census"
    );
    rows.push(Row {
        phase,
        supported,
        operations,
        resident: map.len(),
        capacity: map.capacity(),
        table_requested_bytes: map.table_bytes(),
        record_bytes: M::record_bytes(),
        counts: count::snapshot(),
    });
}
fn finish<K, V, M: Observed<K, V>>(mut rows: Vec<Row>, map: M) -> Vec<Row> {
    drop(map);
    let final_counts = count::snapshot();
    count::end();
    assert_eq!(
        final_counts.requested_live_bytes, 0,
        "all tracked allocations released"
    );
    assert_eq!(
        final_counts.values_created, final_counts.values_destroyed,
        "exactly-once native Drop"
    );
    assert_eq!(
        final_counts.key_hash_calls,
        final_counts.hasher_finish_calls
    );
    rows.push(Row {
        phase: "destroy",
        supported: true,
        operations: 1,
        resident: 0,
        capacity: None,
        table_requested_bytes: None,
        record_bytes: M::record_bytes(),
        counts: final_counts,
    });
    rows
}

fn lifecycle<K: KeyData, V: Native, M: Observed<Key<K>, V>>(n: usize, collision: bool) -> Vec<Row> {
    // Query material and report buffers are not engine-owned allocation costs.
    // They are created before begin and remain alive until after finish.
    let queries: Vec<_> = (0..5 * n).map(|id| Key(K::make(id as u64))).collect();
    let mut rows = Vec::with_capacity(12);
    let hasher = Build::new(collision);
    count::begin();
    let mut map = M::new(0, hasher);
    capture(&mut rows, &map, "empty", 0, true);
    for id in 0..n {
        assert!(
            map.insert(Key(K::make(id as u64)), V::make(id as u64))
                .is_none()
        );
    }
    capture(&mut rows, &map, "build-from-empty", n, true);
    for (id, query) in queries[..n].iter().enumerate() {
        assert_eq!(map.read(query), Some(id as u64));
    }
    capture(&mut rows, &map, "hit", n, true);
    for query in &queries[4 * n..] {
        assert_eq!(map.read(query), None);
    }
    capture(&mut rows, &map, "miss", n, true);
    for (id, query) in queries[..n / 2].iter().enumerate() {
        let value = map.remove(query).unwrap();
        assert_eq!(value.checked_id(), id as u64);
        // Reinsert the same owned native value; only the owned key is recreated.
        assert!(map.insert(Key(K::make(id as u64)), value).is_none());
    }
    capture(&mut rows, &map, "delete-reinsert-pair", n / 2, true);
    let reserved = map.reserve(n);
    capture(
        &mut rows,
        &map,
        "reserve-additional-n",
        usize::from(reserved),
        reserved,
    );
    for id in n..4 * n {
        assert!(
            map.insert(Key(K::make(id as u64)), V::make(id as u64))
                .is_none()
        );
    }
    capture(&mut rows, &map, "grow-to-four-n", 3 * n, true);
    let retained = (n / 8).max(1);
    for (id, query) in queries[..4 * n].iter().enumerate().skip(retained) {
        let value = map.remove(query).unwrap();
        assert_eq!(value.checked_id(), id as u64);
        drop(value);
    }
    capture(
        &mut rows,
        &map,
        "delete-to-one-eighth-n",
        4 * n - retained,
        true,
    );
    let shrunk = map.shrink();
    capture(
        &mut rows,
        &map,
        "shrink-to-fit",
        usize::from(shrunk),
        shrunk,
    );
    for (id, query) in queries[..retained].iter().enumerate() {
        let value = map.remove(query).unwrap();
        assert_eq!(value.checked_id(), id as u64);
        drop(value);
    }
    capture(&mut rows, &map, "clear-retained-table", retained, true);
    assert_eq!(map.len(), 0);
    finish(rows, map)
}

fn full_capacity<K: KeyData, V: Native, M: Observed<Key<K>, V>>(n: usize) -> Vec<Row> {
    let hasher = Build::new(false);
    let probe = M::new(n, hasher.clone());
    let capacity = probe
        .capacity()
        .expect("full-capacity requires exposed table capacity");
    drop(probe);
    let queries: Vec<_> = (0..capacity).map(|id| Key(K::make(id as u64))).collect();
    let mut rows = Vec::with_capacity(8);
    count::begin();
    let mut map = M::new(n, hasher);
    capture(&mut rows, &map, "empty-reserved", 0, true);
    for id in 0..capacity {
        assert!(
            map.insert(Key(K::make(id as u64)), V::make(id as u64))
                .is_none()
        );
    }
    assert_eq!(map.len(), capacity);
    assert_eq!(map.capacity(), Some(capacity));
    capture(&mut rows, &map, "fill-nominal-capacity", capacity, true);
    let old = map
        .insert(Key(K::make(0)), V::make(capacity as u64))
        .unwrap();
    assert_eq!(old.checked_id(), 0);
    drop(old);
    capture(&mut rows, &map, "first-hit-replacement", 1, true);
    for id in 1..capacity {
        let old = map
            .insert(Key(K::make(id as u64)), V::make((capacity + id) as u64))
            .unwrap();
        assert_eq!(old.checked_id(), id as u64);
        drop(old);
    }
    capture(
        &mut rows,
        &map,
        "remaining-hit-replacements",
        capacity - 1,
        true,
    );
    for (id, query) in queries.iter().enumerate() {
        let value = map.remove(query).unwrap();
        assert_eq!(value.checked_id(), (capacity + id) as u64);
        drop(value);
    }
    assert_eq!(map.len(), 0);
    capture(&mut rows, &map, "clear-retained-table", capacity, true);
    finish(rows, map)
}

struct Args {
    mode: String,
    key: String,
    value: String,
    scenario: String,
    n: usize,
}
fn run<K: KeyData, V: Native, M: Observed<Key<K>, V>>(args: &Args) {
    let rows = match args.scenario.as_str() {
        "lifecycle" => lifecycle::<K, V, M>(args.n, false),
        "collision" => lifecycle::<K, V, M>(args.n, true),
        "full-capacity" => full_capacity::<K, V, M>(args.n),
        other => panic!("unknown scenario: {other}"),
    };
    let mut output = stdout().lock();
    for row in rows {
        let value = serde_json::json!({
            "kind": "logical-allocation-census", "mode": args.mode, "key": args.key,
            "value": args.value, "scenario": args.scenario, "n": args.n, "hash_seed": 7,
            "key_object_bytes": size_of::<Key<K>>(), "value_object_bytes": size_of::<V>(),
            "observation": row,
        });
        serde_json::to_writer(&mut output, &value).unwrap();
        writeln!(output).unwrap();
    }
}
fn map_dispatch<K: KeyData, V: Native>(args: &Args) {
    match args.mode.as_str() {
        "direct" => run::<K, V, Control<Direct<Key<K>, V, Build>>>(args),
        "lean" => run::<K, V, Control<Lean<Key<K>, V, Build>>>(args),
        "cached-eq" => run::<K, V, Control<Cached<Key<K>, V, Build, true, false>>>(args),
        "cached-filter" => run::<K, V, Control<Cached<Key<K>, V, Build, true, true>>>(args),
        "recompute-filter" => run::<K, V, Control<Cached<Key<K>, V, Build, false, true>>>(args),
        "lazy" => run::<K, V, Control<LazyCached<Key<K>, V, Build>>>(args),
        "baseline" => run::<K, V, Baseline<Key<K>, V>>(args),
        "baseline-filter" => run::<K, V, Filtered<Key<K>, V>>(args),
        other => panic!("unknown mode: {other}"),
    }
}
fn value_dispatch<K: KeyData>(args: &Args) {
    match args.value.as_str() {
        "u64" => map_dispatch::<K, Inline<0>>(args),
        "owned64" => map_dispatch::<K, Owned64>(args),
        "inline256" => map_dispatch::<K, Inline<248>>(args),
        "boxed256" => map_dispatch::<K, Box<Inline<248>>>(args),
        other => panic!("unknown value: {other}"),
    }
}
fn main() {
    let mut args = Args {
        mode: "direct".into(),
        key: "u64".into(),
        value: "u64".into(),
        scenario: "lifecycle".into(),
        n: 256,
    };
    let mut cli = std::env::args().skip(1);
    while let Some(flag) = cli.next() {
        let value = cli.next().expect("flag requires a value");
        match flag.as_str() {
            "--mode" => args.mode = value,
            "--key" => args.key = value,
            "--value" => args.value = value,
            "--scenario" => args.scenario = value,
            "--n" => args.n = value.parse().expect("positive integer n"),
            other => panic!("unknown argument: {other}"),
        }
    }
    assert!((8..=65_536).contains(&args.n));
    match args.key.as_str() {
        "u64" => value_dispatch::<u64>(&args),
        "bytes64" => value_dispatch::<Bytes<64>>(&args),
        "bytes256" => value_dispatch::<Bytes<256>>(&args),
        other => panic!("unknown key: {other}"),
    }
}
