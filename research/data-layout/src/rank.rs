//! Exact rank-addressed page dictionary used only for the layout experiment.
//!
//! A mapped key is split into page bits, six group bits, and a residue. The
//! bitmap ranks nonempty groups into a dense vector of entry offsets. Native
//! values live in the page's entry vector; reads return ordinary borrows.
//!
//! This is a blocked/rank dictionary experiment, not a novelty claim. A page can
//! grow without bound under adversarial keys: insertion/removal moves O(m)
//! entries in a page of m entries. Growth sorts each rebuilt page, costing
//! O(n + sum(m_i log m_i)) rather than a worst-case O(n) promise.

use std::mem::size_of;

struct Entry<V> {
    residue: u64,
    value: V,
}

struct Page<V> {
    occupied: u64,
    starts: Vec<u32>,
    entries: Vec<Entry<V>>,
}

impl<V> Page<V> {
    fn new() -> Self {
        Self {
            occupied: 0,
            starts: Vec::new(),
            entries: Vec::new(),
        }
    }

    #[inline]
    fn rank(&self, group: u32) -> usize {
        (self.occupied & ((1_u64 << group) - 1)).count_ones() as usize
    }

    #[inline]
    fn bounds(&self, rank: usize) -> (usize, usize) {
        let start = self.starts[rank] as usize;
        let end = self
            .starts
            .get(rank + 1)
            .map_or(self.entries.len(), |&offset| offset as usize);
        (start, end)
    }

    #[inline]
    fn position(&self, group: u32, residue: u64) -> Option<usize> {
        if self.occupied & (1_u64 << group) == 0 {
            return None;
        }
        let (start, end) = self.bounds(self.rank(group));
        self.entries[start..end]
            .binary_search_by_key(&residue, |entry| entry.residue)
            .ok()
            .map(|index| start + index)
    }

    fn insert(&mut self, group: u32, residue: u64, value: V) -> Option<V> {
        let rank = self.rank(group);
        let bit = 1_u64 << group;
        let is_new_group = self.occupied & bit == 0;
        let insertion = if is_new_group {
            self.starts
                .get(rank)
                .map_or(self.entries.len(), |&offset| offset as usize)
        } else {
            let (start, end) = self.bounds(rank);
            match self.entries[start..end].binary_search_by_key(&residue, |entry| entry.residue) {
                Ok(index) => {
                    return Some(std::mem::replace(
                        &mut self.entries[start + index].value,
                        value,
                    ));
                }
                Err(index) => start + index,
            }
        };

        // Offset narrowing is a real representation limit, not an unchecked
        // assumption. Check before changing the bitmap or any existing entry.
        assert!(self.entries.len() < u32::MAX as usize, "page offset limit");
        self.entries.insert(insertion, Entry { residue, value });
        if is_new_group {
            self.starts.insert(rank, insertion as u32);
            self.occupied |= bit;
        }
        for start in &mut self.starts[rank + 1..] {
            *start += 1;
        }
        None
    }

    fn remove(&mut self, group: u32, residue: u64) -> Option<V> {
        let bit = 1_u64 << group;
        if self.occupied & bit == 0 {
            return None;
        }
        let rank = self.rank(group);
        let (start, end) = self.bounds(rank);
        let position = self.entries[start..end]
            .binary_search_by_key(&residue, |entry| entry.residue)
            .ok()?;
        let entry = self.entries.remove(start + position);
        let later = if end - start == 1 {
            self.occupied &= !bit;
            self.starts.remove(rank);
            rank
        } else {
            rank + 1
        };
        for offset in &mut self.starts[later..] {
            *offset -= 1;
        }
        Some(entry.value)
    }

    // During rebuilding only, residue holds all mapped bits above page bits:
    // the group in the low six bits followed by the actual residue.
    fn finish_rebuild(&mut self) {
        self.entries
            .sort_unstable_by_key(|entry| (entry.residue & 63, entry.residue >> 6));
        let mut previous = None;
        for (index, entry) in self.entries.iter_mut().enumerate() {
            let group = (entry.residue & 63) as u32;
            if previous != Some(group) {
                self.occupied |= 1_u64 << group;
                self.starts
                    .push(u32::try_from(index).expect("page offset limit"));
                previous = Some(group);
            }
            entry.residue >>= 6;
        }
    }
}

/// A safe, exact integer-key dictionary with owned generic native values.
///
/// This experiment provides no TTL, synchronization, transaction, persistence,
/// shrink policy or keyed collision protection. Unused vector capacity is
/// retained after deletion and included in [`Self::reserved_bytes`].
pub struct RankMap<V> {
    pages: Box<[Page<V>]>,
    len: usize,
    page_bits: u32,
}

