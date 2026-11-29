use crate::joint_cell::{CELL_CAPACITY, HORIZON_INFINITY as GATE_INFINITY, JointCell, Record};
use std::borrow::Borrow;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

/// Encode an actual located coordinate, never an unchecked client-supplied ID.
/// Each cell occupies at least CELL_CAPACITY bytes, and Vec allocations occupy
/// at most isize::MAX bytes. Hence cell*CELL_CAPACITY+slot+1 is in
/// 1..=isize::MAX for every resident slot; neither multiply nor add can wrap.
#[inline]
pub(crate) fn encode_coordinate(at: (usize, usize)) -> NonZeroUsize {
    NonZeroUsize::new(at.0 * CELL_CAPACITY + at.1 + 1).unwrap()
}

#[inline]
pub(crate) fn decode_coordinate(encoded: NonZeroUsize) -> (usize, usize) {
    let flat = encoded.get() - 1;
    (flat / CELL_CAPACITY, flat % CELL_CAPACITY)
}

#[cfg(test)]
mod coordinate_tests {
    use super::*;

    #[test]
    fn packed_coordinates_cover_all_cell_slots_at_allocation_boundary() {
        type Cell = JointCell<(), (), false, false, false, 4>;
        assert!(size_of::<Cell>() >= CELL_CAPACITY);
        assert_eq!(size_of::<Option<NonZeroUsize>>(), size_of::<usize>());
        let maximum_cells = isize::MAX as usize / size_of::<Cell>();
        for cell in [0, 1, 2, maximum_cells - 1] {
            for slot in 0..CELL_CAPACITY {
                let encoded = encode_coordinate((cell, slot));
                assert_eq!(decode_coordinate(encoded), (cell, slot));
                assert!(encoded.get() <= isize::MAX as usize);
            }
        }
        assert_eq!(encode_coordinate((0, 0)).get(), 1);
        assert_eq!(encode_coordinate((0, 3)).get(), 4);
        assert_eq!(encode_coordinate((1, 0)).get(), 5);
    }

    #[test]
    fn packed_coordinate_falls_back_after_home_changes_on_growth() {
        let mut map = RegionMap::<u64, u64, false, false, false, false, 4>::new(0);
        map.insert_absent(7, 7, 70, None);
        let before = map.find(7, &7).unwrap();
        let hint = encode_coordinate(before);
        map.reserve(128);
        let after = map.find(7, &7).unwrap();
        assert_ne!(before, after);
        assert!(!map.matches(decode_coordinate(hint), 7, &7));
        assert_eq!(
            map.resolve(Some(decode_coordinate(hint)), 7, &7),
            Some(after)
        );
    }
}

/// FUSED=false,CACHED=true is the route-only matched control. FUSED=true,
/// CACHED=true is a same-layout read-source ablation (both costs are paid).
pub(crate) struct RegionMap<
    K,
    V,
    const FUSED: bool,
    const CACHED: bool,
    const SINGLE: bool = false,
    const PACKED: bool = false,
    const HORIZON: u8 = 0,
> {
    cells: Vec<JointCell<K, V, FUSED, SINGLE, PACKED, HORIZON>>,
    overflow: Vec<usize>,
    minima: Vec<Option<Instant>>,
    gates: Vec<u64>,
    anchor: Instant,
    pub(crate) next_expiry: Option<Instant>,
    len: usize,
}

impl<
    K: Eq,
    V,
    const FUSED: bool,
    const CACHED: bool,
    const SINGLE: bool,
    const PACKED: bool,
    const HORIZON: u8,
