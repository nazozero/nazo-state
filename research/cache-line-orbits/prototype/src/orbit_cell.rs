//! Cache-line representation of the inherited Issue #26 rank family.
//!
//! `Option<T>` must be one word for the cell to occupy 64 bytes. In particular,
//! `T = Box<Record>` and `T = NonZeroU64` meet that condition on this target.
//! The family encodes one home bit per occupied descriptor in its arrangement.
//! The new implementation compiles decoding and finding a legal local move;
//! it does not invent the inherited family or provide a global routing theorem.

#[path = "orbit_tables.rs"]
mod tables;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Work {
    pub survivor_transfers: u8,
    /// Field-width store model, not measured retired stores or DRAM traffic.
    pub modeled_store_bytes: usize,
}

#[repr(C, align(64))]
#[derive(Debug)]
pub struct OrbitCell<T, const PACKED: bool = false> {
    pub(crate) residues: [u64; 4],
    pub(crate) slots: [Option<T>; 4],
}

impl<T, const PACKED: bool> Default for OrbitCell<T, PACKED> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, const PACKED: bool> OrbitCell<T, PACKED> {
    const FLAG: u64 = 1 << 63;

    pub fn new() -> Self {
        Self {
            residues: [0; 4],
            slots: std::array::from_fn(|_| None),
        }
    }

    #[inline]
    pub fn occupancy(&self) -> u8 {
        u8::from(self.slots[0].is_some())
            | (u8::from(self.slots[1].is_some()) << 1)
            | (u8::from(self.slots[2].is_some()) << 2)
            | (u8::from(self.slots[3].is_some()) << 3)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.occupancy().count_ones() as usize
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.occupancy() == 0
    }

    #[inline]
    pub fn residue(&self, slot: usize) -> u64 {
        if PACKED {
            self.residues[slot] & !Self::FLAG
        } else {
            self.residues[slot]
        }
    }

    #[inline]
    fn set_residue(&mut self, slot: usize, residue: u64) {
        let metadata = if PACKED && slot == 0 {
            self.residues[0] & Self::FLAG
        } else {
            0
        };
        self.residues[slot] = residue | metadata;
    }

    /// Independent cell metadata. Only packed cells reserve this high bit.
    /// The caller maintains the routing invariant giving this bit meaning.
    #[inline]
    pub fn continuation(&self) -> bool {
        assert!(PACKED, "full-width cells have no reserved metadata bit");
        self.residues[0] & Self::FLAG != 0
    }

    #[inline]
    pub fn set_continuation(&mut self, value: bool) {
        assert!(PACKED, "full-width cells have no reserved metadata bit");
        self.residues[0] = (self.residues[0] & !Self::FLAG) | (u64::from(value) << 63);
    }

    #[inline]
    pub fn matching_mask(&self, residue: u64) -> u8 {
        let matches = u8::from(self.residue(0) == residue)
            | (u8::from(self.residue(1) == residue) << 1)
            | (u8::from(self.residue(2) == residue) << 2)
            | (u8::from(self.residue(3) == residue) << 3);
        matches & self.occupancy()
    }

    #[inline]
    pub fn get_slot(&self, slot: usize) -> Option<&T> {
        self.slots[slot].as_ref()
    }

    #[inline]
    pub fn get_slot_mut(&mut self, slot: usize) -> Option<&mut T> {
        self.slots[slot].as_mut()
    }

    #[inline]
    fn comparison(a: u64, b: u64) -> usize {
        usize::from(a < b) + 2 * usize::from(a > b)
    }

    #[inline]
    fn signature(&self) -> usize {
        let q = [
            self.residue(0),
            self.residue(1),
            self.residue(2),
            self.residue(3),
        ];
        usize::from(self.occupancy()) * 729
            + Self::comparison(q[0], q[1])
            + 3 * Self::comparison(q[0], q[2])
            + 9 * Self::comparison(q[0], q[3])
            + 27 * Self::comparison(q[1], q[2])
            + 81 * Self::comparison(q[1], q[3])
            + 243 * Self::comparison(q[2], q[3])
    }

    #[inline]
    fn decode(&self) -> u16 {
        let word = tables::DECODER[self.signature()];
        assert_ne!(word, u16::MAX, "cell is outside the certified family");
        word
    }

