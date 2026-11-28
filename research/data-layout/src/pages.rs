use crate::mix;
use hashbrown::HashTable;

#[derive(Default, Clone)]
#[repr(C, align(64))]
pub struct PackedPage {
    values: [u64; 4],
    residues: [[u8; 7]; 4],
    occupied: u8,
    borrowed: u8,
    padding: [u8; 2],
}

const _: () = assert!(size_of::<PackedPage>() == 64);

impl PackedPage {
    #[inline]
    fn residue(&self, lane: usize) -> u64 {
        let r = self.residues[lane];
        u64::from_le_bytes([r[0], r[1], r[2], r[3], r[4], r[5], r[6], 0])
    }

    #[inline]
    fn find(&self, residue: u64, borrowed: bool) -> Option<usize> {
        let mut mask = self.occupied
            & if borrowed {
                self.borrowed
            } else {
                !self.borrowed
            };
        while mask != 0 {
            let lane = mask.trailing_zeros() as usize;
            if self.residue(lane) == residue {
                return Some(lane);
            }
            mask &= mask - 1;
        }
        None
    }

    #[inline]
    fn vacant(&self) -> Option<usize> {
        let free = !self.occupied & 15;
        (free != 0).then(|| free.trailing_zeros() as usize)
    }

    #[inline]
    fn put(&mut self, lane: usize, residue: u64, value: u64, borrowed: bool) {
        debug_assert_eq!(residue >> 56, 0);
        self.residues[lane].copy_from_slice(&residue.to_le_bytes()[..7]);
        self.values[lane] = value;
        self.occupied |= 1 << lane;
        if borrowed {
            self.borrowed |= 1 << lane;
        } else {
            self.borrowed &= !(1 << lane);
        }
    }
}

/// Storage variants are public only so experimental map aliases remain usable.
/// This trait exists to compile the same map policy against two exact layouts.
#[doc(hidden)]
pub trait PageStorage: Default + Clone {
    fn residue(&self, lane: usize) -> u64;
    fn find(&self, residue: u64, borrowed: bool) -> Option<usize>;
    fn vacant(&self) -> Option<usize>;
    fn put(&mut self, lane: usize, residue: u64, value: u64, borrowed: bool);
    fn value(&self, lane: usize) -> &u64;
    fn value_mut(&mut self, lane: usize) -> &mut u64;
    fn clear(&mut self, lane: usize);
    fn is_occupied(&self, lane: usize) -> bool;
    fn is_borrowed(&self, lane: usize) -> bool;
}

impl PageStorage for PackedPage {
    #[inline]
    fn residue(&self, lane: usize) -> u64 {
        self.residue(lane)
    }
    #[inline]
    fn find(&self, q: u64, borrowed: bool) -> Option<usize> {
        self.find(q, borrowed)
    }
    #[inline]
    fn vacant(&self) -> Option<usize> {
        self.vacant()
    }
    #[inline]
    fn put(&mut self, lane: usize, q: u64, value: u64, borrowed: bool) {
        self.put(lane, q, value, borrowed);
    }
    #[inline]
    fn value(&self, lane: usize) -> &u64 {
        &self.values[lane]
    }
    #[inline]
    fn value_mut(&mut self, lane: usize) -> &mut u64 {
        &mut self.values[lane]
    }
    #[inline]
    fn clear(&mut self, lane: usize) {
        self.occupied &= !(1 << lane);
        self.borrowed &= !(1 << lane);
    }
    #[inline]
    fn is_occupied(&self, lane: usize) -> bool {
        self.occupied & (1 << lane) != 0
    }
    #[inline]
    fn is_borrowed(&self, lane: usize) -> bool {
        self.borrowed & (1 << lane) != 0
    }
}

/// Address bits pay for two state bits inside each full-word certificate.
/// q<<2 | 2 | owner is nonzero for every occupied key including q=0.
#[derive(Default, Clone)]
#[repr(C, align(64))]
pub struct WordPage {
    codes: [u64; 4],
    values: [u64; 4],
}
const _: () = assert!(size_of::<WordPage>() == 64);

