
// Round-4 wrapper appended after the byte-identical pinned #29 pair clock.
#[derive(Default)]
pub struct BenchState {
    inner: Clock,
}

impl BenchState {
    pub fn step(&mut self, op: &crate::FrontierOp) -> u64 {
        let parent = [op.parent.unwrap_or(0)];
        self.inner.insert(if op.parent.is_some() { &parent } else { &[] }).unwrap();
        let a = self.inner.events[op.a];
        let b = self.inner.events[op.b];
        let r = self.inner.events[op.r];
        u64::from(r.member_of(a.union(b))) | (u64::from(r.member_of(a.intersection(b))) << 1)
    }

    pub fn retained_capacity_bytes(&self) -> usize {
        self.inner.events.capacity() * std::mem::size_of::<Stamp>()
    }

    pub fn records(&self) -> (usize, usize, usize) {
        (self.inner.events.len(), 0, 0)
    }
}