    /// Returns the home bits indexed by physical slot. Empty-slot bits are zero.
    #[inline]
    pub fn decoded_homes(&self) -> u8 {
        (self.decode() >> 8) as u8
    }

    /// Compact live-pair decoder. Comparisons involving empty slots are omitted.
    /// The 16 occupancy strata use 860 u16 entries in total (1,720 bytes).
    #[inline]
    fn decode_compact(&self) -> u16 {
        let q = [
            self.residue(0),
            self.residue(1),
            self.residue(2),
            self.residue(3),
        ];
        let occupied = self.occupancy();
        // Constant offsets avoid a dependent offset-table load. A full cell
        // shares one common arm; partial occupancy pays the dispatch explicitly.
        let index = if occupied == 15 {
            131 + Self::comparison(q[0], q[1])
                + 3 * Self::comparison(q[0], q[2])
                + 9 * Self::comparison(q[0], q[3])
                + 27 * Self::comparison(q[1], q[2])
                + 81 * Self::comparison(q[1], q[3])
                + 243 * Self::comparison(q[2], q[3])
        } else {
            match occupied {
                0 => 0,
                1 => 1,
                2 => 2,
                3 => 3 + Self::comparison(q[0], q[1]),
                4 => 6,
                5 => 7 + Self::comparison(q[0], q[2]),
                6 => 10 + Self::comparison(q[1], q[2]),
                7 => {
                    13 + Self::comparison(q[0], q[1])
                        + 3 * Self::comparison(q[0], q[2])
                        + 9 * Self::comparison(q[1], q[2])
                }
                8 => 40,
                9 => 41 + Self::comparison(q[0], q[3]),
                10 => 44 + Self::comparison(q[1], q[3]),
                11 => {
                    47 + Self::comparison(q[0], q[1])
                        + 3 * Self::comparison(q[0], q[3])
                        + 9 * Self::comparison(q[1], q[3])
                }
                12 => 74 + Self::comparison(q[2], q[3]),
                13 => {
                    77 + Self::comparison(q[0], q[2])
                        + 3 * Self::comparison(q[0], q[3])
                        + 9 * Self::comparison(q[2], q[3])
                }
                14 => {
                    104 + Self::comparison(q[1], q[2])
                        + 3 * Self::comparison(q[1], q[3])
                        + 9 * Self::comparison(q[2], q[3])
                }
                _ => unreachable!(),
            }
        };
        let word = tables::COMPACT_DECODER[index];
        assert_ne!(word, u16::MAX, "cell is outside the certified family");
        word
    }

    #[inline]
    pub fn decoded_homes_compact(&self) -> u8 {
        (self.decode_compact() >> 8) as u8
    }

    #[inline]
    pub fn find_index_compact(&self, residue: u64, home: u8) -> Option<usize> {
        assert!(home < 2);
        let matches = self.matching_mask(residue);
        if matches == 0 {
            return None;
        }
        let matches = Self::home_matches(matches, self.decoded_homes_compact(), home);
        (matches != 0).then(|| matches.trailing_zeros() as usize)
    }

    #[inline]
    pub fn find_compact(&self, residue: u64, home: u8) -> Option<&T> {
        self.find_index_compact(residue, home)
            .and_then(|slot| self.slots[slot].as_ref())
    }

    #[inline]
    fn distinct_except(&self, others: u8) -> bool {
        let q = [
            self.residue(0),
            self.residue(1),
            self.residue(2),
            self.residue(3),
        ];
        match others {
            0 | 1 | 2 | 4 | 8 => true,
            3 => q[0] != q[1],
            5 => q[0] != q[2],
            6 => q[1] != q[2],
            9 => q[0] != q[3],
            10 => q[1] != q[3],
            12 => q[2] != q[3],
            7 => (q[0] != q[1]) & (q[0] != q[2]) & (q[1] != q[2]),
            11 => (q[0] != q[1]) & (q[0] != q[3]) & (q[1] != q[3]),
            13 => (q[0] != q[2]) & (q[0] != q[3]) & (q[2] != q[3]),
            14 => (q[1] != q[2]) & (q[1] != q[3]) & (q[2] != q[3]),
            _ => unreachable!("the query removes at least one occupied slot"),
        }
    }

