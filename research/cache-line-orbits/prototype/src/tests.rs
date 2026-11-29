use super::*;
use std::collections::{BTreeMap, hash_map::DefaultHasher};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

type Deterministic = BuildHasherDefault<DefaultHasher>;

struct Payload {
    id: u64,
    drops: Arc<AtomicUsize>,
}
impl Drop for Payload {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

fn exercise<const ORBIT: bool, const RESIDUE: bool>() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut allocated = 0;
    let mut expected = BTreeMap::new();
    let mut addresses = BTreeMap::new();
    let mut map = LineMap::<u64, Payload, Deterministic, ORBIT, RESIDUE>::with_capacity_and_hasher(
        0,
        Deterministic::default(),
    );
    let mut seed = 0x1234_5678_9abc_def0_u64;
    for step in 0..12000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let key = seed & 511;
        match (seed >> 32) % 5 {
            0..=2 => {
                allocated += 1;
                let before = expected.insert(key, step);
                let old = map.insert(
                    key,
                    Payload {
                        id: step,
                        drops: drops.clone(),
                    },
                );
                assert_eq!(old.as_ref().map(|x| x.id), before);
                if before.is_none() {
                    addresses.insert(key, map.get(&key).unwrap() as *const Payload as usize);
                }
            }
            3 => {
                assert_eq!(
                    map.remove(&key).as_ref().map(|x| x.id),
                    expected.remove(&key)
                );
                addresses.remove(&key);
            }
            _ => assert_eq!(map.get(&key).map(|x| x.id), expected.get(&key).copied()),
        }
        if step % 257 == 0 {
            map.validate();
            for (key, value) in &expected {
                assert_eq!(map.get(key).map(|x| x.id), Some(*value));
                assert_eq!(
                    map.get(key).unwrap() as *const Payload as usize,
                    addresses[key]
                );
            }
        }
        if step % 997 == 0 {
            map.reserve(1500);
            map.shrink_to_fit();
        }
        assert_eq!(map.len(), expected.len());
    }
    map.validate();
    drop(map);
    assert_eq!(drops.load(Ordering::Relaxed), allocated);
}

#[test]
fn orbit_random_native_ownership_and_growth() {
    exercise::<true, false>();
}
#[test]
fn explicit_random_native_ownership_and_growth() {
    exercise::<false, false>();
}
#[test]
fn residue_random_native_ownership_and_growth() {
    exercise::<false, true>();
}

#[derive(Default)]
struct ConstantHasher;
impl Hasher for ConstantHasher {
    fn finish(&self) -> u64 {
        u64::MAX
    }
    fn write(&mut self, _: &[u8]) {}
}

fn collisions<const ORBIT: bool>() {
    let mut map = LineMap::<Box<[u8]>,u64,BuildHasherDefault<ConstantHasher>,ORBIT>::with_capacity_and_hasher(0, Default::default());
    for i in 0u64..1000 {
        let mut key = vec![42; 256];
        key[248..].copy_from_slice(&i.to_le_bytes());
        assert_eq!(map.insert(key.into_boxed_slice(), i), None);
    }
    assert_eq!(map.footprint().hash_fibres, 1);
    map.validate();
    for i in 0u64..1000 {
        let mut key = vec![42; 256];
        key[248..].copy_from_slice(&i.to_le_bytes());
        assert_eq!(map.get(key.as_slice()), Some(&i));
        if i % 2 == 0 {
            assert_eq!(map.remove(key.as_slice()), Some(i));
        }
    }
    map.validate();
    assert_eq!(map.len(), 500);
}
#[test]
fn orbit_all_hashes_collide_with_long_keys() {
    collisions::<true>();
}
#[test]
fn explicit_all_hashes_collide_with_long_keys() {
    collisions::<false>();
}

#[derive(Default)]
struct IdentityHasher(u64);
impl Hasher for IdentityHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0 = u64::from_le_bytes(bytes.try_into().unwrap());
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}

#[test]
fn overflow_certificate_deletions_wrap_and_equal_residues() {
    let mut map =
        OrbitMap::<u64, u64, BuildHasherDefault<IdentityHasher>>::with_capacity_and_hasher(
            64,
            Default::default(),
        );
    // Same routing home, alternating home bits; values remain full exact keys.
    let keys: Vec<_> = (0u64..48)
        .map(|i| ((i / 2) << 12) | (31 << 1) | (i & 1))
        .collect();
    for &k in &keys {
        map.insert(k, k);
    }
    map.validate();
    for &k in keys.iter().step_by(2) {
        assert_eq!(map.remove(&k), Some(k));
        map.validate();
    }
    for &k in keys.iter().skip(1).step_by(2) {
        assert_eq!(map.get(&k), Some(&k));
    }
    for &k in keys.iter().step_by(2) {
        map.insert(k, k);
    }
    for &k in &keys {
        assert_eq!(map.remove(&k), Some(k));
        map.validate();
    }
    assert_eq!(map.overflow.iter().sum::<usize>(), 0);
    assert!(map.cells.iter().all(|c| !c.continuation()));
}

