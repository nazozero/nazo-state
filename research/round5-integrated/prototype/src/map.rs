use crate::joint_cell::{JointCell, Record};
use std::borrow::Borrow;
use std::time::Instant;

/// FUSED=false,CACHED=true is the route-only matched control. FUSED=true,
/// CACHED=true is a same-layout read-source ablation (both costs are paid).
pub(crate) struct RegionMap<
    K,
    V,
    const FUSED: bool,
    const CACHED: bool,
    const SINGLE: bool = false,
    const PACKED: bool = false,
> {
    cells: Vec<JointCell<K, V, FUSED, SINGLE, PACKED>>,
    overflow: Vec<usize>,
    minima: Vec<Option<Instant>>,
    pub(crate) next_expiry: Option<Instant>,
    len: usize,
}

impl<K: Eq, V, const FUSED: bool, const CACHED: bool, const SINGLE: bool, const PACKED: bool>
    RegionMap<K, V, FUSED, CACHED, SINGLE, PACKED>
{
    pub(crate) fn new(capacity: usize) -> Self {
        let count = Self::required_cells(capacity);
        Self {
            cells: (0..count).map(|_| JointCell::new(false)).collect(),
            overflow: vec![0; count],
            minima: if CACHED {
                vec![None; count]
            } else {
                Vec::new()
            },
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
        let old_deadline = if CACHED {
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
        old
    }

    pub(crate) fn renew(&mut self, at: (usize, usize), expires_at: Option<Instant>) {
        let old_deadline = if CACHED {
            self.get(at).unwrap().expires_at
        } else {
            None
        };
        self.note_expiry(expires_at);
        self.cells[at.0].renew_index(at.1, expires_at).unwrap();
        self.update_minimum(at.0, old_deadline, expires_at);
    }

    pub(crate) fn remove(&mut self, at: (usize, usize)) -> Box<Record<K, V>> {
        let hash = self.get(at).unwrap().hash;
        let old = self.cells[at.0].remove_index(at.1).unwrap().0;
        if CACHED && old.expires_at.is_some() && old.expires_at == self.minima[at.0] {
            self.refresh_min(at.0);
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

    pub(crate) fn sweep(&mut self, now: Instant) -> (usize, usize, Vec<Box<Record<K, V>>>) {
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
