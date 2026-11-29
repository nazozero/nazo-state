use super::*;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, PartialEq, Eq, Hash)]
struct ArbitraryKey {
    id: u64,
    bytes: Vec<u8>,
}

fn key(id: u64) -> ArbitraryKey {
    let len = [0, 1, 7, 8, 9, 31, 64, 257][(id as usize) & 7];
    ArbitraryKey {
        id,
        bytes: (0..len).map(|i| mix(id ^ i as u64) as u8).collect(),
    }
}

fn differential<const MODE: u8>() {
    let mut map = Map::<ArbitraryKey, u64, _, MODE, true>::with_capacity_and_hasher(0, FastBuild);
    let mut expected = HashMap::new();
    // Cross the four-bit route window before randomized capacity changes.
    for id in 0..1024 {
        assert_eq!(
            map.insert(key(id), id + 1),
            expected.insert(key(id), id + 1)
        );
    }
    let mut state = 0xd1ff_1234_5500_9876;
    for step in 0..12_000_u64 {
        state = mix(state + step);
        let id = (state >> 8) & 2047;
        match state & 7 {
            0..=2 => {
                assert_eq!(map.insert(key(id), state), expected.insert(key(id), state));
            }
            3..=4 => {
                assert_eq!(map.remove(&key(id)), expected.remove_entry(&key(id)));
            }
            _ => assert_eq!(map.get(&key(id)), expected.get(&key(id))),
        }
        if step % 239 == 0 {
            map.reserve(4096);
        }
        if step % 241 == 0 {
            map.shrink_to_fit();
        }
        assert_eq!(map.len(), expected.len());
    }
    for id in 0..2048 {
        assert_eq!(map.get(&key(id)), expected.get(&key(id)));
    }
    let stats = map.stats();
    if MODE < 2 {
        assert!(stats.projected_routes > 0);
    } else {
        assert_eq!(stats.projected_routes, 0);
    }
    assert!(stats.native_hash_routes > 0);
    for (k, v) in expected {
        assert_eq!(map.remove(&k), Some((k, v)));
    }
    assert!(map.is_empty());
    map.shrink_to_fit();
    assert_eq!(map.footprint().tile_count, 1);
}

#[test]
fn arbitrary_key_differential_all_modes() {
    differential::<0>();
    differential::<1>();
    differential::<2>();
    differential::<3>();
}

fn churn<const MODE: u8>() {
    let mut map = Map::<u64, u64, _, MODE>::with_capacity_and_hasher(512, FastBuild);
    let mut ids: Vec<u64> = (0..512).collect();
    for &id in &ids {
        map.insert(id, mix(id));
    }
    for i in 0..8192 {
        let slot = i % ids.len();
        let old = ids[slot];
        assert_eq!(map.remove(&old), Some((old, mix(old))));
        assert_eq!(map.get(&old), None);
        let fresh = i as u64 + 512;
        ids[slot] = fresh;
        assert_eq!(map.insert(fresh, mix(fresh)), None);
        assert_eq!(map.get(&fresh), Some(&mix(fresh)));
        if i % 509 == 0 {
            map.reserve(4096);
            map.shrink_to_fit();
        }
    }
    assert_eq!(map.len(), ids.len());
    for id in ids {
        assert_eq!(map.get(&id), Some(&mix(id)));
    }
}

#[test]
fn sustained_fresh_key_churn_all_modes() {
    churn::<0>();
    churn::<1>();
    churn::<2>();
    churn::<3>();
}

#[derive(Clone, Default)]
struct ConstantBuild;
struct ConstantHasher;
impl BuildHasher for ConstantBuild {
    type Hasher = ConstantHasher;
    fn build_hasher(&self) -> ConstantHasher {
        ConstantHasher
    }
}
impl Hasher for ConstantHasher {
    fn finish(&self) -> u64 {
        0
    }
    fn write(&mut self, _: &[u8]) {}
}

fn collisions<const MODE: u8>() {
    for n in [48, 128] {
        let mut map = Map::<ArbitraryKey, u64, _, MODE>::with_capacity_and_hasher(0, ConstantBuild);
        for id in 0..n {
            assert_eq!(map.insert(key(id), id * 3), None);
        }
        assert_eq!(map.footprint().main_nodes, SLOTS);
        assert_eq!(map.footprint().spill_nodes, n as usize - SLOTS);
        assert_eq!(map.get(&key(n + 1)), None);
        map.reserve(8192);
        for id in 0..n {
            assert_eq!(map.get(&key(id)), Some(&(id * 3)));
        }
        // Mix main promotion, head-spill deletion and interior-spill deletion.
        for id in (1..n).step_by(2) {
            assert_eq!(map.remove(&key(id)), Some((key(id), id * 3)));
        }
        map.shrink_to_fit();
        for id in (0..n).rev().filter(|id| id % 2 == 0) {
            assert_eq!(map.remove(&key(id)), Some((key(id), id * 3)));
        }
        assert!(map.is_empty());
        for id in n..n + 48 {
            assert_eq!(map.insert(key(id), id), None);
            assert_eq!(map.get(&key(id)), Some(&id));
        }
    }
}

