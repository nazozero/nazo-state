//! Periodic background plus sparse current defects for exact cyclic products.
//!
//! This is a sequential scalar witness in 64 independent GF(2) lanes. The
//! high halves preserve raw identity; one period-sized aggregate accounts for
//! the background. All ordinary point updates remain supported.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

#[derive(Debug)]
struct Factor {
    high: Vec<u64>,
    defect: BTreeMap<usize, u64>,
}

impl Factor {
    fn new(
        low: &[u64],
        high: Vec<u64>,
        period: usize,
        background: u64,
        weight: u64,
        folded: &mut [u64],
    ) -> Self {
        let defect = low
            .iter()
            .zip(&high)
            .enumerate()
            .filter_map(|(i, (&lo, &hi))| {
                folded[i % period] ^= weight & hi;
                let base = if i.is_multiple_of(period) {
                    background
                } else {
                    0
                };
                let value = lo ^ hi ^ base;
                (value != 0).then_some((i, value))
            })
            .collect();
        Self { high, defect }
    }

    fn value(&self, index: usize, period: usize, background: u64) -> u64 {
        let q = self.high.len();
        assert!(index < 2 * q);
        if index >= q {
            return self.high[index - q];
        }
        let base = if index.is_multiple_of(period) {
            background
        } else {
            0
        };
        self.high[index] ^ base ^ self.defect.get(&index).copied().unwrap_or(0)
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
        match self.defect.entry(index) {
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
}

/// A fixed periodic background with exact support for every raw point update.
#[derive(Debug)]
pub struct PeriodicProduct {
    x: Factor,
    y: Factor,
    period: usize,
    alpha: u64,
    beta: u64,
    folded: Vec<u64>,
}

/// Algorithmic value accesses and arithmetic, not physical CPU/cache counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Coefficient {
    pub value: u64,
    pub aggregate_reads: usize,
    pub high_reads: usize,
    pub support_visits: usize,
    pub sparse_lookups: usize,
    pub background_tests: usize,
    pub products: usize,
}

impl PeriodicProduct {
    /// Borrows low halves, moves high halves, and constructs the derived state.
    /// `period` must be a positive divisor of the nonzero half length.
    /// `alpha` and `beta` are GF(2) coefficients independently in each bit lane.
    pub fn new(
        x_low: &[u64],
        x_high: Vec<u64>,
        y_low: &[u64],
        y_high: Vec<u64>,
        period: usize,
        alpha: u64,
        beta: u64,
    ) -> Self {
        let q = x_high.len();
        assert!(q > 0 && q <= usize::MAX / 2);
        assert!(period > 0 && q.is_multiple_of(period));
        assert_eq!(x_low.len(), q);
        assert_eq!(y_low.len(), q);
        assert_eq!(y_high.len(), q);
        let mut folded = vec![0; period];
        let x = Factor::new(x_low, x_high, period, alpha, beta, &mut folded);
        let y = Factor::new(y_low, y_high, period, beta, alpha, &mut folded);
        Self {
            x,
            y,
            period,
            alpha,
            beta,
            folded,
        }
    }

    pub fn half_len(&self) -> usize {
        self.x.high.len()
    }

    pub fn period(&self) -> usize {
        self.period
    }

    pub fn support_sizes(&self) -> (usize, usize) {
        (self.x.defect.len(), self.y.defect.len())
    }

    /// Includes the two background words, excluding map keys/nodes and indices.
    pub fn stored_scalar_values(&self) -> usize {
        2 * self.half_len() + self.period + self.x.defect.len() + self.y.defect.len() + 2
    }

    pub fn x(&self, index: usize) -> u64 {
        self.x.value(index, self.period, self.alpha)
    }

    pub fn y(&self, index: usize) -> u64 {
        self.y.value(index, self.period, self.beta)
    }

    pub fn xor_x_pair(&mut self, index: usize, low_delta: u64, high_delta: u64) {
        self.x.xor_pair(index, low_delta, high_delta);
        let delta = self.beta & high_delta;
        if delta != 0 {
            self.folded[index % self.period] ^= delta;
        }
    }

    pub fn xor_y_pair(&mut self, index: usize, low_delta: u64, high_delta: u64) {
        self.y.xor_pair(index, low_delta, high_delta);
        let delta = self.alpha & high_delta;
        if delta != 0 {
            self.folded[index % self.period] ^= delta;
        }
    }

    pub fn xor_x(&mut self, index: usize, delta: u64) {
        let q = self.half_len();
        assert!(index < 2 * q);
        if index < q {
            self.xor_x_pair(index, delta, 0);
        } else {
            self.xor_x_pair(index - q, 0, delta);
        }
    }