    /// Query-local home recovery. Distinct live residues use a 512-byte bit-plane
    /// table whose address depends on occupancy/query slot, not comparison order.
    /// Repeated residues use the compact, fully general decoder above.
    #[inline]
    pub fn find_index_query_local(&self, residue: u64, home: u8) -> Option<usize> {
        assert!(home < 2);
        let matches = self.matching_mask(residue);
        if matches == 0 {
            return None;
        }
        let occupied = self.occupancy();
        if matches.is_power_of_two() && self.distinct_except(occupied & !matches) {
            let slot = matches.trailing_zeros() as usize;
            let plane = tables::QUERY_PLANES[usize::from(occupied) * 4 + slot];
            let q = [
                self.residue(0),
                self.residue(1),
                self.residue(2),
                self.residue(3),
            ];
            let bits = u32::from(q[0] < q[1])
                | (u32::from(q[0] < q[2]) << 1)
                | (u32::from(q[0] < q[3]) << 2)
                | (u32::from(q[1] < q[2]) << 3)
                | (u32::from(q[1] < q[3]) << 4)
                | (u32::from(q[2] < q[3]) << 5);
            (((plane >> bits) & 1) as u8 == home).then_some(slot)
        } else {
            let matches = Self::home_matches(matches, self.decoded_homes_compact(), home);
            (matches != 0).then(|| matches.trailing_zeros() as usize)
        }
    }

    #[inline]
    pub fn find_query_local(&self, residue: u64, home: u8) -> Option<&T> {
        self.find_index_query_local(residue, home)
            .and_then(|slot| self.slots[slot].as_ref())
    }

    /// The exact inherited rank-and-linear-table algorithm, kept as a control.
    /// This uses the same physical cell; layout changes are not hidden in timing.
    pub fn decoded_homes_legacy(&self) -> u8 {
        let mut visible = [-1_i8; 4];
        for (i, rank) in visible.iter_mut().enumerate() {
            if self.slots[i].is_none() {
                continue;
            }
            *rank = 0;
            for j in 0..4 {
                if self.slots[j].is_some()
                    && self.residue(j) < self.residue(i)
                    && !(0..j)
                        .any(|k| self.slots[k].is_some() && self.residue(k) == self.residue(j))
                {
                    *rank += 1;
                }
            }
        }
        let row = tables::FAMILY
            .iter()
            .find(|row| (0..4).all(|i| (if row[i] < 0 { -1 } else { row[i] / 2 }) == visible[i]))
            .expect("cell is outside the certified family");
        row.iter().enumerate().fold(0, |homes, (i, key)| {
            homes | if *key < 0 { 0 } else { ((*key & 1) as u8) << i }
        })
    }

    #[inline]
    fn home_matches(matches: u8, homes: u8, home: u8) -> u8 {
        matches & if home == 0 { !homes } else { homes }
    }

    #[inline]
    pub fn find_index(&self, residue: u64, home: u8) -> Option<usize> {
        assert!(home < 2);
        let matches = self.matching_mask(residue);
        if matches == 0 {
            return None;
        }
        let matches = Self::home_matches(matches, self.decoded_homes(), home);
        (matches != 0).then(|| matches.trailing_zeros() as usize)
    }

    #[inline]
    pub fn find(&self, residue: u64, home: u8) -> Option<&T> {
        self.find_index(residue, home)
            .and_then(|slot| self.slots[slot].as_ref())
    }

    pub fn find_legacy_eager(&self, residue: u64, home: u8) -> Option<&T> {
        assert!(home < 2);
        let homes = self.decoded_homes_legacy();
        let matches = Self::home_matches(self.matching_mask(residue), homes, home);
        if matches == 0 {
            None
        } else {
            self.slots[matches.trailing_zeros() as usize].as_ref()
        }
    }

    pub fn find_legacy_lazy(&self, residue: u64, home: u8) -> Option<&T> {
        assert!(home < 2);
        let matches = self.matching_mask(residue);
        if matches == 0 {
            return None;
        }
        let matches = Self::home_matches(matches, self.decoded_homes_legacy(), home);
        if matches == 0 {
            None
        } else {
            self.slots[matches.trailing_zeros() as usize].as_ref()
        }
    }