#[test]
fn complete_hash_collisions_all_modes() {
    collisions::<0>();
    collisions::<1>();
    collisions::<2>();
    collisions::<3>();
}

struct Tracked {
    id: usize,
    drops: Arc<Vec<AtomicUsize>>,
}
impl Drop for Tracked {
    fn drop(&mut self) {
        self.drops[self.id].fetch_add(1, Ordering::Relaxed);
    }
}

fn native<const MODE: u8>() {
    let drops = Arc::new((0..65).map(|_| AtomicUsize::new(0)).collect::<Vec<_>>());
    let mut map = Map::<u64, Tracked, _, MODE>::with_capacity_and_hasher(0, ConstantBuild);
    for id in 0..64 {
        map.insert(
            id,
            Tracked {
                id: id as usize,
                drops: drops.clone(),
            },
        );
    }
    // Address preservation is a property of this candidate, not a condition
    // imposed on an inline control with the ordinary borrowed-map contract.
    let addresses: Vec<_> = (0..64)
        .map(|id| map.get(&id).unwrap() as *const Tracked as usize)
        .collect();
    map.reserve(8192);
    map.shrink_to_fit();
    drop(map.insert(
        5,
        Tracked {
            id: 64,
            drops: drops.clone(),
        },
    ));
    assert_eq!(drops[5].load(Ordering::Relaxed), 1);
    drop(map.remove(&7));
    assert_eq!(drops[7].load(Ordering::Relaxed), 1);
    for (id, &address) in addresses.iter().enumerate() {
        if id != 7 {
            assert_eq!(
                map.get(&(id as u64)).unwrap() as *const Tracked as usize,
                address
            );
        }
    }
    drop(map);
    assert!(drops.iter().all(|n| n.load(Ordering::Relaxed) == 1));
}

#[test]
fn native_non_clone_ownership_and_candidate_address_stability() {
    native::<0>();
    native::<1>();
    native::<2>();
    native::<3>();
}

#[repr(align(256))]
struct Aligned([u8; 4097]);

#[test]
fn over_aligned_large_native_values() {
    let mut map = Map::<u64, Aligned, _, 0>::with_capacity_and_hasher(1, FastBuild);
    for id in 0..24 {
        map.insert(id, Aligned([id as u8; 4097]));
    }
    map.reserve(4096);
    map.shrink_to_fit();
    for id in 0..24 {
        let value = map.get(&id).unwrap();
        assert_eq!((value as *const Aligned as usize) % 256, 0);
        assert_eq!(value.0[4096], id as u8);
    }
    for id in 0..24 {
        assert_eq!(map.remove(&id).unwrap().1.0[2048], id as u8);
    }
}

struct BombKey {
    id: u64,
    hash_panic: Arc<AtomicBool>,
    eq_panic: Arc<AtomicBool>,
}
impl Hash for BombKey {
    fn hash<H: Hasher>(&self, h: &mut H) {
        assert!(
            !self.hash_panic.load(Ordering::Relaxed),
            "requested hash panic"
        );
        h.write_u64(0);
    }
}
impl PartialEq for BombKey {
    fn eq(&self, rhs: &Self) -> bool {
        assert!(
            !self.eq_panic.load(Ordering::Relaxed),
            "requested equality panic"
        );
        self.id == rhs.id
    }
}
impl Eq for BombKey {}

fn panics<const MODE: u8>() {
    let hash_panic = Arc::new(AtomicBool::new(false));
    let eq_panic = Arc::new(AtomicBool::new(false));
    let make_key = |id| BombKey {
        id,
        hash_panic: hash_panic.clone(),
        eq_panic: eq_panic.clone(),
    };
    let mut map = Map::<BombKey, u64, _, MODE>::with_capacity_and_hasher(0, FastBuild);
    for id in 0..48 {
        map.insert(make_key(id), id);
    }
    for flag in [&hash_panic, &eq_panic] {
        flag.store(true, Ordering::Relaxed);
        assert!(catch_unwind(AssertUnwindSafe(|| map.insert(make_key(99), 99))).is_err());
        assert!(catch_unwind(AssertUnwindSafe(|| map.remove(&make_key(7)))).is_err());
        // Representation-only capacity changes use stored evidence and call
        // neither user Hash nor Eq, even with both hooks ready to panic.
        map.reserve(1024);
        map.shrink_to_fit();
        flag.store(false, Ordering::Relaxed);
        assert_eq!(map.len(), 48);
        for id in 0..48 {
            assert_eq!(map.get(&make_key(id)), Some(&id));
        }
        assert!(map.get(&make_key(99)).is_none());
    }
}

