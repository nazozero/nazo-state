
// Round-4 wrapper appended after the byte-identical pinned #27 module.
// All queries treat target and two additional raw symbols as unavailable.
pub struct BenchState {
    code: Code,
    raw: Vec<u8>,
    hints: Vec<u8>,
}

impl BenchState {
    pub fn new(h: usize, raw: Vec<u8>) -> Self {
        let code = Code::construct(h);
        assert_eq!(raw.len(), code.len());
        let hints = code.encode(&raw);
        Self { code, raw, hints }
    }

    pub fn step(&mut self, op: &crate::GainOp, dense_control: bool) -> u64 {
        self.code.delta(&mut self.raw, &mut self.hints, op.update, op.delta);
        if dense_control {
            u64::from(self.dense_recover(op.target, op.unavailable))
        } else {
            // Fresh exact selector and its allocations are inside each timed op.
            let plan = self.code.plan(op.target, &op.unavailable);
            u64::from(plan.read(&self.hints, &self.raw, &op.unavailable, op.target))
        }
    }

    // A deliberately simple all-hint decoder under exactly the same erasures.
    // This is a correctness/mechanism control, not a best mature algorithm.
    fn dense_recover(&self, target: usize, unavailable: [usize; 2]) -> u8 {
        let unknown = [target, unavailable[0], unavailable[1]];
        let mut rows = vec![[0_u8; 4]; self.code.h];
        for (row, &hint) in rows.iter_mut().zip(&self.hints) {
            row[3] = hint;
        }
        for (column, &id) in unknown.iter().enumerate() {
            let edge = self.code.edge(id);
            rows[edge.u][column] ^= 1;
            rows[edge.v][column] ^= edge.a;
        }
        for id in 0..self.raw.len() {
            if !unknown.contains(&id) {
                let value = self.raw[id];
                let edge = self.code.edge(id);
                rows[edge.u][3] ^= value;
                rows[edge.v][3] ^= mul(edge.a, value);
            }
        }
        for column in 0..3 {
            let pivot = (column..rows.len())
                .find(|&row| rows[row][column] != 0)
                .expect("the pinned code has three-column independence");
            rows.swap(column, pivot);
            let reciprocal = inv(rows[column][column]);
            for value in &mut rows[column][column..] {
                *value = mul(*value, reciprocal);
            }
            let pivot_row = rows[column];
            for (row_index, row) in rows.iter_mut().enumerate() {
                if row_index != column {
                    let factor = row[column];
                    if factor != 0 {
                        for j in column..4 {
                            row[j] ^= mul(factor, pivot_row[j]);
                        }
                    }
                }
            }
        }
        rows[0][3]
    }

    pub fn validate_final(&self, expected: &[u8]) {
        assert_eq!(self.raw, expected);
        assert_eq!(self.hints, self.code.encode(expected));
    }

    pub fn retained_capacity_bytes(&self) -> usize {
        self.raw.capacity() + self.hints.capacity()
    }
}
