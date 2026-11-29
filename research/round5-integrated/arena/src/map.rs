//! C4 gate geometry with a movable, guarded native owner arena.
//!
//! Slot IDs are current storage coordinates, not generation or borrow tokens.
//! An exclusive region guard must cover every arena/directory mutation; shared
//! guards cover every native reference. Growth can move native records between
//! guards. The sparse slot/free-chain representation is a conventional slab.

use std::borrow::Borrow;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

const CAPACITY: usize = 4;
const FINGERPRINT_MASK: u64 = (1u64 << 48) - 1;
pub(crate) const GATE_INFINITY: u64 = (1u64 << 63) - 1;

#[derive(Debug)]
pub(crate) struct Record<K, V> {
    pub(crate) hash: u64,
    pub(crate) key: K,
    pub(crate) value: V,
    pub(crate) expires_at: Option<Instant>,
}

#[cfg(test)]
mod owner_tests {
    use super::*;

    #[test]
    fn native_slot_niche_encoding_is_bounded_by_allocatable_storage() {
        let slot_bytes = size_of::<Slot<(), ()>>();
        assert!(slot_bytes > 0);
        let maximum_slots = isize::MAX as usize / slot_bytes;
        assert_eq!(size_of::<Option<NonZeroUsize>>(), size_of::<usize>());
        for id in [0, 1, maximum_slots - 1] {
            let encoded = NonZeroUsize::new(id + 1).unwrap();
            assert_eq!(encoded.get() - 1, id);
            assert!(encoded.get() <= isize::MAX as usize);
        }
    }

    fn stable_ids<const H: u8>() {
        let mut map = RegionMap::<u64, u64, H>::new(0);
        for key in 0..12 {
            map.insert_absent(key, 0, key + 10, None);
        }
        let ids: Vec<_> = (0..12)
            .map(|key| map.resolve_owner(None, 0, &key).unwrap())
            .collect();
        let old_cells = map.cells.len();
        map.reserve(1024);
        assert!(map.cells.len() > old_cells);
        for key in 0..12 {
            assert_eq!(
                map.resolve_owner(Some(ids[key as usize]), 0, &key),
                Some(ids[key as usize])
            );
        }
        map.validate();

        let removed = [1, 3, 8];
        for key in removed {
            let at = map.find(0, &key).unwrap();
            assert_eq!(map.remove(at).key, key);
            map.validate();
        }
        for (key, old_key) in (100..103).zip(removed.into_iter().rev()) {
            map.insert_absent(key, 0, key, None);
            let id = map.resolve_owner(None, 0, &key).unwrap();
            assert_eq!(id, ids[old_key as usize]);
            assert_eq!(map.resolve_owner(Some(id), 0, &old_key), None);
            map.validate();
        }
        for key in (0..12).filter(|key| !removed.contains(key)) {
            assert_eq!(
                map.resolve_owner(Some(ids[key as usize]), 0, &key),
                Some(ids[key as usize])
            );
        }

        let at = map.find(0, &0).unwrap();
        let old = map.remove(at);
        assert_eq!(old.value, 10);
        map.insert_absent(0, 0, 999, None);
        assert_eq!(map.resolve_owner(Some(ids[0]), 0, &0), Some(ids[0]));
        assert_eq!(map.owner(ids[0]).unwrap().value, 999);
        assert_eq!(map.resolve_owner(Some(usize::MAX), 0, &0), Some(ids[0]));
        map.validate();
    }

    #[test]
    fn sparse_ids_survive_rehash_and_intrusive_reuse_revalidates_current_keys() {
        stable_ids::<1>();
        stable_ids::<2>();
        stable_ids::<3>();
        stable_ids::<4>();
    }

