//! Current-state square-zero cyclic convolution in 64 independent GF(2) lanes.
//!
//! Each logical factor has two halves. We own its high half and a sparse map
//! of low XOR high. Every raw point and convolution coefficient stays exact
//! under arbitrary updates; equal changes to a paired low/high slot touch
//! only the high value. Costs depend on the current support, not history.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

#[derive(Debug)]
struct Factor {
    high: Vec<u64>,
    difference: BTreeMap<usize, u64>,
}

impl Factor {
    fn new(low: &[u64], high: Vec<u64>) -> Self {
        assert!(!high.is_empty());
        assert_eq!(low.len(), high.len());
        let difference = low
            .iter()
            .zip(&high)
            .enumerate()
            .filter_map(|(i, (&lo, &hi))| (lo ^ hi != 0).then_some((i, lo ^ hi)))
            .collect();
        Self { high, difference }
    }

    fn value(&self, index: usize) -> u64 {
        let q = self.high.len();
        assert!(index < 2 * q);
        if index < q {
            self.high[index] ^ self.difference.get(&index).copied().unwrap_or(0)
        } else {
            self.high[index - q]
        }
    }

    fn xor_pair(&mut self, index: usize, low_delta: u64, high_delta: u64) {
        assert!(index < self.high.len());
        if high_delta != 0 {
            self.high[index] ^= high_delta;
        }
        let delta = low_delta ^ high_delta;
        if delta == 0 {
            return;
        }
        match self.difference.entry(index) {
            Entry::Vacant(entry) => {
                entry.insert(delta);
            }
            Entry::Occupied(mut entry) => {
                let next = *entry.get() ^ delta;
                if next == 0 {
                    entry.remove();
                } else {
                    *entry.get_mut() = next;
                }
            }
        }
    }

    fn xor_at(&mut self, index: usize, delta: u64) {
        let q = self.high.len();
        assert!(index < 2 * q);
        if index < q {
            self.xor_pair(index, delta, 0);
        } else {
            self.xor_pair(index - q, 0, delta);
        }
    }
}

/// An exact scalar witness. It owns current state, with no logged operations.
#[derive(Debug)]
pub struct CyclicProduct {
    x: Factor,
    y: Factor,
}

/// Algorithmic value-access counts, not CPU, allocator, or cache measurements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Coefficient {
    pub value: u64,
    pub high_reads: usize,
    pub support_visits: usize,
    pub sparse_lookups: usize,
    pub products: usize,
}

impl CyclicProduct {
    /// Borrows low halves for initialization and moves high halves into storage.
    pub fn new(x_low: &[u64], x_high: Vec<u64>, y_low: &[u64], y_high: Vec<u64>) -> Self {
        assert_eq!(x_high.len(), y_high.len());
        // Allocation by Vec already bounds the byte extent; this also states
        // the public 2*q index domain before the two factors are constructed.
        assert!(x_high.len() <= usize::MAX / 2);
        Self {
            x: Factor::new(x_low, x_high),
            y: Factor::new(y_low, y_high),
        }
    }

    pub fn half_len(&self) -> usize {
        self.x.high.len()
    }

    pub fn support_sizes(&self) -> (usize, usize) {
        (self.x.difference.len(), self.y.difference.len())
    }

    pub fn stored_scalar_values(&self) -> usize {
        2 * self.half_len() + self.x.difference.len() + self.y.difference.len()
    }

    pub fn x(&self, index: usize) -> u64 {
        self.x.value(index)
    }

    pub fn y(&self, index: usize) -> u64 {
        self.y.value(index)
    }

    pub fn xor_x(&mut self, index: usize, delta: u64) {
        self.x.xor_at(index, delta);
    }

    pub fn xor_y(&mut self, index: usize, delta: u64) {
        self.y.xor_at(index, delta);
    }

    pub fn xor_x_pair(&mut self, index: usize, low_delta: u64, high_delta: u64) {
        self.x.xor_pair(index, low_delta, high_delta);
    }

    pub fn xor_y_pair(&mut self, index: usize, low_delta: u64, high_delta: u64) {
        self.y.xor_pair(index, low_delta, high_delta);
    }

