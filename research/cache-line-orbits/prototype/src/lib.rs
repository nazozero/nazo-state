//! Research fixture for compiled physical orbits and an explicit-word control.
//! Full keys and native values are owned exactly once. Hash equality is never
//! key equality. Routing/overflow counters and Box ownership are prior art.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

pub mod certificate_cell;
pub mod certificate_map;
pub mod orbit_cell;
pub mod word_map;
pub use certificate_map::CertificateMap;
pub use word_map::WordMap;

use orbit_cell::{OrbitCell, Work};
use std::borrow::Borrow;
use std::hash::{BuildHasher, Hash};
use std::time::Instant;

struct Node<K, V> {
    key: K,
    value: V,
    deadline: Option<Instant>,
    next: Option<Box<Node<K, V>>>,
}

impl<K, V> Node<K, V> {
    #[inline]
    fn live(&self) -> bool {
        self.deadline
            .is_none_or(|deadline| Instant::now() < deadline)
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct WriteWork {
    pub survivor_transfers: u64,
    pub modeled_descriptor_store_bytes: u64,
    pub overflow_counter_updates: u64,
    pub allocations: u64,
    pub rehashes: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub directory_bytes: usize,
    pub overflow_bytes: usize,
    /// Requested allocation payload; excludes malloc overhead and key buffers.
    pub node_bytes: usize,
    pub nodes: usize,
    pub hash_fibres: usize,
    pub cell_count: usize,
}

/// An owning exact-key map used to test local representations. `ORBIT=true`
/// omits the low hash bit from each word and recovers it from the arrangement.
/// Its spare word bit carries the continuation flag. `ORBIT=false` is an
/// identical-sized explicit full-hash control, using the side counter on misses.
/// Both use classic group probing and exact overflow accounting, not a newly
/// claimed routing algorithm. `len` counts resident records, including expired.
pub struct LineMap<K, V, S, const ORBIT: bool, const RESIDUE: bool = false> {
    cells: Vec<OrbitCell<Box<Node<K, V>>, ORBIT>>,
    overflow: Vec<usize>,
    records: usize,
    fibres: usize,
    hash_builder: S,
    work: WriteWork,
}

pub type OrbitMap<K, V, S> = LineMap<K, V, S, true>;
pub type ExplicitMap<K, V, S> = LineMap<K, V, S, false>;
/// Strong control: discard the unused low fingerprint bit; full keys stay exact.
pub type ResidueMap<K, V, S> = LineMap<K, V, S, false, true>;

impl<K, V, S, const ORBIT: bool, const RESIDUE: bool> LineMap<K, V, S, ORBIT, RESIDUE> {
    pub fn with_capacity_and_hasher(capacity: usize, hash_builder: S) -> Self {
        let cells = capacity
            .div_ceil(3)
            .max(1)
            .checked_next_power_of_two()
            .expect("capacity overflow");
        Self {
            cells: (0..cells).map(|_| OrbitCell::new()).collect(),
            overflow: vec![0; cells],
            records: 0,
            fibres: 0,
            hash_builder,
            work: WriteWork::default(),
        }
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
                * std::mem::size_of::<OrbitCell<Box<Node<K, V>>, ORBIT>>(),
            overflow_bytes: self.overflow.capacity() * std::mem::size_of::<usize>(),
            node_bytes: self.records * std::mem::size_of::<Node<K, V>>(),
            nodes: self.records,
            hash_fibres: self.fibres,
            cell_count: self.cells.len(),
        }
    }

    #[inline]
    fn home(&self, hash: u64) -> usize {
        // Routing depends only on the residue. The unused bit is deliberately
        // omitted in the strong control instead of artificially made necessary.
        let residue = hash >> 1;
        ((residue ^ (residue >> 32)) as usize) & (self.cells.len() - 1)
    }

    #[inline]
    fn continuation(&self, index: usize) -> bool {
        if ORBIT || RESIDUE {
            self.cells[index].residues[0] >> 63 != 0
        } else {
            self.overflow[index] != 0
        }
    }

    #[inline]
    fn refresh_flag(&mut self, index: usize) {
        if ORBIT || RESIDUE {
            self.cells[index].residues[0] = (self.cells[index].residues[0] & (u64::MAX >> 1))
                | (u64::from(self.overflow[index] != 0) << 63);
        }
    }

    #[inline]
    fn account(&mut self, work: Work) {
        self.work.survivor_transfers += u64::from(work.survivor_transfers);
        self.work.modeled_descriptor_store_bytes += work.modeled_store_bytes as u64;
    }

    #[inline]
    fn matching_mask(&self, index: usize, residue: u64) -> u8 {
        let cell = &self.cells[index];
        if RESIDUE {
            let q = u64::MAX >> 1;
            (u8::from(cell.residues[0] & q == residue)
                | (u8::from(cell.residues[1] & q == residue) << 1)
                | (u8::from(cell.residues[2] & q == residue) << 2)
                | (u8::from(cell.residues[3] & q == residue) << 3))
                & cell.occupancy()
        } else {
            cell.matching_mask(residue)
        }
    }

    fn hash_slot(&self, hash: u64) -> Option<(usize, usize)> {
        let mut index = self.home(hash);
        let start = index;
        loop {
            let cell = &self.cells[index];
            let slot = if ORBIT {
                cell.find_index(hash >> 1, (hash & 1) as u8)
            } else {
                let mask = self.matching_mask(index, if RESIDUE { hash >> 1 } else { hash });
                (mask != 0).then(|| mask.trailing_zeros() as usize)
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

    fn place_fibre(&mut self, hash: u64, node: Box<Node<K, V>>) {
        let mut index = self.home(hash);
        loop {
            if self.cells[index].len() < 4 {
                if ORBIT {
                    let work = match self.cells[index].insert(hash >> 1, (hash & 1) as u8, node) {
                        Ok(work) => work,
                        Err(_) => panic!("internal duplicate hash fibre"),
                    };
                    self.account(work);
                } else {
                    let cell = &mut self.cells[index];
                    let slot = cell.slots.iter().position(Option::is_none).unwrap();
                    cell.residues[slot] = if RESIDUE { hash >> 1 } else { hash };
                    cell.slots[slot] = Some(node);
                    self.work.modeled_descriptor_store_bytes += 16;
                }
                self.refresh_flag(index);
                self.fibres += 1;
                return;
            }
            self.overflow[index] += 1;
            self.work.overflow_counter_updates += 1;
            self.refresh_flag(index);
            index = (index + 1) & (self.cells.len() - 1);
        }
    }

    fn rebuild(&mut self, cells: usize) {
        let replacement = (0..cells).map(|_| OrbitCell::new()).collect();
        let old = std::mem::replace(&mut self.cells, replacement);
        self.overflow = vec![0; cells];
        self.fibres = 0;
        self.work.rehashes += 1;
        for mut cell in old {
            if ORBIT {
                for (residue, home, node) in cell.into_entries().into_iter().flatten() {
                    self.place_fibre((residue << 1) | u64::from(home), node);
                }
            } else {
                for i in 0..4 {
                    if let Some(node) = cell.slots[i].take() {
                        let hash = if RESIDUE {
                            (cell.residues[i] & (u64::MAX >> 1)) << 1
                        } else {
                            cell.residues[i]
                        };
                        self.place_fibre(hash, node);
                    }
                }
            }
        }
    }

    pub fn reserve(&mut self, additional: usize) {
        let needed = self
            .fibres
            .checked_add(additional)
            .expect("capacity overflow")
            .div_ceil(3)
            .max(1)
            .checked_next_power_of_two()
            .expect("capacity overflow");
        if needed > self.cells.len() {
            self.rebuild(needed);
        }
    }

    /// Rebuilds only descriptors. The address of every surviving K/V is stable.
    pub fn shrink_to_fit(&mut self) {
        let needed = self.fibres.div_ceil(3).max(1).next_power_of_two();
        if needed < self.cells.len() {
            self.rebuild(needed);
        }
    }

    fn take_single_fibre(&mut self, hash: u64, index: usize, slot: usize) -> Box<Node<K, V>> {
        let result = if ORBIT {
            let (node, work) = self.cells[index].remove(hash >> 1, (hash & 1) as u8);
            self.account(work);
            node.unwrap()
        } else {
            let node = self.cells[index].slots[slot].take().unwrap();
            self.cells[index].residues[slot] = 0;
            self.work.modeled_descriptor_store_bytes += 16;
            node
        };
        let mut passed = self.home(hash);
        while passed != index {
            self.overflow[passed] -= 1;
            self.work.overflow_counter_updates += 1;
            self.refresh_flag(passed);
            passed = (passed + 1) & (self.cells.len() - 1);
        }
        self.refresh_flag(index);
        self.fibres -= 1;
        result
    }
}

impl<K: Hash + Eq, V, S: BuildHasher, const ORBIT: bool, const RESIDUE: bool>
    LineMap<K, V, S, ORBIT, RESIDUE>
{
    #[inline]
    pub fn get<Q: ?Sized + Hash + Eq>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.get_hashed(key, self.hash_builder.hash_one(key))
    }

    /// Hash must be computed by this map's builder. Used for diagnostic ablations.
    #[inline]
    pub fn get_hashed<Q: ?Sized + Eq>(&self, key: &Q, hash: u64) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        let residue = if ORBIT || RESIDUE { hash >> 1 } else { hash };
        let mut index = self.home(hash);
        let start = index;
        loop {
            let cell = &self.cells[index];
            let mut mask = self.matching_mask(index, residue);
            // The exact key settles the query. A read need not decode the
            // omitted hash bit or touch the 79-state representation tables.
            while mask != 0 {
                let slot = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let mut node = cell.get_slot(slot).map(Box::as_ref);
                while let Some(record) = node {
                    if record.key.borrow() == key {
                        return record.live().then_some(&record.value);
                    }
                    node = record.next.as_deref();
                }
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

    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.insert_deadline(key, value, None)
    }

    pub fn insert_until(&mut self, key: K, value: V, deadline: Instant) -> Option<V> {
        self.insert_deadline(key, value, Some(deadline))
    }

    fn insert_deadline(&mut self, key: K, value: V, deadline: Option<Instant>) -> Option<V> {
        let hash = self.hash_builder.hash_one(&key);
        if let Some((index, slot)) = self.hash_slot(hash) {
            let head = self.cells[index].slots[slot].as_mut().unwrap();
            let mut cursor = Some(head.as_mut());
            while let Some(record) = cursor {
                if record.key == key {
                    let live = record.live();
                    record.deadline = deadline;
                    let old = std::mem::replace(&mut record.value, value);
                    return if live { Some(old) } else { None };
                }
                cursor = record.next.as_deref_mut();
            }
            // Same 64-bit hash, distinct full key. Keep an exact collision fibre.
            let node = Box::new(Node {
                key,
                value,
                deadline,
                next: None,
            });
            let old = self.cells[index].slots[slot].replace(node);
            self.cells[index].slots[slot].as_mut().unwrap().next = old;
            self.records += 1;
            self.work.allocations += 1;
            return None;
        }
        self.reserve(1);
        let node = Box::new(Node {
            key,
            value,
            deadline,
            next: None,
        });
        self.place_fibre(hash, node);
        self.records += 1;
        self.work.allocations += 1;
        None
    }

    pub fn remove<Q: ?Sized + Hash + Eq>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let hash = self.hash_builder.hash_one(key);
        let (index, slot) = self.hash_slot(hash)?;
        let head = self.cells[index].slots[slot].as_ref().unwrap();
        if head.next.is_none() {
            if head.key.borrow() != key {
                return None;
            }
            let node = self.take_single_fibre(hash, index, slot);
            self.records -= 1;
            let live = node.live();
            return if live { Some(node.value) } else { None };
        }
        let mut cursor = &mut self.cells[index].slots[slot];
        while cursor.is_some() {
            if cursor.as_ref().unwrap().key.borrow() == key {
                let mut node = cursor.take().unwrap();
                *cursor = node.next.take();
                self.records -= 1;
                let live = node.live();
                return if live { Some(node.value) } else { None };
            }
            cursor = &mut cursor.as_mut().unwrap().next;
        }
        None
    }

    /// Stage the FnOnce result before changing the logical map. A panicking
    /// closure leaves the old value, deadline and placement untouched.
    pub fn update<R>(&mut self, key: K, change: impl FnOnce(Option<&V>) -> (Option<V>, R)) -> R {
        let (value, result) = change(self.get(&key));
        match value {
            Some(value) => {
                self.insert(key, value);
            }
            None => {
                self.remove(&key);
            }
        }
        result
    }

    /// Full structural check used outside timed loops. It recomputes all exact
    /// overflow obligations and rechecks complete hash fibres and native keys.
    pub fn validate(&self) {
        let mut expected = vec![0usize; self.cells.len()];
        let mut records = 0;
        let mut fibres = 0;
        for (index, cell) in self.cells.iter().enumerate() {
            let homes = if ORBIT { cell.decoded_homes() } else { 0 };
            for slot in 0..4 {
                if let Some(head) = &cell.slots[slot] {
                    fibres += 1;
                    let hash = if ORBIT {
                        ((cell.residues[slot] & (u64::MAX >> 1)) << 1)
                            | u64::from((homes >> slot) & 1)
                    } else if RESIDUE {
                        (cell.residues[slot] & (u64::MAX >> 1)) << 1
                    } else {
                        cell.residues[slot]
                    };
                    let mut node = Some(head.as_ref());
                    while let Some(record) = node {
                        let actual = self.hash_builder.hash_one(&record.key);
                        if RESIDUE {
                            assert_eq!(actual >> 1, hash >> 1);
                        } else {
                            assert_eq!(actual, hash);
                        }
                        let mut other = record.next.as_deref();
                        while let Some(candidate) = other {
                            assert!(record.key != candidate.key, "duplicate exact key");
                            other = candidate.next.as_deref();
                        }
                        records += 1;
                        node = record.next.as_deref();
                    }
                    assert_eq!(self.hash_slot(hash), Some((index, slot)));
                    let mut passed = self.home(hash);
                    while passed != index {
                        expected[passed] += 1;
                        passed = (passed + 1) & (self.cells.len() - 1);
                    }
                }
            }
            if ORBIT || RESIDUE {
                assert_eq!(self.continuation(index), self.overflow[index] != 0);
            }
        }
        assert_eq!(self.overflow, expected);
        assert_eq!(self.records, records);
        assert_eq!(self.fibres, fibres);
    }
}

impl<K, V, S, const ORBIT: bool, const RESIDUE: bool> Drop for LineMap<K, V, S, ORBIT, RESIDUE> {
    fn drop(&mut self) {
        // An adversarial hash may form a long fibre. Avoid recursive list drop.
        for cell in &mut self.cells {
            for slot in &mut cell.slots {
                let mut next = slot.take();
                while let Some(mut node) = next {
                    next = node.next.take();
                }
            }
        }
    }
}