    #[test]
    fn gate_fragments_stay_at_physical_words_when_ids_tail_fill() {
        for gate in [
            0,
            1,
            0xffff,
            0x10000,
            (1u64 << 31) + 3,
            (1u64 << 47) + 7,
            (1u64 << 62) + 11,
            GATE_INFINITY,
        ] {
            for bit in [false, true] {
                let mut cell = Cell::new();
                cell.set_continuation(bit);
                cell.reset_horizon(gate);
                for id in 0..4 {
                    cell.insert(id, id as u64 + 7);
                    assert_eq!(cell.horizon(), gate);
                    assert_eq!(cell.continuation(), bit);
                }
                assert_eq!(cell.remove(1), 1);
                assert_eq!(cell.owner(1), Some(3));
                assert!(cell.fingerprint_matches(1, 10));
                assert_eq!(cell.horizon(), gate);
                cell.set_continuation(!bit);
                assert_eq!(cell.remove(0), 0);
                assert_eq!(cell.owner(0), Some(2));
                assert!(cell.fingerprint_matches(0, 9));
                assert_eq!(cell.remove(1), 3);
                assert_eq!(cell.remove(0), 2);
                assert_eq!(cell.len(), 0);
                assert_eq!(cell.horizon(), gate);
                assert_eq!(cell.continuation(), !bit);
            }
        }
    }

    #[test]
    fn native_layout_census_reports_enum_and_directory_costs() {
        use std::mem::size_of;
        assert_eq!(size_of::<Option<NonZeroUsize>>(), size_of::<usize>());
        if size_of::<usize>() == 8 {
            assert_eq!(size_of::<Cell>(), 64);
        }
        assert!(size_of::<Slot<u64, u64>>() >= size_of::<Record<u64, u64>>());
        eprintln!(
            "arena_layout pointer={} cell={} record_u64={} slot_u64={} map_u64={} record_4096={} slot_4096={}",
            size_of::<usize>(),
            size_of::<Cell>(),
            size_of::<Record<u64, u64>>(),
            size_of::<Slot<u64, u64>>(),
            size_of::<RegionMap<u64, u64, 4>>(),
            size_of::<Record<u64, [u8; 4096]>>(),
            size_of::<Slot<u64, [u8; 4096]>>()
        );
    }
}

enum Slot<K, V> {
    Occupied(Record<K, V>),
    Vacant { next: Option<NonZeroUsize> },
}

// Same 64B C4 directory shape on the admitted eight-byte-pointer target.
// Only the owner representation changes from Box to a nonzero arena ID.
#[repr(align(64))]
struct Cell {
    words: [u64; CAPACITY],
    owners: [Option<NonZeroUsize>; CAPACITY],
}

impl Cell {
    fn new() -> Self {
        let mut words = [0; CAPACITY];
        for (index, word) in words.iter_mut().enumerate() {
            *word = ((GATE_INFINITY >> (16 * index)) & 0xffff) << 48;
        }
        Self {
            words,
            owners: [None; CAPACITY],
        }
    }

    fn len(&self) -> usize {
        self.owners.iter().filter(|owner| owner.is_some()).count()
    }

    fn is_full(&self) -> bool {
        self.owners[CAPACITY - 1].is_some()
    }

    fn owner(&self, slot: usize) -> Option<usize> {
        self.owners
            .get(slot)
            .copied()
            .flatten()
            .map(|id| id.get() - 1)
    }

    fn fingerprint_matches(&self, slot: usize, hash: u64) -> bool {
        self.words
            .get(slot)
            .is_some_and(|word| word & FINGERPRINT_MASK == hash & FINGERPRINT_MASK)
    }

    fn continuation(&self) -> bool {
        self.words[3] >> 63 != 0
    }

    fn set_continuation(&mut self, continuation: bool) {
        self.words[3] = (self.words[3] & !(1u64 << 63)) | (u64::from(continuation) << 63);
    }

    fn horizon(&self) -> u64 {
        let mut metadata = 0;
        for (index, word) in self.words.iter().enumerate() {
            metadata |= (word >> 48) << (16 * index);
        }
        metadata & GATE_INFINITY
    }

    fn reset_horizon(&mut self, horizon: u64) {
        if horizon == self.horizon() {
            return;
        }
        let metadata = horizon | (u64::from(self.continuation()) << 63);
        for (index, word) in self.words.iter_mut().enumerate() {
            *word = (*word & FINGERPRINT_MASK) | (((metadata >> (16 * index)) & 0xffff) << 48);
        }
    }

    fn insert(&mut self, id: usize, hash: u64) {
        let destination = self.len();
        self.words[destination] =
            (self.words[destination] & !FINGERPRINT_MASK) | (hash & FINGERPRINT_MASK);
        // A nonzero-sized Slot and Vec's allocation limit exclude usize::MAX.
        self.owners[destination] = Some(NonZeroUsize::new(id + 1).unwrap());
    }

