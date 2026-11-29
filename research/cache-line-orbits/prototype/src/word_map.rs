//! Sequential exact-u64-key tier. Keys live in the 64-byte descriptor cell;
//! the allocation owns only V. The orbit variant recovers the omitted key bit
//! from the certified physical permutation, so a matching residue alone is
//! insufficient. Routing hashes are not identity and can collide arbitrarily.
//! No TTL, transactions, concurrent publication, or durability is provided.

use crate::orbit_cell::{OrbitCell, Work};
use crate::{Footprint, WriteWork};
use std::hash::BuildHasher;

pub struct WordMap<V, S, const ORBIT: bool, const DECODER: u8 = 0> {
    cells: Vec<OrbitCell<Box<V>, ORBIT>>,
    overflow: Vec<usize>,
    records: usize,
    hash_builder: S,
    work: WriteWork,
}

impl<V, S, const ORBIT: bool, const DECODER: u8> WordMap<V, S, ORBIT, DECODER> {
    pub fn with_capacity_and_hasher(capacity: usize, hash_builder: S) -> Self {
        assert!(DECODER <= 2, "unknown decoder");
        let cells = Self::required_cells(capacity);
        Self {
            cells: (0..cells).map(|_| OrbitCell::new()).collect(),
            overflow: vec![0; cells],
            records: 0,
            hash_builder,
            work: WriteWork::default(),
        }
    }

    fn required_cells(records: usize) -> usize {
        records
            .div_ceil(3)
            .max(1)
            .checked_next_power_of_two()
            .expect("capacity overflow")
    }

    pub fn len(&self) -> usize {
        self.records
    }

    pub fn is_empty(&self) -> bool {
        self.records == 0
    }

    pub fn capacity(&self) -> usize {
        self.cells.len() * 3
    }

    pub fn write_work(&self) -> WriteWork {
        self.work
    }

    pub fn footprint(&self) -> Footprint {
        Footprint {
            directory_bytes: self.cells.capacity()
                * std::mem::size_of::<OrbitCell<Box<V>, ORBIT>>(),
            overflow_bytes: self.overflow.capacity() * std::mem::size_of::<usize>(),
            node_bytes: self.records * std::mem::size_of::<V>(),
            nodes: self.records,
            // The shared reporting field counts descriptors here: no collision
            // fibre or heap copy of the key exists in this exact-word tier.
            hash_fibres: self.records,
            cell_count: self.cells.len(),
        }
    }

    #[inline]
    fn home(&self, hash: u64) -> usize {
        (hash.rotate_right(23) as usize) & (self.cells.len() - 1)
    }

    #[inline]
    fn continuation(&self, index: usize) -> bool {
        if ORBIT {
            self.cells[index].continuation()
        } else {
            self.overflow[index] != 0
        }
    }

    #[inline]
    fn refresh_flag(&mut self, index: usize) {
        if ORBIT {
            self.cells[index].set_continuation(self.overflow[index] != 0);
        }
    }

    #[inline]
    fn account(&mut self, work: Work) {
        self.work.survivor_transfers += u64::from(work.survivor_transfers);
        self.work.modeled_descriptor_store_bytes += work.modeled_store_bytes as u64;
    }

    #[inline]
    fn key_slot(&self, key: u64, hash: u64) -> Option<(usize, usize)> {
        let mut index = self.home(hash);
        let start = index;
        loop {
            let cell = &self.cells[index];
            let slot = if ORBIT {
                match DECODER {
                    0 => cell.find_index(key >> 1, (key & 1) as u8),
                    1 => cell.find_index_compact(key >> 1, (key & 1) as u8),
                    _ => cell.find_index_query_local(key >> 1, (key & 1) as u8),
                }
            } else {
                let matches = cell.matching_mask(key);
                (matches != 0).then(|| matches.trailing_zeros() as usize)
            };
            if let Some(slot) = slot {
                return Some((index, slot));
            }
            if !self.continuation(index) {
                return None;
            }
            index = (index + 1) & (self.cells.len() - 1);
            if index == start {
                return None;
            }
        }
    }