#[test]
fn hash_and_equality_panic_before_mutation() {
    panics::<0>();
    panics::<1>();
    panics::<2>();
    panics::<3>();
}

#[test]
fn colored_skew_is_charged_as_real_slab_capacity() {
    let mut colored = Map::<u64, u64, _, 0>::with_capacity_and_hasher(64, ConstantBuild);
    let mut uniform = Map::<u64, u64, _, 3>::with_capacity_and_hasher(64, ConstantBuild);
    for id in 0..33 {
        colored.insert(id, id);
        uniform.insert(id, id);
    }
    let a = colored.footprint();
    let b = uniform.footprint();
    assert_eq!(a.slab_count, 2);
    assert_eq!(b.slab_count, 1);
    assert_eq!(a.arena_bytes, 2 * b.arena_bytes);
    assert_eq!(a.color_counts[0], 33);
    assert_eq!(a.color_counts.iter().sum::<usize>(), 33);
    let retained = a.arena_bytes;
    for id in 0..33 {
        colored.remove(&id);
    }
    colored.shrink_to_fit();
    assert_eq!(colored.footprint().arena_bytes, retained);
    assert_eq!(colored.footprint().live_nodes, 0);
}

#[test]
fn exact_cache_line_and_owner_layout() {
    assert_eq!(size_of::<Header<u64, u64>>(), 64);
    assert_eq!(align_of::<Header<u64, u64>>(), 64);
    assert_eq!(size_of::<Tile<u64, u64>>(), 192);
    assert_eq!(align_of::<Tile<u64, u64>>(), 64);
    assert_eq!(std::mem::offset_of!(Tile<u64, u64>, owners), 64);
}

struct PanickingDrop {
    id: usize,
    counts: Arc<Vec<AtomicUsize>>,
    trigger: Arc<AtomicBool>,
}
impl Drop for PanickingDrop {
    fn drop(&mut self) {
        self.counts[self.id].fetch_add(1, Ordering::Relaxed);
        if self.trigger.swap(false, Ordering::Relaxed) {
            panic!("one requested native destructor panic");
        }
    }
}

#[test]
fn one_native_drop_panic_still_drains_remaining_owners() {
    let counts = Arc::new((0..48).map(|_| AtomicUsize::new(0)).collect::<Vec<_>>());
    let trigger = Arc::new(AtomicBool::new(false));
    let mut map = Map::<u64, PanickingDrop, _, 0>::with_capacity_and_hasher(0, ConstantBuild);
    for id in 0..48 {
        map.insert(
            id as u64,
            PanickingDrop {
                id,
                counts: counts.clone(),
                trigger: trigger.clone(),
            },
        );
    }
    trigger.store(true, Ordering::Relaxed);
    assert!(catch_unwind(AssertUnwindSafe(|| drop(map))).is_err());
    assert!(counts.iter().all(|c| c.load(Ordering::Relaxed) == 1));
}

#[test]
fn inline_swiss_borrows_non_clone_values_without_stable_address_promise() {
    struct Native {
        tracked: Tracked,
        _pin: std::marker::PhantomPinned,
    }
    let drops = Arc::new((0..32).map(|_| AtomicUsize::new(0)).collect::<Vec<_>>());
    let mut table = hashbrown::HashMap::with_hasher(FastBuild);
    for id in 0..32 {
        table.insert(
            id,
            Native {
                tracked: Tracked {
                    id,
                    drops: drops.clone(),
                },
                _pin: std::marker::PhantomPinned,
            },
        );
    }
    {
        let borrowed = table.get(&17).unwrap();
        assert_eq!(borrowed.tracked.id, 17);
    }
    // The borrow ended. No Clone/Unpin bound prohibits relocation here.
    table.reserve(4096);
    table.shrink_to_fit();
    assert_eq!(table.remove(&17).unwrap().tracked.id, 17);
    drop(table);
    assert!(drops.iter().all(|c| c.load(Ordering::Relaxed) == 1));
}
