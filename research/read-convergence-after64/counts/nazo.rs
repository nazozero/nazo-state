use crate::config::Data;
use nazo_state::Store;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::hash_map::{DefaultHasher, RandomState};
use std::hash::{BuildHasher, Hash, Hasher};
use std::rc::Rc;

#[derive(Default)]
struct Calls {
    hashes: Cell<usize>,
    builds: Cell<usize>,
    finishes: Cell<usize>,
    writes: Cell<usize>,
    usize_writes: Cell<usize>,
    bytes: Cell<usize>,
    equalities: Cell<usize>,
}
fn inc(c: &Cell<usize>) {
    c.set(c.get() + 1);
}
impl Calls {
    fn reset(&self) {
        self.hashes.set(0);
        self.builds.set(0);
        self.finishes.set(0);
        self.writes.set(0);
        self.usize_writes.set(0);
        self.bytes.set(0);
        self.equalities.set(0);
    }
    fn snapshot(&self) -> Value {
        json!({"key_hash_calls":self.hashes.get(), "build_hasher_calls":self.builds.get(),
            "finish_calls":self.finishes.get(), "write_calls":self.writes.get(),
            "write_usize_calls":self.usize_writes.get(), "write_bytes":self.bytes.get(),
            "full_equality_calls":self.equalities.get()})
    }
    fn assert_hashes(&self, n: usize) {
        assert_eq!(self.hashes.get(), n);
        assert_eq!(self.builds.get(), n);
        assert_eq!(self.finishes.get(), n);
    }
}

#[derive(Clone)]
struct CountingBuilder {
    inner: RandomState,
    calls: Rc<Calls>,
}
struct CountingHasher {
    inner: DefaultHasher,
    calls: Rc<Calls>,
}
impl BuildHasher for CountingBuilder {
    type Hasher = CountingHasher;
    fn build_hasher(&self) -> Self::Hasher {
        inc(&self.calls.builds);
        CountingHasher { inner: self.inner.build_hasher(), calls: self.calls.clone() }
    }
}
impl Hasher for CountingHasher {
    fn finish(&self) -> u64 {
        inc(&self.calls.finishes);
        self.inner.finish()
    }
    fn write(&mut self, bytes: &[u8]) {
        inc(&self.calls.writes);
        self.calls.bytes.set(self.calls.bytes.get() + bytes.len());
        self.inner.write(bytes);
    }
    fn write_usize(&mut self, value: usize) {
        inc(&self.calls.usize_writes);
        self.inner.write_usize(value);
    }
    fn write_u64(&mut self, value: u64) {
        // Preserve DefaultHasher's method dispatch in the collision control.
        self.inner.write_u64(value);
    }
}

#[derive(Clone)]
struct Key {
    bytes: [u8; 16],
    calls: Rc<Calls>,
    collide: bool,
}
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        inc(&self.calls.hashes);
        if self.collide {
            0u64.hash(state);
        } else {
            self.bytes.hash(state);
        }
    }
}
impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        inc(&self.calls.equalities);
        self.bytes == other.bytes
    }
}
impl Eq for Key {}

pub fn count_reads(data: &Data, shards: usize) {
    let calls = Rc::new(Calls::default());
    let random = RandomState::new();
    let builder = CountingBuilder { inner: random.clone(), calls: calls.clone() };
    let queries: Vec<_> = data.keys.iter().map(|bytes| Key {
        bytes: *bytes, calls: calls.clone(), collide: false,
    }).collect();
    // The wrapper changes the key layout and costs. Verify the hash stream is
    // exactly that of the acceptance array key; never time this diagnostic.
    for query in &queries {
        assert_eq!(builder.hash_one(query), random.hash_one(query.bytes));
    }
    let store = Store::with_hasher_and_shards(queries.len(), shards, builder);
    for (i, query) in queries.iter().enumerate() {
        assert_eq!(store.insert(query.clone(), i), None);
    }
    calls.reset();
    let mut ordinary_per_query = Vec::with_capacity(queries.len());
    for (i, query) in queries.iter().enumerate() {
        let before = calls.equalities.get();
        assert_eq!(store.read(query, |v| v.copied()), Some(i));
        ordinary_per_query.push(calls.equalities.get() - before);
    }
    calls.assert_hashes(queries.len());
    assert!(ordinary_per_query.iter().all(|n| *n >= 1));
    let ordinary = calls.snapshot();

    calls.reset();
    let handles: Vec<_> = queries.iter().map(|q| store.prepare_read(q)).collect();
    calls.assert_hashes(queries.len());
    assert_eq!(calls.equalities.get(), 0);
    let construction = calls.snapshot();

    calls.reset();
    for (i, handle) in handles.iter().enumerate() {
        let before = calls.equalities.get();
        assert_eq!(handle.read(|v| v.copied()), Some(i));
        assert_eq!(calls.equalities.get() - before, ordinary_per_query[i]);
    }
    calls.assert_hashes(0);
    let prepared = calls.snapshot();

    calls.reset();
    for bytes in &data.absent {
        let query = Key { bytes: *bytes, calls: calls.clone(), collide: false };
        assert_eq!(store.read(&query, |v| v.copied()), None);
    }
    calls.assert_hashes(data.absent.len());
    let absent = calls.snapshot();
    println!("{}", json!({"diagnostic":"nazo_hash_eq_counts", "shards":shards,
        "keys":queries.len(), "ordinary":ordinary, "construction":construction,
        "prepared":prepared, "absent":absent,
        "ordinary_prepared_equalities_per_query_identical":true,
        "handle_bytes_sized_query":std::mem::size_of_val(&handles[0]),
        "unmodified_randomstate_hash_stream_verified":true,
        "timed":false, "key_wrapper_changes_layout":true}));
}

pub fn prove_collision_identity() {
    let calls = Rc::new(Calls::default());
    let builder = CountingBuilder { inner: RandomState::new(), calls: calls.clone() };
    let key = |id: u64| {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&id.to_le_bytes());
        Key { bytes, calls: calls.clone(), collide: true }
    };
    let store = Store::with_hasher_and_shards(64, 64, builder);
    for id in 0..32 {
        assert_eq!(store.insert(key(id), id), None);
    }
    for id in 0..32 {
        assert_eq!(store.read(&key(id), |v| v.copied()), Some(id));
    }
    let missing = key(32);
    calls.reset();
    assert_eq!(store.read(&missing, |v| v.copied()), None);
    calls.assert_hashes(1);
    // All 32 distinct residents have exactly the query's 64-bit hash. A hash
    // comparison or a SIMD tag alone cannot reject this absent query.
    assert_eq!(calls.equalities.get(), 32);
    let ordinary = calls.snapshot();
    let prepared = store.prepare_read(&missing);
    calls.reset();
    assert_eq!(prepared.read(|v| v.copied()), None);
    calls.assert_hashes(0);
    assert_eq!(calls.equalities.get(), 32);
    println!("{}",json!({"diagnostic":"full_hash_collision_identity", "resident_keys":32,
        "ordinary_absent":ordinary, "prepared_absent":calls.snapshot(),
        "all_present_values_checked":true, "timed":false}));
}