    /// Computes one full length-2*q cyclic coefficient without materialization.
    /// AND is the product in each GF(2) bit lane, not GF(2^64) multiplication.
    pub fn coefficient(&self, index: usize) -> Coefficient {
        let q = self.half_len();
        assert!(index < 2 * q);
        let i = index % q;
        let mut result = Coefficient::default();

        for (&j, &coefficient) in &self.y.difference {
            let source = if i >= j { i - j } else { q - (j - i) };
            result.value ^= coefficient & self.x.high[source];
            result.high_reads += 1;
            result.support_visits += 1;
            result.products += 1;
        }
        for (&j, &coefficient) in &self.x.difference {
            let source = if i >= j { i - j } else { q - (j - i) };
            result.value ^= coefficient & self.y.high[source];
            result.high_reads += 1;
            result.support_visits += 1;
            result.products += 1;
        }

        // This term is ordinary polynomial multiplication, including its
        // upper-half carry. Folding it modulo z^q-1 would be incorrect.
        let (small, large) = if self.x.difference.len() <= self.y.difference.len() {
            (&self.x.difference, &self.y.difference)
        } else {
            (&self.y.difference, &self.x.difference)
        };
        for (&j, &coefficient) in small {
            result.support_visits += 1;
            if let Some(other) = index.checked_sub(j).filter(|&other| other < q) {
                result.sparse_lookups += 1;
                if let Some(&value) = large.get(&other) {
                    result.value ^= coefficient & value;
                    result.products += 1;
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::CyclicProduct;

    // The oracle computes the original formula on full logical arrays. It
    // does not use the split, sparse supports, or the square-zero identity.
    fn oracle(x: &[u64], y: &[u64], k: usize) -> u64 {
        (0..x.len()).fold(0, |answer, j| {
            answer ^ (x[j] & y[(k + x.len() - j) % x.len()])
        })
    }

    fn make(x: &[u64], y: &[u64]) -> CyclicProduct {
        let q = x.len() / 2;
        // Copies are test-oracle setup. The representation constructor moves
        // its supplied high arrays and does not retain the borrowed low ones.
        CyclicProduct::new(&x[..q], x[q..].to_vec(), &y[..q], y[q..].to_vec())
    }

    fn check(state: &CyclicProduct, x: &[u64], y: &[u64]) {
        let (sx, sy) = state.support_sizes();
        for k in 0..x.len() {
            assert_eq!(state.x(k), x[k]);
            assert_eq!(state.y(k), y[k]);
            let answer = state.coefficient(k);
            assert_eq!(answer.value, oracle(x, y, k));
            assert_eq!(answer.high_reads, sx + sy);
            assert_eq!(answer.support_visits, sx + sy + sx.min(sy));
            assert!(answer.sparse_lookups <= sx.min(sy));
            assert!(answer.products <= sx + sy + sx.min(sy));
        }
    }

    #[test]
    fn exhaustive_binary_states_and_every_single_coordinate_update() {
        for q in 1..=3 {
            let n = 2 * q;
            for bits in 0_u64..(1 << (2 * n)) {
                let mut x: Vec<_> = (0..n).map(|i| (bits >> i) & 1).collect();
                let mut y: Vec<_> = (0..n).map(|i| (bits >> (n + i)) & 1).collect();
                let mut state = make(&x, &y);
                check(&state, &x, &y);
                for k in 0..n {
                    x[k] ^= 1;
                    state.xor_x(k, 1);
                    check(&state, &x, &y);
                    x[k] ^= 1;
                    state.xor_x(k, 1);
                    y[k] ^= 1;
                    state.xor_y(k, 1);
                    check(&state, &x, &y);
                    y[k] ^= 1;
                    state.xor_y(k, 1);
                }
            }
        }
    }

    fn next(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[test]
    fn unrestricted_and_compatible_word_histories() {
        let mut seed = 0x24_2026_1129;
        for q in [3, 7, 16, 63, 256] {
            let mut x: Vec<_> = (0..2 * q).map(|_| next(&mut seed)).collect();
            let mut y: Vec<_> = (0..2 * q).map(|_| next(&mut seed)).collect();
            let mut state = make(&x, &y);
            for step in 0..4096 {
                let i = (next(&mut seed) as usize) % q;
                let a = next(&mut seed);
                let b = next(&mut seed);
                match step % 4 {
                    0 => {
                        state.xor_x_pair(i, a, a);
                        x[i] ^= a;
                        x[i + q] ^= a;
                        state.xor_y_pair(i, b, b);
                        y[i] ^= b;
                        y[i + q] ^= b;
                    }
                    1 => {
                        state.xor_x_pair(i, a, b);
                        x[i] ^= a;
                        x[i + q] ^= b;
                    }
                    2 => {
                        state.xor_y(i, a);
                        y[i] ^= a;
                    }
                    _ => {
                        state.xor_y(i + q, b);
                        y[i + q] ^= b;
                    }
                }
                let k = (next(&mut seed) as usize) % (2 * q);
                assert_eq!(state.coefficient(k).value, oracle(&x, &y, k));
                assert_eq!(state.x(k), x[k]);
                assert_eq!(state.y(k), y[k]);
                if step % 257 == 0 {
                    check(&state, &x, &y);
                }
            }
            check(&state, &x, &y);
        }
    }

    #[test]
    fn cancellation_erases_support_and_equal_pairs_do_not_grow_it() {
        let q = 32;
        let low = vec![0x55aa_0123_4567_89ab; q];
        let mut state = CyclicProduct::new(&low, low.clone(), &low, low.clone());
        for step in 0..10_000 {
            let i = step % q;
            state.xor_x_pair(i, step as u64, step as u64);
            state.xor_y_pair(i, !(step as u64), !(step as u64));
        }
        assert_eq!(state.support_sizes(), (0, 0));
        assert_eq!(state.stored_scalar_values(), 2 * q);
        for k in 0..2 * q {
            let result = state.coefficient(k);
            assert_eq!(result.value, 0);
            assert_eq!(result.high_reads + result.support_visits, 0);
        }
        state.xor_x(0, 1);
        state.xor_y(q, 2);
        assert_eq!(state.support_sizes(), (1, 1));
        state.xor_x(0, 1);
        state.xor_y(q, 2);
        assert_eq!(state.support_sizes(), (0, 0));
    }

    #[test]
    fn ordinary_base_carry_is_not_folded() {
        let state = CyclicProduct::new(&[0, 1], vec![0, 0], &[0, 1], vec![0, 0]);
        assert_eq!(state.coefficient(0).value, 0);
        assert_eq!(state.coefficient(2).value, 1);
    }
}
