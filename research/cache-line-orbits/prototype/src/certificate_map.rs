//! Exact-u64-key fixture with one implicit regional continuation certificate.
//!
//! Global routing, occupancy budget, overflow accounting and staged rehashing
//! are inherited controls from WordMap. Pair-order implicit bits are prior art.
//! This fixture tests whether encoding the required stop/continue certificate
//! is cheaper than recovering a bit of every record identity on the read path.
//! No TTL, concurrent publication, transaction or durability claim is made.

use crate::certificate_cell::{CertificateCell, Work};
use crate::{Footprint, WriteWork};
use std::hash::BuildHasher;

/// `EMBEDDED=false` maintains precisely the same encoded layouts and mutation
/// work, but reads the continuation bit from the side counter. It is a causal
/// read-path control, not an optimized explicit-metadata implementation.
/// `TWO_FIELDS=true` changes only the embedded query getter; all mutations keep
/// using the original certified controller and the default remains C7 behavior.
pub struct CertificateMap<V, S, const EMBEDDED: bool = true, const TWO_FIELDS: bool = false> {
    cells: Vec<CertificateCell<Box<V>>>,
    overflow: Vec<usize>,
    records: usize,
    hash_builder: S,
    work: WriteWork,
    moved_survivors: u64,
    swaps: u64,
}

