//! Full coimage, cheap systematic reads: n even, v_j = ones + e_j.
//! A single residual XOR sum plus the selected raw word replaces n separately
//! materialized feedback summaries. The global lazy mechanism is established;
//! this witness tests the model-specific full-coimage example, not its priority.

pub trait CoimageState: Sized {
    fn new(values: Vec<u64>) -> Self;
    fn len(&self) -> usize;
    fn get(&self, index: usize) -> u64;
    fn xor_at(&mut self, index: usize, delta: u64);
    fn feedback(&mut self, index: usize, mask: u64, bias: u64);
    fn capacity_bytes(&self) -> usize;

    fn is_empty(&self) -> bool {
        false
    }

    fn set(&mut self, index: usize, value: u64) {
        self.xor_at(index, self.get(index) ^ value);
    }
}

fn validate(values: &[u64]) {
    assert!(!values.is_empty() && values.len().is_multiple_of(2));
}

/// Full materialization with a cached global XOR sum.
pub struct Direct {
    values: Vec<u64>,
    sum: u64,
}

impl CoimageState for Direct {
    fn new(values: Vec<u64>) -> Self {
        validate(&values);
        let sum = values.iter().fold(0, |a, &b| a ^ b);
        Self { values, sum }
    }

    fn len(&self) -> usize {
        self.values.len()
    }

    fn get(&self, index: usize) -> u64 {
        self.values[index]
    }

    fn xor_at(&mut self, index: usize, delta: u64) {
        self.values[index] ^= delta;
        self.sum ^= delta;
    }

    fn feedback(&mut self, index: usize, mask: u64, bias: u64) {
        let delta = bias ^ (mask & (self.sum ^ self.values[index]));
        for value in &mut self.values {
            *value ^= delta;
        }
        // n is even, so a common row delta does not change the XOR sum.
    }

    fn capacity_bytes(&self) -> usize {
        self.values.capacity() * size_of::<u64>()
    }
}

/// Best simple global-lazy control and the systematic action-lift coincide.
/// Count this as one algorithm with two mathematical descriptions.
pub struct GlobalLazy {
    residual: Vec<u64>,
    tag: u64,
    residual_sum: u64,
}

impl CoimageState for GlobalLazy {
    fn new(values: Vec<u64>) -> Self {
        validate(&values);
        let residual_sum = values.iter().fold(0, |a, &b| a ^ b);
        Self {
            residual: values,
            tag: 0,
            residual_sum,
        }
    }

    fn len(&self) -> usize {
        self.residual.len()
    }

    fn get(&self, index: usize) -> u64 {
        self.residual[index] ^ self.tag
    }

    fn xor_at(&mut self, index: usize, delta: u64) {
        self.residual[index] ^= delta;
        self.residual_sum ^= delta;
    }

    fn feedback(&mut self, index: usize, mask: u64, bias: u64) {
        let delta = bias ^ (mask & (self.residual_sum ^ self.residual[index] ^ self.tag));
        self.tag ^= delta;
    }

    fn capacity_bytes(&self) -> usize {
        self.residual.capacity() * size_of::<u64>()
    }
}

/// Exact full-coimage materialization: cache v_j^T residual for all j.
/// This is a deliberately explicit comparison of maintaining every derivative
/// versus reading one current raw coordinate; it is not the best control.
pub struct EagerCoimage {
    residual: Vec<u64>,
    derivatives: Vec<u64>,
    tag: u64,
}

impl CoimageState for EagerCoimage {
    fn new(values: Vec<u64>) -> Self {
        validate(&values);
        let sum = values.iter().fold(0, |a, &b| a ^ b);
        let derivatives = values.iter().map(|&value| sum ^ value).collect();
        Self {
            residual: values,
            derivatives,
            tag: 0,
        }
    }

    fn len(&self) -> usize {
        self.residual.len()
    }

    fn get(&self, index: usize) -> u64 {
        self.residual[index] ^ self.tag
    }

    fn xor_at(&mut self, index: usize, delta: u64) {
        self.residual[index] ^= delta;
        for (j, derivative) in self.derivatives.iter_mut().enumerate() {
            if j != index {
                *derivative ^= delta;
            }
        }
    }

    fn feedback(&mut self, index: usize, mask: u64, bias: u64) {
        self.tag ^= bias ^ (mask & (self.derivatives[index] ^ self.tag));
    }

    fn capacity_bytes(&self) -> usize {
        (self.residual.capacity() + self.derivatives.capacity()) * size_of::<u64>()
    }
}

#[derive(Clone, Copy)]
pub struct Operation {
    pub point: bool,
    pub set: bool,
    pub index: usize,
    pub value: u64,
    pub bias: u64,
    pub query: usize,
}

impl Operation {
    pub fn apply<S: CoimageState>(self, state: &mut S) -> u64 {
        if self.point {
            if self.set {
                state.set(self.index, self.value);
            } else {
                state.xor_at(self.index, self.value);
            }
        } else {
            state.feedback(self.index, self.value, self.bias);
        }
        state.get(self.query)
    }
}

pub fn trace(n: usize, count: usize, point_percent: u64, mut seed: u64) -> Vec<Operation> {
    assert!(n > 0 && n.is_multiple_of(2) && point_percent <= 100);
    (0..count)
        .map(|step| Operation {
            point: super::random(&mut seed) % 100 < point_percent,
            set: step.is_multiple_of(2),
            index: super::random(&mut seed) as usize % n,
            value: super::random(&mut seed),
            bias: super::random(&mut seed),
            query: super::random(&mut seed) as usize % n,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oracle(values: &mut [u64], op: Operation) -> u64 {
        if op.point {
            if op.set {
                values[op.index] = op.value;
            } else {
                values[op.index] ^= op.value;
            }
        } else {
            let sum = values
                .iter()
                .enumerate()
                .fold(0, |a, (j, &v)| a ^ if j == op.index { 0 } else { v });
            let delta = op.bias ^ (op.value & sum);
            for value in values.iter_mut() {
                *value ^= delta;
            }
        }
        values[op.query]
    }

    #[test]
    fn full_coimage_dense_mixed_traces_match_independent_raw_oracle() {
        for n in [2, 4, 16, 256] {
            let mut seed = 0x24c0_2026_1129;
            let initial: Vec<_> = (0..n).map(|_| crate::random(&mut seed)).collect();
            for points in [0, 20, 50, 100] {
                let mut raw = initial.clone();
                let mut direct = Direct::new(initial.clone());
                let mut lazy = GlobalLazy::new(initial.clone());
                let mut eager = EagerCoimage::new(initial.clone());
                for op in trace(n, 2048, points, 0xe14a_39c5_d6b7_028f) {
                    let expected = oracle(&mut raw, op);
                    assert_eq!(op.apply(&mut direct), expected);
                    assert_eq!(op.apply(&mut lazy), expected);
                    assert_eq!(op.apply(&mut eager), expected);
                }
                for (i, &value) in raw.iter().enumerate() {
                    assert_eq!(direct.get(i), value);
                    assert_eq!(lazy.get(i), value);
                    assert_eq!(eager.get(i), value);
                }
            }
        }
    }

    #[test]
    fn singular_unbiased_action_needs_no_inverse() {
        let mut state = GlobalLazy::new(vec![1, 2, 4, 8]);
        state.feedback(0, u64::MAX, 0);
        assert_eq!(state.get(0), 15);
        let after: Vec<_> = (0..4).map(|i| state.get(i)).collect();
        state.feedback(0, u64::MAX, 0);
        assert_eq!((0..4).map(|i| state.get(i)).collect::<Vec<_>>(), after);
    }
}
