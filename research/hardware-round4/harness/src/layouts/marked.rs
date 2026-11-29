// Derived from Issue #28 fixed SHA 16a49082ccec43d00c354bae1e640487ecfb5a52.
//! Sequential exact-record construction, not a concurrent or durable engine.
//! The integer skeleton has one 0/1 cell per class per block. Full keys and
//! non-Clone native payloads live in stable Boxes; only owning handles move.
//! The witness index is separate, fully charged metadata.

use std::collections::VecDeque;

const NONE: usize = usize::MAX;

pub struct Record<K, V> {
    pub key: K,
    pub value: V,
    pub kind: usize,
}

type Cell<K, V> = Option<Box<Record<K, V>>>;

struct Block<K, V> {
    cells: Box<[Cell<K, V>]>,
    mask: usize,
    capacity: usize,
}

impl<K, V> Block<K, V> {
    fn bucket(&self) -> usize {
        2 * self.mask + usize::from(self.mask.count_ones() < self.capacity as u32)
    }
}

#[derive(Clone, Copy)]
struct Link {
    prev: usize,
    next: usize,
}

struct Buckets {
    heads: Vec<usize>,
    links: Vec<Link>,
}

impl Buckets {
    fn new(q: usize) -> Self {
        Self {
            heads: vec![NONE; 2 << q],
            links: Vec::new(),
        }
    }

    fn add(&mut self, id: usize, bucket: usize) {
        let next = self.heads[bucket];
        self.links[id] = Link { prev: NONE, next };
        if next != NONE {
            self.links[next].prev = id;
        }
        self.heads[bucket] = id;
    }

    fn remove(&mut self, id: usize, bucket: usize) {
        let Link { prev, next } = self.links[id];
        if prev == NONE {
            self.heads[bucket] = next;
        } else {
            self.links[prev].next = next;
        }
        if next != NONE {
            self.links[next].prev = prev;
        }
        self.links[id] = Link {
            prev: NONE,
            next: NONE,
        };
    }