impl<V, S, const EMBEDDED: bool, const TWO_FIELDS: bool>
    CertificateMap<V, S, EMBEDDED, TWO_FIELDS>
{
    pub fn with_capacity_and_hasher(capacity: usize, hash_builder: S) -> Self {
        let cells = Self::required_cells(capacity);
        Self {
            cells: (0..cells).map(|_| CertificateCell::new()).collect(),
            overflow: vec![0; cells],
            records: 0,
            hash_builder,
            work: WriteWork::default(),
            moved_survivors: 0,
            swaps: 0,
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
    /// Cumulative moved-survivor events and pair swaps, in addition to the literal
    /// transfer count (which charges three temporary transfers for each swap).
    pub fn moved_survivors_and_swaps(&self) -> (u64, u64) {
        (self.moved_survivors, self.swaps)
    }

    pub fn footprint(&self) -> Footprint {
        Footprint {
            directory_bytes: self.cells.capacity() * std::mem::size_of::<CertificateCell<Box<V>>>(),
            overflow_bytes: self.overflow.capacity() * std::mem::size_of::<usize>(),
            node_bytes: self.records * std::mem::size_of::<V>(),
            nodes: self.records,
            hash_fibres: self.records,
            cell_count: self.cells.len(),
        }
    }

    #[inline]
    fn home(&self, hash: u64) -> usize {
        // Exactly the WordMap routing control, independent of certificate layout.
        (hash.rotate_right(23) as usize) & (self.cells.len() - 1)
    }

    #[inline]
    fn continuation(&self, index: usize) -> bool {
        if EMBEDDED {
            if TWO_FIELDS {
                self.cells[index].continuation_two_fields()
            } else {
                self.cells[index].continuation()
            }
        } else {
            self.overflow[index] != 0
        }
    }

    #[inline]
    fn account(&mut self, work: Work) {
        self.work.survivor_transfers += u64::from(work.survivor_transfers);
        self.work.modeled_descriptor_store_bytes += work.modeled_store_bytes as u64;
        self.moved_survivors += u64::from(work.moved_survivors);
        self.swaps += u64::from(work.swaps);
    }

    #[inline]
    fn key_slot(&self, key: u64, hash: u64) -> Option<(usize, usize)> {
        let mut index = self.home(hash);
        let start = index;
        loop {
            // Full-width exact identity is present directly in the cell. No
            // origin-bit recovery, LUT or native-value load is needed to reject.
            if let Some(slot) = self.cells[index].find_index(key) {
                return Some((index, slot));
            }
            if !self.continuation(index) {
                return None;
            }
            index = (index + 1) & (self.cells.len() - 1);
            // Valid history can leave every overflow counter positive even
            // while most cells are empty/sparse. Positivity is not termination.
            if index == start {
                return None;
            }
        }
    }

    fn place_absent(&mut self, key: u64, hash: u64, value: Box<V>) {
        let mut index = self.home(hash);
        loop {
            if self.cells[index].len() < 4 {
                let work = match self.cells[index].insert(key, value) {
                    Ok(work) => work,
                    Err(_) => panic!("internal duplicate exact word key"),
                };
                self.account(work);
                // Cell membership updates preserve its previous certificate.
                return;
            }
            self.overflow[index] += 1;
            self.work.overflow_counter_updates += 1;
            if self.overflow[index] == 1 {
                let work = self.cells[index].set_continuation(true);
                self.account(work);
            }
            index = (index + 1) & (self.cells.len() - 1);
        }
    }

    fn keys(&self) -> impl Iterator<Item = u64> + '_ {
        // This physical slot order MUST agree with into_entries in rebuild.
        self.cells
            .iter()
            .flat_map(|cell| cell.entries().into_iter().flatten().map(|(key, _)| key))
    }
}

impl<V, S: BuildHasher, const EMBEDDED: bool, const TWO_FIELDS: bool>
    CertificateMap<V, S, EMBEDDED, TWO_FIELDS>
{
    #[inline]
    pub fn get(&self, key: &u64) -> Option<&V> {
        let hash = self.hash_builder.hash_one(key);
        let (index, slot) = self.key_slot(*key, hash)?;
        self.cells[index].get_slot(slot).map(Box::as_ref)
    }

    pub fn insert(&mut self, key: u64, value: V) -> Option<V> {
        let hash = self.hash_builder.hash_one(key);
        if let Some((index, slot)) = self.key_slot(key, hash) {
            return Some(std::mem::replace(
                self.cells[index].get_slot_mut(slot).unwrap().as_mut(),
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
        let (index, _) = self.key_slot(*key, hash)?;
        let (value, work) = self.cells[index].remove(*key);
        self.account(work);
        let value = value.unwrap();
        let mut passed = self.home(hash);
        while passed != index {
            self.overflow[passed] -= 1;
            self.work.overflow_counter_updates += 1;
            if self.overflow[passed] == 0 {
                let work = self.cells[passed].set_continuation(false);
                self.account(work);
            }
            passed = (passed + 1) & (self.cells.len() - 1);
        }
        // The destination is not in this record's strict preceding route;
        // removing this member does not change its outbound obligations.
        self.records -= 1;
        Some(*value)
    }

    fn rebuild(&mut self, cell_count: usize) {
        // Stage every user-code hash and replacement allocation before moving
        // any owner. A hash panic leaves placement, native addresses and capacity.
        let hashes: Vec<_> = self
            .keys()
            .map(|key| self.hash_builder.hash_one(key))
            .collect();
        let replacement = (0..cell_count).map(|_| CertificateCell::new()).collect();
        let counters = vec![0; cell_count];
        let old = std::mem::replace(&mut self.cells, replacement);
        self.overflow = counters;
        self.work.rehashes += 1;
        let mut hashes = hashes.into_iter();
        for cell in old {
            // Drain without normalization: the hash/owner zip preserves exact
            // key identity even when the first pair is deliberately reversed.
            for (key, value) in cell.into_entries().into_iter().flatten() {
                self.place_absent(key, hashes.next().unwrap(), value);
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

    pub fn shrink_to_fit(&mut self) {
        let needed = Self::required_cells(self.records);
        if needed < self.cells.len() {
            self.rebuild(needed);
        }
    }

    pub fn validate(&self) {
        let mut expected = vec![0_usize; self.cells.len()];
        let mut keys = std::collections::BTreeSet::new();
        for (index, cell) in self.cells.iter().enumerate() {
            cell.validate();
            assert_eq!(cell.continuation(), self.overflow[index] != 0);
            for (slot, entry) in cell.entries().into_iter().enumerate() {
                let Some((key, _)) = entry else {
                    continue;
                };
                assert!(keys.insert(key), "duplicate exact key");
                let hash = self.hash_builder.hash_one(key);
                assert_eq!(self.key_slot(key, hash), Some((index, slot)));
                let mut passed = self.home(hash);
                while passed != index {
                    expected[passed] += 1;
                    passed = (passed + 1) & (self.cells.len() - 1);
                }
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

    fn differential<S: BuildHasher + Default, const EMBEDDED: bool, const TWO_FIELDS: bool>() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let mut constructed = 0;
        let mut map = CertificateMap::<Native, S, EMBEDDED, TWO_FIELDS>::with_capacity_and_hasher(
            0,
            S::default(),
        );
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
        let mut random = 0x4d595df4d0f33173_u64;
        for step in 0..8_000_u64 {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let key = (random >> 8) % 257;
            match random & 7 {
                0..=3 => {
                    constructed += 1;
                    let old = map.insert(
                        key,
                        Native {
                            value: step,
                            dropped: dropped.clone(),
                        },
                    );
                    assert_eq!(old.as_ref().map(|v| v.value), expected.insert(key, step));
                    addresses
                        .entry(key)
                        .or_insert_with(|| map.get(&key).unwrap() as *const Native as usize);
                }
                4..=5 => {
                    let old = map.remove(&key);
                    assert_eq!(old.as_ref().map(|v| v.value), expected.remove(&key));
                    addresses.remove(&key);
                }
                _ => assert_eq!(map.get(&key).map(|v| v.value), expected.get(&key).copied()),
            }
            if step % 127 == 0 {
                map.reserve(193);
                map.shrink_to_fit();
                map.validate();
                assert_eq!(map.len(), expected.len());
                for (&key, &value) in &expected {
                    let native = map.get(&key).unwrap();
                    assert_eq!(native.value, value);
                    assert_eq!(native as *const Native as usize, addresses[&key]);
                }
            }
        }
        for &key in expected.keys() {
            assert!(map.remove(&key).is_some());
        }
        map.shrink_to_fit();
        map.validate();
        assert!(map.is_empty());
        drop(map);
        assert_eq!(dropped.load(Ordering::Relaxed), constructed);
    }

    #[test]
    fn differential_nonclone_identity_addresses_and_capacity() {
        assert_eq!(std::mem::size_of::<CertificateCell<Box<Native>>>(), 64);
        differential::<BuildHasherDefault<Mixing>, true, false>();
        differential::<BuildHasherDefault<Mixing>, false, false>();
        differential::<BuildHasherDefault<Collision>, true, false>();
        differential::<BuildHasherDefault<Collision>, false, false>();
    }

    #[derive(Default)]
    struct Identity(u64);
    impl Hasher for Identity {
        fn finish(&self) -> u64 {
            self.0
        }
        fn write_u64(&mut self, value: u64) {
            self.0 = value;
        }
        fn write(&mut self, bytes: &[u8]) {
            self.0 = u64::from_le_bytes(bytes.try_into().unwrap());
        }
    }

    fn positive_cycle<const EMBEDDED: bool, const TWO_FIELDS: bool>() {
        let mut map =
            CertificateMap::<u64, BuildHasherDefault<Identity>, EMBEDDED, TWO_FIELDS>::with_capacity_and_hasher(
                12,
                BuildHasherDefault::default(),
            );
        assert_eq!(map.cells.len(), 4);
        let mut survivors = Vec::new();
        for home in 0..4 {
            let fill = 4 - map.cells[home].len();
            let fillers: Vec<_> = (0..fill)
                .map(|i| ((home as u64) << 23) | i as u64)
                .collect();
            for &key in &fillers {
                assert!(map.insert(key, key + 1).is_none());
            }
            let spill = ((home as u64) << 23) | 7;
            assert!(map.insert(spill, spill + 1).is_none());
            for &key in &fillers {
                assert_eq!(map.remove(&key), Some(key + 1));
            }
            if home == 0 {
                assert!(map.cells[0].is_empty());
                assert!(map.cells[0].continuation());
                assert_eq!(map.get(&spill), Some(&(spill + 1)));
            }
            survivors.push(spill);
            map.validate();
        }
        assert_eq!(map.len(), 4);
        assert!(map.overflow.iter().all(|&count| count > 0));
        assert!(
            map.cells
                .iter()
                .all(|cell| cell.len() == 1 && cell.continuation())
        );
        for home in 0..4 {
            let absent = ((home as u64) << 23) | 99;
            assert_eq!(map.get(&absent), None);
            assert_eq!(map.remove(&absent), None);
            assert_eq!(map.insert(absent, 123), None);
            assert_eq!(map.remove(&absent), Some(123));
        }
        for &key in &survivors {
            assert_eq!(map.get(&key), Some(&(key + 1)));
        }
        map.reserve(193);
        map.shrink_to_fit();
        map.validate();
        for &key in &survivors {
            assert_eq!(map.remove(&key), Some(key + 1));
        }
        map.shrink_to_fit();
        map.validate();
        assert!(map.is_empty());
        assert!(map.overflow.iter().all(|&count| count == 0));
    }

    #[test]
    fn all_positive_continuation_cycle_is_valid_and_misses_terminate() {
        positive_cycle::<true, false>();
        positive_cycle::<false, false>();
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
            let left = self.0.load(Ordering::Relaxed);
            assert_ne!(left, 0, "intentional hash panic");
            if left != usize::MAX {
                self.0.store(left - 1, Ordering::Relaxed);
            }
            for &byte in bytes {
                self.1 = self.1.wrapping_mul(131).wrapping_add(u64::from(byte));
            }
        }
    }

    fn panic_case<const EMBEDDED: bool>() {
        let budget = Arc::new(AtomicUsize::new(usize::MAX));
        let dropped = Arc::new(AtomicUsize::new(0));
        let mut map = CertificateMap::<Native, _, EMBEDDED>::with_capacity_and_hasher(
            30,
            PanicBuilder(budget.clone()),
        );
        for key in 0..9 {
            map.insert(
                key,
                Native {
                    value: key + 1,
                    dropped: dropped.clone(),
                },
            );
        }
        let addresses: Vec<_> = (0..9)
            .map(|key| map.get(&key).unwrap() as *const Native as usize)
            .collect();
        let capacity = map.capacity();
        budget.store(3, Ordering::Relaxed);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| map.reserve(100))).is_err()
        );
        budget.store(3, Ordering::Relaxed);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| map.shrink_to_fit())).is_err()
        );
        budget.store(usize::MAX, Ordering::Relaxed);
        assert_eq!(map.len(), 9);
        assert_eq!(map.capacity(), capacity);
        assert_eq!(dropped.load(Ordering::Relaxed), 0);
        for key in 0..9 {
            let value = map.get(&key).unwrap();
            assert_eq!(value.value, key + 1);
            assert_eq!(value as *const Native as usize, addresses[key as usize]);
        }
        map.validate();
        drop(map);
        assert_eq!(dropped.load(Ordering::Relaxed), 9);
    }

    #[test]
    fn complete_hash_staging_preserves_native_owners_on_panic() {
        panic_case::<true>();
        panic_case::<false>();
    }

    fn same_layout<
        const LEFT_EMBEDDED: bool,
        const LEFT_TWO: bool,
        const RIGHT_EMBEDDED: bool,
        const RIGHT_TWO: bool,
    >() {
        type Builder = BuildHasherDefault<Mixing>;
        let mut embedded =
            CertificateMap::<u64, Builder, LEFT_EMBEDDED, LEFT_TWO>::with_capacity_and_hasher(
                0,
                Builder::default(),
            );
        let mut side =
            CertificateMap::<u64, Builder, RIGHT_EMBEDDED, RIGHT_TWO>::with_capacity_and_hasher(
                0,
                Builder::default(),
            );
        for step in 0..1_000_u64 {
            let key = step.wrapping_mul(73) % 191;
            if step % 5 == 0 {
                assert_eq!(embedded.remove(&key), side.remove(&key));
            } else {
                assert_eq!(embedded.insert(key, step), side.insert(key, step));
            }
            if step % 31 == 0 {
                embedded.reserve(97);
                side.reserve(97);
                embedded.shrink_to_fit();
                side.shrink_to_fit();
            }
            assert_eq!(embedded.len(), side.len());
            assert_eq!(embedded.overflow, side.overflow);
            assert_eq!(embedded.cells.len(), side.cells.len());
            for (left, right) in embedded.cells.iter().zip(&side.cells) {
                assert_eq!(left.words, right.words);
                assert_eq!(left.occupancy(), right.occupancy());
                assert_eq!(
                    left.entries().map(|e| e.map(|(k, v)| (k, **v))),
                    right.entries().map(|e| e.map(|(k, v)| (k, **v)))
                );
            }
        }
        embedded.validate();
        side.validate();
        assert_eq!(
            embedded.moved_survivors_and_swaps(),
            side.moved_survivors_and_swaps()
        );
        assert_eq!(
            embedded.write_work().modeled_descriptor_store_bytes,
            side.write_work().modeled_descriptor_store_bytes
        );
        let left = embedded.write_work();
        let right = side.write_work();
        assert_eq!(
            (
                left.survivor_transfers,
                left.overflow_counter_updates,
                left.allocations,
                left.rehashes
            ),
            (
                right.survivor_transfers,
                right.overflow_counter_updates,
                right.allocations,
                right.rehashes
            )
        );
    }

    #[test]
    fn side_counter_control_preserves_identical_physical_layouts() {
        same_layout::<true, false, false, false>();
    }

    #[test]
    fn two_field_query_preserves_semantics_layout_and_mutation_work() {
        differential::<BuildHasherDefault<Mixing>, true, true>();
        differential::<BuildHasherDefault<Collision>, true, true>();
        positive_cycle::<true, true>();
        same_layout::<true, false, true, true>();
    }
}