    fn remove(&mut self, slot: usize) -> usize {
        let tail = self.len() - 1;
        let removed = self.owners[slot].take().unwrap().get() - 1;
        if slot != tail {
            self.owners[slot] = self.owners[tail].take();
            // Packed gate fragments belong to physical words, not owner IDs.
            self.words[slot] =
                (self.words[slot] & !FINGERPRINT_MASK) | (self.words[tail] & FINGERPRINT_MASK);
        }
        removed
    }
}

pub(crate) struct RegionMap<K, V, const H: u8> {
    cells: Vec<Cell>,
    overflow: Vec<usize>,
    gates: Vec<u64>,
    arena: Vec<Slot<K, V>>,
    free_head: Option<NonZeroUsize>,
    anchor: Instant,
    pub(crate) next_expiry: Option<Instant>,
    len: usize,
}

impl<K: Eq, V, const H: u8> RegionMap<K, V, H> {
    pub(crate) fn new(capacity: usize) -> Self {
        assert!((1..=4).contains(&H));
        let count = Self::required_cells(capacity);
        Self {
            cells: (0..count).map(|_| Cell::new()).collect(),
            overflow: vec![0; count],
            gates: if H >= 3 {
                vec![GATE_INFINITY; count]
            } else {
                Vec::new()
            },
            arena: Vec::with_capacity(capacity),
            free_head: None,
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

    pub(crate) fn owner(&self, id: usize) -> Option<&Record<K, V>> {
        match self.arena.get(id)? {
            Slot::Occupied(record) => Some(record),
            Slot::Vacant { .. } => None,
        }
    }

    fn owner_mut(&mut self, id: usize) -> &mut Record<K, V> {
        match &mut self.arena[id] {
            Slot::Occupied(record) => record,
            Slot::Vacant { .. } => unreachable!("a located owner is occupied"),
        }
    }

    pub(crate) fn owner_id(&self, at: (usize, usize)) -> Option<usize> {
        self.cells.get(at.0)?.owner(at.1)
    }

    pub(crate) fn get(&self, at: (usize, usize)) -> Option<&Record<K, V>> {
        self.owner(self.owner_id(at)?)
    }

    pub(crate) fn matches<Q: Eq + ?Sized>(&self, at: (usize, usize), hash: u64, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.cells.get(at.0).is_some_and(|cell| {
            cell.fingerprint_matches(at.1, hash)
                && cell
                    .owner(at.1)
                    .and_then(|id| self.owner(id))
                    .is_some_and(|record| record.hash == hash && record.key.borrow() == key)
        })
    }

    pub(crate) fn find<Q: Eq + ?Sized>(&self, hash: u64, key: &Q) -> Option<(usize, usize)>
    where
        K: Borrow<Q>,
    {
        let start = self.home(hash);
        let mut index = start;
        loop {
            let cell = &self.cells[index];
            for slot in 0..CAPACITY {
                if cell.fingerprint_matches(slot, hash)
                    && cell
                        .owner(slot)
                        .and_then(|id| self.owner(id))
                        .is_some_and(|record| record.hash == hash && record.key.borrow() == key)
                {
                    return Some((index, slot));
                }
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

    /// A current-key positive witness. Reuse and reallocation are harmless
    /// because the current slot, full hash and key are checked under the guard.
    pub(crate) fn resolve_owner<Q: Eq + ?Sized>(
        &self,
        hint: Option<usize>,
        hash: u64,
        key: &Q,
    ) -> Option<usize>
    where
        K: Borrow<Q>,
    {
        hint.filter(|&id| {
            self.owner(id)
                .is_some_and(|record| record.hash == hash && record.key.borrow() == key)
        })
        .or_else(|| self.find(hash, key).and_then(|at| self.owner_id(at)))
    }

    fn note_expiry(&mut self, deadline: Option<Instant>) {
        if let Some(deadline) = deadline {
            self.next_expiry = Some(self.next_expiry.map_or(deadline, |d| d.min(deadline)));
        }
    }

    fn encoded_time(&self, time: Instant) -> u64 {
        time.checked_duration_since(self.anchor).map_or(0, |d| {
            d.as_nanos().min(u128::from(GATE_INFINITY - 1)) as u64
        })
    }

    fn encode_deadline(&self, deadline: Option<Instant>) -> u64 {
        deadline.map_or(GATE_INFINITY, |d| self.encoded_time(d))
    }

    fn gate(&self, index: usize) -> u64 {
        if H >= 3 {
            self.gates[index]
        } else {
            self.cells[index].horizon()
        }
    }

    fn set_gate(&mut self, index: usize, gate: u64) {
        if H >= 3 {
            self.gates[index] = gate;
        } else {
            self.cells[index].reset_horizon(gate);
        }
    }

    fn minimum(&self, index: usize) -> Option<Instant> {
        self.cells[index]
            .owners
            .iter()
            .filter_map(|id| {
                id.and_then(|id| self.owner(id.get() - 1))
                    .and_then(|r| r.expires_at)
            })
            .min()
    }

    fn lower_gate(&mut self, index: usize, deadline: Option<Instant>) {
        let encoded = self.encode_deadline(deadline);
        if encoded < self.gate(index) {
            self.set_gate(index, encoded);
        }
    }

    fn refresh_gate(&mut self, index: usize) {
        let minimum = self.minimum(index);
        self.set_gate(index, self.encode_deadline(minimum));
    }

    fn update_gate(&mut self, index: usize, old: Option<Instant>, new: Option<Instant>) {
        let encoded = self.encode_deadline(new);
        let gate = self.gate(index);
        if encoded < gate {
            self.set_gate(index, encoded);
        } else if (H == 1 || H == 3) && encoded > gate && self.encode_deadline(old) == gate {
            self.refresh_gate(index);
        }
    }

    fn place(&mut self, id: usize) {
        let record = self.owner(id).unwrap();
        let hash = record.hash;
        let deadline = record.expires_at;
        let mut index = self.home(hash);
        self.note_expiry(deadline);
        loop {
            if !self.cells[index].is_full() {
                self.cells[index].insert(id, hash);
                self.lower_gate(index, deadline);
                return;
            }
            self.overflow[index] += 1;
            if self.overflow[index] == 1 {
                self.cells[index].set_continuation(true);
            }
            index = (index + 1) & (self.cells.len() - 1);
        }
    }

    /// Reserve every potentially new native slot before durable publication.
    /// Existing sparse IDs are preserved, although native addresses can move.
    pub(crate) fn reserve(&mut self, additional: usize) {
        let vacancies = self.arena.len() - self.len;
        self.arena.reserve(additional.saturating_sub(vacancies));
        let count =
            Self::required_cells(self.len.checked_add(additional).expect("capacity overflow"));
        if count <= self.cells.len() {
            return;
        }
        let replacement = (0..count).map(|_| Cell::new()).collect();
        let old = std::mem::replace(&mut self.cells, replacement);
        self.overflow = vec![0; count];
        self.gates = if H >= 3 {
            vec![GATE_INFINITY; count]
        } else {
            Vec::new()
        };
        self.next_expiry = None;
        for cell in old {
            for id in cell.owners.into_iter().flatten() {
                self.place(id.get() - 1);
            }
        }
    }

    fn allocate(&mut self, record: Record<K, V>) -> usize {
        if let Some(free) = self.free_head {
            let id = free.get() - 1;
            self.free_head = match &self.arena[id] {
                Slot::Vacant { next } => *next,
                Slot::Occupied(_) => unreachable!("free chain contains only vacancies"),
            };
            self.arena[id] = Slot::Occupied(record);
            id
        } else {
            let id = self.arena.len();
            self.arena.push(Slot::Occupied(record));
            id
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
        let id = self.allocate(Record {
            hash,
            key,
            value,
            expires_at,
        });
        self.place(id);
        self.len += 1;
    }

    pub(crate) fn replace(
        &mut self,
        at: (usize, usize),
        value: V,
        expires_at: Option<Instant>,
    ) -> V {
        let id = self.owner_id(at).unwrap();
        let old_deadline = if H == 1 || H == 3 {
            self.owner(id).unwrap().expires_at
        } else {
            None
        };
        self.note_expiry(expires_at);
        let record = self.owner_mut(id);
        record.expires_at = expires_at;
        let old = std::mem::replace(&mut record.value, value);
        self.update_gate(at.0, old_deadline, expires_at);
        old
    }

    pub(crate) fn renew(&mut self, at: (usize, usize), expires_at: Option<Instant>) {
        let id = self.owner_id(at).unwrap();
        let old_deadline = if H == 1 || H == 3 {
            self.owner(id).unwrap().expires_at
        } else {
            None
        };
        self.note_expiry(expires_at);
        self.owner_mut(id).expires_at = expires_at;
        self.update_gate(at.0, old_deadline, expires_at);
    }

    pub(crate) fn remove(&mut self, at: (usize, usize)) -> Record<K, V> {
        self.remove_inner(at, true)
    }

    fn remove_inner(&mut self, at: (usize, usize), repair_gate: bool) -> Record<K, V> {
        let id = self.cells[at.0].remove(at.1);
        let removed = std::mem::replace(
            &mut self.arena[id],
            Slot::Vacant {
                next: self.free_head,
            },
        );
        self.free_head = Some(NonZeroUsize::new(id + 1).unwrap());
        let old = match removed {
            Slot::Occupied(record) => record,
            Slot::Vacant { .. } => unreachable!("removed directory ID is occupied"),
        };
        if repair_gate
            && (H == 1 || H == 3)
            && old.expires_at.is_some()
            && self.encode_deadline(old.expires_at) == self.gate(at.0)
        {
            self.refresh_gate(at.0);
        }
        let mut passed = self.home(old.hash);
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

    pub(crate) fn sweep(&mut self, now: Instant) -> (usize, usize, Vec<Record<K, V>>) {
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
            let minimum = loop {
                let mut due = None;
                let mut minimum = None;
                for slot in 0..CAPACITY {
                    if let Some(record) = self.get((index, slot)) {
                        examined += 1;
                        if let Some(d) = record.expires_at {
                            if d <= now {
                                due = Some(slot);
                                break;
                            }
                            minimum = Some(minimum.map_or(d, |old: Instant| old.min(d)));
                        }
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

    #[cfg(test)]
    pub(crate) fn validate(&self) {
        let mut referenced = vec![false; self.arena.len()];
        let mut expected = vec![0usize; self.cells.len()];
        let mut count = 0;
        for (index, cell) in self.cells.iter().enumerate() {
            let n = cell.len();
            for (slot, id) in cell.owners.iter().enumerate() {
                assert_eq!(id.is_some(), slot < n);
                let Some(id) = id else {
                    continue;
                };
                let id = id.get() - 1;
                assert!(!referenced[id]);
                referenced[id] = true;
                let record = self.owner(id).unwrap();
                assert!(cell.fingerprint_matches(slot, record.hash));
                assert_eq!(self.find(record.hash, &record.key), Some((index, slot)));
                let mut passed = self.home(record.hash);
                while passed != index {
                    expected[passed] += 1;
                    passed = (passed + 1) & (self.cells.len() - 1);
                }
                count += 1;
            }
            assert_eq!(cell.continuation(), self.overflow[index] != 0);
            let exact = self.encode_deadline(self.minimum(index));
            assert!(self.gate(index) <= exact);
            if H == 1 || H == 3 {
                assert_eq!(self.gate(index), exact);
            }
            if H >= 3 {
                assert_eq!(cell.horizon(), GATE_INFINITY);
            }
        }
        assert_eq!(count, self.len);
        assert_eq!(expected, self.overflow);
        let mut free = self.free_head;
        while let Some(id) = free {
            let id = id.get() - 1;
            assert!(!referenced[id]);
            referenced[id] = true;
            free = match &self.arena[id] {
                Slot::Vacant { next } => *next,
                Slot::Occupied(_) => panic!("free chain includes an occupied record"),
            };
        }
        assert!(referenced.into_iter().all(|seen| seen));
    }
}

#[cfg(test)]
mod inherited_gate_checks {
    //! Adapted from the independent C4 gate checks; this adaptation is not a new independent review.
    use super::GATE_INFINITY as HORIZON_INFINITY;
    use super::RegionMap;
    use std::time::{Duration, Instant};

    type Map<const H: u8> = RegionMap<u64, u64, H>;

    fn fixture<const H: u8>() -> (Map<H>, Instant) {
        let mut map = Map::<H>::new(12);
        let anchor = Instant::now() + Duration::from_secs(2);
        // Set the private clock origin before any records or finite hints exist.
        map.anchor = anchor;
        (map, anchor)
    }

    fn at(anchor: Instant, tick: u64) -> Instant {
        anchor
            .checked_add(Duration::from_nanos(tick))
            .expect("the test target must represent the requested Instant offset")
    }

    #[test]
    fn finite_encoding_never_becomes_infinity_and_is_monotone_at_both_clips() {
        let (map, anchor) = fixture::<1>();
        let infinity = HORIZON_INFINITY;
        let cases = [
            (anchor - Duration::from_secs(1), 0),
            (anchor - Duration::from_nanos(1), 0),
            (anchor, 0),
            (at(anchor, 1), 1),
            (at(anchor, 2), 2),
            (at(anchor, infinity - 2), infinity - 2),
            (at(anchor, infinity - 1), infinity - 1),
            (at(anchor, infinity), infinity - 1),
            (at(anchor, infinity + 1), infinity - 1),
            (at(anchor, u64::MAX), infinity - 1),
        ];
        for (instant, expected) in cases {
            assert_eq!(map.encode_deadline(Some(instant)), expected);
            assert_eq!(map.encoded_time(instant), expected);
            assert!(expected < infinity);
        }
        for pair in cases.windows(2) {
            assert!(pair[0].0 <= pair[1].0);
            assert!(map.encoded_time(pair[0].0) <= map.encoded_time(pair[1].0));
        }
        assert_eq!(map.encode_deadline(None), infinity);
    }

    fn exercise_strict_boundaries<const H: u8>() {
        let (mut map, anchor) = fixture::<H>();
        map.insert_absent(1, 0, 11, Some(at(anchor, 10)));
        map.insert_absent(2, 0, 22, None);
        let (examined, due, retired) = map.sweep(at(anchor, 9));
        assert_eq!((examined, due, retired.len()), (0, 0, 0));
        assert_eq!(map.next_expiry, Some(at(anchor, 10)));
        let (_, due, retired) = map.sweep(at(anchor, 10));
        assert_eq!(due, 1);
        assert_eq!(retired.len(), 1);
        assert_eq!((retired[0].key, retired[0].value), (1, 11));
        assert!(map.find(0, &1).is_none());
        assert!(map.find(0, &2).is_some());
        assert_eq!(map.next_expiry, None);
        let (examined, due, retired) = map.sweep(at(anchor, u64::MAX));
        assert_eq!((examined, due, retired.len()), (0, 0, 0));
    }

    #[test]
    fn strict_boundary_expires_at_equality_and_infinity_never_schedules_a_timer() {
        exercise_strict_boundaries::<1>();
        exercise_strict_boundaries::<2>();
        exercise_strict_boundaries::<3>();
        exercise_strict_boundaries::<4>();
    }

    fn exercise_clipped_native_authority<const H: u8>() {
        let (mut map, anchor) = fixture::<H>();
        let deadline = anchor - Duration::from_nanos(1);
        map.insert_absent(1, 0, 11, Some(deadline));
        let (_, due, retired) = map.sweep(anchor - Duration::from_nanos(2));
        assert_eq!(due, 1); // Equal zero encodings do not prove native expiry.
        assert!(retired.is_empty());
        assert_eq!(map.next_expiry, Some(deadline));
        let (_, _, retired) = map.sweep(deadline);
        assert_eq!(retired.len(), 1);

        let maximum = HORIZON_INFINITY;
        let far = at(anchor, maximum + 10);
        map.insert_absent(2, 0, 22, Some(far));
        let (_, due, retired) = map.sweep(at(anchor, maximum));
        assert_eq!(due, 1); // Saturation is also only permission to inspect.
        assert!(retired.is_empty());
        assert_eq!(map.next_expiry, Some(far));
        assert!(map.find(0, &2).is_some());
        let (_, _, retired) = map.sweep(far);
        assert_eq!(retired.len(), 1);
        assert_eq!(retired[0].value, 22);
    }

    #[test]
    fn pre_anchor_and_saturated_matches_consult_authoritative_native_deadlines() {
        exercise_clipped_native_authority::<1>();
        exercise_clipped_native_authority::<2>();
        exercise_clipped_native_authority::<3>();
        exercise_clipped_native_authority::<4>();
    }

    fn exercise_false_scan_charge<const H: u8>() {
        let (mut map, anchor) = fixture::<H>();
        for (key, deadline) in [(0, 10), (1, 20), (2, 30), (3, 40)] {
            map.insert_absent(key, 0, key, Some(at(anchor, deadline)));
        }
        let lazy = H == 2 || H == 4;
        let mut invalidations = 0;
        let mut false_scans = 0;

        map.renew(map.find(0, &0).unwrap(), Some(at(anchor, 50)));
        invalidations += 1;
        let (examined, due, retired) = map.sweep(at(anchor, 15));
        assert!(retired.is_empty());
        assert_eq!(due, usize::from(lazy));
        assert_eq!(examined, if lazy { 4 } else { 0 });
        false_scans += due;
        assert!(false_scans <= invalidations);
        assert_eq!(map.next_expiry, Some(at(anchor, 20)));
        let (examined, due, retired) = map.sweep(at(anchor, 16));
        assert_eq!((examined, due, retired.len()), (0, 0, 0));

        let _removed = map.remove(map.find(0, &1).unwrap());
        invalidations += 1;
        let (examined, due, retired) = map.sweep(at(anchor, 25));
        assert!(retired.is_empty());
        assert_eq!(due, usize::from(lazy));
        assert_eq!(examined, if lazy { 3 } else { 0 });
        false_scans += due;
        assert!(false_scans <= invalidations);
        assert_eq!(map.next_expiry, Some(at(anchor, 30)));
        let (examined, due, retired) = map.sweep(at(anchor, 26));
        assert_eq!((examined, due, retired.len()), (0, 0, 0));

        // Lowering a future deadline must also lower the shard hint and cell gate.
        map.renew(map.find(0, &2).unwrap(), Some(at(anchor, 27)));
        assert_eq!(map.next_expiry, Some(at(anchor, 27)));
        let (_, _, retired) = map.sweep(at(anchor, 27));
        assert_eq!(retired.len(), 1);
        assert_eq!(retired[0].key, 2);

        map.renew(map.find(0, &3).unwrap(), None);
        invalidations += 1;
        let (_, due, retired) = map.sweep(at(anchor, 45));
        assert!(retired.is_empty());
        assert_eq!(due, usize::from(lazy));
        false_scans += due;
        assert!(false_scans <= invalidations);
        assert_eq!(map.next_expiry, Some(at(anchor, 50)));

        map.replace(map.find(0, &0).unwrap(), 100, None);
        invalidations += 1;
        let (_, due, retired) = map.sweep(at(anchor, 60));
        assert!(retired.is_empty());
        assert_eq!(due, usize::from(lazy));
        false_scans += due;
        assert_eq!(false_scans, if lazy { invalidations } else { 0 });
        assert_eq!(map.next_expiry, None);
        let (examined, due, retired) = map.sweep(at(anchor, 61));
        assert_eq!((examined, due, retired.len()), (0, 0, 0));
        map.validate();
    }

    #[test]
    fn unclipped_false_scans_charge_distinct_invalidations_and_refresh_once() {
        exercise_false_scan_charge::<1>();
        exercise_false_scan_charge::<2>();
        exercise_false_scan_charge::<3>();
        exercise_false_scan_charge::<4>();
    }

    fn exercise_coalesced_mutations<const H: u8>() {
        let (mut map, anchor) = fixture::<H>();
        for (key, deadline) in [(0, 10), (1, 20), (2, 30), (3, 40)] {
            map.insert_absent(key, 0, key, Some(at(anchor, deadline)));
        }
        map.renew(map.find(0, &0).unwrap(), Some(at(anchor, 50)));
        let _removed = map.remove(map.find(0, &1).unwrap());
        map.renew(map.find(0, &2).unwrap(), None);
        let (_, due, retired) = map.sweep(at(anchor, 35));
        assert!(retired.is_empty());
        assert_eq!(due, usize::from(H == 2 || H == 4));
        assert_eq!(map.next_expiry, Some(at(anchor, 40)));
        let (examined, due, retired) = map.sweep(at(anchor, 36));
        assert_eq!((examined, due, retired.len()), (0, 0, 0));
    }

    #[test]
    fn multiple_invalidations_can_share_one_observation_repair() {
        exercise_coalesced_mutations::<1>();
        exercise_coalesced_mutations::<2>();
        exercise_coalesced_mutations::<3>();
        exercise_coalesced_mutations::<4>();
    }
}
