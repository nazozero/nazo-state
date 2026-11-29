
// Round-4 wrapper appended after the byte-identical pinned #29 frozen cuts.
pub struct BenchState {
    inner: Frontier,
}

impl BenchState {
    pub fn new(runs: bool) -> Self {
        Self { inner: Frontier::new(runs) }
    }

    pub fn step(&mut self, op: &crate::FrontierOp) -> u64 {
        let parent = [op.parent.unwrap_or(0)];
        self.inner.insert(if op.parent.is_some() { &parent } else { &[] }).unwrap();
        let mut cost = Cost::default();
        let a = self.inner.events[op.a];
        let b = self.inner.events[op.b];
        let union = self.inner.index.combine(a, b, false, &mut cost);
        let intersection = self.inner.index.combine(a, b, true, &mut cost);
        u64::from(self.inner.index.contains(union, op.r, &mut cost))
            | (u64::from(self.inner.index.contains(intersection, op.r, &mut cost)) << 1)
    }

    pub fn retained_capacity_bytes(&self) -> usize {
        let index_bytes = match &self.inner.index.store {
            Store::Dense(v) => v.capacity() * std::mem::size_of::<Row>(),
            Store::Runs(v) => v.capacity() * std::mem::size_of::<Run>(),
        };
        self.inner.events.capacity() * std::mem::size_of::<Certificate>()
            + self.inner.snapshots.capacity() * std::mem::size_of::<Snapshot>()
            + index_bytes
    }

    pub fn records(&self) -> (usize, usize, usize) {
        (self.inner.events.len(), self.inner.index.records(), self.inner.snapshots.len())
    }
}