    fn place_absent(&mut self, key: u64, hash: u64, value: Box<V>) {
        let mut index = self.home(hash);
        loop {
            if self.cells[index].len() < 4 {
                if ORBIT {
                    let insertion = if DECODER == 0 {
                        self.cells[index].insert(key >> 1, (key & 1) as u8, value)
                    } else {
                        self.cells[index].insert_compact(key >> 1, (key & 1) as u8, value)
                    };
                    let work = match insertion {
                        Ok(work) => work,
                        Err(_) => panic!("internal duplicate exact word key"),
                    };
                    self.account(work);
                } else {
                    let cell = &mut self.cells[index];
                    let slot = cell.slots.iter().position(Option::is_none).unwrap();
                    cell.residues[slot] = key;
                    cell.slots[slot] = Some(value);
                    self.work.modeled_descriptor_store_bytes += 16;
                }
                self.refresh_flag(index);
                return;
            }
            self.overflow[index] += 1;
            self.work.overflow_counter_updates += 1;
            self.refresh_flag(index);
            index = (index + 1) & (self.cells.len() - 1);
        }
    }

    fn keys(&self) -> impl Iterator<Item = u64> + '_ {
        self.cells.iter().flat_map(|cell| {
            let homes = if ORBIT {
                if DECODER == 0 {
                    cell.decoded_homes()
                } else {
                    cell.decoded_homes_compact()
                }
            } else {
                0
            };
            (0..4).filter_map(move |slot| {
                cell.slots[slot].as_ref().map(|_| {
                    if ORBIT {
                        (cell.residue(slot) << 1) | u64::from((homes >> slot) & 1)
                    } else {
                        cell.residues[slot]
                    }
                })
            })
        })
    }
}

impl<V, S: BuildHasher, const ORBIT: bool, const DECODER: u8> WordMap<V, S, ORBIT, DECODER> {
    #[inline]
    pub fn get(&self, key: &u64) -> Option<&V> {
        let hash = self.hash_builder.hash_one(key);
        let (index, slot) = self.key_slot(*key, hash)?;
        self.cells[index].slots[slot].as_deref()
    }

    pub fn insert(&mut self, key: u64, value: V) -> Option<V> {
        let hash = self.hash_builder.hash_one(key);
        if let Some((index, slot)) = self.key_slot(key, hash) {
            return Some(std::mem::replace(
                self.cells[index].slots[slot].as_deref_mut().unwrap(),
                value,
            ));
        }
        self.reserve(1);
        self.place_absent(key, hash, Box::new(value));
        self.records += 1;
        self.work.allocations += u64::from(std::mem::size_of::<V>() != 0);
        None
    }

    pub fn remove(&mut self, key: &u64) -> Option<V> {
        let hash = self.hash_builder.hash_one(key);
        let (index, slot) = self.key_slot(*key, hash)?;
        let value = if ORBIT {
            let (value, work) = if DECODER == 0 {
                self.cells[index].remove(key >> 1, (key & 1) as u8)
            } else {
                self.cells[index].remove_compact(key >> 1, (key & 1) as u8)
            };
            self.account(work);
            value.unwrap()
        } else {
            let cell = &mut self.cells[index];
            let value = cell.slots[slot].take().unwrap();
            cell.residues[slot] = 0;
            self.work.modeled_descriptor_store_bytes += 16;
            value
        };
        let mut passed = self.home(hash);
        while passed != index {
            self.overflow[passed] -= 1;
            self.work.overflow_counter_updates += 1;
            self.refresh_flag(passed);
            passed = (passed + 1) & (self.cells.len() - 1);
        }
        self.refresh_flag(index);
        self.records -= 1;
        Some(*value)
    }

    /// Rehashing may invoke user-provided BuildHasher code. Every hash and all
    /// replacement storage are staged before detaching the original owners.
    /// A hashing panic therefore leaves all records and placement unchanged.
    fn rebuild(&mut self, cell_count: usize) {
        let hashes: Vec<u64> = self
            .keys()
            .map(|key| self.hash_builder.hash_one(key))
            .collect();
        let replacement = (0..cell_count).map(|_| OrbitCell::new()).collect();
        let counters = vec![0; cell_count];
        let old = std::mem::replace(&mut self.cells, replacement);
        self.overflow = counters;
        self.work.rehashes += 1;
        let mut hashes = hashes.into_iter();
        for mut cell in old {
            if ORBIT {
                let entries = if DECODER == 0 {
                    cell.into_entries()
                } else {
                    cell.into_entries_compact()
                };
                for (q, h, value) in entries.into_iter().flatten() {
                    self.place_absent((q << 1) | u64::from(h), hashes.next().unwrap(), value);
                }
            } else {
                for slot in 0..4 {
                    if let Some(value) = cell.slots[slot].take() {
                        self.place_absent(cell.residues[slot], hashes.next().unwrap(), value);
                    }
                }
            }
        }
        assert!(hashes.next().is_none());
    }

