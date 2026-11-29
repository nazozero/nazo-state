//! Independent public-API adversarial tests, with a BTreeMap oracle.
use super::{FastBuild, ProjectionMap};
use super::{Node, PRESENT, REGIONS, SLOTS, Stats, Tile, WIDTH, matches};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Clone, Copy, Default)]
struct ConstantBuild;

struct ConstantHasher;

impl Hasher for ConstantHasher {
    fn finish(&self) -> u64 {
        0xfeed_face_dead_beef
    }

    fn write(&mut self, _: &[u8]) {}
}

impl BuildHasher for ConstantBuild {
    type Hasher = ConstantHasher;

    fn build_hasher(&self) -> Self::Hasher {
        ConstantHasher
    }
}

struct Tracked {
    id: usize,
    bytes: Vec<u8>,
    drops: Arc<Vec<AtomicUsize>>,
}

impl Drop for Tracked {
    fn drop(&mut self) {
        assert_eq!(self.drops[self.id].fetch_add(1, Ordering::Relaxed), 0);
    }
}

fn tracker(n: usize) -> Arc<Vec<AtomicUsize>> {
    Arc::new((0..n).map(|_| AtomicUsize::new(0)).collect())
}

fn tracked(id: usize, drops: &Arc<Vec<AtomicUsize>>) -> Tracked {
    Tracked {
        id,
        bytes: vec![id as u8; 32 + id % 37],
        drops: Arc::clone(drops),
    }
}

fn assert_destroyed(drops: &[AtomicUsize], range: std::ops::Range<usize>) {
    for id in range {
        assert_eq!(drops[id].load(Ordering::Relaxed), 1, "object {id}");
    }
}

