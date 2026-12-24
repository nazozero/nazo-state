use super::{HashBytes, HashTable, RandomState};

// The leaves, not this sparse side table, determine canonical order. A
// timestamp change must not shift all later members or scan for a new minimum.
pub(in crate::byte_memory::table::resident) struct MemberTimes {
    pub(in crate::byte_memory::table::resident) items: Vec<(Box<[u8]>, u64)>,
    positions: HashTable<usize>,
    hash: RandomState,
    bytes: usize,
}
impl MemberTimes {
    pub(in crate::byte_memory::table::resident) fn new() -> Box<Self> {
        Box::new(Self {
            items: Vec::new(),
            positions: HashTable::new(),
            hash: RandomState::new(),
            bytes: 0,
        })
    }
    pub(in crate::byte_memory::table::resident) fn get(&self, x: &[u8]) -> Option<u64> {
        let i = self
            .positions
            .find(self.hash.hash_bytes(x), |&i| self.items[i].0.as_ref() == x)?;
        Some(self.items[*i].1)
    }
    // Heap order makes the next deadline exact. Repair only the modified
    // branch, retaining one copy of the name even after repeated renewals.
    fn repair(&mut self, mut i: usize) {
        loop {
            let next = if i > 0 && self.items[i].1 < self.items[(i - 1) / 2].1 {
                (i - 1) / 2
            } else {
                let left = 2 * i + 1;
                if left >= self.items.len() {
                    break;
                }
                let right = left + 1;
                let child = if right < self.items.len() && self.items[right].1 < self.items[left].1
                {
                    right
                } else {
                    left
                };
                if self.items[child].1 >= self.items[i].1 {
                    break;
                }
                child
            };
            let pair = [i, next];
            let hashes = pair.map(|j| self.hash.hash_bytes(&self.items[j].0));
            let [a, b] = self
                .positions
                .get_disjoint_mut(hashes, |n, &pos| pos == pair[n]);
            std::mem::swap(a.unwrap(), b.unwrap());
            self.items.swap(i, next);
            i = next;
        }
    }
    pub(in crate::byte_memory::table::resident) fn put(&mut self, x: &[u8], stamp: u64) {
        let h = self.hash.hash_bytes(x);
        let i = if let Some(&i) = self.positions.find(h, |&i| self.items[i].0.as_ref() == x) {
            self.items[i].1 = stamp;
            i
        } else {
            let i = self.items.len();
            self.positions
                .insert_unique(h, i, |&j| self.hash.hash_bytes(&self.items[j].0));
            self.items.push((x.into(), stamp));
            self.bytes += x.len();
            i
        };
        self.repair(i);
    }
    pub(in crate::byte_memory::table::resident) fn remove(&mut self, x: &[u8]) -> bool {
        let Ok(entry) = self
            .positions
            .find_entry(self.hash.hash_bytes(x), |&i| self.items[i].0.as_ref() == x)
        else {
            return false;
        };
        let (i, _) = entry.remove();
        self.items.swap_remove(i);
        self.bytes -= x.len();
        if let Some((name, _)) = self.items.get(i) {
            *self
                .positions
                .find_mut(self.hash.hash_bytes(name), |&j| j == self.items.len())
                .unwrap() = i;
            self.repair(i);
        }
        true
    }
    // Iterate the expired prefix of the heap without mutating the live
    // index before durable acknowledgement. At most two children per hit.
    pub(in crate::byte_memory::table::resident) fn visit_due(
        &self,
        i: usize,
        now: u64,
        visit: &mut impl FnMut(&[u8]),
    ) -> Option<u64> {
        match self.try_visit_due(i, now, &mut |member| {
            visit(member);
            Ok::<_, std::convert::Infallible>(())
        }) {
            Ok(next) => next,
            Err(never) => match never {},
        }
    }
    /// Stop immediately when a caller's work or byte allowance is exhausted;
    /// the ordinary visitor is the same monomorphized traversal.
    pub(in crate::byte_memory::table::resident) fn try_visit_due<E>(
        &self,
        i: usize,
        now: u64,
        visit: &mut impl FnMut(&[u8]) -> Result<(), E>,
    ) -> Result<Option<u64>, E> {
        let Some((member, stamp)) = self.items.get(i) else {
            return Ok(None);
        };
        if *stamp >= now {
            return Ok(Some(*stamp));
        }
        visit(member)?;
        let left = self.try_visit_due(2 * i + 1, now, visit)?;
        let right = self.try_visit_due(2 * i + 2, now, visit)?;
        Ok(match (left, right) {
            (Some(a), Some(b)) => Some(a.min(b)),
            _ => left.or(right),
        })
    }
    pub(super) fn allocated(&self) -> usize {
        size_of::<Self>()
            + self.positions.allocation_size()
            + self.items.capacity() * size_of::<(Box<[u8]>, u64)>()
            + self.bytes
    }
}
