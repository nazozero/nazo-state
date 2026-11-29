use baseline_hash_filter::{Change, Store};
use std::cell::Cell;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::rc::Rc;

// All tested keys have the same low bucket bits and the same seven-bit tag.
// The differing bits remain present in the already-stored complete hash.
#[derive(Default)]
struct SameProbeHasher(u64);
impl Hasher for SameProbeHasher {
    fn finish(&self) -> u64 {
        self.0 << 16
    }
    fn write(&mut self, bytes: &[u8]) {
        assert_eq!(bytes.len(), 8);
        self.0 = u64::from_ne_bytes(bytes.try_into().unwrap());
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}

struct CountedKey {
    id: u64,
    comparisons: Rc<Cell<usize>>,
}
impl Hash for CountedKey {
    fn hash<H: Hasher>(&self, hasher: &mut H) {
        hasher.write_u64(self.id);
    }
}
impl PartialEq for CountedKey {
    fn eq(&self, other: &Self) -> bool {
        self.comparisons.set(self.comparisons.get() + 1);
        self.id == other.id
    }
}
impl Eq for CountedKey {}

#[test]
fn same_probe_different_full_hash_avoids_key_comparison_in_each_path() {
    let comparisons = Rc::new(Cell::new(0));
    let key = |id| CountedKey {
        id,
        comparisons: Rc::clone(&comparisons),
    };
    let store =
        Store::with_hasher_and_shards(128, 1, BuildHasherDefault::<SameProbeHasher>::default());
    for id in 0..96 {
        store.insert(key(id), id);
    }
    comparisons.set(0);
    let absent = key(1000);
    let prepared = store.prepare_read(&absent);
    assert_eq!(prepared.read(|v| v.copied()), None);
    assert_eq!(store.remove(&absent), None);
    store.update(key(1001), |current| {
        assert!(current.is_none());
        (Change::set(1001), ())
    });
    store
        .transaction([key(1002), key(1003)], |current| {
            assert!(current.iter().all(Option::is_none));
            ([Change::Delete, Change::set(1003)], ())
        })
        .unwrap();
    // Positive candidate matching still invokes Eq below; these misses do not.
    assert_eq!(comparisons.get(), 0);
    assert_eq!(store.read(&key(1001), |v| v.copied()), Some(1001));
    assert_eq!(store.read(&key(1003), |v| v.copied()), Some(1003));
    assert_eq!(comparisons.get(), 2);
}

#[test]
fn equal_full_hashes_still_require_exact_key_identity() {
    let comparisons = Rc::new(Cell::new(0));
    let key = |id| CountedKey {
        id,
        comparisons: Rc::clone(&comparisons),
    };
    let store =
        Store::with_hasher_and_shards(0, 1, BuildHasherDefault::<SameProbeHasher>::default());
    // Shifting drops these high bits; all 128 full hashes are identical.
    for id in 0..128u64 {
        store.insert(key(id << 48), id);
    }
    for id in 0..128u64 {
        assert_eq!(store.read(&key(id << 48), |v| v.copied()), Some(id));
    }
    assert_eq!(store.read(&key(128 << 48), |v| v.copied()), None);
    store
        .transaction([key(1 << 48), key(2 << 48)], |_| {
            ([Change::Delete, Change::set(900)], ())
        })
        .unwrap();
    assert_eq!(store.remove(&key(1 << 48)), None);
    assert_eq!(store.remove(&key(2 << 48)), Some(900));
    assert_eq!(store.resident_len(), 126);
    assert!(comparisons.get() > 128);
}

#[test]
fn borrowed_string_prepared_read_survives_growth_delete_and_reinsertion() {
    let store = Store::with_shards(0, 1);
    let name = "shared-prefix/".repeat(32) + "target";
    store.insert(name.clone(), 7);
    let prepared = store.prepare_read(name.as_str());
    for id in 0..4096 {
        store.insert(format!("{name}/{id}"), id);
    }
    assert_eq!(prepared.read(|v| v.copied()), Some(7));
    assert_eq!(store.remove(name.as_str()), Some(7));
    assert_eq!(prepared.read(|v| v.copied()), None);
    store.insert(name.clone(), 19);
    assert_eq!(prepared.read(|v| v.copied()), Some(19));
}