    #[inline]
    fn move_descriptor(&mut self, encoded: u16) {
        let source = usize::from(encoded & 3);
        let destination = usize::from((encoded >> 2) & 3);
        debug_assert!(self.slots[destination].is_none());
        debug_assert!(self.slots[source].is_some());
        self.set_residue(destination, self.residue(source));
        self.slots[destination] = self.slots[source].take();
        self.set_residue(source, 0);
    }

    #[inline]
    fn apply_moves(&mut self, plan: u16) -> u8 {
        assert_ne!(plan & 0x8000, 0, "request has no certified plan");
        let count = (plan & 3) as u8;
        if count > 0 {
            self.move_descriptor((plan >> 2) & 15);
        }
        if count > 1 {
            self.move_descriptor((plan >> 6) & 15);
        }
        count
    }

    /// Inserts an absent exact `(residue, home)`. Full and duplicate requests
    /// return the unchanged incoming value. Neither failure mutates the cell.
    #[inline]
    pub fn insert(&mut self, residue: u64, home: u8, value: T) -> Result<Work, T> {
        self.insert_with_decoder::<false>(residue, home, value)
    }

    #[inline]
    pub fn insert_compact(&mut self, residue: u64, home: u8, value: T) -> Result<Work, T> {
        self.insert_with_decoder::<true>(residue, home, value)
    }

    fn insert_with_decoder<const COMPACT: bool>(
        &mut self,
        residue: u64,
        home: u8,
        value: T,
    ) -> Result<Work, T> {
        assert!(home < 2);
        assert!(
            !PACKED || residue < Self::FLAG,
            "packed residues have 63 bits"
        );
        let occupied = self.occupancy();
        if occupied == 15 {
            return Err(value);
        }
        let decoded = if COMPACT {
            self.decode_compact()
        } else {
            self.decode()
        };
        let matches = Self::home_matches(self.matching_mask(residue), (decoded >> 8) as u8, home);
        if matches != 0 {
            return Err(value);
        }
        let mut less = 0;
        let mut equal = false;
        for i in 0..4 {
            less += usize::from(self.slots[i].is_some() && self.residue(i) < residue);
            equal |= self.slots[i].is_some() && self.residue(i) == residue;
        }
        let action = 4 * less + 2 * usize::from(equal) + usize::from(home);
        let plan = tables::PLANS[usize::from(decoded & 255)][action];
        let survivor_transfers = self.apply_moves(plan);
        let slot = usize::from((plan >> 10) & 3);
        debug_assert!(self.slots[slot].is_none());
        self.set_residue(slot, residue);
        self.slots[slot] = Some(value);
        let descriptor_bytes = 8 + std::mem::size_of::<Option<T>>();
        Ok(Work {
            survivor_transfers,
            modeled_store_bytes: descriptor_bytes * (1 + 2 * usize::from(survivor_transfers)),
        })
    }

    /// Removes the exact key, returning the original native T without Clone.
    #[inline]
    pub fn remove(&mut self, residue: u64, home: u8) -> (Option<T>, Work) {
        self.remove_with_decoder::<false>(residue, home)
    }

    #[inline]
    pub fn remove_compact(&mut self, residue: u64, home: u8) -> (Option<T>, Work) {
        self.remove_with_decoder::<true>(residue, home)
    }

    fn remove_with_decoder<const COMPACT: bool>(
        &mut self,
        residue: u64,
        home: u8,
    ) -> (Option<T>, Work) {
        assert!(home < 2);
        let matches = self.matching_mask(residue);
        if matches == 0 {
            return (None, Work::default());
        }
        let decoded = if COMPACT {
            self.decode_compact()
        } else {
            self.decode()
        };
        let matches = Self::home_matches(matches, (decoded >> 8) as u8, home);
        if matches == 0 {
            return (None, Work::default());
        }
        let slot = matches.trailing_zeros() as usize;
        let plan = tables::PLANS[usize::from(decoded & 255)][16 + slot];
        let old = self.slots[slot].take();
        self.set_residue(slot, 0);
        let survivor_transfers = self.apply_moves(plan);
        let descriptor_bytes = 8 + std::mem::size_of::<Option<T>>();
        (
            old,
            Work {
                survivor_transfers,
                modeled_store_bytes: descriptor_bytes * (1 + 2 * usize::from(survivor_transfers)),
            },
        )
    }

