//! A shared witness pair for routing and exact expiration minima.
//!
//! At occupancy >= 2, the first pair both encodes continuation by exact identity
//! order and contains an owner attaining the cell's earliest deadline. The
//! cell stores no independent length, continuation bit or minimum. Owners are
//! boxed so moving a descriptor does not move its native record. Mutation and
//! borrowing require the caller's exclusion; this module is not a publication
//! protocol. See representation-review.md for the proof and cost boundary.

use std::borrow::Borrow;
use std::cmp::Ordering;
use std::time::Instant;

pub const CELL_CAPACITY: usize = 4;

#[derive(Debug)]
pub struct Record<K, V> {
    pub hash: u64,
    pub key: K,
    pub value: V,
    pub expires_at: Option<Instant>,
}

/// Source-level accounting, not hardware-retired instructions or cache misses.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Work {
    pub survivor_moves: usize,
    pub deadline_reads: usize,
}

/// Exactly 64 bytes on a target with eight-byte pointers and u64 alignment.
/// The alignment is explicit; native pointee allocations are additional.
#[repr(align(64))]
pub struct JointCell<K, V, const FUSED: bool = true> {
    words: [u64; CELL_CAPACITY],
    owners: [Option<Box<Record<K, V>>>; CELL_CAPACITY],
}

fn earlier(a: Option<Instant>, b: Option<Instant>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a < b,
        (Some(_), None) => true,
        _ => false,
    }
}