    pub fn xor_y(&mut self, index: usize, delta: u64) {
        let q = self.half_len();
        assert!(index < 2 * q);
        if index < q {
            self.xor_y_pair(index, delta, 0);
        } else {
            self.xor_y_pair(index - q, 0, delta);
        }
    }

    /// One coefficient of the full length-2*q cyclic convolution, computed lazily.
    pub fn coefficient(&self, index: usize) -> Coefficient {
        let q = self.half_len();
        assert!(index < 2 * q);
        let i = index % q;
        let d = self.period;
        let mut answer = Coefficient {
            value: self.folded[index % d],
            aggregate_reads: 1,
            background_tests: 1,
            ..Coefficient::default()
        };

        // This is the ordinary G^2 coefficient, including the upper half.
        if index <= 2 * (q - d) && index.is_multiple_of(2 * d) {
            answer.value ^= self.alpha & self.beta;
            answer.products += 1;
        }

        for (&j, &coefficient) in &self.y.defect {
            let source = if i >= j { i - j } else { q - (j - i) };
            answer.value ^= coefficient & self.x.high[source];
            answer.high_reads += 1;
            answer.support_visits += 1;
            answer.products += 1;

            // Fuse the ordinary alpha*G*dy term into the same support visit.
            // A cyclic fold here would incorrectly discard the carry.
            answer.background_tests += 1;
            if index
                .checked_sub(j)
                .is_some_and(|offset| offset <= q - d && offset.is_multiple_of(d))
            {
                answer.value ^= self.alpha & coefficient;
                answer.products += 1;
            }
        }
        for (&j, &coefficient) in &self.x.defect {
            let source = if i >= j { i - j } else { q - (j - i) };
            answer.value ^= coefficient & self.y.high[source];
            answer.high_reads += 1;
            answer.support_visits += 1;
            answer.products += 1;

            answer.background_tests += 1;
            if index
                .checked_sub(j)
                .is_some_and(|offset| offset <= q - d && offset.is_multiple_of(d))
            {
                answer.value ^= self.beta & coefficient;
                answer.products += 1;
            }
        }

        let (small, large) = if self.x.defect.len() <= self.y.defect.len() {
            (&self.x.defect, &self.y.defect)
        } else {
            (&self.y.defect, &self.x.defect)
        };
        // The defect/defect product is ordinary as well, not cyclic-q.
        for (&j, &coefficient) in small {
            answer.support_visits += 1;
            if let Some(other) = index.checked_sub(j).filter(|&other| other < q) {
                answer.sparse_lookups += 1;
                if let Some(&value) = large.get(&other) {
                    answer.value ^= coefficient & value;
                    answer.products += 1;
                }
            }
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::PeriodicProduct;

    // Direct logical-array formula, independent of the background decomposition.
    fn oracle(x: &[u64], y: &[u64], k: usize) -> u64 {
        (0..x.len()).fold(0, |answer, j| {
            answer ^ (x[j] & y[(k + x.len() - j) % x.len()])
        })
    }

    fn make(x: &[u64], y: &[u64], d: usize, alpha: u64, beta: u64) -> PeriodicProduct {
        let q = x.len() / 2;
        PeriodicProduct::new(
            &x[..q],
            x[q..].to_vec(),
            &y[..q],
            y[q..].to_vec(),
            d,
            alpha,
            beta,
        )
    }

    fn check(state: &PeriodicProduct, x: &[u64], y: &[u64]) {
        let q = state.half_len();
        let d = state.period();
        let (dx, dy) = state.support_sizes();
        let mut folded = vec![0; d];
        for i in 0..q {
            folded[i % d] ^= (state.beta & x[q + i]) ^ (state.alpha & y[q + i]);
        }
        assert_eq!(state.folded, folded);
        assert_eq!(state.stored_scalar_values(), 2 * q + d + dx + dy + 2);
        for k in 0..x.len() {
            assert_eq!(state.x(k), x[k]);
            assert_eq!(state.y(k), y[k]);
            let answer = state.coefficient(k);
            assert_eq!(answer.value, oracle(x, y, k));
            assert_eq!(answer.aggregate_reads, 1);
            assert_eq!(answer.high_reads, dx + dy);
            assert_eq!(answer.support_visits, dx + dy + dx.min(dy));
            assert_eq!(answer.background_tests, dx + dy + 1);
            assert!(answer.sparse_lookups <= dx.min(dy));
            assert!(answer.products <= 2 * (dx + dy) + dx.min(dy) + 1);
        }
    }

    #[test]
    fn exhaustive_binary_states_backgrounds_and_single_updates() {
        let mut cases = 0;
        for q in 1_usize..=3 {
            let n = 2 * q;
            for d in (1..=q).filter(|&d| q.is_multiple_of(d)) {
                for alpha in [0, 1] {
                    for beta in [0, 1] {
                        for bits in 0_u64..(1 << (2 * n)) {
                            let mut x: Vec<_> = (0..n).map(|i| (bits >> i) & 1).collect();
                            let mut y: Vec<_> = (0..n).map(|i| (bits >> (n + i)) & 1).collect();
                            let mut state = make(&x, &y, d, alpha, beta);
                            cases += 1;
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
            }
        }
        assert_eq!(cases, 34_880);
    }

    fn next(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[test]
    fn arbitrary_word_histories_preserve_all_observations() {
        let mut seed = 0x24_2026_1129_5045;
        for (q, d) in [(3, 1), (6, 2), (7, 7), (16, 4), (63, 7), (256, 16)] {
            let alpha = next(&mut seed);
            let beta = next(&mut seed);
            let mut x: Vec<_> = (0..2 * q).map(|_| next(&mut seed)).collect();
            let mut y: Vec<_> = (0..2 * q).map(|_| next(&mut seed)).collect();
            let mut state = make(&x, &y, d, alpha, beta);
            for step in 0..2048 {
                let i = (next(&mut seed) as usize) % q;
                let a = next(&mut seed);
                let b = next(&mut seed);
                match step % 4 {
                    0 => {
                        state.xor_x_pair(i, a, a);
                        x[i] ^= a;
                        x[q + i] ^= a;
                        state.xor_y_pair(i, b, b);
                        y[i] ^= b;
                        y[q + i] ^= b;
                    }
                    1 => {
                        state.xor_x_pair(i, a, b);
                        x[i] ^= a;
                        x[q + i] ^= b;
                    }
                    2 => {
                        state.xor_y(i, a);
                        y[i] ^= a;
                    }
                    _ => {
                        state.xor_y(q + i, b);
                        y[q + i] ^= b;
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
    fn dense_periodic_background_ignores_history_and_cancels_defects() {
        let q = 81;
        let d = 3;
        let alpha = 0xaaaaaaaaaaaaaaaa;
        let beta = 0xcccccccccccccccc;
        let mut seed = 0x7065_7269_6f64;
        let mut x: Vec<_> = (0..2 * q).map(|_| next(&mut seed)).collect();
        let mut y: Vec<_> = (0..2 * q).map(|_| next(&mut seed)).collect();
        for i in 0..q {
            x[i] = x[q + i] ^ if i.is_multiple_of(d) { alpha } else { 0 };
            y[i] = y[q + i] ^ if i.is_multiple_of(d) { beta } else { 0 };
        }
        let mut state = make(&x, &y, d, alpha, beta);
        assert_eq!(state.support_sizes(), (0, 0));
        for step in 0..10_000 {
            let i = step % q;
            let a = next(&mut seed);
            let b = next(&mut seed);
            state.xor_x_pair(i, a, a);
            state.xor_y_pair(i, b, b);
            x[i] ^= a;
            x[q + i] ^= a;
            y[i] ^= b;
            y[q + i] ^= b;
        }
        check(&state, &x, &y);
        assert_eq!(state.support_sizes(), (0, 0));
        for k in 0..2 * q {
            let answer = state.coefficient(k);
            assert_eq!(answer.aggregate_reads, 1);
            assert_eq!(answer.high_reads + answer.support_visits, 0);
        }
        let a = 0x0123456789abcdef;
        let b = 0xfedcba9876543210;
        for _ in 0..2 {
            state.xor_x(1, a);
            state.xor_y(q + 4, b);
            x[1] ^= a;
            y[q + 4] ^= b;
            check(&state, &x, &y);
        }
        assert_eq!(state.support_sizes(), (0, 0));
    }

    #[test]
    fn ordinary_background_and_mixed_carries_are_not_folded() {
        let mixed = PeriodicProduct::new(
            &[1, 0, 1, 0],
            vec![0; 4],
            &[0, 0, 0, 1],
            vec![0; 4],
            2,
            1,
            0,
        );
        assert_eq!(mixed.support_sizes(), (0, 1));
        assert_eq!(mixed.coefficient(1).value, 0);
        assert_eq!(mixed.coefficient(3).value, 1);
        assert_eq!(mixed.coefficient(5).value, 1);

        let square = PeriodicProduct::new(&[1; 3], vec![0; 3], &[1; 3], vec![0; 3], 1, 1, 1);
        assert_eq!(square.support_sizes(), (0, 0));
        for k in 0_usize..6 {
            assert_eq!(square.coefficient(k).value, u64::from(k.is_multiple_of(2)));
        }
    }
}