impl PageStorage for WordPage {
    #[inline]
    fn residue(&self, lane: usize) -> u64 {
        self.codes[lane] >> 2
    }
    #[inline]
    fn find(&self, q: u64, borrowed: bool) -> Option<usize> {
        let code = (q << 2) | 2 | u64::from(borrowed);
        self.codes.iter().position(|&c| c == code)
    }
    #[inline]
    fn vacant(&self) -> Option<usize> {
        self.codes.iter().position(|&c| c == 0)
    }
    #[inline]
    fn put(&mut self, lane: usize, q: u64, value: u64, borrowed: bool) {
        debug_assert_eq!(q >> 62, 0);
        self.codes[lane] = (q << 2) | 2 | u64::from(borrowed);
        self.values[lane] = value;
    }
    #[inline]
    fn value(&self, lane: usize) -> &u64 {
        &self.values[lane]
    }
    #[inline]
    fn value_mut(&mut self, lane: usize) -> &mut u64 {
        &mut self.values[lane]
    }
    #[inline]
    fn clear(&mut self, lane: usize) {
        self.codes[lane] = 0;
    }
    #[inline]
    fn is_occupied(&self, lane: usize) -> bool {
        self.codes[lane] != 0
    }
    #[inline]
    fn is_borrowed(&self, lane: usize) -> bool {
        self.codes[lane] & 1 != 0
    }
}

pub type PageMap = LayoutMap<PackedPage>;
pub type WordPageMap = LayoutMap<WordPage>;

/// Exact specialized integer dictionary; no locks, TTL, transactions or durability.
/// Quotienting, fixed bucket pairing and overflow tables are known mechanisms.
pub struct LayoutMap<P: PageStorage> {
    pages: Box<[P]>,
    overflow: HashTable<(u64, u64)>,
    len: usize,
    bits: u32,
    paired: bool,
}

impl<P: PageStorage> LayoutMap<P> {
    pub fn with_capacity(capacity: usize, paired: bool) -> Self {
        // Target at most 3/4 primary occupancy. 2^8 pages make residues <=56b.
        let count = capacity
            .div_ceil(3)
            .max(256)
            .checked_next_power_of_two()
            .expect("page count overflow");
        Self {
            pages: vec![P::default(); count].into_boxed_slice(),
            overflow: HashTable::new(),
            len: 0,
            bits: count.trailing_zeros(),
            paired,
        }
    }

    #[inline]
    fn home(&self, mapped: u64) -> usize {
        mapped as usize & (self.pages.len() - 1)
    }

    #[inline]
    fn location(&self, home: usize, residue: u64) -> Option<(usize, usize)> {
        if let Some(lane) = self.pages[home].find(residue, false) {
            return Some((home, lane));
        }
        if self.paired {
            return self.pages[home ^ 1]
                .find(residue, true)
                .map(|lane| (home ^ 1, lane));
        }
        None
    }

    #[inline]
    pub fn get(&self, key: &u64) -> Option<&u64> {
        let mapped = mix(*key);
        let home = self.home(mapped);
        if let Some((page, lane)) = self.location(home, mapped >> self.bits) {
            return Some(self.pages[page].value(lane));
        }
        self.overflow.find(mapped, |e| e.0 == mapped).map(|e| &e.1)
    }

    #[inline]
    pub fn insert(&mut self, key: u64, value: u64) -> Option<u64> {
        let mapped = mix(key);
        let home = self.home(mapped);
        if let Some((page, lane)) = self.location(home, mapped >> self.bits) {
            return Some(std::mem::replace(self.pages[page].value_mut(lane), value));
        }
        // An overflow key may outlive primary deletions. Check it before taking
        // a newly vacant lane or a second copy would shadow its old value.
        if let Some(entry) = self.overflow.find_mut(mapped, |e| e.0 == mapped) {
            return Some(std::mem::replace(&mut entry.1, value));
        }
        if self.len == self.pages.len() * 3 {
            self.grow();
        }
        self.place_unique(mapped, value);
        self.len += 1;
        None
    }

    fn place_unique(&mut self, mapped: u64, value: u64) {
        let home = self.home(mapped);
        let residue = mapped >> self.bits;
        if let Some(lane) = self.pages[home].vacant() {
            self.pages[home].put(lane, residue, value, false);
        } else if self.paired && self.pages[home ^ 1].vacant().is_some() {
            let lane = self.pages[home ^ 1].vacant().unwrap();
            self.pages[home ^ 1].put(lane, residue, value, true);
        } else {
            self.overflow
                .insert_unique(mapped, (mapped, value), |e| e.0);
        }
    }