fn next(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn collision_case<const MODE: u8>() {
    let drops = tracker(514);
    let mut map = ProjectionMap::<u64, Tracked, ConstantBuild, MODE>::with_capacity_and_hasher(
        0,
        ConstantBuild,
    );
    for key in 0..512_u64 {
        assert!(map.insert(key, tracked(key as usize, &drops)).is_none());
    }
    let addresses: Vec<_> = (0..512_u64)
        .map(|k| map.get(&k).unwrap() as *const Tracked as usize)
        .collect();
    map.check();
    assert_eq!(map.len(), 512);
    assert!(map.get(&u64::MAX).is_none());
    for key in 0..512_u64 {
        assert_eq!(map.get(&key).unwrap().id, key as usize);
    }
    let old = map.insert(511, tracked(512, &drops)).unwrap();
    assert_eq!(old.id, 511);
    drop(old);
    assert_eq!(
        map.get(&511).unwrap() as *const Tracked as usize,
        addresses[511]
    );
    map.reserve(4096);
    for (key, &address) in addresses.iter().enumerate() {
        assert_eq!(
            map.get(&(key as u64)).unwrap() as *const Tracked as usize,
            address
        );
    }
    for key in (0..512_u64).step_by(2) {
        let old = map.remove(&key).unwrap();
        assert_eq!(old.id, key as usize);
        drop(old);
        assert!(map.remove(&key).is_none());
        assert!(map.get(&key).is_none());
    }
    map.shrink_to_fit();
    map.check();
    for key in (1..512_u64).step_by(2) {
        assert_eq!(
            map.get(&key).unwrap() as *const Tracked as usize,
            addresses[key as usize]
        );
    }
    assert!(map.insert(u64::MAX, tracked(513, &drops)).is_none());
    assert_eq!(map.get(&u64::MAX).unwrap().id, 513);
    drop(map);
    assert_destroyed(&drops, 0..514);
}

#[test]
fn exact_full_hash_collisions_all_modes_and_native_lifetime() {
    collision_case::<0>();
    collision_case::<1>();
    collision_case::<2>();
    collision_case::<3>();
    collision_case::<4>();
    collision_case::<5>();
    collision_case::<6>();
}

fn differential_case<const MODE: u8>() {
    let mut map =
        ProjectionMap::<u64, u64, FastBuild, MODE>::with_capacity_and_hasher(0, FastBuild);
    let mut oracle = BTreeMap::new();
    let mut seed = 0x31c2_b8d7_a429_51ef;
    for key in [0, 1, u64::MAX, u64::MAX - 1, 1 << 63] {
        assert_eq!(map.insert(key, key ^ 19), oracle.insert(key, key ^ 19));
    }
    for step in 0..24_000 {
        let r = next(&mut seed);
        let key = match r & 15 {
            0 => 0,
            1 => u64::MAX,
            2 => u64::MAX - 1,
            _ => (r >> 8) % 769,
        };
        match (r >> 4) & 7 {
            0..=3 => {
                let value = next(&mut seed);
                assert_eq!(map.insert(key, value), oracle.insert(key, value));
            }
            4..=5 => assert_eq!(map.remove(&key), oracle.remove(&key)),
            _ => assert_eq!(map.get(&key).copied(), oracle.get(&key).copied()),
        }
        if step % 997 == 0 {
            map.reserve(1000 + step % 2000);
        }
        if step % 607 == 0 {
            map.shrink_to_fit();
        }
        if step % 127 == 0 {
            map.check();
            assert_eq!(map.len(), oracle.len());
            for key in 0..769 {
                assert_eq!(map.get(&key).copied(), oracle.get(&key).copied());
            }
        }
    }
    map.check();
    assert_eq!(map.len(), oracle.len());
    for (key, value) in oracle {
        assert_eq!(map.remove(&key), Some(value));
    }
    assert_eq!(map.len(), 0);
    map.shrink_to_fit();
    map.check();
    assert!(map.get(&0).is_none());
}

#[test]
fn sustained_churn_differential_all_modes() {
    differential_case::<0>();
    differential_case::<1>();
    differential_case::<2>();
    differential_case::<3>();
    differential_case::<4>();
    differential_case::<5>();
    differential_case::<6>();
}

fn variable_keys_case<const MODE: u8>() {
    let drops = tracker(512);
    let mut map =
        ProjectionMap::<Vec<u8>, Tracked, FastBuild, MODE>::with_capacity_and_hasher(0, FastBuild);
    let keys: Vec<Vec<u8>> = (0_u64..512)
        .map(|id| {
            if id == 0 {
                return Vec::new();
            }
            let mut key = vec![0_u8; 64 + id as usize % 193];
            key[..8].copy_from_slice(&id.to_le_bytes());
            key
        })
        .collect();
    for (id, key) in keys.iter().enumerate() {
        assert!(map.insert(key.clone(), tracked(id, &drops)).is_none());
    }
    let addresses: Vec<_> = keys
        .iter()
        .map(|key| map.get(key).unwrap() as *const Tracked as usize)
        .collect();
    for reserve in [1024, 4096, 16384] {
        map.reserve(reserve);
        map.check();
        for (id, key) in keys.iter().enumerate() {
            let value = map.get(key).unwrap();
            assert_eq!(value.id, id);
            assert_eq!(value.bytes, vec![id as u8; 32 + id % 37]);
            assert_eq!(value as *const Tracked as usize, addresses[id]);
        }
    }
    for (id, key) in keys.iter().enumerate().take(480) {
        let value = map.remove(key).unwrap();
        assert_eq!(value.id, id);
        drop(value);
    }
    map.shrink_to_fit();
    map.check();
    for id in 480..512 {
        assert_eq!(
            map.get(&keys[id]).unwrap() as *const Tracked as usize,
            addresses[id]
        );
    }
    drop(map);
    assert_destroyed(&drops, 0..512);
}

#[test]
fn arbitrary_variable_length_keys_and_stable_nonclone_values() {
    variable_keys_case::<0>();
    variable_keys_case::<1>();
    variable_keys_case::<2>();
    variable_keys_case::<3>();
    variable_keys_case::<4>();
    variable_keys_case::<5>();
    variable_keys_case::<6>();
}

struct PanicKey {
    id: u64,
    hash_panics: Arc<AtomicBool>,
    eq_panics: Arc<AtomicBool>,
}

impl Hash for PanicKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        assert!(
            !self.hash_panics.load(Ordering::Relaxed),
            "requested Hash panic"
        );
        state.write_u64(0); // Force Eq even for distinct keys.
    }
}

impl PartialEq for PanicKey {
    fn eq(&self, other: &Self) -> bool {
        assert!(
            !self.eq_panics.load(Ordering::Relaxed),
            "requested Eq panic"
        );
        self.id == other.id
    }
}

impl Eq for PanicKey {}