impl<K: Ord, V, const FUSED: bool> JointCell<K, V, FUSED> {
    pub fn new(continuation: bool) -> Self {
        let mut words = [0; CELL_CAPACITY];
        words[0] = u64::from(continuation);
        Self {
            words,
            owners: std::array::from_fn(|_| None),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.owners.iter().filter(|owner| owner.is_some()).count()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.owners[0].is_none() && self.owners[1].is_none()
    }

    #[inline]
    pub fn is_full(&self) -> bool {
        self.owners[CELL_CAPACITY - 1].is_some()
    }

    #[inline]
    pub fn get(&self, index: usize) -> Option<&Record<K, V>> {
        self.owners.get(index)?.as_deref()
    }

    /// A candidate position remains untrusted until both hash and full key
    /// match under the current caller-held guard. No raw pointer is cached.
    #[inline]
    pub fn matches<Q: Eq + ?Sized>(&self, index: usize, hash: u64, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        index < CELL_CAPACITY
            && self.words[index] == hash
            && self.owners[index]
                .as_ref()
                .is_some_and(|record| record.key.borrow() == key)
    }

    #[inline]
    pub fn find_index<Q: Eq + ?Sized>(&self, hash: u64, key: &Q) -> Option<usize>
    where
        K: Borrow<Q>,
    {
        (0..CELL_CAPACITY).find(|&index| self.matches(index, hash, key))
    }

    fn identity_cmp(&self, left: usize, right: usize) -> Ordering {
        self.words[left].cmp(&self.words[right]).then_with(|| {
            self.owners[left]
                .as_ref()
                .unwrap()
                .key
                .cmp(&self.owners[right].as_ref().unwrap().key)
        })
    }

    fn incoming_cmp(&self, incoming: &Record<K, V>, right: usize) -> Ordering {
        incoming
            .hash
            .cmp(&self.words[right])
            .then_with(|| incoming.key.cmp(&self.owners[right].as_ref().unwrap().key))
    }

    #[inline]
    pub fn continuation(&self) -> bool {
        match (self.owners[0].is_some(), self.owners[1].is_some()) {
            (true, true) => self.identity_cmp(0, 1).is_lt(),
            (true, false) => false,
            (false, true) => true,
            (false, false) => self.words[0] != 0,
        }
    }

    /// Reads at most two boxed deadlines. None means no finite deadline.
    /// This is a current exact minimum, not a prediction after future changes.
    #[inline]
    pub fn minimum(&self) -> Option<Instant> {
        if !FUSED {
            return self
                .entries()
                .filter_map(|(_, record)| record.expires_at)
                .min();
        }
        let left = self.owners[0].as_ref().and_then(|r| r.expires_at);
        let right = self.owners[1].as_ref().and_then(|r| r.expires_at);
        if earlier(right, left) { right } else { left }
    }

    fn move_into_hole(&mut self, source: usize, destination: usize) {
        debug_assert!(self.owners[destination].is_none());
        debug_assert!(self.owners[source].is_some());
        self.words[destination] = self.words[source];
        self.owners[destination] = self.owners[source].take();
    }

    fn swap_descriptors(&mut self, left: usize, right: usize) {
        self.words.swap(left, right);
        self.owners.swap(left, right);
    }

    pub fn set_continuation(&mut self, continuation: bool) -> Work {
        if self.continuation() == continuation {
            return Work::default();
        }
        let moves = match self.len() {
            0 => {
                self.words[0] = u64::from(continuation);
                0
            }
            1 => {
                self.move_into_hole(usize::from(!continuation), usize::from(continuation));
                1
            }
            _ => {
                self.swap_descriptors(0, 1);
                2
            }
        };
        Work {
            survivor_moves: moves,
            deadline_reads: 0,
        }
    }

    /// Rejects an existing exact key or a full cell and returns the incoming
    /// owner unchanged. At most one old descriptor moves on acceptance.
    pub fn insert(&mut self, record: Box<Record<K, V>>) -> Result<Work, Box<Record<K, V>>> {
        if self.is_full() || self.find_index(record.hash, &record.key).is_some() {
            return Err(record);
        }
        let n = self.len();
        let bit = self.continuation();
        let mut work = Work::default();
        let destination = match n {
            0 => usize::from(bit),
            1 => {
                let old = usize::from(bit);
                let new = usize::from(self.incoming_cmp(&record, old).is_lt() ^ bit);
                if old == new {
                    self.move_into_hole(old, 1 - old);
                    work.survivor_moves = 1;
                }
                new
            }
            _ => {
                work.deadline_reads = if FUSED { 2 } else { 0 };
                if FUSED && earlier(record.expires_at, self.minimum()) {
                    let target = usize::from(self.incoming_cmp(&record, 1).is_lt() != bit);
                    self.move_into_hole(target, n);
                    work.survivor_moves = 1;
                    target
                } else {
                    n
                }
            }
        };
        self.words[destination] = record.hash;
        self.owners[destination] = Some(record);
        Ok(work)
    }

    /// Select a true current minimum, preferring the surviving first-pair
    /// owner and then the tail on ties. This choice avoids unnecessary moves
    /// in the deletion repair; every deadline examined is charged.
    fn minimum_index(&self, preferred: &[usize]) -> (usize, usize) {
        let mut winner = None;
        let mut best_deadline = None;
        let mut reads = 0;
        let mut seen = [false; CELL_CAPACITY];
        for index in preferred.iter().copied().chain(0..CELL_CAPACITY) {
            if seen[index] {
                continue;
            }
            seen[index] = true;
            let Some(record) = self.owners[index].as_ref() else {
                continue;
            };
            reads += 1;
            let deadline = record.expires_at;
            if winner.is_none() || earlier(deadline, best_deadline) {
                winner = Some(index);
                best_deadline = deadline;
            }
        }
        (winner.unwrap(), reads)
    }

    /// At most three direct vacancy transfers of distinct surviving owners.
    /// Removing a tail or a non-witness descriptor does not scan deadlines.
    pub fn remove_index(&mut self, index: usize) -> Option<(Box<Record<K, V>>, Work)> {
        self.get(index)?;
        let n = self.len();
        let bit = self.continuation();
        let removed = self.owners[index].take().unwrap();
        let mut work = Work::default();
        match n - 1 {
            0 => self.words[0] = u64::from(bit),
            1 => {
                let source = self.owners.iter().position(Option::is_some).unwrap();
                let destination = usize::from(bit);
                if source != destination {
                    self.move_into_hole(source, destination);
                    work.survivor_moves = 1;
                }
            }
            _ if index >= 2 => {
                if index != n - 1 {
                    self.move_into_hole(n - 1, index);
                    work.survivor_moves = 1;
                }
            }
            _ => {
                let other = 1 - index;
                let tail = n - 1;
                let (minimum, reads) = if FUSED {
                    self.minimum_index(&[other, tail])
                } else {
                    (tail, 0)
                };
                work.deadline_reads = reads;
                let donor = if minimum == other { tail } else { minimum };
                let direct = if index == 0 {
                    self.identity_cmp(donor, other).is_lt() == bit
                } else {
                    self.identity_cmp(other, donor).is_lt() == bit
                };
                if direct {
                    self.move_into_hole(donor, index);
                    work.survivor_moves += 1;
                } else {
                    self.move_into_hole(other, index);
                    self.move_into_hole(donor, other);
                    work.survivor_moves += 2;
                }
                if donor != tail {
                    self.move_into_hole(tail, donor);
                    work.survivor_moves += 1;
                }
            }
        }
        Some((removed, work))
    }

    fn promote_minimum(&mut self, minimum: usize) -> usize {
        if minimum < 2 {
            return 0;
        }
        let target = usize::from(self.identity_cmp(minimum, 1).is_lt() != self.continuation());
        self.swap_descriptors(minimum, target);
        2
    }

    /// A scan is needed only when the update invalidates every old pair witness.
    /// Each resident deadline loaded by this source path is charged once.
    fn renew_existing(&mut self, index: usize, deadline: Option<Instant>) -> Work {
        if !FUSED || self.len() <= 2 {
            self.owners[index].as_mut().unwrap().expires_at = deadline;
            return Work::default();
        }
        if index >= 2 {
            let previous_minimum = self.minimum();
            self.owners[index].as_mut().unwrap().expires_at = deadline;
            return Work {
                survivor_moves: if earlier(deadline, previous_minimum) {
                    self.promote_minimum(index)
                } else {
                    0
                },
                deadline_reads: 2,
            };
        }
        let old = self.owners[index].as_ref().unwrap().expires_at;
        self.owners[index].as_mut().unwrap().expires_at = deadline;
        if !earlier(old, deadline) {
            return Work {
                survivor_moves: 0,
                deadline_reads: 1,
            };
        }
        let other = 1 - index;
        let other_deadline = self.owners[other].as_ref().unwrap().expires_at;
        if !earlier(old, other_deadline) {
            return Work {
                survivor_moves: 0,
                deadline_reads: 2,
            };
        }

        // The changed owner was a strict pair minimum and has been extended.
        // Its old deadline is a lower bound on every unchanged resident.
        let (mut minimum, mut best) = if earlier(deadline, other_deadline) {
            (index, deadline)
        } else {
            (other, other_deadline)
        };
        let mut reads = 2;
        for (candidate, owner) in self.owners.iter().enumerate().skip(2) {
            let Some(record) = owner.as_ref() else {
                continue;
            };
            let candidate_deadline = record.expires_at;
            reads += 1;
            if earlier(candidate_deadline, best) {
                minimum = candidate;
                best = candidate_deadline;
            }
            if candidate_deadline == old {
                break;
            }
        }
        Work {
            survivor_moves: self.promote_minimum(minimum),
            deadline_reads: reads,
        }
    }

    /// The caller decides whether an expired record may be renewed. This
    /// local operation changes metadata and never clones/serializes V.
    pub fn renew_index(&mut self, index: usize, deadline: Option<Instant>) -> Option<Work> {
        self.get(index)?;
        Some(self.renew_existing(index, deadline))
    }

    pub fn replace_value_index(
        &mut self,
        index: usize,
        value: V,
        deadline: Option<Instant>,
    ) -> Option<(V, Work)> {
        let record = self.owners.get_mut(index)?.as_mut()?;
        let old = std::mem::replace(&mut record.value, value);
        Some((old, self.renew_existing(index, deadline)))
    }

    pub fn entries(&self) -> impl Iterator<Item = (usize, &Record<K, V>)> {
        self.owners
            .iter()
            .enumerate()
            .filter_map(|(index, record)| record.as_deref().map(|record| (index, record)))
    }

    pub fn into_entries(self) -> impl Iterator<Item = Box<Record<K, V>>> {
        self.owners.into_iter().flatten()
    }

    #[cfg(test)]
    pub(crate) fn validate(&self) {
        let n = self.len();
        match n {
            0 => assert!(self.words[0] <= 1),
            1 => {
                assert!(self.owners[2..].iter().all(Option::is_none));
                assert!(self.owners[usize::from(self.continuation())].is_some());
            }
            _ => {
                for (i, owner) in self.owners.iter().enumerate() {
                    assert_eq!(owner.is_some(), i < n);
                }
            }
        }
        for (i, record) in self.entries() {
            assert_eq!(self.words[i], record.hash);
            for (_, other) in self.entries().filter(|(j, _)| *j > i) {
                assert!(record.key != other.key);
            }
        }
        let exact_minimum = self.entries().filter_map(|(_, r)| r.expires_at).min();
        assert_eq!(self.minimum(), exact_minimum);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
    use std::time::Duration;

    fn deadline(base: Instant, rank: usize) -> Option<Instant> {
        (rank < 3).then(|| base + Duration::from_secs(rank as u64))
    }

    fn check(cell: &JointCell<u64, u64>, expected_bit: bool) {
        assert_eq!(cell.continuation(), expected_bit);
        let entries: Vec<_> = cell.entries().collect();
        let n = entries.len();
        if n == 1 {
            assert_eq!(entries[0].0, usize::from(expected_bit));
        } else if n >= 2 {
            assert_eq!(
                entries.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
                (0..n).collect::<Vec<_>>()
            );
        }
        let actual = entries.iter().filter_map(|(_, r)| r.expires_at).min();
        assert_eq!(cell.minimum(), actual);
        for (index, record) in entries {
            assert_eq!(cell.words[index], record.hash);
            assert_eq!(record.key, record.value);
            assert_eq!(cell.find_index(record.hash, &record.key), Some(index));
        }
        assert!(cell.find_index(0, &u64::MAX).is_none());
    }

    fn copy_model(cell: &JointCell<u64, u64>) -> JointCell<u64, u64> {
        JointCell {
            words: cell.words,
            owners: std::array::from_fn(|i| {
                cell.owners[i].as_ref().map(|r| {
                    Box::new(Record {
                        hash: r.hash,
                        key: r.key,
                        value: r.value,
                        expires_at: r.expires_at,
                    })
                })
            }),
        }
    }

    fn permutations(values: &mut [u64], index: usize, out: &mut Vec<Vec<u64>>) {
        if index == values.len() {
            out.push(values.to_vec());
            return;
        }
        for j in index..values.len() {
            values.swap(index, j);
            permutations(values, index + 1, out);
            values.swap(index, j);
        }
    }

    #[test]
    fn exhaustive_joint_certificate_transitions() {
        let base = Instant::now();
        let mut states = 0usize;
        let mut requests = 0usize;
        // Two hash geometries include complete collisions, plus four deadline
        // classes with ties and infinity. Every legal permutation is visited.
        for colliding in [false, true] {
            for n in 0..=CELL_CAPACITY {
                let mut orders = Vec::new();
                permutations(&mut (0..n as u64).collect::<Vec<_>>(), 0, &mut orders);
                for order in &orders {
                    for encoded in 0..4usize.pow(n as u32) {
                        for bit in [false, true] {
                            let mut cell = JointCell::new(bit);
                            for (position, &key) in order.iter().enumerate() {
                                let index = if n == 1 { usize::from(bit) } else { position };
                                let hash = if colliding { 0 } else { key };
                                cell.words[index] = hash;
                                cell.owners[index] = Some(Box::new(Record {
                                    hash,
                                    key,
                                    value: key,
                                    expires_at: deadline(base, (encoded >> (2 * key)) & 3),
                                }));
                            }
                            if cell.continuation() != bit {
                                continue;
                            }
                            if cell.minimum()
                                != cell.entries().filter_map(|(_, r)| r.expires_at).min()
                            {
                                continue;
                            }
                            states += 1;
                            check(&cell, bit);
                            let mut flipped = copy_model(&cell);
                            assert!(flipped.set_continuation(!bit).survivor_moves <= 2);
                            check(&flipped, !bit);
                            requests += 1;
                            for (index, record) in cell.entries() {
                                let mut deleted = copy_model(&cell);
                                let (old, work) = deleted.remove_index(index).unwrap();
                                assert_eq!(old.key, record.key);
                                assert!(work.survivor_moves <= 3);
                                check(&deleted, bit);
                                assert!(deleted.find_index(record.hash, &record.key).is_none());
                                requests += 1;
                                for rank in 0..4 {
                                    let mut renewed = copy_model(&cell);
                                    let work =
                                        renewed.renew_index(index, deadline(base, rank)).unwrap();
                                    assert!(work.survivor_moves <= 2);
                                    check(&renewed, bit);
                                    requests += 1;
                                }
                            }
                            for rank in 0..4 {
                                // All order positions for the new exact identity.
                                for insertion_rank in 0..=n {
                                    let mut inserted = copy_model(&cell);
                                    for owner in inserted.owners.iter_mut().flatten() {
                                        owner.key = 2 * owner.key + 1;
                                        owner.value = owner.key;
                                        if !colliding {
                                            owner.hash = owner.key;
                                        }
                                    }
                                    for i in 0..CELL_CAPACITY {
                                        if let Some(owner) = &inserted.owners[i] {
                                            inserted.words[i] = owner.hash;
                                        }
                                    }
                                    let key = (2 * insertion_rank) as u64;
                                    let result = inserted.insert(Box::new(Record {
                                        hash: if colliding { 0 } else { key },
                                        key,
                                        value: key,
                                        expires_at: deadline(base, rank),
                                    }));
                                    assert_eq!(result.is_ok(), n < CELL_CAPACITY);
                                    if let Ok(work) = result {
                                        assert!(work.survivor_moves <= 1);
                                    }
                                    check(&inserted, bit);
                                    requests += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        eprintln!("joint_certificate_states={states} requests={requests}");
        assert!(states > 1_000 && requests > 20_000);
    }

    #[test]
    fn three_transfer_deletion_is_necessary_in_family() {
        let base = Instant::now();
        let mut cell = JointCell::new(true);
        for (key, seconds) in [0, 5, 1, 6].into_iter().enumerate() {
            cell.insert(Box::new(Record {
                hash: key as u64,
                key: key as u64,
                value: key as u64,
                expires_at: Some(base + Duration::from_secs(seconds)),
            }))
            .unwrap();
        }
        let (_, work) = cell.remove_index(0).unwrap();
        assert_eq!(work.survivor_moves, 3);
        check(&cell, true);
    }

    #[test]
    fn non_clone_owners_remain_at_stable_addresses_and_drop_once() {
        struct Native(Arc<AtomicUsize>);
        impl Drop for Native {
            fn drop(&mut self) {
                self.0.fetch_add(1, AtomicOrdering::Relaxed);
            }
        }
        let drops = Arc::new(AtomicUsize::new(0));
        let base = Instant::now();
        let mut cell = JointCell::<u64, Native>::new(false);
        let mut addresses = Vec::new();
        for key in 0..4u64 {
            let record = Box::new(Record {
                hash: 0,
                key,
                value: Native(drops.clone()),
                expires_at: Some(base + Duration::from_secs(10 - key)),
            });
            addresses.push((&*record as *const Record<u64, Native>) as usize);
            assert!(cell.insert(record).is_ok());
        }
        cell.set_continuation(true);
        let index = cell.find_index(0, &0).unwrap();
        cell.renew_index(index, Some(base));
        for (_, record) in cell.entries() {
            assert_eq!(
                (record as *const Record<u64, Native>) as usize,
                addresses[record.key as usize]
            );
        }
        let index = cell.find_index(0, &2).unwrap();
        let (removed, _) = cell.remove_index(index).unwrap();
        assert_eq!(
            (&*removed as *const Record<u64, Native>) as usize,
            addresses[2]
        );
        assert_eq!(drops.load(AtomicOrdering::Relaxed), 0);
        drop(removed);
        assert_eq!(drops.load(AtomicOrdering::Relaxed), 1);
        drop(cell);
        assert_eq!(drops.load(AtomicOrdering::Relaxed), 4);
        assert_eq!(std::mem::size_of::<JointCell<u64, Native>>(), 64);
    }

    #[test]
    fn explicit_minimum_control_preserves_routing_and_native_map() {
        let base = Instant::now();
        let mut fused = JointCell::<u64, u64, true>::new(false);
        let mut control = JointCell::<u64, u64, false>::new(false);
        let mut random = 0xdeadbeef_u64;
        for _ in 0..20_000 {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let key = (random >> 5) % 7;
            let rank = ((random >> 11) % 4) as usize;
            match random % 4 {
                0 => {
                    let record = || {
                        Box::new(Record {
                            hash: 0,
                            key,
                            value: key,
                            expires_at: deadline(base, rank),
                        })
                    };
                    assert_eq!(
                        fused.insert(record()).is_ok(),
                        control.insert(record()).is_ok()
                    );
                }
                1 => {
                    let left = fused
                        .find_index(0, &key)
                        .and_then(|i| fused.remove_index(i));
                    let right = control
                        .find_index(0, &key)
                        .and_then(|i| control.remove_index(i));
                    assert_eq!(
                        left.as_ref().map(|(r, _)| r.key),
                        right.as_ref().map(|(r, _)| r.key)
                    );
                    if let Some((_, work)) = right {
                        assert!(work.survivor_moves <= 2);
                    }
                }
                2 => {
                    if let Some(i) = fused.find_index(0, &key) {
                        fused.renew_index(i, deadline(base, rank));
                    }
                    if let Some(i) = control.find_index(0, &key) {
                        assert_eq!(
                            control.renew_index(i, deadline(base, rank)).unwrap(),
                            Work::default()
                        );
                    }
                }
                _ => {
                    let bit = random & 16 != 0;
                    fused.set_continuation(bit);
                    control.set_continuation(bit);
                }
            }
            let snapshot = |cell: &JointCell<u64, u64>| {
                let mut result = cell
                    .entries()
                    .map(|(_, r)| (r.key, r.value, r.expires_at))
                    .collect::<Vec<_>>();
                result.sort();
                result
            };
            let mut control_snapshot = control
                .entries()
                .map(|(_, r)| (r.key, r.value, r.expires_at))
                .collect::<Vec<_>>();
            control_snapshot.sort();
            assert_eq!(snapshot(&fused), control_snapshot);
            assert_eq!(fused.continuation(), control.continuation());
            assert_eq!(fused.minimum(), control.minimum());
        }
        assert_eq!(std::mem::size_of::<JointCell<u64, u64, false>>(), 64);
    }

    #[test]
    fn renewal_repairs_only_invalidated_witnesses_and_stops_at_old_bound() {
        let base = Instant::now();
        let build = |seconds: [u64; 4]| {
            let mut cell = JointCell::<u64, u64>::new(true);
            for (key, seconds) in seconds.into_iter().enumerate() {
                let key = key as u64;
                cell.insert(Box::new(Record {
                    hash: key,
                    key,
                    value: key,
                    expires_at: Some(base + Duration::from_secs(seconds)),
                }))
                .unwrap();
            }
            cell
        };
        let mut cell = build([1, 5, 3, 4]);
        let at = cell.find_index(3, &3).unwrap();
        assert_eq!(
            cell.renew_index(at, Some(base + Duration::from_secs(6)))
                .unwrap(),
            Work {
                survivor_moves: 0,
                deadline_reads: 2
            }
        );
        let at = cell.find_index(2, &2).unwrap();
        assert_eq!(
            cell.renew_index(at, Some(base)).unwrap(),
            Work {
                survivor_moves: 2,
                deadline_reads: 2
            }
        );
        let at = cell.find_index(0, &0).unwrap();
        assert_eq!(
            cell.renew_index(at, Some(base)).unwrap(),
            Work {
                survivor_moves: 0,
                deadline_reads: 1
            }
        );
        let at = cell.find_index(2, &2).unwrap();
        assert_eq!(
            cell.renew_index(at, None).unwrap(),
            Work {
                survivor_moves: 0,
                deadline_reads: 2
            }
        );
        cell.validate();

        let mut cell = build([0, 5, 0, 6]);
        let at = cell.find_index(0, &0).unwrap();
        assert_eq!(
            cell.renew_index(at, None).unwrap(),
            Work {
                survivor_moves: 2,
                deadline_reads: 3
            }
        );
        assert_eq!(cell.minimum(), Some(base));
        cell.validate();
    }
}