impl<V> RankMap<V> {
    pub fn with_capacity(capacity: usize) -> Self {
        let pages = capacity
            .div_ceil(64)
            .max(1)
            .checked_next_power_of_two()
            .expect("page count overflow");
        Self::with_pages(pages)
    }

    fn with_pages(pages: usize) -> Self {
        let page_bits = pages.trailing_zeros();
        assert!(page_bits < 58, "mapped key needs six group bits");
        Self {
            pages: (0..pages).map(|_| Page::new()).collect(),
            len: 0,
            page_bits,
        }
    }

    #[inline]
    fn location(&self, mapped: u64) -> (usize, u32, u64) {
        (
            mapped as usize & (self.pages.len() - 1),
            ((mapped >> self.page_bits) & 63) as u32,
            mapped >> (self.page_bits + 6),
        )
    }

    #[inline]
    pub fn get(&self, key: &u64) -> Option<&V> {
        let (page, group, residue) = self.location(crate::mix(*key));
        let page = &self.pages[page];
        page.position(group, residue)
            .map(|index| &page.entries[index].value)
    }

    pub fn insert(&mut self, key: u64, value: V) -> Option<V> {
        let mapped = crate::mix(key);
        if self.len == self.pages.len() * 64 {
            let (page, group, residue) = self.location(mapped);
            if let Some(index) = self.pages[page].position(group, residue) {
                return Some(std::mem::replace(
                    &mut self.pages[page].entries[index].value,
                    value,
                ));
            }
            self.grow();
        }
        let (page, group, residue) = self.location(mapped);
        let old = self.pages[page].insert(group, residue, value);
        if old.is_none() {
            self.len += 1;
        }
        old
    }

    pub fn remove(&mut self, key: &u64) -> Option<V> {
        let (page, group, residue) = self.location(crate::mix(*key));
        let old = self.pages[page].remove(group, residue);
        if old.is_some() {
            self.len -= 1;
        }
        old
    }

