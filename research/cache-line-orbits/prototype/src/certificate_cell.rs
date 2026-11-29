//! One necessary region certificate encoded by descriptor order/position.
//! Pair-order implicit bits are prior art. See REGION_CERTIFICATES.md for the
//! exact variable-occupancy family, physical costs, and originality boundary.
#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Literal descriptor transfers: one per vacancy move; three per swap,
    /// including the conceptual temporary. Not a count of distinct identities.
    pub survivor_transfers: u8,
    /// Distinct surviving descriptor identities that change slot in this action.
    pub moved_survivors: u8,
    pub swaps: u8,
    /// Cell field-width writes only; neither retired stores nor writeback bytes.
    pub modeled_store_bytes: usize,
}

#[repr(C, align(64))]
#[derive(Debug)]
pub struct CertificateCell<T> {
    pub(crate) words: [u64; 4],
    pub(crate) slots: [Option<T>; 4],
}

impl<T> Default for CertificateCell<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> CertificateCell<T> {
    pub fn new() -> Self {
        Self {
            words: [0; 4],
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

    /// A certificate is meaningful even when the cell has no live descriptor.
    #[inline]
    pub fn continuation(&self) -> bool {
        match self.occupancy() {
            0 => self.words[0] != 0,
            1 => false,
            2 => true,
            3 | 7 | 15 => self.words[0] < self.words[1],
            _ => unreachable!("cell does not have an admitted occupancy"),
        }
    }

    /// Equivalent on every admitted state, using only the first two owners.
    /// Inactive words may contain arbitrary data except the empty certificate.
    #[inline]
    pub fn continuation_two_fields(&self) -> bool {
        let p0 = self.slots[0].is_some();
        let p1 = self.slots[1].is_some();
        let w0 = self.words[0];
        let w1 = self.words[1];
        (p0 & p1 & (w0 < w1)) | (!p0 & (p1 | (w0 != 0)))
    }

    #[inline]
    pub fn matching_mask(&self, word: u64) -> u8 {
        let matches = u8::from(self.words[0] == word)
            | (u8::from(self.words[1] == word) << 1)
            | (u8::from(self.words[2] == word) << 2)
            | (u8::from(self.words[3] == word) << 3);
        matches & self.occupancy()
    }

    #[inline]
    pub fn find_index(&self, word: u64) -> Option<usize> {
        let matches = self.matching_mask(word);
        (matches != 0).then(|| matches.trailing_zeros() as usize)
    }

    #[inline]
    pub fn find(&self, word: u64) -> Option<&T> {
        self.find_index(word)
            .and_then(|slot| self.slots[slot].as_ref())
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
    fn owner_width() -> usize {
        std::mem::size_of::<Option<T>>()
    }

    #[inline]
    fn move_into_vacancy(&mut self, source: usize, destination: usize, work: &mut Work) {
        debug_assert_ne!(source, destination);
        debug_assert!(self.slots[source].is_some());
        debug_assert!(self.slots[destination].is_none());
        self.words[destination] = self.words[source];
        self.slots[destination] = self.slots[source].take();
        // The inactive word is not read for identity/certificate in a nonempty
        // cell, so clearing it would add an unnecessary store.
        work.survivor_transfers += 1;
        work.moved_survivors += 1;
        work.modeled_store_bytes += 8 + 2 * Self::owner_width();
    }

    /// Changes only the regional certificate. All exact key/owner pairs survive.
    pub fn set_continuation(&mut self, flag: bool) -> Work {
        let occupied = self.occupancy();
        if self.continuation() == flag {
            return Work::default();
        }
        let mut work = Work::default();
        match occupied {
            0 => {
                self.words[0] = u64::from(flag);
                work.modeled_store_bytes = 8;
            }
            1 | 2 => {
                self.move_into_vacancy(
                    occupied.trailing_zeros() as usize,
                    usize::from(flag),
                    &mut work,
                );
            }
            3 | 7 | 15 => {
                self.words.swap(0, 1);
                self.slots.swap(0, 1);
                work.survivor_transfers = 3;
                work.moved_survivors = 2;
                work.swaps = 1;
                work.modeled_store_bytes = 2 * (8 + Self::owner_width());
            }
            _ => unreachable!("cell does not have an admitted occupancy"),
        }
        work
    }

    /// Inserts an absent full-width word while preserving the old certificate.
    /// Duplicate/full requests return the unchanged caller-owned value.
    pub fn insert(&mut self, word: u64, value: T) -> Result<Work, T> {
        let occupied = self.occupancy();
        let count = occupied.count_ones() as usize;
        if count == 4 || self.find_index(word).is_some() {
            return Err(value);
        }
        let flag = self.continuation();
        let mut work = Work::default();
        let destination = match count {
            0 => usize::from(flag),
            1 => {
                let source = occupied.trailing_zeros() as usize;
                let destination = usize::from((word < self.words[source]) ^ flag);
                let retained = 1 - destination;
                if source != retained {
                    self.move_into_vacancy(source, retained, &mut work);
                }
                destination
            }
            2 | 3 => count,
            _ => unreachable!(),
        };
        debug_assert!(self.slots[destination].is_none());
        self.words[destination] = word;
        self.slots[destination] = Some(value);
        work.modeled_store_bytes += 8 + Self::owner_width();
        Ok(work)
    }

    /// Returns the original native owner. At most two surviving descriptors
    /// transfer directly into vacancies; the regional certificate is preserved.
    pub fn remove(&mut self, word: u64) -> (Option<T>, Work) {
        let Some(slot) = self.find_index(word) else {
            return (None, Work::default());
        };
        let count = self.len();
        let flag = self.continuation();
        let old = self.slots[slot].take();
        let mut work = Work {
            modeled_store_bytes: Self::owner_width(),
            ..Work::default()
        };
        match count {
            1 => {
                // Empty cells may still have outbound obligations: keep flag.
                self.words[0] = u64::from(flag);
                work.modeled_store_bytes += 8;
            }
            2 => {
                let source = slot ^ 1;
                let destination = usize::from(flag);
                if source != destination {
                    self.move_into_vacancy(source, destination, &mut work);
                }
            }
            3 | 4 => {
                let last = count - 1;
                if slot != last {
                    if slot >= 2 {
                        self.move_into_vacancy(last, slot, &mut work);
                    } else {
                        let correct_order = if slot == 0 {
                            self.words[last] < self.words[1]
                        } else {
                            self.words[0] < self.words[last]
                        };
                        if correct_order == flag {
                            self.move_into_vacancy(last, slot, &mut work);
                        } else {
                            // Fuse prefix repair with the hole path. Moving the
                            // tail first and then swapping would need a temporary.
                            let other = slot ^ 1;
                            self.move_into_vacancy(other, slot, &mut work);
                            self.move_into_vacancy(last, other, &mut work);
                        }
                    }
                }
            }
            _ => unreachable!(),
        }
        (old, work)
    }

    /// Preserves physical slot order, including None positions.
    pub fn entries(&self) -> [Option<(u64, &T)>; 4] {
        std::array::from_fn(|slot| {
            self.slots[slot]
                .as_ref()
                .map(|owner| (self.words[slot], owner))
        })
    }

    /// Consumes the cell without normalizing or reordering its descriptors.
    pub fn into_entries(mut self) -> [Option<(u64, T)>; 4] {
        std::array::from_fn(|slot| {
            self.slots[slot]
                .take()
                .map(|owner| (self.words[slot], owner))
        })
    }

    pub fn validate(&self) {
        let occupied = self.occupancy();
        assert!(matches!(occupied, 0 | 1 | 2 | 3 | 7 | 15));
        if occupied == 0 {
            assert!(
                self.words[0] <= 1,
                "empty certificate word is not canonical"
            );
        }
        for left in 0..4 {
            if self.slots[left].is_some() {
                for right in left + 1..4 {
                    if self.slots[right].is_some() {
                        assert_ne!(self.words[left], self.words[right], "duplicate full word");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn layouts() -> Vec<([Option<usize>; 4], bool)> {
        let mut out = Vec::new();
        for a in 0..6 {
            for b in 0..6 {
                for c in 0..6 {
                    for d in 0..6 {
                        let cells = [a, b, c, d].map(|key| (key < 5).then_some(key));
                        let mask = cells
                            .iter()
                            .enumerate()
                            .fold(0_u8, |m, (i, x)| m | (u8::from(x.is_some()) << i));
                        if !matches!(mask, 0 | 1 | 2 | 3 | 7 | 15) {
                            continue;
                        }
                        let live: Vec<_> = cells.iter().flatten().copied().collect();
                        if live
                            .iter()
                            .enumerate()
                            .any(|(i, key)| live[..i].contains(key))
                        {
                            continue;
                        }
                        if mask == 0 {
                            out.push((cells, false));
                            out.push((cells, true));
                        } else {
                            let flag = match mask {
                                1 => false,
                                2 => true,
                                _ => cells[0] < cells[1],
                            };
                            out.push((cells, flag));
                        }
                    }
                }
            }
        }
        assert_eq!(out.len(), 212);
        out
    }

    fn make(layout: [Option<usize>; 4], flag: bool, labels: [u64; 5]) -> CertificateCell<Box<u64>> {
        let mut cell = CertificateCell::new();
        cell.words = [u64::MAX, 0xdead_beef, 91, 0];
        for (slot, key) in layout.into_iter().enumerate() {
            if let Some(key) = key {
                cell.words[slot] = labels[key];
                cell.slots[slot] = Some(Box::new(key as u64 + 1));
            }
        }
        if cell.is_empty() {
            cell.words[0] = u64::from(flag);
        }
        cell.validate();
        assert_certificate(&cell, flag);
        cell
    }

    fn assert_certificate<T>(cell: &CertificateCell<T>, expected: bool) {
        assert_eq!(cell.continuation(), expected);
        assert_eq!(cell.continuation_two_fields(), expected);
    }

    fn snapshot(cell: &CertificateCell<Box<u64>>) -> BTreeMap<u64, (u64, usize)> {
        cell.entries()
            .into_iter()
            .flatten()
            .map(|(key, owner)| (key, (**owner, &**owner as *const u64 as usize)))
            .collect()
    }

    #[test]
    fn all_physical_states_requests_flags_extremes_and_empty_certificates() {
        let mut requests = 0;
        for (layout, flag) in layouts() {
            for labels in [[0, 1, 2, 3, 4], [0, 17, 1 << 40, (1 << 63) - 1, u64::MAX]] {
                for wanted_flag in [false, true] {
                    let mut cell = make(layout, flag, labels);
                    let before = snapshot(&cell);
                    let work = cell.set_continuation(wanted_flag);
                    assert!(work.survivor_transfers <= 3);
                    assert!(work.moved_survivors <= 2);
                    assert!(work.modeled_store_bytes <= 32);
                    assert_certificate(&cell, wanted_flag);
                    assert_eq!(snapshot(&cell), before);
                    cell.validate();
                    requests += 1;
                }
                for key in labels.into_iter().chain([999]) {
                    let cell = make(layout, flag, labels);
                    let expected = snapshot(&cell);
                    assert_eq!(cell.find(key).map(|v| **v), expected.get(&key).map(|x| x.0));
                    assert_certificate(&cell, flag);
                    let mut cell = make(layout, flag, labels);
                    let mut expected = snapshot(&cell);
                    let incoming = Box::new(1234);
                    let address = &*incoming as *const u64 as usize;
                    let accepted = expected.len() < 4 && !expected.contains_key(&key);
                    let result = cell.insert(key, incoming);
                    assert_eq!(result.is_ok(), accepted);
                    if accepted {
                        let work = result.unwrap();
                        assert!(work.survivor_transfers <= 1);
                        assert_eq!(work.swaps, 0);
                        assert!(work.modeled_store_bytes <= 40);
                        expected.insert(key, (1234, address));
                    } else {
                        assert_eq!(*result.unwrap_err(), 1234);
                    }
                    cell.validate();
                    assert_certificate(&cell, flag);
                    assert_eq!(snapshot(&cell), expected);
                    let mut cell = make(layout, flag, labels);
                    let mut expected = snapshot(&cell);
                    let wanted = expected.remove(&key);
                    let (old, work) = cell.remove(key);
                    assert_eq!(
                        old.as_ref().map(|v| (**v, &**v as *const u64 as usize)),
                        wanted
                    );
                    assert!(work.survivor_transfers <= 2);
                    assert_eq!(work.swaps, 0);
                    assert!(work.modeled_store_bytes <= 56);
                    cell.validate();
                    assert_certificate(&cell, flag);
                    assert_eq!(snapshot(&cell), expected);
                    let positions: Vec<_> = cell
                        .entries()
                        .into_iter()
                        .enumerate()
                        .filter_map(|(i, e)| e.map(|(k, _)| (i, k)))
                        .collect();
                    let drained = cell.into_entries();
                    let actual: Vec<_> = drained
                        .iter()
                        .enumerate()
                        .filter_map(|(i, e)| e.as_ref().map(|(k, _)| (i, *k)))
                        .collect();
                    assert_eq!(positions, actual);
                    requests += 3;
                }
            }
        }
        assert_eq!(requests, 212 * 2 * (2 + 6 * 3));
    }

    #[test]
    fn two_field_reader_matches_with_arbitrary_inactive_word_relations() {
        let garbage = [0, 1, 2, 17, (1 << 63) - 1, u64::MAX];
        let mut checked = 0;
        for (layout, flag) in layouts() {
            for labels in [[0, 1, 2, 3, 4], [0, 17, 1 << 40, (1 << 63) - 1, u64::MAX]] {
                let mut cell = make(layout, flag, labels);
                for d0 in garbage {
                    for d1 in garbage {
                        let words = [d0, d1, !d0, !d1];
                        for (slot, word) in words.into_iter().enumerate() {
                            if cell.slots[slot].is_none() {
                                cell.words[slot] = word;
                            }
                        }
                        if cell.is_empty() {
                            cell.words[0] = u64::from(flag);
                        }
                        cell.validate();
                        assert_certificate(&cell, flag);
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 212 * 2 * 36);
    }

    struct Native {
        serial: u64,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for Native {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn native_non_clone_addresses_and_destructors_survive_long_histories() {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut created = 0;
        let mut cell = CertificateCell::new();
        let mut expected = BTreeMap::new();
        let mut flag = false;
        let mut rng = 0xd3c0_6464_2024_1100_u64;
        for step in 0..20_000 {
            assert_certificate(&cell, flag);
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let key = rng % 11;
            match (rng >> 9) % 3 {
                0 => {
                    flag = rng & 1 != 0;
                    cell.set_continuation(flag);
                }
                1 => {
                    let incoming = Box::new(Native {
                        serial: step,
                        drops: Arc::clone(&drops),
                    });
                    let address = &*incoming as *const Native as usize;
                    created += 1;
                    let accepted = expected.len() < 4 && !expected.contains_key(&key);
                    let result = cell.insert(key, incoming);
                    assert_eq!(result.is_ok(), accepted);
                    if accepted {
                        expected.insert(key, (step, address));
                    }
                }
                _ => {
                    let wanted = expected.remove(&key);
                    let (old, _) = cell.remove(key);
                    assert_eq!(
                        old.as_ref()
                            .map(|value| (value.serial, &**value as *const Native as usize)),
                        wanted
                    );
                }
            }
            cell.validate();
            assert_certificate(&cell, flag);
            assert_eq!(cell.len(), expected.len());
            for (key, &(serial, address)) in &expected {
                let value = cell.find(*key).unwrap();
                assert_eq!(value.serial, serial);
                assert_eq!(&**value as *const Native as usize, address);
            }
        }
        drop(cell);
        assert_eq!(drops.load(Ordering::Relaxed), created);
    }

    #[test]
    fn niche_owners_fit_one_line_and_swap_cost_is_not_two_transfers() {
        assert_eq!(std::mem::size_of::<CertificateCell<Box<Native>>>(), 64);
        assert_eq!(std::mem::align_of::<CertificateCell<Box<Native>>>(), 64);
        assert!(std::mem::size_of::<CertificateCell<u64>>() > 64);
        let mut cell = CertificateCell::new();
        assert_certificate(&cell, false);
        cell.insert(0, Box::new(4)).unwrap();
        assert_certificate(&cell, false);
        cell.insert(u64::MAX, Box::new(5)).unwrap();
        assert_certificate(&cell, false);
        let work = cell.set_continuation(true);
        assert_certificate(&cell, true);
        assert_eq!(work.moved_survivors, 2);
        assert_eq!(work.survivor_transfers, 3);
        assert_eq!(work.swaps, 1);
        assert_eq!(work.modeled_store_bytes, 32);
        cell.remove(0);
        assert_certificate(&cell, true);
        cell.remove(u64::MAX);
        assert_eq!(cell.occupancy(), 0);
        assert_eq!(cell.words[0], 1);
        assert_certificate(&cell, true);
    }
}
