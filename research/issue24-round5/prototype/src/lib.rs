//! Crossing-partition feedback actions, in 64 independent GF(2) lanes.
//!
//! This is a sequential scalar witness, not the predecessor cyclic-product
//! workload. AND multiplies independent bit lanes; it is not GF(2^64).

pub mod coimage;

/// Fixed dense coordinate universe, row-major with replicas innermost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub rows: usize,
    pub columns: usize,
    pub replicas: usize,
}

impl Shape {
    pub fn new(rows: usize, columns: usize, replicas: usize) -> Self {
        assert!(rows > 0 && columns > 0 && replicas > 0);
        let shape = Self {
            rows,
            columns,
            replicas,
        };
        shape.len();
        shape
    }

    pub fn len(self) -> usize {
        self.rows
            .checked_mul(self.columns)
            .and_then(|n| n.checked_mul(self.replicas))
            .expect("coordinate extent overflow")
    }

    pub fn is_empty(self) -> bool {
        false
    }

    pub fn row(self, index: usize) -> usize {
        assert!(index < self.len());
        index / (self.columns * self.replicas)
    }

    pub fn column(self, index: usize) -> usize {
        assert!(index < self.len());
        index / self.replicas % self.columns
    }

    pub fn index(self, row: usize, column: usize, replica: usize) -> usize {
        assert!(row < self.rows && column < self.columns && replica < self.replicas);
        (row * self.columns + column) * self.replicas + replica
    }

    pub fn odd(self) -> bool {
        !self.replicas.is_multiple_of(2)
    }
}

/// A compact logical mutation: XOR one row by mask AND one current column sum.
#[derive(Clone, Copy, Debug)]
pub struct Feedback {
    pub row: usize,
    pub column: usize,
    pub mask: u64,
    pub bias: u64,
}

/// Identical scalar contract for every representation.
pub trait State: Sized {
    fn new(shape: Shape, values: Vec<u64>) -> Self;
    fn shape(&self) -> Shape;
    fn get(&self, index: usize) -> u64;
    fn column(&self, column: usize) -> u64;
    fn xor_at(&mut self, index: usize, delta: u64);
    fn xor_row(&mut self, row: usize, delta: u64);
    /// Actual retained vector capacities, excluding headers and allocator slack.
    fn vector_capacity_bytes(&self) -> usize;

    fn set(&mut self, index: usize, value: u64) {
        self.xor_at(index, self.get(index) ^ value);
    }

    fn feedback(&mut self, action: Feedback) {
        let delta = action.bias ^ (self.column(action.column) & action.mask);
        self.xor_row(action.row, delta);
    }

    /// Both right-hand sides observe the same pre-mutation state.
    /// This is sequential batch semantics, not a concurrent publication claim.
    fn simultaneous(&mut self, actions: [Feedback; 2]) {
        let first = actions[0].bias ^ (self.column(actions[0].column) & actions[0].mask);
        let second = actions[1].bias ^ (self.column(actions[1].column) & actions[1].mask);
        self.xor_row(actions[0].row, first);
        self.xor_row(actions[1].row, second);
    }
}

fn initial_columns(shape: Shape, values: &[u64]) -> Vec<u64> {
    assert_eq!(values.len(), shape.len());
    let mut sums = vec![0; shape.columns];
    for (index, &value) in values.iter().enumerate() {
        sums[shape.column(index)] ^= value;
    }
    sums
}

/// Complete physical values plus maintained exact column sums.
/// The control already avoids rescanning a column before each feedback action.
pub struct Direct {
    shape: Shape,
    values: Vec<u64>,
    columns: Vec<u64>,
}

impl State for Direct {
    fn new(shape: Shape, values: Vec<u64>) -> Self {
        let columns = initial_columns(shape, &values);
        Self {
            shape,
            values,
            columns,
        }
    }

    fn shape(&self) -> Shape {
        self.shape
    }

    fn get(&self, index: usize) -> u64 {
        self.values[index]
    }

    fn column(&self, column: usize) -> u64 {
        self.columns[column]
    }

    fn xor_at(&mut self, index: usize, delta: u64) {
        self.values[index] ^= delta;
        self.columns[self.shape.column(index)] ^= delta;
    }

    fn xor_row(&mut self, row: usize, delta: u64) {
        assert!(row < self.shape.rows);
        if delta == 0 {
            return;
        }
        let width = self.shape.columns * self.shape.replicas;
        for value in &mut self.values[row * width..(row + 1) * width] {
            *value ^= delta;
        }
        if self.shape.odd() {
            for value in &mut self.columns {
                *value ^= delta;
            }
        }
    }