    fn grow(&mut self) {
        let old_bits = self.page_bits;
        let replacement = Self::with_pages(self.pages.len() * 2);
        let old_pages = std::mem::replace(&mut self.pages, replacement.pages);
        self.page_bits += 1;
        for (page_index, page) in old_pages.into_vec().into_iter().enumerate() {
            let entry_count = page.entries.len();
            let mut entries = page.entries.into_iter();
            let mut occupied = page.occupied;
            for (rank, &start) in page.starts.iter().enumerate() {
                let group = occupied.trailing_zeros();
                occupied &= occupied - 1;
                let end = page
                    .starts
                    .get(rank + 1)
                    .map_or(entry_count, |&offset| offset as usize);
                for mut entry in entries.by_ref().take(end - start as usize) {
                    let mapped = (entry.residue << (old_bits + 6))
                        | (u64::from(group) << old_bits)
                        | page_index as u64;
                    let target = mapped as usize & (self.pages.len() - 1);
                    entry.residue = mapped >> self.page_bits;
                    self.pages[target].entries.push(entry);
                }
            }
        }
        for page in &mut self.pages {
            page.finish_rebuild();
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Struct headers plus exact requested backing-array capacities. This is
    /// not allocator usable size, RSS, or recursive payload heap allocation.
    pub fn reserved_bytes(&self) -> usize {
        size_of::<Self>()
            + self.pages.len() * size_of::<Page<V>>()
            + self
                .pages
                .iter()
                .map(|page| {
                    page.starts.capacity() * size_of::<u32>()
                        + page.entries.capacity() * size_of::<Entry<V>>()
                })
                .sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::RankMap;
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn check_invariants<V>(map: &RankMap<V>) {
        let mut total = 0;
        for page in &map.pages {
            assert_eq!(page.occupied.count_ones() as usize, page.starts.len());
            assert_eq!(page.entries.is_empty(), page.starts.is_empty());
            if !page.starts.is_empty() {
                assert_eq!(page.starts[0], 0);
            }
            for rank in 0..page.starts.len() {
                let (start, end) = page.bounds(rank);
                assert!(start < end);
                assert!(
                    page.entries[start..end]
                        .windows(2)
                        .all(|pair| pair[0].residue < pair[1].residue)
                );
            }
            total += page.entries.len();
        }
        assert_eq!(map.len, total);
    }

    #[test]
    fn differential_operations_and_growth() {
        let mut map = RankMap::with_capacity(0);
        let mut reference = BTreeMap::new();
        for key in [0, u64::MAX, 1, 1 << 63] {
            assert_eq!(map.insert(key, key ^ 7), reference.insert(key, key ^ 7));
        }
        let mut state = 0x571e_ba81_9ea5_3e29_u64;
        for step in 0..100_000 {
            state = crate::mix(state.wrapping_add(0x9e37_79b9_7f4a_7c15));
            let key = if state & 7 == 0 {
                state.rotate_left(17)
            } else {
                (state >> 17) & 4095
            };
            match state & 3 {
                0 | 1 => {
                    let value = state ^ step;
                    assert_eq!(map.insert(key, value), reference.insert(key, value));
                }
                2 => assert_eq!(map.remove(&key), reference.remove(&key)),
                _ => assert_eq!(map.get(&key), reference.get(&key)),
            }
            assert_eq!(map.len(), reference.len());
            if step % 257 == 0 {
                check_invariants(&map);
            }
        }
        for (key, value) in &reference {
            assert_eq!(map.get(key), Some(value));
        }
        let pages = map.pages.len();
        for key in reference.keys() {
            assert_eq!(map.remove(key), reference.get(key).copied());
        }
        assert!(map.is_empty());
        assert_eq!(map.pages.len(), pages);
        check_invariants(&map);
    }

    #[test]
    fn all_groups_and_equal_group_collisions() {
        let mut map = RankMap::with_capacity(4096);
        // Sixty-four pages, six group bits. All keys initially target page 0,
        // and 32 keys share each of its 64 groups.
        let mut keys = Vec::new();
        for residue in (0..32_u64).rev() {
            for group in (0..64_u64).rev() {
                let mapped = (residue << 12) | (group << 6);
                let key = crate::unmix(mapped);
                assert_eq!(crate::mix(key), mapped);
                assert_eq!(map.insert(key, mapped), None);
                keys.push((key, mapped));
            }
        }
        check_invariants(&map);
        for &(key, mapped) in &keys {
            assert_eq!(map.get(&key), Some(&mapped));
            assert_eq!(map.insert(key, mapped ^ 1), Some(mapped));
        }
        for &(key, mapped) in &keys {
            assert_eq!(map.remove(&key), Some(mapped ^ 1));
            assert_eq!(map.remove(&key), None);
            check_invariants(&map);
        }
        assert!(map.is_empty());
    }

    #[test]
    fn collision_heavy_resize_preserves_identity() {
        let mut map = RankMap::with_capacity(0);
        let mut keys = Vec::new();
        // All low 20 mapped bits are zero: page/group collisions survive all
        // resizes in this test, and residue still distinguishes every key.
        for index in (0..1200_u64).rev() {
            let mapped = index << 20;
            let key = crate::unmix(mapped);
            assert_eq!(map.insert(key, mapped), None);
            keys.push((key, mapped));
        }
        check_invariants(&map);
        for (key, mapped) in keys {
            assert_eq!(map.get(&key), Some(&mapped));
            assert_eq!(map.remove(&key), Some(mapped));
        }
        check_invariants(&map);
    }

    #[test]
    fn replacement_does_not_grow_at_threshold() {
        let mut map = RankMap::with_capacity(64);
        for key in 0..64 {
            map.insert(key, key);
        }
        let pages = map.pages.len();
        assert_eq!(map.insert(0, 9), Some(0));
        assert_eq!(map.pages.len(), pages);
        assert_eq!(map.insert(u64::MAX, 2), None);
        assert_eq!(map.pages.len(), pages * 2);
        check_invariants(&map);
    }

    #[test]
    fn native_values_are_moved_and_dropped_once() {
        struct Payload {
            bytes: Box<[u8]>,
            drops: Arc<AtomicUsize>,
        }
        impl Drop for Payload {
            fn drop(&mut self) {
                self.drops.fetch_add(1, Ordering::Relaxed);
            }
        }
        let drops = Arc::new(AtomicUsize::new(0));
        let make = |byte| Payload {
            bytes: vec![byte; 31].into_boxed_slice(),
            drops: drops.clone(),
        };
        let mut map = RankMap::with_capacity(0);
        map.insert(0, make(7));
        let address = map.get(&0).unwrap().bytes.as_ptr();
        for key in 1..700 {
            map.insert(key, make(key as u8));
        }
        assert_eq!(map.get(&0).unwrap().bytes.as_ptr(), address);
        assert_eq!(map.get(&0).unwrap().bytes[0], 7);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        let replaced = map.insert(0, make(8)).unwrap();
        assert_eq!(replaced.bytes.as_ptr(), address);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        drop(replaced);
        let removed = map.remove(&1).unwrap();
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        drop(removed);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
        drop(map);
        assert_eq!(drops.load(Ordering::Relaxed), 701);
    }
}