    #[inline]
    pub fn remove(&mut self, key: &u64) -> Option<u64> {
        let mapped = mix(*key);
        let home = self.home(mapped);
        if let Some((page, lane)) = self.location(home, mapped >> self.bits) {
            let page = &mut self.pages[page];
            let value = *page.value(lane);
            page.clear(lane);
            self.len -= 1;
            return Some(value);
        }
        let entry = self.overflow.find_entry(mapped, |e| e.0 == mapped).ok()?;
        let value = entry.remove().0.1;
        self.len -= 1;
        Some(value)
    }

    fn grow(&mut self) {
        let count = self.pages.len().checked_mul(2).expect("capacity overflow");
        let pages = std::mem::replace(
            &mut self.pages,
            vec![P::default(); count].into_boxed_slice(),
        );
        let overflow = std::mem::replace(&mut self.overflow, HashTable::new());
        let old_bits = self.bits;
        self.bits += 1;
        for (physical, page) in pages.iter().enumerate() {
            for lane in 0..4 {
                if page.is_occupied(lane) {
                    let logical = physical ^ usize::from(page.is_borrowed(lane));
                    let mapped = (page.residue(lane) << old_bits) | logical as u64;
                    self.place_unique(mapped, *page.value(lane));
                }
            }
        }
        for (mapped, value) in overflow {
            self.place_unique(mapped, value);
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn overflow_len(&self) -> usize {
        self.overflow.len()
    }

    pub fn borrowed_len(&self) -> usize {
        self.pages
            .iter()
            .map(|p| (0..4).filter(|&i| p.is_borrowed(i)).count())
            .sum()
    }

    pub fn primary_slots(&self) -> usize {
        self.pages.len() * 4
    }

    /// Requested table storage including object headers and actual capacities.
    /// Excludes allocator metadata and transient resize peak; not an RSS metric.
    pub fn reserved_bytes(&self) -> usize {
        size_of::<Self>() + size_of_val(&*self.pages) + self.overflow.allocation_size()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unmix;
    use std::collections::BTreeMap;

    #[test]
    fn actual_page_layout_is_one_aligned_line() {
        assert_eq!(size_of::<PackedPage>(), 64);
        assert_eq!(align_of::<PackedPage>(), 64);
        assert_eq!(size_of::<WordPage>(), 64);
        assert_eq!(align_of::<WordPage>(), 64);
    }

    #[test]
    fn certificate_extremes_and_reuse_keep_occupancy_and_owner() {
        fn check<P: PageStorage>() {
            let mut page = P::default();
            assert_eq!(page.find(0, false), None);
            assert_eq!(page.find(0, true), None);
            for (lane, (q, owner)) in [
                (0, false),
                (0, true),
                ((1 << 56) - 1, false),
                ((1 << 56) - 1, true),
            ]
            .into_iter()
            .enumerate()
            {
                page.put(lane, q, lane as u64, owner);
                assert_eq!(page.find(q, owner), Some(lane));
                assert_eq!(page.residue(lane), q);
                assert_eq!(page.is_borrowed(lane), owner);
                assert!(page.is_occupied(lane));
            }
            page.clear(0);
            page.clear(1);
            assert_eq!(page.find(0, false), None);
            assert_eq!(page.find(0, true), None);
            page.put(0, 0, 99, true);
            assert_eq!(page.find(0, false), None);
            assert_eq!(page.find(0, true), Some(0));
            assert_eq!(*page.value(0), 99);
        }
        check::<PackedPage>();
        check::<WordPage>();
    }

    #[test]
    fn model_traces_cover_delete_replace_growth_and_all_key_bits() {
        model_traces_cover_delete_replace_growth_and_all_key_bits_for::<PackedPage>();
        model_traces_cover_delete_replace_growth_and_all_key_bits_for::<WordPage>();
    }

    fn model_traces_cover_delete_replace_growth_and_all_key_bits_for<P: PageStorage>() {
        for paired in [false, true] {
            let mut map = LayoutMap::<P>::with_capacity(0, paired);
            let mut oracle = BTreeMap::new();
            for key in [0, 1, 1 << 63, u64::MAX] {
                assert_eq!(map.insert(key, key), oracle.insert(key, key));
            }
            // Small initial capacity forces repeated growth before churn.
            for i in 0..20_000u64 {
                let key = mix(i);
                assert_eq!(map.insert(key, i), oracle.insert(key, i));
            }
            for i in 0..100_000u64 {
                let x = mix(i.wrapping_add(91));
                let key = mix(x % 32_768);
                match x % 3 {
                    0 => assert_eq!(map.insert(key, i), oracle.insert(key, i)),
                    1 => assert_eq!(map.remove(&key), oracle.remove(&key)),
                    _ => assert_eq!(map.get(&key), oracle.get(&key)),
                }
                assert_eq!(map.len(), oracle.len());
            }
            for (key, value) in oracle {
                assert_eq!(map.get(&key), Some(&value));
                assert_eq!(map.remove(&key), Some(value));
            }
            assert!(map.is_empty());
        }
    }

    #[test]
    fn exact_collision_and_neighbor_residue_counterexamples() {
        exact_collision_and_neighbor_residue_counterexamples_for::<PackedPage>();
        exact_collision_and_neighbor_residue_counterexamples_for::<WordPage>();
    }

    fn exact_collision_and_neighbor_residue_counterexamples_for<P: PageStorage>() {
        for paired in [false, true] {
            let mut map = LayoutMap::<P>::with_capacity(32, paired);
            let keys: Vec<_> = (0..50).map(|q| unmix(q << 8)).collect();
            for (i, key) in keys.iter().enumerate() {
                assert_eq!(map.insert(*key, i as u64), None);
            }
            assert!(map.overflow_len() > 0);
            // Equal residue, different homes: borrowed owner bit matters.
            let neighbor = unmix((4 << 8) | 1);
            map.insert(neighbor, 999);
            assert_eq!(map.get(&keys[4]), Some(&4));
            assert_eq!(map.get(&neighbor), Some(&999));
            // A deletion must not allow an overflow key to be duplicated.
            map.remove(&keys[0]);
            assert_eq!(map.insert(keys[49], 1234), Some(49));
            assert_eq!(map.remove(&keys[49]), Some(1234));
            assert_eq!(map.get(&keys[49]), None);
            assert_eq!(map.len(), 49);
        }
    }

    #[test]
    fn paired_pages_reduce_overflow_without_silent_capacity_loss() {
        paired_pages_reduce_overflow_without_silent_capacity_loss_for::<PackedPage>();
        paired_pages_reduce_overflow_without_silent_capacity_loss_for::<WordPage>();
    }

    fn paired_pages_reduce_overflow_without_silent_capacity_loss_for<P: PageStorage>() {
        let mut single = LayoutMap::<P>::with_capacity(0, false);
        let mut paired = LayoutMap::<P>::with_capacity(0, true);
        for q in 0..8 {
            let key = unmix(q << 8);
            single.insert(key, q);
            paired.insert(key, q);
        }
        assert_eq!(single.overflow_len(), 4);
        assert_eq!(paired.overflow_len(), 0);
        assert_eq!(paired.borrowed_len(), 4);
        let key = unmix(8 << 8);
        paired.insert(key, 8);
        assert_eq!(paired.overflow_len(), 1);
    }

    #[test]
    fn borrowed_origin_survives_multiple_splits() {
        borrowed_origin_survives_multiple_splits_for::<PackedPage>();
        borrowed_origin_survives_multiple_splits_for::<WordPage>();
    }

    fn borrowed_origin_survives_multiple_splits_for<P: PageStorage>() {
        for paired in [false, true] {
            let mut map = LayoutMap::<P>::with_capacity(0, paired);
            for q in 0..801 {
                for home in 0..2 {
                    let mapped = (q << 8) | home;
                    assert_eq!(map.insert(unmix(mapped), mapped), None);
                }
            }
            assert!(map.bits >= 10);
            for q in 0..801 {
                for home in 0..2 {
                    let mapped = (q << 8) | home;
                    assert_eq!(map.get(&unmix(mapped)), Some(&mapped));
                }
            }
        }
    }

    #[test]
    fn overflow_does_not_automatically_refill_primary_holes() {
        overflow_does_not_automatically_refill_primary_holes_for::<PackedPage>();
        overflow_does_not_automatically_refill_primary_holes_for::<WordPage>();
    }

    fn overflow_does_not_automatically_refill_primary_holes_for<P: PageStorage>() {
        let mut map = LayoutMap::<P>::with_capacity(0, false);
        for q in 0..5 {
            map.insert(unmix(q << 8), q);
        }
        assert_eq!(map.overflow_len(), 1);
        for q in 0..4 {
            map.remove(&unmix(q << 8));
        }
        // Exactness is preserved, but all live entries can now be overflow.
        assert_eq!(map.len(), 1);
        assert_eq!(map.overflow_len(), 1);
        assert_eq!(map.get(&unmix(4 << 8)), Some(&4));
    }
}