    fn vector_capacity_bytes(&self) -> usize {
        (self.values.capacity() + self.columns.capacity()) * size_of::<u64>()
    }
}

/// Ordinary row lazy tags with eagerly maintained logical column aggregates.
/// Bulk row mutation avoids all raw writes but may change every column summary.
pub struct EagerTags {
    shape: Shape,
    residual: Vec<u64>,
    tags: Vec<u64>,
    columns: Vec<u64>,
}

impl State for EagerTags {
    fn new(shape: Shape, values: Vec<u64>) -> Self {
        let columns = initial_columns(shape, &values);
        Self {
            shape,
            residual: values,
            tags: vec![0; shape.rows],
            columns,
        }
    }

    fn shape(&self) -> Shape {
        self.shape
    }

    fn get(&self, index: usize) -> u64 {
        self.residual[index] ^ self.tags[self.shape.row(index)]
    }

    fn column(&self, column: usize) -> u64 {
        self.columns[column]
    }

    fn xor_at(&mut self, index: usize, delta: u64) {
        self.residual[index] ^= delta;
        self.columns[self.shape.column(index)] ^= delta;
    }

    fn xor_row(&mut self, row: usize, delta: u64) {
        self.tags[row] ^= delta;
        if self.shape.odd() && delta != 0 {
            for value in &mut self.columns {
                *value ^= delta;
            }
        }
    }

    fn vector_capacity_bytes(&self) -> usize {
        (self.residual.capacity() + self.tags.capacity() + self.columns.capacity())
            * size_of::<u64>()
    }
}

/// Row tags with no maintained aggregate. Column queries pay the actual scan.
pub struct ScanningTags {
    shape: Shape,
    residual: Vec<u64>,
    tags: Vec<u64>,
}

impl State for ScanningTags {
    fn new(shape: Shape, values: Vec<u64>) -> Self {
        assert_eq!(values.len(), shape.len());
        Self {
            shape,
            residual: values,
            tags: vec![0; shape.rows],
        }
    }

    fn shape(&self) -> Shape {
        self.shape
    }

    fn get(&self, index: usize) -> u64 {
        self.residual[index] ^ self.tags[self.shape.row(index)]
    }

    fn column(&self, column: usize) -> u64 {
        assert!(column < self.shape.columns);
        let mut sum = 0;
        for row in 0..self.shape.rows {
            for replica in 0..self.shape.replicas {
                sum ^= self.residual[self.shape.index(row, column, replica)];
            }
            if self.shape.odd() {
                sum ^= self.tags[row];
            }
        }
        sum
    }

    fn xor_at(&mut self, index: usize, delta: u64) {
        self.residual[index] ^= delta;
    }

    fn xor_row(&mut self, row: usize, delta: u64) {
        self.tags[row] ^= delta;
    }

    fn vector_capacity_bytes(&self) -> usize {
        (self.residual.capacity() + self.tags.capacity()) * size_of::<u64>()
    }
}

/// Residual column sums plus the rank-one image of all current row tags.
/// No support set, mutation log, normalization or per-column bulk rewrite.
pub struct FactoredTags {
    shape: Shape,
    residual: Vec<u64>,
    tags: Vec<u64>,
    residual_columns: Vec<u64>,
    /// For odd replicas: XOR(tags). For even replicas: identically zero.
    image: u64,
}

impl State for FactoredTags {
    fn new(shape: Shape, values: Vec<u64>) -> Self {
        let residual_columns = initial_columns(shape, &values);
        Self {
            shape,
            residual: values,
            tags: vec![0; shape.rows],
            residual_columns,
            image: 0,
        }
    }

    fn shape(&self) -> Shape {
        self.shape
    }

    fn get(&self, index: usize) -> u64 {
        self.residual[index] ^ self.tags[self.shape.row(index)]
    }

    fn column(&self, column: usize) -> u64 {
        self.residual_columns[column] ^ self.image
    }

    fn xor_at(&mut self, index: usize, delta: u64) {
        self.residual[index] ^= delta;
        self.residual_columns[self.shape.column(index)] ^= delta;
    }

    fn xor_row(&mut self, row: usize, delta: u64) {
        self.tags[row] ^= delta;
        if self.shape.odd() {
            self.image ^= delta;
        }
    }