fn panic_case<const MODE: u8>() {
    let hash_panics = Arc::new(AtomicBool::new(false));
    let eq_panics = Arc::new(AtomicBool::new(false));
    let key = |id| PanicKey {
        id,
        hash_panics: Arc::clone(&hash_panics),
        eq_panics: Arc::clone(&eq_panics),
    };
    let drops = tracker(34);
    let mut map =
        ProjectionMap::<PanicKey, Tracked, FastBuild, MODE>::with_capacity_and_hasher(0, FastBuild);
    for id in 0..32 {
        assert!(map.insert(key(id), tracked(id as usize, &drops)).is_none());
    }
    let addresses: Vec<_> = (0..32)
        .map(|id| map.get(&key(id)).unwrap() as *const Tracked as usize)
        .collect();
    hash_panics.store(true, Ordering::Relaxed);
    assert!(catch_unwind(AssertUnwindSafe(|| map.insert(key(0), tracked(32, &drops)))).is_err());
    assert!(catch_unwind(AssertUnwindSafe(|| map.remove(&key(0)))).is_err());
    hash_panics.store(false, Ordering::Relaxed);
    eq_panics.store(true, Ordering::Relaxed);
    assert!(catch_unwind(AssertUnwindSafe(|| map.insert(key(0), tracked(33, &drops)))).is_err());
    assert!(catch_unwind(AssertUnwindSafe(|| map.remove(&key(0)))).is_err());
    // Capacity transformations must use cached hashes, not user Hash/Eq.
    hash_panics.store(true, Ordering::Relaxed);
    map.reserve(4096);
    map.shrink_to_fit();
    hash_panics.store(false, Ordering::Relaxed);
    eq_panics.store(false, Ordering::Relaxed);
    map.check();
    assert_eq!(map.len(), 32);
    for id in 0..32 {
        assert_eq!(map.get(&key(id)).unwrap().id, id as usize);
        assert_eq!(
            map.get(&key(id)).unwrap() as *const Tracked as usize,
            addresses[id as usize]
        );
    }
    drop(map);
    assert_destroyed(&drops, 0..34);
}

#[test]
fn hash_eq_panics_leave_state_and_ownership_unchanged() {
    panic_case::<0>();
    panic_case::<1>();
    panic_case::<2>();
    panic_case::<3>();
    panic_case::<4>();
    panic_case::<5>();
    panic_case::<6>();
}

#[test]
fn retained_projection_window_survives_exhaustion_and_shrink() {
    let mut map =
        ProjectionMap::<u64, u64, FastBuild, 3, true>::with_capacity_and_hasher(0, FastBuild);
    let mut seed = 0x77ed_3210_942f_bc03;
    let keys: Vec<_> = (0..96).map(|_| next(&mut seed)).collect();
    for (i, &key) in keys.iter().enumerate() {
        assert_eq!(map.insert(key, i as u64), None);
    }
    let addresses: Vec<_> = keys
        .iter()
        .map(|key| map.get(key).unwrap() as *const u64 as usize)
        .collect();
    // The retained projection advertises 15 future routing bits. Force a
    // growth beyond that horizon with few native allocations, then shrink.
    assert!(map.stats().migration_projected_routes > 0);
    let before = map.stats();
    map.reserve(18 * (1 << 17));
    map.check();
    assert_eq!(map.footprint().tag_bits_remaining, 15);
    assert_eq!(
        map.stats().migration_native_hash_reads - before.migration_native_hash_reads,
        keys.len() as u64
    );
    for (i, &key) in keys.iter().enumerate() {
        assert_eq!(map.get(&key), Some(&(i as u64)));
        assert_eq!(map.get(&key).unwrap() as *const u64 as usize, addresses[i]);
    }
    map.shrink_to_fit();
    map.check();
    assert_eq!(map.footprint().tag_bits_remaining, 15);
    for (i, &key) in keys.iter().enumerate() {
        assert_eq!(map.get(&key), Some(&(i as u64)));
        assert_eq!(map.get(&key).unwrap() as *const u64 as usize, addresses[i]);
    }
    for round in 0..8 {
        map.reserve(128 << round);
        for (i, &key) in keys.iter().enumerate() {
            assert_eq!(map.remove(&key), Some(i as u64));
            assert_eq!(map.insert(key, i as u64), None);
        }
        map.shrink_to_fit();
        map.check();
    }
    let before = map.stats();
    map.refresh_projection();
    assert_eq!(
        map.stats().migration_native_hash_reads - before.migration_native_hash_reads,
        keys.len() as u64
    );
    map.check();
    for (i, &key) in keys.iter().enumerate() {
        assert_eq!(map.get(&key), Some(&(i as u64)));
    }
}