    pub fn reserve(&mut self, additional: usize) {
        let records = self
            .records
            .checked_add(additional)
            .expect("capacity overflow");
        let needed = Self::required_cells(records);
        if needed > self.cells.len() {
            self.rebuild(needed);
        }
    }

    /// Surviving V addresses stay fixed: only descriptor ownership moves.
    pub fn shrink_to_fit(&mut self) {
        let needed = Self::required_cells(self.records);
        if needed < self.cells.len() {
            self.rebuild(needed);
        }
    }

    /// Full structural validation is outside timed loops. Hash equality is
    /// never substituted for exact key equality, including all-collision input.
    pub fn validate(&self) {
        let mut expected = vec![0_usize; self.cells.len()];
        let mut keys = std::collections::BTreeSet::new();
        for (index, cell) in self.cells.iter().enumerate() {
            let homes = if ORBIT {
                if DECODER == 0 {
                    cell.decoded_homes()
                } else {
                    cell.decoded_homes_compact()
                }
            } else {
                0
            };
            for slot in 0..4 {
                if cell.slots[slot].is_none() {
                    continue;
                }
                let key = if ORBIT {
                    (cell.residue(slot) << 1) | u64::from((homes >> slot) & 1)
                } else {
                    cell.residues[slot]
                };
                assert!(keys.insert(key), "duplicate exact word key");
                let hash = self.hash_builder.hash_one(key);
                assert_eq!(self.key_slot(key, hash), Some((index, slot)));
                let mut passed = self.home(hash);
                while passed != index {
                    expected[passed] += 1;
                    passed = (passed + 1) & (self.cells.len() - 1);
                }
            }
            if ORBIT {
                assert_eq!(cell.continuation(), self.overflow[index] != 0);
            }
        }
        assert_eq!(keys.len(), self.records);
        assert_eq!(self.overflow, expected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::hash::{BuildHasherDefault, Hasher};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    #[derive(Default)]
    struct Collision;
    impl Hasher for Collision {
        fn finish(&self) -> u64 {
            0
        }
        fn write(&mut self, _: &[u8]) {}
    }

    #[derive(Default)]
    struct Mixing(u64);
    impl Hasher for Mixing {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write(&mut self, bytes: &[u8]) {
            for &byte in bytes {
                self.0 = self
                    .0
                    .wrapping_mul(0x9e3779b97f4a7c15)
                    .wrapping_add(u64::from(byte));
            }
        }
    }

    struct Native {
        value: u64,
        dropped: Arc<AtomicUsize>,
    }
    impl Drop for Native {
        fn drop(&mut self) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn exercise<S: BuildHasher + Default, const ORBIT: bool, const DECODER: u8>() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let mut constructed = 0;
        let mut map =
            WordMap::<Native, S, ORBIT, DECODER>::with_capacity_and_hasher(0, S::default());
        let mut expected = BTreeMap::new();
        let mut addresses = BTreeMap::new();
        for key in [0, 1, 2, 3, u64::MAX - 1, u64::MAX, 1 << 63, (1 << 63) + 1] {
            constructed += 1;
            assert!(
                map.insert(
                    key,
                    Native {
                        value: key,
                        dropped: dropped.clone()
                    }
                )
                .is_none()
            );
            expected.insert(key, key);
            addresses.insert(key, map.get(&key).unwrap() as *const Native as usize);
        }
        let mut rng = 0x4d595df4d0f33173_u64;
        for step in 0..8_000_u64 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let key = (rng >> 8) % 257;
            match rng & 7 {
                0..=3 => {
                    constructed += 1;
                    let old = map.insert(
                        key,
                        Native {
                            value: step,
                            dropped: dropped.clone(),
                        },
                    );
                    assert_eq!(old.as_ref().map(|x| x.value), expected.insert(key, step));
                    addresses
                        .entry(key)
                        .or_insert_with(|| map.get(&key).unwrap() as *const Native as usize);
                }
                4..=5 => {
                    let old = map.remove(&key);
                    assert_eq!(old.as_ref().map(|x| x.value), expected.remove(&key));
                    addresses.remove(&key);
                }
                _ => assert_eq!(map.get(&key).map(|x| x.value), expected.get(&key).copied()),
            }
            if step % 127 == 0 {
                map.reserve(193);
                map.shrink_to_fit();
                map.validate();
                assert_eq!(map.len(), expected.len());
                for (&key, &value) in &expected {
                    assert_eq!(map.get(&key).unwrap().value, value);
                    assert_eq!(
                        map.get(&key).unwrap() as *const Native as usize,
                        addresses[&key]
                    );
                }
            }
        }
        map.validate();
        for key in expected.keys() {
            assert!(map.remove(key).is_some());
        }
        map.shrink_to_fit();
        map.validate();
        assert!(map.is_empty());
        drop(map);
        assert_eq!(dropped.load(Ordering::Relaxed), constructed);
    }

    #[test]
    fn differential_exact_words_and_stable_native_addresses() {
        assert_eq!(std::mem::size_of::<OrbitCell<Box<Native>, true>>(), 64);
        assert_eq!(std::mem::size_of::<OrbitCell<Box<Native>, false>>(), 64);
        exercise::<BuildHasherDefault<Mixing>, true, 0>();
        exercise::<BuildHasherDefault<Mixing>, false, 0>();
        exercise::<BuildHasherDefault<Collision>, true, 0>();
        exercise::<BuildHasherDefault<Collision>, false, 0>();
    }

    #[test]
    fn compact_and_query_decoders_preserve_all_word_map_semantics() {
        exercise::<BuildHasherDefault<Mixing>, true, 1>();
        exercise::<BuildHasherDefault<Mixing>, true, 2>();
        exercise::<BuildHasherDefault<Collision>, true, 1>();
        exercise::<BuildHasherDefault<Collision>, true, 2>();
    }

    #[derive(Clone)]
    struct PanicBuilder(Arc<AtomicUsize>);
    struct PanicHasher(Arc<AtomicUsize>, u64);
    impl BuildHasher for PanicBuilder {
        type Hasher = PanicHasher;
        fn build_hasher(&self) -> Self::Hasher {
            PanicHasher(self.0.clone(), 0)
        }
    }
    impl Hasher for PanicHasher {
        fn finish(&self) -> u64 {
            self.1
        }
        fn write(&mut self, bytes: &[u8]) {
            let remaining = self.0.load(Ordering::Relaxed);
            assert_ne!(remaining, 0, "intentional hashing panic");
            if remaining != usize::MAX {
                self.0.store(remaining - 1, Ordering::Relaxed);
            }
            for &byte in bytes {
                self.1 = self.1.wrapping_mul(131).wrapping_add(u64::from(byte));
            }
        }
    }

    fn panic_case<const ORBIT: bool, const DECODER: u8>() {
        let panic = Arc::new(AtomicUsize::new(usize::MAX));
        let mut map = WordMap::<u64, _, ORBIT, DECODER>::with_capacity_and_hasher(
            30,
            PanicBuilder(panic.clone()),
        );
        for key in 0..9 {
            map.insert(key, key + 1);
        }
        let addresses: Vec<_> = (0..9)
            .map(|key| map.get(&key).unwrap() as *const u64 as usize)
            .collect();
        let capacity = map.capacity();
        // Fail after several resident hashes: interleaving hashes with owner
        // movement would lose records even if the first hash was staged.
        panic.store(3, Ordering::Relaxed);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| map.reserve(100))).is_err()
        );
        panic.store(3, Ordering::Relaxed);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| map.shrink_to_fit())).is_err()
        );
        panic.store(usize::MAX, Ordering::Relaxed);
        assert_eq!(map.capacity(), capacity);
        assert_eq!(map.len(), 9);
        for key in 0..9 {
            assert_eq!(map.get(&key), Some(&(key + 1)));
            assert_eq!(
                map.get(&key).unwrap() as *const u64 as usize,
                addresses[key as usize]
            );
        }
        map.validate();
    }

    #[test]
    fn hashing_panics_before_rebuild_leaves_owners_and_layout_unchanged() {
        panic_case::<true, 0>();
        panic_case::<true, 1>();
        panic_case::<true, 2>();
        panic_case::<false, 0>();
    }
}