    fn candidate(&self, bucket: usize, excluded: Option<usize>, stats: &mut Work) -> Option<usize> {
        stats.bucket_reads += 1;
        let mut id = self.heads[bucket];
        if id != NONE {
            stats.candidate_reads += 1;
            if Some(id) == excluded {
                id = self.links[id].next;
                stats.candidate_reads += usize::from(id != NONE);
            }
        }
        (id != NONE).then_some(id)
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Work {
    pub mask_tests: usize,
    pub bucket_reads: usize,
    pub candidate_reads: usize,
    pub key_comparisons: usize,
    pub key_slot_probes: usize,
    pub old_record_moves: usize,
    pub changed_blocks: usize,
    pub index_relinks: usize,
}

#[derive(Clone, Copy)]
struct Step {
    block: usize,
    incoming: usize,
    outgoing: Option<usize>,
}

struct Path {
    source: usize,
    steps: Vec<Step>,
}

/// Full physical state: exact records, exact capacities, and a witness index.
/// Prototype mask bound is q <= 10; the mathematical construction is for
/// arbitrary fixed finite q. The dense directory explicitly costs 2^(q+1).
pub struct Layout<K, V> {
    q: usize,
    blocks: Vec<Block<K, V>>,
    index: Buckets,
}

impl<K: Eq, V> Layout<K, V> {
    pub fn new(q: usize, capacities: &[usize]) -> Self {
        assert!((1..=10).contains(&q));
        let mut result = Self {
            q,
            blocks: Vec::new(),
            index: Buckets::new(q),
        };
        for &capacity in capacities {
            result.append_empty(capacity);
        }
        result
    }

    /// Appending does not move any native payload. Vec directory growth can
    /// move O(N) metadata and is NOT included in fixed-N local-update bounds.
    pub fn append_empty(&mut self, capacity: usize) -> usize {
        assert!(capacity <= self.q);
        let id = self.blocks.len();
        let cells = (0..self.q)
            .map(|_| None)
            .collect::<Vec<_>>()
            .into_boxed_slice();
        self.blocks.push(Block {
            cells,
            mask: 0,
            capacity,
        });
        self.index.links.push(Link {
            prev: NONE,
            next: NONE,
        });
        self.index.add(id, self.blocks[id].bucket());
        id
    }

    /// Explicit test/recovery constructor step. Full-key uniqueness is checked
    /// by scanning the existing records; this is not a free lookup operation.
    pub fn place_initial(&mut self, block: usize, record: Box<Record<K, V>>) {
        assert!(record.kind < self.q);
        assert!(self.get(&record.key).is_none());
        let b = &self.blocks[block];
        assert!(b.mask.count_ones() < b.capacity as u32);
        assert!(b.cells[record.kind].is_none());
        self.index.remove(block, b.bucket());
        let b = &mut self.blocks[block];
        let kind = record.kind;
        b.cells[kind] = Some(record);
        b.mask |= 1 << kind;
        self.index.add(block, b.bucket());
    }

    fn locate(&self, key: &K, work: &mut Work) -> Option<(usize, usize)> {
        for (i, block) in self.blocks.iter().enumerate() {
            for (t, record) in block.cells.iter().enumerate() {
                work.key_slot_probes += 1;
                if let Some(record) = record {
                    work.key_comparisons += 1;
                    if record.key == *key {
                        return Some((i, t));
                    }
                }
            }
        }
        None
    }

    pub fn get(&self, key: &K) -> Option<&V> {
        let (i, t) = self.locate(key, &mut Work::default())?;
        Some(&self.blocks[i].cells[t].as_ref()?.value)
    }

    pub fn records(&self) -> impl Iterator<Item = (usize, &Record<K, V>)> {
        self.blocks.iter().enumerate().flat_map(|(i, b)| {
            b.cells
                .iter()
                .filter_map(move |r| r.as_deref().map(|r| (i, r)))
        })
    }

    pub fn masks(&self) -> Vec<usize> {
        self.blocks.iter().map(|b| b.mask).collect()
    }
    pub fn capacities(&self) -> Vec<usize> {
        self.blocks.iter().map(|b| b.capacity).collect()
    }

    /// Size of the index's allocated element buffers, excluding allocator
    /// headers and Vec headers; native cells/records are not part of this sum.
    pub fn index_bytes(&self) -> usize {
        self.index.heads.capacity() * size_of::<usize>()
            + self.index.links.capacity() * size_of::<Link>()
    }

    fn edge(&self, a: usize, b: usize, excluded: Option<usize>, work: &mut Work) -> Option<usize> {
        for mask in 0..(1 << self.q) {
            work.mask_tests += 1;
            // path() has already checked every terminal for a. A block
            // with spare capacity and an empty a cell would terminate that
            // path immediately, so only full blocks can supply this edge.
            if mask & (1 << a) == 0
                && mask & (1 << b) != 0
                && let Some(id) = self.index.candidate(2 * mask, excluded, work)
            {
                return Some(id);
            }
        }
        None
    }

    /// A virtual vacancy is a staged capacity increase or the vacancy created
    /// by removing a named record before retagging. Its mask is exact staged
    /// occupancy, while every other index predicate still describes old state.
    fn terminal(
        &self,
        t: usize,
        excluded: Option<usize>,
        virtual_vacancy: Option<(usize, usize)>,
        work: &mut Work,
    ) -> Option<usize> {
        if let Some((id, mask)) = virtual_vacancy
            && mask & (1 << t) == 0
        {
            return Some(id);
        }
        for mask in 0..(1 << self.q) {
            work.mask_tests += 1;
            if mask & (1 << t) == 0
                && let Some(id) = self.index.candidate(2 * mask + 1, excluded, work)
            {
                return Some(id);
            }
        }
        None
    }

    fn path(
        &self,
        roots: usize,
        excluded: Option<usize>,
        virtual_vacancy: Option<(usize, usize)>,
        work: &mut Work,
    ) -> Option<Path> {
        let mut seen = vec![false; self.q];
        let mut parents = vec![None; self.q];
        let mut queue = VecDeque::with_capacity(self.q);
        for (t, visited) in seen.iter_mut().enumerate() {
            if roots & (1 << t) != 0 {
                *visited = true;
                queue.push_back(t);
            }
        }
        while let Some(a) = queue.pop_front() {
            if let Some(id) = self.terminal(a, excluded, virtual_vacancy, work) {
                let mut steps = vec![Step {
                    block: id,
                    incoming: a,
                    outgoing: None,
                }];
                let mut source = a;
                while let Some((previous, witness)) = parents[source] {
                    steps.push(Step {
                        block: witness,
                        incoming: previous,
                        outgoing: Some(source),
                    });
                    source = previous;
                }
                steps.reverse();
                // This follows from the shortest-path shortcut lemma; keep
                // an executable check because exact native transport relies on it.
                for i in 0..steps.len() {
                    assert!(steps[..i].iter().all(|s| s.block != steps[i].block));
                }
                return Some(Path { source, steps });
            }
            for b in 0..self.q {
                if !seen[b]
                    && let Some(witness) = self.edge(a, b, excluded, work)
                {
                    seen[b] = true;
                    parents[b] = Some((a, witness));
                    queue.push_back(b);
                }
            }
        }
        None
    }

    fn touched(path: &Path, anchor: Option<usize>) -> Vec<usize> {
        let mut ids: Vec<_> = path.steps.iter().map(|s| s.block).collect();
        if let Some(id) = anchor
            && !ids.contains(&id)
        {
            ids.push(id);
        }
        ids
    }

    fn detach(&mut self, ids: &[usize]) {
        for &id in ids {
            self.index.remove(id, self.blocks[id].bucket());
        }
    }

    fn reattach(&mut self, ids: &[usize], work: &mut Work) {
        for &id in ids {
            self.index.add(id, self.blocks[id].bucket());
        }
        work.changed_blocks = ids.len();
        work.index_relinks = 2 * ids.len();
    }

    fn transport(&mut self, path: &Path, record: Box<Record<K, V>>) {
        let mut carried = Some(record);
        for step in &path.steps {
            let b = &mut self.blocks[step.block];
            let record = carried.take().expect("one carried record per path edge");
            assert_eq!(record.kind, step.incoming);
            assert!(b.cells[step.incoming].is_none());
            if let Some(t) = step.outgoing {
                carried = Some(b.cells[t].take().expect("exact outgoing witness"));
                b.mask &= !(1 << t);
            }
            b.cells[step.incoming] = Some(record);
            b.mask |= 1 << step.incoming;
            assert!(b.mask.count_ones() <= b.capacity as u32);
        }
        assert!(carried.is_none());
    }

    /// Fresh record may be placed anywhere. `grow` changes only that block's
    /// capacity; it does not pin the new record's physical address to it.
    pub fn insert(
        &mut self,
        record: Box<Record<K, V>>,
        grow: Option<usize>,
    ) -> Result<Work, Box<Record<K, V>>> {
        let mut work = Work::default();
        if record.kind >= self.q || self.locate(&record.key, &mut work).is_some() {
            return Err(record);
        }
        if grow.is_some_and(|j| j >= self.blocks.len() || self.blocks[j].capacity == self.q) {
            return Err(record);
        }
        let vacancy = grow.map(|j| (j, self.blocks[j].mask));
        let Some(path) = self.path(1 << record.kind, grow, vacancy, &mut work) else {
            return Err(record);
        };
        let ids = Self::touched(&path, grow);
        self.detach(&ids);
        if let Some(j) = grow {
            self.blocks[j].capacity += 1;
        }
        work.old_record_moves = path.steps.len() - 1;
        self.transport(&path, record);
        self.reattach(&ids, &mut work);
        Ok(work)
    }

    pub fn shrink(&mut self, j: usize) -> Option<Work> {
        let b = self.blocks.get(j)?;
        if b.capacity == 0 {
            return None;
        }
        let mut work = Work::default();
        if b.mask.count_ones() < b.capacity as u32 {
            self.detach(&[j]);
            self.blocks[j].capacity -= 1;
            self.reattach(&[j], &mut work);
            return Some(work);
        }
        let path = self.path(b.mask, Some(j), None, &mut work)?;
        let ids = Self::touched(&path, Some(j));
        self.detach(&ids);
        let b = &mut self.blocks[j];
        let record = b.cells[path.source].take().expect("occupied source");
        b.mask &= !(1 << path.source);
        b.capacity -= 1;
        work.old_record_moves = path.steps.len();
        self.transport(&path, record);
        self.reattach(&ids, &mut work);
        Some(work)
    }

    pub fn remove(&mut self, key: &K) -> Option<(Box<Record<K, V>>, Work)> {
        let mut work = Work::default();
        let (j, t) = self.locate(key, &mut work)?;
        self.detach(&[j]);
        let record = self.blocks[j].cells[t].take()?;
        self.blocks[j].mask &= !(1 << t);
        self.reattach(&[j], &mut work);
        Some((record, work))
    }

    /// Change one named record's placement class, preserving its key and V.
    /// The plan is computed before mutation; a rejected request leaves state
    /// unchanged. Concurrent/panic/durable publication is a separate gate.
    pub fn change_kind(&mut self, key: &K, new_kind: usize) -> Option<Work> {
        if new_kind >= self.q {
            return None;
        }
        let mut work = Work::default();
        let (j, old_kind) = self.locate(key, &mut work)?;
        if old_kind == new_kind {
            return Some(work);
        }
        let vacancy_mask = self.blocks[j].mask & !(1 << old_kind);
        let path = self.path(1 << new_kind, Some(j), Some((j, vacancy_mask)), &mut work)?;
        let ids = Self::touched(&path, Some(j));
        self.detach(&ids);
        let mut record = self.blocks[j].cells[old_kind].take().expect("named record");
        self.blocks[j].mask = vacancy_mask;
        record.kind = new_kind;
        work.old_record_moves = if path.steps[0].block == j {
            0
        } else {
            path.steps.len()
        };
        self.transport(&path, record);
        self.reattach(&ids, &mut work);
        Some(work)
    }

    /// Explicit O(Nq+2^q) audit, never included in move-discovery counters.
    pub fn validate(&self) {
        let mut seen = vec![false; self.blocks.len()];
        for (bucket, &head) in self.index.heads.iter().enumerate() {
            let mut previous = NONE;
            let mut id = head;
            while id != NONE {
                assert!(!seen[id], "duplicate/cyclic index membership");
                seen[id] = true;
                assert_eq!(self.index.links[id].prev, previous);
                assert_eq!(self.blocks[id].bucket(), bucket);
                previous = id;
                id = self.index.links[id].next;
            }
        }
        assert!(seen.iter().all(|x| *x));
        for b in &self.blocks {
            let mut mask = 0;
            for (t, r) in b.cells.iter().enumerate() {
                if let Some(r) = r {
                    assert_eq!(r.kind, t);
                    mask |= 1 << t;
                }
            }
            assert_eq!(mask, b.mask);
            assert!(mask.count_ones() <= b.capacity as u32);
        }
    }
}

// Read-only planning hooks added for matched finder/whole-plan diagnostics.
impl<K: Eq, V> Layout<K, V> {
    /// Bulk-load hook for the deterministic distinct-ID benchmark generator.
    /// Exact uniqueness is established by that generator and checked again over
    /// records() before/after timing. Timed operations still call locate().
    pub(super) fn seed_distinct(&mut self, block: usize, record: Box<Record<K, V>>) {
        let b = &self.blocks[block];
        assert!(record.kind < self.q);
        assert!(b.mask.count_ones() < b.capacity as u32);
        assert!(b.cells[record.kind].is_none());
        self.index.remove(block, b.bucket());
        let b = &mut self.blocks[block];
        let kind = record.kind;
        b.cells[kind] = Some(record);
        b.mask |= 1 << kind;
        self.index.add(block, b.bucket());
    }

    pub(super) fn probe_plan(&self, key: Option<&K>, kind: usize, grow: usize) -> (Work, usize) {
        let mut work = Work::default();
        if let Some(key) = key {
            assert!(self.locate(key, &mut work).is_none());
        }
        let path = self
            .path(
                1 << kind,
                Some(grow),
                Some((grow, self.blocks[grow].mask)),
                &mut work,
            )
            .expect("fixed admitted planning control");
        (work, path.steps.len())
    }

    pub(super) fn requested_layout_buffer_bytes(&self) -> usize {
        self.blocks.capacity() * size_of::<Block<K, V>>()
            + self
                .blocks
                .iter()
                .map(|b| b.cells.len() * size_of::<Option<Box<Record<K, V>>>>())
                .sum::<usize>()
            + self.index_bytes()
    }

    /// Charged target metadata observation, not a free key/donor search.
    pub(super) fn singleton_kind(&self, block: usize) -> usize {
        let b = &self.blocks[block];
        assert_eq!(b.capacity, 1);
        assert_eq!(b.mask.count_ones(), 1);
        b.mask.trailing_zeros() as usize
    }
}