    pub fn entries(&self) -> [Option<(u64, u8, &T)>; 4] {
        self.entries_with_decoder::<false>()
    }

    pub fn entries_compact(&self) -> [Option<(u64, u8, &T)>; 4] {
        self.entries_with_decoder::<true>()
    }

    fn entries_with_decoder<const COMPACT: bool>(&self) -> [Option<(u64, u8, &T)>; 4] {
        let homes = if COMPACT {
            self.decoded_homes_compact()
        } else {
            self.decoded_homes()
        };
        std::array::from_fn(|i| {
            self.slots[i]
                .as_ref()
                .map(|value| (self.residue(i), (homes >> i) & 1, value))
        })
    }

    pub fn into_entries(self) -> [Option<(u64, u8, T)>; 4] {
        self.into_entries_with_decoder::<false>()
    }

    pub fn into_entries_compact(self) -> [Option<(u64, u8, T)>; 4] {
        self.into_entries_with_decoder::<true>()
    }

    fn into_entries_with_decoder<const COMPACT: bool>(mut self) -> [Option<(u64, u8, T)>; 4] {
        let homes = if COMPACT {
            self.decoded_homes_compact()
        } else {
            self.decoded_homes()
        };
        std::array::from_fn(|i| {
            let residue = self.residue(i);
            self.slots[i]
                .take()
                .map(|value| (residue, (homes >> i) & 1, value))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::num::NonZeroU64;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn one_line_for_niche_handles() {
        assert_eq!(std::mem::size_of::<OrbitCell<Box<u64>>>(), 64);
        assert_eq!(std::mem::align_of::<OrbitCell<Box<u64>>>(), 64);
        assert_eq!(std::mem::size_of::<OrbitCell<NonZeroU64>>(), 64);
        // Option<u64> has an explicit discriminant: this is not a 64B cell.
        assert!(std::mem::size_of::<OrbitCell<u64>>() > 64);
    }

    fn make_cell(row: &[i8; 4], labels: &[u64]) -> OrbitCell<Box<u64>> {
        let mut cell = OrbitCell::new();
        for (slot, key) in row.iter().copied().enumerate() {
            if key >= 0 {
                cell.residues[slot] = labels[(key / 2) as usize];
                cell.slots[slot] = Some(Box::new(key as u64 + 1));
            }
        }
        cell
    }

    fn snapshot(cell: &OrbitCell<Box<u64>>) -> BTreeMap<(u64, u8), (u64, usize)> {
        cell.entries()
            .into_iter()
            .flatten()
            .map(|(q, home, value)| ((q, home), (**value, &**value as *const u64 as usize)))
            .collect()
    }

    #[test]
    fn inherited_family_all_requests_and_extreme_labels() {
        let alphabets = [
            [0, 1, 2, 3, 4],
            [1, 7, 1024, 1 << 63, u64::MAX],
            [0, 1 << 20, 1 << 40, u64::MAX - 1, u64::MAX],
        ];
        let mut requests = 0;
        for row in &tables::FAMILY {
            for labels in alphabets {
                let cell = make_cell(row, &labels);
                assert_eq!(cell.decoded_homes(), cell.decoded_homes_legacy());
                assert_eq!(cell.decoded_homes(), cell.decoded_homes_compact());
                let expected = snapshot(&cell);
                for residue in labels {
                    for home in 0..2 {
                        let key = (residue, home);
                        assert_eq!(
                            cell.find(residue, home).map(|v| **v),
                            expected.get(&key).map(|x| x.0)
                        );
                        assert_eq!(
                            cell.find_compact(residue, home).map(|v| **v),
                            expected.get(&key).map(|x| x.0)
                        );
                        assert_eq!(
                            cell.find_query_local(residue, home).map(|v| **v),
                            expected.get(&key).map(|x| x.0)
                        );
                        assert_eq!(
                            cell.find_legacy_eager(residue, home).map(|v| **v),
                            expected.get(&key).map(|x| x.0)
                        );
                        assert_eq!(
                            cell.find_legacy_lazy(residue, home).map(|v| **v),
                            expected.get(&key).map(|x| x.0)
                        );
                        let mut inserted = make_cell(row, &labels);
                        let mut wanted = snapshot(&inserted);
                        let incoming = Box::new(999);
                        let incoming_address = &*incoming as *const u64 as usize;
                        let accepted = wanted.len() < 4 && !wanted.contains_key(&key);
                        let result = inserted.insert(residue, home, incoming);
                        if accepted {
                            assert!(result.unwrap().survivor_transfers <= 2);
                            wanted.insert(key, (999, incoming_address));
                        } else {
                            assert_eq!(*result.unwrap_err(), 999);
                        }
                        assert_eq!(snapshot(&inserted), wanted);
                        let mut deleted = make_cell(row, &labels);
                        let mut wanted = snapshot(&deleted);
                        let expected_old = wanted.remove(&key);
                        let (old, work) = deleted.remove(residue, home);
                        assert_eq!(
                            old.as_ref().map(|v| (**v, &**v as *const u64 as usize)),
                            expected_old
                        );
                        assert!(work.survivor_transfers <= 2);
                        assert_eq!(snapshot(&deleted), wanted);
                        requests += 3;
                    }
                }
            }
        }
        assert_eq!(requests, 79 * 3 * 5 * 2 * 3);
    }

    struct NonClone {
        serial: u64,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for NonClone {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn repeated_insert_delete_preserves_pointees_and_lifetimes() {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut made = 0;
        let mut cell: OrbitCell<Box<NonClone>> = OrbitCell::new();
        let mut oracle = BTreeMap::new();
        let mut rng = 0x6f72_6269_7463_656c_u64;
        for step in 0..20_000 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let key = ((rng >> 8) % 7, (rng & 1) as u8);
            if rng & 4 == 0 {
                let value = Box::new(NonClone {
                    serial: step,
                    drops: Arc::clone(&drops),
                });
                let address = &*value as *const NonClone as usize;
                made += 1;
                let accepted = oracle.len() < 4 && !oracle.contains_key(&key);
                let result = if step & 1 == 0 {
                    cell.insert_compact(key.0, key.1, value)
                } else {
                    cell.insert(key.0, key.1, value)
                };
                assert_eq!(result.is_ok(), accepted);
                if accepted {
                    oracle.insert(key, (step, address));
                }
            } else {
                let expected = oracle.remove(&key);
                let (actual, work) = if step & 1 == 0 {
                    cell.remove_compact(key.0, key.1)
                } else {
                    cell.remove(key.0, key.1)
                };
                assert!(work.survivor_transfers <= 2);
                assert_eq!(
                    actual
                        .as_ref()
                        .map(|v| (v.serial, &**v as *const NonClone as usize)),
                    expected
                );
            }
            for (key, (serial, address)) in &oracle {
                let value = cell.find(key.0, key.1).unwrap();
                assert_eq!(value.serial, *serial);
                assert_eq!(&**value as *const NonClone as usize, *address);
            }
            assert_eq!(cell.len(), oracle.len());
        }
        drop(cell);
        assert_eq!(drops.load(Ordering::Relaxed), made);
    }

    #[test]
    fn packed_flag_is_independent_and_survives_every_local_move() {
        let labels = [0, 1, 9, (1_u64 << 63) - 1];
        for row in &tables::FAMILY {
            for flag in [false, true] {
                for residue in labels {
                    for home in 0..2 {
                        let control = make_cell(row, &labels);
                        let expected = snapshot(&control);
                        let mut cell: OrbitCell<Box<u64>, true> = OrbitCell {
                            residues: control.residues,
                            slots: control.slots,
                        };
                        cell.set_continuation(flag);
                        assert_eq!(cell.continuation(), flag);
                        assert_eq!(cell.decoded_homes(), cell.decoded_homes_legacy());
                        assert_eq!(cell.decoded_homes(), cell.decoded_homes_compact());
                        assert_eq!(
                            cell.find(residue, home).map(|v| **v),
                            expected.get(&(residue, home)).map(|x| x.0)
                        );
                        let (removed, _) = cell.remove(residue, home);
                        assert_eq!(cell.continuation(), flag);
                        if let Some(value) = removed {
                            assert!(cell.insert(residue, home, value).is_ok());
                        } else {
                            let _ = cell.insert(residue, home, Box::new(999));
                        }
                        assert_eq!(cell.continuation(), flag);
                        assert_eq!(cell.decoded_homes(), cell.decoded_homes_legacy());
                        assert!(cell.residues[1..].iter().all(|q| *q < 1_u64 << 63));
                        assert!(cell.find(1_u64 << 63, home).is_none());
                        assert!(cell.find_compact(1_u64 << 63, home).is_none());
                        assert!(cell.find_query_local(1_u64 << 63, home).is_none());
                    }
                }
            }
        }
        assert_eq!(std::mem::size_of::<OrbitCell<Box<u64>, true>>(), 64);
    }

    #[test]
    fn read_candidates_ignore_empty_residue_bytes() {
        for row in &tables::FAMILY {
            for labels in [[0, 1, 2, 3], [0, 17, 1_u64 << 63, u64::MAX]] {
                let cell = make_cell(row, &labels);
                let expected = snapshot(&cell);
                let homes = cell.decoded_homes();
                for garbage in [[0; 4], [u64::MAX; 4], [1, 0xdead_beef, 0, u64::MAX - 1]] {
                    let mut candidate = make_cell(row, &labels);
                    for (slot, value) in garbage.into_iter().enumerate() {
                        if candidate.slots[slot].is_none() {
                            candidate.residues[slot] = value;
                        }
                    }
                    assert_eq!(candidate.decoded_homes_compact(), homes);
                    for residue in labels.into_iter().chain([999, u64::MAX - 7]) {
                        for home in 0..2 {
                            let wanted = expected.get(&(residue, home)).map(|value| value.0);
                            assert_eq!(
                                candidate.find_compact(residue, home).map(|value| **value),
                                wanted
                            );
                            assert_eq!(
                                candidate
                                    .find_query_local(residue, home)
                                    .map(|value| **value),
                                wanted
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn compact_mutation_and_owned_iteration_cover_every_family_row() {
        let mut requests = 0;
        for row in &tables::FAMILY {
            for labels in [
                [0, 1, 2, 3, 4],
                [0, 17, 1_u64 << 32, (1_u64 << 63) - 1, u64::MAX],
            ] {
                for residue in labels {
                    for home in 0..2 {
                        let key = (residue, home);
                        let mut inserted = make_cell(row, &labels);
                        let mut wanted = snapshot(&inserted);
                        let incoming = Box::new(999);
                        let address = &*incoming as *const u64 as usize;
                        let accepted = wanted.len() < 4 && !wanted.contains_key(&key);
                        let result = inserted.insert_compact(residue, home, incoming);
                        if accepted {
                            assert!(result.unwrap().survivor_transfers <= 2);
                            wanted.insert(key, (999, address));
                        } else {
                            assert_eq!(*result.unwrap_err(), 999);
                        }
                        assert_eq!(snapshot(&inserted), wanted);
                        let borrowed: BTreeMap<_, _> = inserted
                            .entries_compact()
                            .into_iter()
                            .flatten()
                            .map(|(q, h, value)| {
                                ((q, h), (**value, &**value as *const u64 as usize))
                            })
                            .collect();
                        assert_eq!(borrowed, wanted);
                        let consumed: BTreeMap<_, _> = inserted
                            .into_entries_compact()
                            .into_iter()
                            .flatten()
                            .map(|(q, h, value)| ((q, h), (*value, &*value as *const u64 as usize)))
                            .collect();
                        assert_eq!(consumed, wanted);
                        let mut removed = make_cell(row, &labels);
                        let mut wanted = snapshot(&removed);
                        let expected = wanted.remove(&key);
                        let (old, work) = removed.remove_compact(residue, home);
                        assert_eq!(
                            old.as_ref()
                                .map(|value| (**value, &**value as *const u64 as usize)),
                            expected
                        );
                        assert!(work.survivor_transfers <= 2);
                        assert_eq!(snapshot(&removed), wanted);
                        requests += 2;
                    }
                }
            }
        }
        assert_eq!(requests, 79 * 2 * 5 * 2 * 2);
    }
}