fn scalar_matches(tags: &[u16; SLOTS], needle: u16) -> u64 {
    tags.iter().enumerate().fold(0, |mask, (i, &tag)| {
        mask | if tag == needle { 3_u64 << (2 * i) } else { 0 }
    })
}

#[test]
fn simd_match_and_vacancy_mask_agree_with_scalar_oracle() {
    for hole in 0..SLOTS {
        let mut tags = [0x8081; SLOTS];
        tags[hole] = 0;
        assert_eq!(matches(&tags, 0), 3_u64 << (2 * hole));
        assert_eq!(matches(&tags, 0x8081), scalar_matches(&tags, 0x8081));
    }
    let mut seed = 0x756a_b089_0132_dcef;
    for _ in 0..2048 {
        let tags = std::array::from_fn(|_| next(&mut seed) as u16);
        for needle in [0, u16::MAX, tags[0], tags[7], tags[8], tags[15], tags[23]] {
            assert_eq!(matches(&tags, needle), scalar_matches(&tags, needle));
        }
    }
    for tag in [0, 1, 0x0080, 0x0100, 0x8000, u16::MAX] {
        let tags = [tag; SLOTS];
        assert_eq!(matches(&tags, tag), (1_u64 << (2 * SLOTS)) - 1);
    }
}

fn internal_tag(allowed: u8, identity: usize) -> u16 {
    PRESENT | (u16::from(allowed) << 12) | (identity as u16 + 1)
}

fn internal_node(identity: usize) -> Box<Node<usize, usize>> {
    Box::new(Node {
        hash: identity as u64,
        key: identity,
        value: identity + 1000,
        next: None,
    })
}

#[test]
fn two_survivor_move_bound_is_tight_in_general_internal_family() {
    // This manual family admits singleton masks, unlike the default hash
    // role generator {3,5,6,7}. It proves the general three-region bound is
    // tight; it is not claimed to occur in the default hash workload.
    let mut tile = Tile::<usize, usize>::new();
    for slot in 0..SLOTS - 1 {
        let allowed = match slot / WIDTH {
            0 => 3,
            1 => 6,
            2 => 4,
            _ => unreachable!(),
        };
        tile.header.tags[slot] = internal_tag(allowed, slot);
        *tile.owner_mut(slot) = Some(internal_node(slot));
    }
    let before: Vec<_> = (0..SLOTS - 1)
        .map(|slot| {
            let node = tile.owner(slot).as_ref().unwrap();
            (&**node as *const Node<usize, usize> as usize, slot)
        })
        .collect();
    let mut work = Stats::default();
    let plan = tile.plan::<0, true>(1, &mut work).unwrap();
    assert_eq!(plan.moves, 2);
    tile.execute::<true>(plan, internal_tag(1, 23), internal_node(23), &mut work);
    assert_eq!(work.moved_owners, 2);
    let mut moved = 0;
    let mut seen = [false; SLOTS];
    for slot in 0..SLOTS {
        let node = tile.owner(slot).as_ref().unwrap();
        let id = node.key;
        assert!(!seen[id]);
        seen[id] = true;
        assert_eq!(node.value, id + 1000);
        assert_ne!(
            ((tile.header.tags[slot] >> 12) & 7) & (1 << (slot / WIDTH)),
            0
        );
        if id < SLOTS - 1 {
            assert_eq!(&**node as *const Node<usize, usize> as usize, before[id].0);
            moved += usize::from(slot != before[id].1);
        }
    }
    assert!(seen.iter().all(|&present| present));
    assert_eq!(moved, 2);
}