    fn vector_capacity_bytes(&self) -> usize {
        (self.residual.capacity() + self.tags.capacity() + self.residual_columns.capacity())
            * size_of::<u64>()
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Mutation {
    Xor { index: usize, delta: u64 },
    Set { index: usize, value: u64 },
    Feedback(Feedback),
    Simultaneous([Feedback; 2]),
}

#[derive(Clone, Copy, Debug)]
pub struct Operation {
    pub mutation: Mutation,
    pub query_index: usize,
    pub query_column: usize,
}

impl Operation {
    /// One mutation followed by one raw read and one exact column read.
    pub fn apply<S: State>(self, state: &mut S) -> (u64, u64) {
        match self.mutation {
            Mutation::Xor { index, delta } => state.xor_at(index, delta),
            Mutation::Set { index, value } => state.set(index, value),
            Mutation::Feedback(action) => state.feedback(action),
            Mutation::Simultaneous(actions) => state.simultaneous(actions),
        }
        (state.get(self.query_index), state.column(self.query_column))
    }
}

pub fn random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

pub fn initial_values(shape: Shape, seed: u64) -> Vec<u64> {
    let mut seed = seed;
    (0..shape.len()).map(|_| random(&mut seed)).collect()
}

/// `point_percent` controls only mutation composition; observations stay equal.
pub fn trace(shape: Shape, count: usize, point_percent: u64, seed: u64) -> Vec<Operation> {
    assert!(point_percent <= 100);
    let mut seed = seed;
    (0..count)
        .map(|step| {
            let choice = random(&mut seed) % 100;
            let mutation = if choice < point_percent {
                let index = random(&mut seed) as usize % shape.len();
                let value = random(&mut seed);
                if step.is_multiple_of(2) {
                    Mutation::Xor {
                        index,
                        delta: value,
                    }
                } else {
                    Mutation::Set { index, value }
                }
            } else {
                let action = Feedback {
                    row: random(&mut seed) as usize % shape.rows,
                    column: random(&mut seed) as usize % shape.columns,
                    mask: random(&mut seed),
                    bias: random(&mut seed),
                };
                if step.is_multiple_of(7) {
                    Mutation::Simultaneous([
                        action,
                        Feedback {
                            row: random(&mut seed) as usize % shape.rows,
                            column: random(&mut seed) as usize % shape.columns,
                            mask: random(&mut seed),
                            bias: random(&mut seed),
                        },
                    ])
                } else {
                    Mutation::Feedback(action)
                }
            };
            Operation {
                mutation,
                query_index: random(&mut seed) as usize % shape.len(),
                query_column: random(&mut seed) as usize % shape.columns,
            }
        })
        .collect()
}

/// Independent scalar oracle with no tags and no cached column sums.
pub fn oracle_apply(shape: Shape, values: &mut [u64], operation: Operation) -> (u64, u64) {
    fn column(shape: Shape, values: &[u64], col: usize) -> u64 {
        (0..shape.rows)
            .flat_map(|row| (0..shape.replicas).map(move |replica| shape.index(row, col, replica)))
            .fold(0, |answer, index| answer ^ values[index])
    }
    fn row_xor(shape: Shape, values: &mut [u64], row: usize, delta: u64) {
        for col in 0..shape.columns {
            for replica in 0..shape.replicas {
                values[shape.index(row, col, replica)] ^= delta;
            }
        }
    }
    match operation.mutation {
        Mutation::Xor { index, delta } => values[index] ^= delta,
        Mutation::Set { index, value } => values[index] = value,
        Mutation::Feedback(action) => {
            let delta = action.bias ^ (column(shape, values, action.column) & action.mask);
            row_xor(shape, values, action.row, delta);
        }
        Mutation::Simultaneous(actions) => {
            let first =
                actions[0].bias ^ (column(shape, values, actions[0].column) & actions[0].mask);
            let second =
                actions[1].bias ^ (column(shape, values, actions[1].column) & actions[1].mask);
            row_xor(shape, values, actions[0].row, first);
            row_xor(shape, values, actions[1].row, second);
        }
    }
    (
        values[operation.query_index],
        column(shape, values, operation.query_column),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check<S: State>(shape: Shape, values: &[u64], state: &S) {
        for (i, &value) in values.iter().enumerate() {
            assert_eq!(state.get(i), value, "raw index {i}");
        }
        for col in 0..shape.columns {
            let expected = (0..shape.rows)
                .flat_map(|row| (0..shape.replicas).map(move |r| shape.index(row, col, r)))
                .fold(0, |answer, i| answer ^ values[i]);
            assert_eq!(state.column(col), expected, "column {col}");
        }
    }

    fn validate<S: State>(shape: Shape, operations: &[Operation], values: Vec<u64>) {
        let mut oracle = values.clone();
        let mut state = S::new(shape, values);
        check(shape, &oracle, &state);
        for (step, &op) in operations.iter().enumerate() {
            assert_eq!(op.apply(&mut state), oracle_apply(shape, &mut oracle, op));
            if step.is_multiple_of(31) {
                check(shape, &oracle, &state);
            }
        }
        check(shape, &oracle, &state);
    }

    #[test]
    fn dense_arbitrary_mutations_and_snapshot_batches_match_raw_oracle() {
        for shape in [
            Shape::new(1, 1, 1),
            Shape::new(2, 3, 1),
            Shape::new(3, 4, 2),
            Shape::new(5, 7, 3),
            Shape::new(16, 31, 1),
        ] {
            for point_percent in [0, 20, 50, 100] {
                let ops = trace(shape, 1024, point_percent, 0x24a5_2026_1129);
                let values = initial_values(shape, 0xd50a_e12c_9347_81b5);
                validate::<Direct>(shape, &ops, values.clone());
                validate::<EagerTags>(shape, &ops, values.clone());
                validate::<ScanningTags>(shape, &ops, values.clone());
                validate::<FactoredTags>(shape, &ops, values);
            }
        }
    }

    #[test]
    fn exhaustive_tiny_binary_states_actions_and_sets() {
        let shape = Shape::new(2, 2, 1);
        for bits in 0..16_u64 {
            let initial: Vec<_> = (0..4).map(|i| (bits >> i) & 1).collect();
            for row in 0..2 {
                for col in 0..2 {
                    for mask in [0, 1] {
                        let mut ops = Vec::new();
                        for index in 0..4 {
                            ops.push(Operation {
                                mutation: Mutation::Feedback(Feedback {
                                    row,
                                    column: col,
                                    mask,
                                    bias: 0,
                                }),
                                query_index: index,
                                query_column: col,
                            });
                            for value in [0, 1] {
                                ops.push(Operation {
                                    mutation: Mutation::Set { index, value },
                                    query_index: index,
                                    query_column: col,
                                });
                            }
                        }
                        validate::<FactoredTags>(shape, &ops, initial.clone());
                    }
                }
            }
        }
    }

    #[test]
    fn noninvertible_feedback_and_snapshot_are_not_sequential_composition() {
        let shape = Shape::new(2, 2, 1);
        let action = Feedback {
            row: 0,
            column: 0,
            mask: u64::MAX,
            bias: 0,
        };
        let mut state = FactoredTags::new(shape, vec![1, 2, 4, 8]);
        state.feedback(action);
        assert_eq!(state.column(0), 0);
        assert_eq!(state.get(0), 4);
        let first = Feedback {
            row: 0,
            column: 0,
            mask: u64::MAX,
            bias: 0,
        };
        let second = Feedback {
            row: 1,
            column: 0,
            mask: u64::MAX,
            bias: 0,
        };
        let mut simultaneous = FactoredTags::new(shape, vec![1, 2, 4, 8]);
        let mut sequential = FactoredTags::new(shape, vec![1, 2, 4, 8]);
        simultaneous.simultaneous([first, second]);
        sequential.feedback(first);
        sequential.feedback(second);
        assert_eq!(simultaneous.get(2), 1);
        assert_eq!(sequential.get(2), 4);
        assert_ne!(simultaneous.column(0), sequential.column(0));
    }

    #[test]
    fn replicas_change_feedback_rank_without_changing_raw_density() {
        for replicas in [1, 2, 3, 4] {
            let shape = Shape::new(3, 5, replicas);
            let values = initial_values(shape, 0xa49f_72e1_c370_b685);
            let mut state = FactoredTags::new(shape, values);
            let before: Vec<_> = (0..shape.columns).map(|col| state.column(col)).collect();
            state.xor_row(1, 0x1234);
            for (col, old) in before.into_iter().enumerate() {
                assert_eq!(
                    state.column(col),
                    old ^ if shape.odd() { 0x1234 } else { 0 }
                );
            }
            assert_eq!(state.image, if shape.odd() { 0x1234 } else { 0 });
        }
    }
}
