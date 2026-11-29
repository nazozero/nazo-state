//! Direct native storage with the frozen four-slot routing and expiry contract.
//!
//! Every movement happens under the region's exclusive guard. In particular,
//! `place` reads the incoming native deadline and lowers the destination gate
//! during the same relocation pass. No opaque container moves records behind
//! this maintenance, and no numeric coordinate grants a native borrow.
use std::borrow::Borrow;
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

// This has the C5 four-word observation vector but native records live here.
// It is deliberately NOT asserted to occupy one cache line. Wide inline values
// enlarge the stride and every growth/tail-fill moves their real native bytes.
#[repr(align(64))]
struct Cell<K, V> {
    words: [u64; CAPACITY],
    records: [Option<Record<K, V>>; CAPACITY],
}
impl<K, V> Cell<K, V> {
    fn new() -> Self {
        let mut words = [0; CAPACITY];
        for (index, word) in words.iter_mut().enumerate() {
            *word = ((GATE_INFINITY >> (16 * index)) & 0xffff) << 48;
        }
        Self {
            words,
            records: std::array::from_fn(|_| None),
        }
    }
    fn len(&self) -> usize {
        self.records.iter().filter(|r| r.is_some()).count()
    }
    fn is_full(&self) -> bool {
        self.records[CAPACITY - 1].is_some()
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
    fn insert(&mut self, record: Record<K, V>) {
        let destination = self.len();
        self.words[destination] =
            (self.words[destination] & !FINGERPRINT_MASK) | (record.hash & FINGERPRINT_MASK);
        self.records[destination] = Some(record);
    }
    fn remove(&mut self, slot: usize) -> Record<K, V> {
        let tail = self.len() - 1;
        let removed = self.records[slot].take().unwrap();
        if slot != tail {
            self.records[slot] = self.records[tail].take();
            // Gate fragments belong to physical words, not moving records.
            self.words[slot] =
                (self.words[slot] & !FINGERPRINT_MASK) | (self.words[tail] & FINGERPRINT_MASK);
        }
        removed
    }
}

/// Observation of constructed vector capacities, not allocator usable bytes.
/// Store-level aggregation locks shards separately and is not one atomic snapshot.
#[derive(Default, Debug, Clone, Copy)]
pub struct StorageStats {
    pub resident_records: usize,
    pub physical_cells: usize,
    pub cell_capacity: usize,
    pub cell_stride_bytes: usize,
    pub cell_capacity_bytes: usize,
    pub auxiliary_capacity_bytes: usize,
}

pub(crate) struct RegionMap<K, V, const H: u8> {
    cells: Vec<Cell<K, V>>,
    overflow: Vec<usize>,
    gates: Vec<u64>,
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
    pub(crate) fn storage_stats(&self) -> StorageStats {
        let stride = std::mem::size_of::<Cell<K, V>>();
        StorageStats {
            resident_records: self.len,
            physical_cells: self.cells.len(),
            cell_capacity: self.cells.capacity(),
            cell_stride_bytes: stride,
            cell_capacity_bytes: self.cells.capacity() * stride,
            auxiliary_capacity_bytes: self.overflow.capacity() * std::mem::size_of::<usize>()
                + self.gates.capacity() * std::mem::size_of::<u64>(),
        }
    }
    pub(crate) fn get(&self, at: (usize, usize)) -> Option<&Record<K, V>> {
        self.cells.get(at.0)?.records.get(at.1)?.as_ref()
    }
    pub(crate) fn matches<Q: Eq + ?Sized>(&self, at: (usize, usize), hash: u64, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.cells.get(at.0).is_some_and(|cell| {
            cell.fingerprint_matches(at.1, hash)
                && cell
                    .records
                    .get(at.1)
                    .and_then(Option::as_ref)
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
                    && cell.records[slot]
                        .as_ref()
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
            .records
            .iter()
            .filter_map(|r| r.as_ref().and_then(|r| r.expires_at))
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
    fn place(&mut self, record: Record<K, V>) {
        let mut index = self.home(record.hash);
        // Actual native arrival evidence, read once and interpreted under this
        // map's anchor. Growth preserves the anchor, but does not copy old gates.
        let deadline = record.expires_at;
        self.note_expiry(deadline);
        loop {
            if !self.cells[index].is_full() {
                self.cells[index].insert(record);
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
    /// Prepare all capacity before durable publication, while the region guard
    /// excludes native borrows. Arrivals rebuild destination gates in one pass.
    pub(crate) fn reserve(&mut self, additional: usize) {
        let count =
            Self::required_cells(self.len.checked_add(additional).expect("capacity overflow"));
        if count <= self.cells.len() {
            return;
        }
        let replacement = (0..count).map(|_| Cell::new()).collect();
        let overflow = vec![0; count];
        let gates = if H >= 3 {
            vec![GATE_INFINITY; count]
        } else {
            Vec::new()
        };
        let mut old = std::mem::replace(&mut self.cells, replacement);
        self.overflow = overflow;
        self.gates = gates;
        self.next_expiry = None;
        // Iterate old cells by reference: moving an entire wide Cell into an
        // iterator would add avoidable staging of every inline payload.
        for cell in &mut old {
            for record in &mut cell.records {
                if let Some(record) = record.take() {
                    self.place(record);
                }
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
        self.place(Record {
            hash,
            key,
            value,
            expires_at,
        });
        self.len += 1;
    }
    pub(crate) fn replace(
        &mut self,
        at: (usize, usize),
        value: V,
        expires_at: Option<Instant>,
    ) -> V {
        let old_deadline = if H == 1 || H == 3 {
            self.get(at).unwrap().expires_at
        } else {
            None
        };
        self.note_expiry(expires_at);
        let record = self.cells[at.0].records[at.1].as_mut().unwrap();
        record.expires_at = expires_at;
        let old = std::mem::replace(&mut record.value, value);
        self.update_gate(at.0, old_deadline, expires_at);
        old
    }
    pub(crate) fn renew(&mut self, at: (usize, usize), expires_at: Option<Instant>) {
        let old_deadline = if H == 1 || H == 3 {
            self.get(at).unwrap().expires_at
        } else {
            None
        };
        self.note_expiry(expires_at);
        self.cells[at.0].records[at.1].as_mut().unwrap().expires_at = expires_at;
        self.update_gate(at.0, old_deadline, expires_at);
    }
    pub(crate) fn remove(&mut self, at: (usize, usize)) -> Record<K, V> {
        self.remove_inner(at, true)
    }
    fn remove_inner(&mut self, at: (usize, usize), repair_gate: bool) -> Record<K, V> {
        // Tail-fill moves only within the same membership set. Removing its
        // old minimum may stale the lazy bound, but can never make it too high.
        let old = self.cells[at.0].remove(at.1);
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
        let mut expected = vec![0usize; self.cells.len()];
        let mut count = 0;
        for (index, cell) in self.cells.iter().enumerate() {
            let n = cell.len();
            for (slot, record) in cell.records.iter().enumerate() {
                assert_eq!(record.is_some(), slot < n);
                let Some(record) = record else {
                    continue;
                };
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
    }
}

#[cfg(test)]
#[path = "inherited_gate_checks.rs"]
mod inherited_gate_checks;

#[cfg(test)]
mod direct_relocation_tests {
    use super::*;
    use std::marker::PhantomPinned;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Native {
        id: u64,
        bytes: [u8; 4096],
        drops: Arc<AtomicUsize>,
        _pin: PhantomPinned,
    }
    impl Drop for Native {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn movement<const H: u8>() {
        let drops = Arc::new(AtomicUsize::new(0));
        let mut map = RegionMap::<u64, Native, H>::new(0);
        let anchor = Instant::now();
        map.anchor = anchor;
        // Some distinct full hashes share a home before growth and separate
        // after growth; others collide completely. All native payloads are
        // deliberately non-Clone and !Unpin with substantial inline storage.
        for id in 0..65_u64 {
            let hash = if id % 3 == 0 { 0 } else { id * 4 };
            map.insert_absent(
                id,
                hash,
                Native {
                    id,
                    bytes: [id as u8; 4096],
                    drops: Arc::clone(&drops),
                    _pin: PhantomPinned,
                },
                (id % 7 == 0).then_some(anchor + Duration::from_nanos(id + 1)),
            );
            map.validate();
        }
        let old_cells = map.cells.len();
        map.reserve(1024);
        assert!(map.cells.len() > old_cells);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        map.validate();
        for id in 0..65_u64 {
            let hash = if id % 3 == 0 { 0 } else { id * 4 };
            let record = map.get(map.find(hash, &id).unwrap()).unwrap();
            assert_eq!(record.value.id, id);
            assert_eq!(record.value.bytes, [id as u8; 4096]);
        }
        let (_, _, retired) = map.sweep(anchor + Duration::from_nanos(70));
        assert_eq!(retired.len(), 10);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        map.validate();
        drop(retired);
        assert_eq!(drops.load(Ordering::Relaxed), 10);
        // Tail fill consumes one owner and moves one survivor, never clones it.
        let removed = map.remove(map.find(4, &1).unwrap());
        assert_eq!(removed.value.id, 1);
        map.validate();
        assert_eq!(drops.load(Ordering::Relaxed), 10);
        drop(removed);
        assert_eq!(drops.load(Ordering::Relaxed), 11);
        drop(map);
        assert_eq!(drops.load(Ordering::Relaxed), 65);
    }
    #[test]
    fn real_native_relocation_preserves_expiry_exact_keys_and_unique_death() {
        movement::<1>();
        movement::<2>();
        movement::<3>();
        movement::<4>();
    }

    #[test]
    fn tail_fill_keeps_gate_fragments_at_physical_words() {
        for gate in [
            0,
            1,
            0xffff,
            0x10000,
            (1u64 << 31) + 3,
            (1u64 << 47) + 7,
            GATE_INFINITY,
        ] {
            for continuation in [false, true] {
                let mut cell = Cell::<u64, u64>::new();
                cell.set_continuation(continuation);
                cell.reset_horizon(gate);
                for id in 0..4_u64 {
                    cell.insert(Record {
                        hash: id + 7,
                        key: id,
                        value: id,
                        expires_at: None,
                    });
                    assert_eq!(cell.horizon(), gate);
                }
                assert_eq!(cell.remove(1).key, 1);
                assert_eq!(cell.records[1].as_ref().unwrap().key, 3);
                assert!(cell.fingerprint_matches(1, 10));
                assert_eq!(cell.horizon(), gate);
                assert_eq!(cell.continuation(), continuation);
                cell.set_continuation(!continuation);
                assert_eq!(cell.remove(0).key, 0);
                assert_eq!(cell.remove(1).key, 3);
                assert_eq!(cell.remove(0).key, 2);
                assert_eq!(cell.len(), 0);
                assert_eq!(cell.horizon(), gate);
                assert_eq!(cell.continuation(), !continuation);
            }
        }
    }

    #[test]
    fn missing_incoming_gate_evidence_is_an_executable_counterexample() {
        let mut map = RegionMap::<u64, u64, 4>::new(4);
        let anchor = Instant::now();
        map.anchor = anchor;
        map.insert_absent(1, 0, 11, Some(anchor + Duration::from_nanos(30)));
        let source = map.find(0, &1).unwrap();
        let destination = 1;
        // Deliberately simulate an opaque relocation that updates native
        // membership but omits the actual incoming deadline observation.
        let record = map.cells[source.0].remove(source.1);
        map.cells[destination].insert(record);
        map.set_gate(source.0, GATE_INFINITY);
        map.set_gate(destination, 100);
        assert!(map.gate(destination) > map.encode_deadline(map.minimum(destination)));
        let (_, _, retired) = map.sweep(anchor + Duration::from_nanos(50));
        assert!(retired.is_empty()); // A real due record was incorrectly skipped.
        assert_eq!(map.cells[destination].records[0].as_ref().unwrap().key, 1);
        // The production path place() always performs this missing observation.
        map.lower_gate(destination, Some(anchor + Duration::from_nanos(30)));
        assert_eq!(map.gate(destination), 30);
    }

    #[test]
    fn native_stride_and_retained_capacity_are_explicit_costs() {
        use std::mem::size_of;
        let mut map = RegionMap::<u64, [u8; 4096], 4>::new(16);
        for id in 0..16 {
            map.insert_absent(id, id, [id as u8; 4096], None);
        }
        let capacity = map.cells.capacity();
        for id in 0..16 {
            let _removed = map.remove(map.find(id, &id).unwrap());
        }
        assert_eq!(map.len(), 0);
        assert_eq!(map.cells.capacity(), capacity);
        assert!(size_of::<Cell<u64, [u8; 4096]>>() >= 4 * 4096);
        eprintln!(
            "direct_native_layout pointer={} cell_u64={} record_u64={} cell_4096={} record_4096={} retained_empty_cells={}",
            size_of::<usize>(),
            size_of::<Cell<u64, u64>>(),
            size_of::<Record<u64, u64>>(),
            size_of::<Cell<u64, [u8; 4096]>>(),
            size_of::<Record<u64, [u8; 4096]>>(),
            capacity
        );
    }
}