#[test]
fn failed_planner_returns_a_full_closed_hall_cut() {
    for (roles, expected) in [([1_u8, 2, 4], 1_u8), ([3, 6, 5], 7)] {
        let mut tile = Tile::<usize, usize>::new();
        for slot in 0..SLOTS {
            tile.header.tags[slot] = internal_tag(roles[slot / WIDTH], slot);
            *tile.owner_mut(slot) = Some(internal_node(slot));
        }
        let cut = tile.plan::<0, false>(1, &mut Stats::default()).unwrap_err();
        assert_eq!(cut, expected);
        assert_eq!(cut & 1, 1);
        let mut capacity = 0;
        for region in 0..REGIONS {
            if cut & (1 << region) == 0 {
                continue;
            }
            for slot in region * WIDTH..(region + 1) * WIDTH {
                assert!(tile.owner(slot).is_some());
                let allowed = ((tile.header.tags[slot] >> 12) & 7) as u8;
                assert_eq!(allowed & !cut, 0);
                capacity += 1;
            }
        }
        assert_eq!(capacity, cut.count_ones() as usize * WIDTH);
        assert!(capacity + 1 > cut.count_ones() as usize * WIDTH);
    }
}

#[derive(Clone, Copy)]
struct RawBuild;

struct RawHasher(u64);

impl Hasher for RawHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(byte);
        }
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}

impl BuildHasher for RawBuild {
    type Hasher = RawHasher;
    fn build_hasher(&self) -> RawHasher {
        RawHasher(0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TestKey {
    id: usize,
    hash: u64,
}

impl Hash for TestKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.hash);
    }
}

fn hidden_route_case<const MODE: u8>() {
    let mut map = ProjectionMap::<TestKey, usize, RawBuild, MODE, true>::with_capacity_and_hasher(
        24, RawBuild,
    );
    // Two home tiles, b=1. Every key is in tile zero and has explicit tag zero,
    // while its hidden h[1] alternates. Full hashes are distinct; a separate
    // test exercises identical full hashes with arbitrary exact keys.
    let keys: Vec<_> = (0..25)
        .map(|id| TestKey {
            id,
            hash: ((id as u64) << 17) | (((id & 1) as u64) << 1),
        })
        .collect();
    for key in &keys {
        assert_eq!(map.insert(*key, key.id), None);
    }
    map.check();
    let before_footprint = map.footprint();
    assert!(before_footprint.hidden_active);
    assert_eq!(before_footprint.tag_bits_remaining, 15);
    assert_eq!(before_footprint.main_records, 24);
    assert_eq!(before_footprint.overflow_records, 1);
    let addresses: Vec<_> = keys
        .iter()
        .map(|key| map.get(key).unwrap() as *const usize as usize)
        .collect();
    let absent = TestKey {
        id: 400,
        hash: 400 << 17,
    };
    let census = map.probe_cost(&absent);
    assert!(!census.found);
    assert_eq!(census.main_candidates, 24);
    assert_eq!(census.spill_candidates, 1);
    let before = map.stats();
    // 25+12=37 exceeds the old 36 target, selecting exactly four tiles.
    map.reserve(12);
    map.check();
    let footprint = map.footprint();
    assert!(!footprint.hidden_active);
    assert_eq!(footprint.tiles, 4);
    assert_eq!(footprint.tag_bits_remaining, 15);
    assert_eq!(
        map.stats().migration_projected_routes - before.migration_projected_routes,
        24
    );
    assert_eq!(
        map.stats().migration_native_hash_reads - before.migration_native_hash_reads,
        1
    );
    assert_eq!(
        map.stats().pointer_decodes - before.pointer_decodes,
        if MODE == 4 || MODE == 6 { 6 } else { 0 }
    );
    for (id, key) in keys.iter().enumerate() {
        assert_eq!(map.get(key), Some(&id));
        assert_eq!(
            map.get(key).unwrap() as *const usize as usize,
            addresses[id]
        );
        assert!(map.probe_cost(key).found);
    }
    // Inactive arbitrary physical placements must not enter the orbit decoder.
    let before = map.stats();
    for key in &keys {
        assert_eq!(map.remove(key), Some(key.id));
        assert_eq!(map.insert(*key, key.id), None);
    }
    assert_eq!(map.stats().pointer_decodes, before.pointer_decodes);
    map.check();
    map.shrink_to_fit();
    map.check();
    assert!(map.footprint().hidden_active);
    // Refilling on shrink must restore a legal family before subsequent edits.
    for key in &keys {
        assert_eq!(map.remove(key), Some(key.id));
        map.check();
        assert_eq!(map.insert(*key, key.id), None);
        map.check();
    }
    let before = map.stats();
    map.refresh_projection();
    map.check();
    assert!(map.footprint().hidden_active);
    assert_eq!(
        map.stats().migration_native_hash_reads - before.migration_native_hash_reads,
        25
    );
    if MODE == 4 || MODE == 6 {
        assert!(map.stats().pointer_moves > 0);
        assert_eq!(map.stats().pointer_moves, map.stats().moved_owners);
    } else {
        assert_eq!(map.stats().pointer_decodes, 0);
        assert_eq!(map.stats().pointer_moves, 0);
        assert_eq!(map.stats().moved_owners, 0);
    }
}