#[test]
fn lazy_ttl_replacement_and_fn_once_panic_staging() {
    let mut map =
        OrbitMap::<u64, u64, Deterministic>::with_capacity_and_hasher(0, Default::default());
    map.insert_until(7, 3, Instant::now() - Duration::from_secs(1));
    assert_eq!(map.get(&7), None);
    assert_eq!(map.insert(7, 4), None);
    assert_eq!(map.get(&7), Some(&4));
    let calls = AtomicUsize::new(0);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        map.update::<()>(7, |_| {
            calls.fetch_add(1, Ordering::Relaxed);
            panic!("staging failure");
        });
    }));
    assert!(result.is_err());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(map.get(&7), Some(&4));
    assert_eq!(map.update(7, |v| (Some(v.unwrap() + 1), 88)), 88);
    assert_eq!(map.get(&7), Some(&5));
    map.insert_until(8, 9, Instant::now() - Duration::from_secs(1));
    assert_eq!(map.remove(&8), None);
    map.validate();
}

#[test]
fn lock_adapter_native_borrows_and_atomic_updates() {
    let map = Arc::new(parking_lot::RwLock::new(
        OrbitMap::<u64, u64, Deterministic>::with_capacity_and_hasher(1, Default::default()),
    ));
    map.write().insert(0, 0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            let map = map.clone();
            scope.spawn(move || {
                for _ in 0..2000 {
                    map.write().update(0, |v| (Some(v.unwrap() + 1), ()));
                }
            });
        }
    });
    assert_eq!(map.read().get(&0), Some(&8000));
    map.read().validate();
}

#[test]
fn owning_cell_is_one_aligned_line() {
    assert_eq!(
        std::mem::size_of::<OrbitCell<Box<Node<u64, Payload>>, true>>(),
        64
    );
    assert_eq!(
        std::mem::align_of::<OrbitCell<Box<Node<u64, Payload>>, true>>(),
        64
    );
}

#[test]
fn residue_pairs_are_one_exact_collision_fibre() {
    let mut map =
        ResidueMap::<u64, u64, BuildHasherDefault<IdentityHasher>>::with_capacity_and_hasher(
            0,
            Default::default(),
        );
    for k in [0, 1, u64::MAX - 1, u64::MAX, 1234, 1235] {
        map.insert(k, k);
    }
    assert_eq!(map.footprint().hash_fibres, 3);
    map.validate();
    for k in [0, 1, u64::MAX - 1, u64::MAX, 1234, 1235] {
        assert_eq!(map.get(&k), Some(&k));
    }
    map.reserve(1000);
    map.shrink_to_fit();
    map.validate();
    for k in [0, 1, u64::MAX - 1, u64::MAX, 1234, 1235] {
        assert_eq!(map.remove(&k), Some(k));
        map.validate();
    }
}

fn continuation_cycle<const ORBIT: bool, const RESIDUE: bool>() {
    let mut map=LineMap::<u64,u64,BuildHasherDefault<IdentityHasher>,ORBIT,RESIDUE>::with_capacity_and_hasher(6,Default::default());
    for k in [0, 4, 8, 12, 16] {
        map.insert(k, k);
    }
    for k in [0, 4, 8] {
        map.remove(&k);
    }
    for k in [2, 6, 10, 14] {
        map.insert(k, k);
    }
    map.validate();
    assert!(map.overflow.iter().all(|n| *n > 0));
    assert_eq!(map.get(&100), None);
    assert_eq!(map.remove(&100), None);
    assert_eq!(map.insert(100, 100), None);
    map.validate();
}
#[test]
fn every_overflow_flag_can_be_nonzero_below_full_capacity() {
    continuation_cycle::<true, false>();
    continuation_cycle::<false, false>();
    continuation_cycle::<false, true>();
}

#[test]
fn word_directory_also_terminates_with_no_zero_overflow_flag() {
    fn run<const ORBIT: bool>() {
        let mut map =
            WordMap::<u64, BuildHasherDefault<IdentityHasher>, ORBIT>::with_capacity_and_hasher(
                6,
                Default::default(),
            );
        for k in [0, 2, 4, 6, 8] {
            map.insert(k, k);
        }
        for k in [0, 2, 4] {
            map.remove(&k);
        }
        for k in [0, 2, 4, 6] {
            let k = k + (1 << 23);
            map.insert(k, k);
        }
        map.validate();
        assert_eq!(map.get(&100), None);
        assert_eq!(map.remove(&100), None);
        assert_eq!(map.insert(100, 100), None);
        map.validate();
    }
    run::<true>();
    run::<false>();
}

#[test]
fn reserve_overflow_is_rejected_without_mutation() {
    let mut map =
        OrbitMap::<u64, u64, Deterministic>::with_capacity_and_hasher(0, Default::default());
    map.insert(1, 9);
    let capacity = map.capacity();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| map.reserve(usize::MAX))).is_err()
    );
    assert_eq!(map.capacity(), capacity);
    assert_eq!(map.get(&1), Some(&9));
    map.validate();
}