> RegionMap<K, V, FUSED, CACHED, SINGLE, PACKED, HORIZON>
{
    pub(crate) fn new(capacity: usize) -> Self {
        assert!(HORIZON <= 4);
        let count = Self::required_cells(capacity);
        Self {
            cells: (0..count).map(|_| JointCell::new(false)).collect(),
            overflow: vec![0; count],
            minima: if CACHED {
                vec![None; count]
            } else {
                Vec::new()
            },
            gates: if HORIZON >= 3 {
                vec![GATE_INFINITY; count]
            } else {
                Vec::new()
            },
            anchor: Instant::now(),
            next_expiry: None,
            len: 0,
        }
    }

    fn required_cells(records: usize) -> usize {
        records.div_ceil(3).max(1).next_power_of_two()
    }

    fn home(&self, hash: u64) -> usize {
        (hash as usize) & (self.cells.len() - 1)
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn get(&self, at: (usize, usize)) -> Option<&Record<K, V>> {
        self.cells.get(at.0)?.get(at.1)
    }

    pub(crate) fn matches<Q: Eq + ?Sized>(&self, at: (usize, usize), hash: u64, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.cells
            .get(at.0)
            .is_some_and(|cell| cell.matches(at.1, hash, key))
    }

    pub(crate) fn find<Q: Eq + ?Sized>(&self, hash: u64, key: &Q) -> Option<(usize, usize)>
    where
        K: Borrow<Q>,
    {
        let start = self.home(hash);
        let mut index = start;
        loop {
            let cell = &self.cells[index];
            if let Some(slot) = cell.find_index(hash, key) {
                return Some((index, slot));
            }
            if !cell.continuation() {
                return None;
            }
            index = (index + 1) & (self.cells.len() - 1);
            if index == start {
                return None;
            }
        }
    }

    pub(crate) fn resolve<Q: Eq + ?Sized>(
        &self,
        hint: Option<(usize, usize)>,
        hash: u64,
        key: &Q,
    ) -> Option<(usize, usize)>
    where
        K: Borrow<Q>,
    {
        hint.filter(|&at| self.matches(at, hash, key))
            .or_else(|| self.find(hash, key))
    }

    fn note_expiry(&mut self, deadline: Option<Instant>) {
        if let Some(deadline) = deadline {
            self.next_expiry = Some(self.next_expiry.map_or(deadline, |d| d.min(deadline)));
        }
    }

    // The finite saturation cap is distinct from infinity. The monotone
    // encoding is only a rejection gate; native Instant decides expiration.
    fn encoded_time(&self, time: Instant) -> u64 {
        time.checked_duration_since(self.anchor).map_or(0, |d| {
            d.as_nanos().min(u128::from(GATE_INFINITY - 1)) as u64
        })
    }

    fn encode_deadline(&self, deadline: Option<Instant>) -> u64 {
        deadline.map_or(GATE_INFINITY, |d| self.encoded_time(d))
    }

    fn gate(&self, index: usize) -> u64 {
        if HORIZON >= 3 {
            self.gates[index]
        } else {
            self.cells[index].horizon()
        }
    }

    fn set_gate(&mut self, index: usize, gate: u64) {
        if HORIZON >= 3 {
            self.gates[index] = gate;
        } else {
            self.cells[index].reset_horizon(gate);
        }
    }

    fn lower_gate(&mut self, index: usize, deadline: Option<Instant>) {
        let encoded = self.encode_deadline(deadline);
        if encoded < self.gate(index) {
            self.set_gate(index, encoded);
        }
    }

    fn refresh_gate(&mut self, index: usize) {
        let minimum = self.cells[index].minimum();
        self.set_gate(index, self.encode_deadline(minimum));
    }

    fn update_gate(&mut self, index: usize, old: Option<Instant>, new: Option<Instant>) {
        let encoded = self.encode_deadline(new);
        let gate = self.gate(index);
        if encoded < gate {
            self.set_gate(index, encoded);
        } else if (HORIZON == 1 || HORIZON == 3)
            && encoded > gate
            && self.encode_deadline(old) == gate
        {
            self.refresh_gate(index);
        }
    }

    fn refresh_min(&mut self, index: usize) {
        if CACHED {
            self.minima[index] = self.cells[index].minimum();
        }
    }

    // Exact summary invalidation. Changes outside the current minimum leave
    // its evidence valid; this is also the candidate's witness premise.
    fn update_minimum(&mut self, index: usize, old: Option<Instant>, new: Option<Instant>) {
        if !CACHED || old == new {
            return;
        }
        let minimum = self.minima[index];
        if new.is_some_and(|d| minimum.is_none_or(|m| d < m)) {
            self.minima[index] = new;
        } else if old.is_some() && old == minimum {
            self.refresh_min(index);
        }
    }

    fn minimum(&self, index: usize) -> Option<Instant> {
        if CACHED {
            self.minima[index]
        } else {
            self.cells[index].minimum()
        }
    }

    fn place(&mut self, record: Box<Record<K, V>>) {
        let mut index = self.home(record.hash);
        let deadline = record.expires_at;
        self.note_expiry(record.expires_at);
        loop {
            if !self.cells[index].is_full() {
                if self.cells[index].insert(record).is_err() {
                    unreachable!("duplicate exact identity");
                }
                if HORIZON != 0 {
                    self.lower_gate(index, deadline);
                }
                if CACHED && deadline.is_some_and(|d| self.minima[index].is_none_or(|m| d < m)) {
                    self.minima[index] = deadline;
                }
                return;
            }
            self.overflow[index] += 1;
            if self.overflow[index] == 1 {
                self.cells[index].set_continuation(true);
            }
            index = (index + 1) & (self.cells.len() - 1);
        }
    }

    pub(crate) fn reserve(&mut self, additional: usize) {
        let count =
            Self::required_cells(self.len.checked_add(additional).expect("capacity overflow"));
        if count <= self.cells.len() {
            return;
        }
        let replacement = (0..count).map(|_| JointCell::new(false)).collect();
        let counters = vec![0; count];
        let minima = if CACHED {
            vec![None; count]
        } else {
            Vec::new()
        };
        let old = std::mem::replace(&mut self.cells, replacement);
        self.overflow = counters;
        self.minima = minima;
        self.gates = if HORIZON >= 3 {
            vec![GATE_INFINITY; count]
        } else {
            Vec::new()
        };
        self.next_expiry = None;
        for cell in old {
            for owner in cell.into_entries() {
                self.place(owner);
            }
        }
    }

    pub(crate) fn insert_absent(
        &mut self,
        key: K,
        hash: u64,
        value: V,
        expires_at: Option<Instant>,
    ) {
        self.reserve(1);
        self.place(Box::new(Record {
            hash,
            key,
            value,
            expires_at,
        }));
        self.len += 1;
    }

    pub(crate) fn replace(
        &mut self,
        at: (usize, usize),
        value: V,
        expires_at: Option<Instant>,
    ) -> V {
        let old_deadline = if CACHED || HORIZON == 1 || HORIZON == 3 {
            self.get(at).unwrap().expires_at
        } else {
            None
        };
        self.note_expiry(expires_at);
        let old = self.cells[at.0]
            .replace_value_index(at.1, value, expires_at)
            .unwrap()
            .0;
        self.update_minimum(at.0, old_deadline, expires_at);
        if HORIZON != 0 {
            self.update_gate(at.0, old_deadline, expires_at);
        }
        old
    }

    pub(crate) fn renew(&mut self, at: (usize, usize), expires_at: Option<Instant>) {
        let old_deadline = if CACHED || HORIZON == 1 || HORIZON == 3 {
            self.get(at).unwrap().expires_at
        } else {
            None
        };
        self.note_expiry(expires_at);
        self.cells[at.0].renew_index(at.1, expires_at).unwrap();
        self.update_minimum(at.0, old_deadline, expires_at);
        if HORIZON != 0 {
            self.update_gate(at.0, old_deadline, expires_at);
        }
    }

    pub(crate) fn remove(&mut self, at: (usize, usize)) -> Box<Record<K, V>> {
        self.remove_inner(at, true)
    }

    // A gated sweep restores its exact summary once before releasing the guard.
    fn remove_inner(&mut self, at: (usize, usize), repair_gate: bool) -> Box<Record<K, V>> {
        let hash = self.get(at).unwrap().hash;
        let old = self.cells[at.0].remove_index(at.1).unwrap().0;
        if CACHED && old.expires_at.is_some() && old.expires_at == self.minima[at.0] {
            self.refresh_min(at.0);
        }
        if repair_gate
            && (HORIZON == 1 || HORIZON == 3)
            && old.expires_at.is_some()
            && self.encode_deadline(old.expires_at) == self.gate(at.0)
        {
            self.refresh_gate(at.0);
        }
        let mut passed = self.home(hash);
        while passed != at.0 {
            self.overflow[passed] -= 1;
            if self.overflow[passed] == 0 {
                self.cells[passed].set_continuation(false);
            }
            passed = (passed + 1) & (self.cells.len() - 1);
        }
        self.len -= 1;
        old
    }

    // H=1/2 keep gates in the descriptor; H=3/4 use a compact side array.
    // Both have identical 48-bit filtering, anchor, policy and native fallback.
    fn sweep_gated(&mut self, now: Instant) -> (usize, usize, Vec<Box<Record<K, V>>>) {
        let time = self.encoded_time(now);
        let mut examined = 0;
        let mut cells_due = 0;
        let mut retired = Vec::new();
        let mut next = None;
        let mut unscanned_gate = GATE_INFINITY;
        for index in 0..self.cells.len() {
            let gate = self.gate(index);
            if time < gate {
                unscanned_gate = unscanned_gate.min(gate);
                continue;
            }
            cells_due += 1;
            // Re-select after tail transfer. The final no-due pass also yields
            // the native minimum, shared by both eager and lazy controls.
            let minimum = loop {
                let mut due = None;
                let mut minimum = None;
                for (slot, record) in self.cells[index].entries() {
                    examined += 1;
                    if let Some(d) = record.expires_at {
                        if d <= now {
                            due = Some(slot);
                            break;
                        }
                        minimum = Some(minimum.map_or(d, |old: Instant| old.min(d)));
                    }
                }
                if let Some(slot) = due {
                    retired.push(self.remove_inner((index, slot), false));
                } else {
                    break minimum;
                }
            };
            self.set_gate(index, self.encode_deadline(minimum));
            if let Some(d) = minimum {
                next = Some(next.map_or(d, |old: Instant| old.min(d)));
            }
        }
        // Construct at most one native wake time after reducing encoded gates.
        // Infinity contributes no finite wake; checked failure reconsiders now.
        if unscanned_gate != GATE_INFINITY {
            let bound = self
                .anchor
                .checked_add(Duration::from_nanos(unscanned_gate))
                .unwrap_or(now);
            next = Some(next.map_or(bound, |d| d.min(bound)));
        }
        self.next_expiry = next;
        (examined, cells_due, retired)
    }

    pub(crate) fn sweep(&mut self, now: Instant) -> (usize, usize, Vec<Box<Record<K, V>>>) {
        if HORIZON != 0 {
            return self.sweep_gated(now);
        }
        let mut examined = 0;
        let mut cells_due = 0;
        let mut retired = Vec::new();
        let mut next = None;
        for index in 0..self.cells.len() {
            let mut minimum = self.minimum(index);
            if minimum.is_some_and(|d| d <= now) {
                cells_due += 1;
                // Membership moves within this cell on deletion; select anew.
                loop {
                    let due = self.cells[index].entries().find_map(|(slot, record)| {
                        examined += 1;
                        record.expires_at.filter(|&d| d <= now).map(|_| slot)
                    });
                    match due {
                        Some(slot) => retired.push(self.remove((index, slot))),
                        None => break,
                    }
                }
                minimum = self.minimum(index);
            }
            if let Some(d) = minimum {
                next = Some(next.map_or(d, |old: Instant| old.min(d)));
            }
        }
        self.next_expiry = next;
        (examined, cells_due, retired)
    }

    #[cfg(test)]
    pub(crate) fn validate(&self) {
        let mut expected = vec![0; self.cells.len()];
        let mut count = 0;
        for (index, cell) in self.cells.iter().enumerate() {
            cell.validate();
            assert_eq!(cell.continuation(), self.overflow[index] != 0);
            if CACHED {
                assert_eq!(self.minima[index], cell.minimum());
            }
            if HORIZON != 0 {
                let exact = self.encode_deadline(cell.minimum());
                assert!(self.gate(index) <= exact);
                if HORIZON == 1 || HORIZON == 3 {
                    assert_eq!(self.gate(index), exact);
                }
            }
            for (slot, record) in cell.entries() {
                count += 1;
                assert_eq!(self.find(record.hash, &record.key), Some((index, slot)));
                let mut passed = self.home(record.hash);
                while passed != index {
                    expected[passed] += 1;
                    passed = (passed + 1) & (self.cells.len() - 1);
                }
            }
        }
        assert_eq!(count, self.len);
        assert_eq!(expected, self.overflow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routed_cell_minima_survive_growth_collisions_and_tail_repair() {
        fn run<const F: bool, const C: bool>() {
            let mut map = RegionMap::<u64, u64, F, C>::new(0);
            let now = Instant::now();
            for key in 0..193 {
                map.insert_absent(
                    key,
                    key % 7,
                    key,
                    Some(now + std::time::Duration::from_nanos(key % 11)),
                );
                map.validate();
            }
            for key in (0..193).step_by(2) {
                let at = map.find(key % 7, &key).unwrap();
                map.renew(at, Some(now));
                map.validate();
            }
            let (_, _, retired) = map.sweep(now);
            assert!(!retired.is_empty());
            map.validate();
            for key in 0..193 {
                if let Some(at) = map.find(key % 7, &key) {
                    assert_eq!(map.remove(at).value, key);
                    map.validate();
                }
            }
            assert_eq!(map.len(), 0);
        }
        run::<true, false>();
        run::<false, true>();
        run::<true, true>();
        run::<false, false>();
    }
}

#[cfg(test)]
#[path = "../tests/support/gate_map_checks.rs"]
mod gate_map_checks;