#[test]
fn implicit_and_explicit_future_bits_route_identical_tags_and_preserve_owners() {
    hidden_route_case::<4>();
    hidden_route_case::<5>();
    hidden_route_case::<6>();
}

fn hidden_window_exhaustion<const MODE: u8>() {
    let mut map =
        ProjectionMap::<u64, u64, RawBuild, MODE, true>::with_capacity_and_hasher(0, RawBuild);
    for key in 0..12 {
        assert_eq!(map.insert(key, key + 1000), None);
    }
    assert!(map.footprint().hidden_active);
    let addresses: Vec<_> = (0..12)
        .map(|key| map.get(&key).unwrap() as *const u64 as usize)
        .collect();
    let before = map.stats();
    // An active bit plus 15 explicit bits cannot route a 17-bit capacity jump.
    map.reserve(18 * (1 << 16));
    map.check();
    assert!(map.footprint().hidden_active); // Exhaustion forced a paid refill.
    assert_eq!(
        map.stats().migration_native_hash_reads - before.migration_native_hash_reads,
        12
    );
    assert_eq!(
        map.stats().migration_projected_routes,
        before.migration_projected_routes
    );
    for (key, &address) in addresses.iter().enumerate() {
        assert_eq!(map.get(&(key as u64)), Some(&(key as u64 + 1000)));
        assert_eq!(
            map.get(&(key as u64)).unwrap() as *const u64 as usize,
            address
        );
    }
    map.shrink_to_fit();
    map.check();
    for key in 0..12 {
        assert_eq!(map.remove(&key), Some(key + 1000));
        map.check();
    }
    assert!(map.is_empty());
    for key in (0..12).rev() {
        assert_eq!(map.insert(key, key + 2000), None);
        map.check();
    }
}

#[test]
fn hidden_window_exhaustion_refills_without_native_relocation() {
    hidden_window_exhaustion::<4>();
    hidden_window_exhaustion::<5>();
    hidden_window_exhaustion::<6>();
}

fn future_delete_with_spill<const MODE: u8>() {
    let mut map = ProjectionMap::<TestKey, usize, RawBuild, MODE, true>::with_capacity_and_hasher(
        24, RawBuild,
    );
    let keys: Vec<_> = (0..25)
        .map(|id| TestKey {
            id,
            hash: ((id as u64) << 17) | (((id & 1) as u64) << 1),
        })
        .collect();
    for &key in &keys {
        assert_eq!(map.insert(key, key.id), None);
    }
    assert_eq!(map.footprint().overflow_records, 1);
    let addresses: Vec<_> = keys
        .iter()
        .map(|key| map.get(key).unwrap() as *const usize as usize)
        .collect();
    let before = map.stats();
    assert_eq!(map.remove(&keys[0]), Some(0));
    map.check();
    assert_eq!(map.stats().spill_promotions - before.spill_promotions, 1);
    assert_eq!(map.footprint().overflow_records, 0);
    assert_eq!(map.footprint().main_records, 24);
    let transfers = map.stats().moved_owners - before.moved_owners;
    assert_eq!(transfers, map.stats().pointer_moves - before.pointer_moves);
    if MODE == 4 || MODE == 6 {
        // Two independent local transitions: removal and overflow admission.
        // The local <=2 theorem does not imply whole-map deletion <=2.
        assert!(transfers <= 4);
        assert_eq!(map.stats().pointer_decodes - before.pointer_decodes, 2);
    } else {
        assert_eq!(transfers, 0);
        assert_eq!(map.stats().pointer_decodes, 0);
    }
    for (id, key) in keys.iter().enumerate().skip(1) {
        assert_eq!(map.get(key), Some(&id));
        assert_eq!(
            map.get(key).unwrap() as *const usize as usize,
            addresses[id]
        );
    }
}

#[test]
fn deletion_with_overflow_charges_both_orbit_repairs_and_promotion() {
    future_delete_with_spill::<4>();
    future_delete_with_spill::<5>();
    future_delete_with_spill::<6>();
}
