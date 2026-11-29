//! Fixed one-parameter kernel selection. No CPU events are inferred here.
//! `line_ids` are actual address/declared-line-size classes or an explicit
//! mathematical layout. The seal's line is always included in write support.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Support {
    pub stores: usize,
    pub lines: usize,
    pub weighted_cost: u128,
}

pub struct Optimizer {
    parity: Box<[bool]>,
    line_ids: Box<[usize]>,
    order: Box<[usize]>,
    seal_line: usize,
    savings: Vec<(u16, u128)>,
}

impl Optimizer {
    pub fn new(parity: &[bool], line_ids: &[usize], seal_line: usize) -> Self {
        assert_eq!(parity.len(), line_ids.len());
        let mut order: Vec<_> = (0..parity.len()).collect();
        order.sort_unstable_by_key(|&i| line_ids[i]);
        Self {
            parity: parity.into(),
            line_ids: line_ids.into(),
            order: order.into(),
            seal_line,
            savings: Vec::with_capacity(parity.len() * 2),
        }
    }

    fn finish(&mut self) -> u16 {
        self.savings.sort_unstable_by_key(|&(value, _)| value);
        let mut best = (0_u128, 1_u16);
        let mut i = 0;
        while i < self.savings.len() {
            let value = self.savings[i].0;
            let mut sum = 0;
            while i < self.savings.len() && self.savings[i].0 == value {
                sum += self.savings[i].1;
                i += 1;
            }
            if sum > best.0 || (sum == best.0 && value < best.1) {
                best = (sum, value);
            }
        }
        best.1
    }

    /// The prior #25 optimum: nonzero scalar mode on odd cuts. This path does
    /// not pay the extra per-line pass required by the new objective.
    pub fn word_mode(&mut self, q0: &[u16]) -> u16 {
        assert_eq!(q0.len(), self.parity.len());
        self.savings.clear();
        for (&value, &odd) in q0.iter().zip(&self.parity) {
            if odd && value != 0 {
                self.savings.push((value, 1));
            }
        }
        self.finish()
    }

    /// Exact for alpha*store_count + sum beta(line)*written(line), with
    /// nonnegative weights fixed independently of the choice of epsilon.
    /// Preparation, grouping, scratch storage and sorting remain real work.
    pub fn weighted(&mut self, q0: &[u16], alpha: u64, beta: impl Fn(usize) -> u64) -> u16 {
        assert_eq!(q0.len(), self.parity.len());
        self.savings.clear();
        for (&value, &odd) in q0.iter().zip(&self.parity) {
            if odd && value != 0 && alpha != 0 {
                self.savings.push((value, u128::from(alpha)));
            }
        }
        let mut i = 0;
        while i < self.order.len() {
            let line = self.line_ids[self.order[i]];
            let mut forced = line == self.seal_line;
            let mut homogeneous = None;
            while i < self.order.len() && self.line_ids[self.order[i]] == line {
                let e = self.order[i];
                if self.parity[e] {
                    if let Some(value) = homogeneous {
                        forced |= value != q0[e];
                    } else {
                        homogeneous = Some(q0[e]);
                    }
                } else {
                    forced |= q0[e] != 0;
                }
                i += 1;
            }
            if !forced
                && let Some(value) = homogeneous
                && value != 0
            {
                let weight = beta(line);
                if weight != 0 {
                    self.savings.push((value, u128::from(weight)));
                }
            }
        }
        self.finish()
    }

    /// Direct support enumeration, separate from choosing epsilon. The caller
    /// decides whether diagnostic counting belongs inside its timed contract.
    pub fn support(
        &self,
        q0: &[u16],
        epsilon: u16,
        alpha: u64,
        beta: impl Fn(usize) -> u64,
    ) -> Support {
        assert_ne!(epsilon, 0);
        assert_eq!(q0.len(), self.parity.len());
        let mut stores = 1;
        let mut lines = 1;
        let mut weighted_lines = u128::from(beta(self.seal_line));
        let mut i = 0;
        while i < self.order.len() {
            let line = self.line_ids[self.order[i]];
            let mut written = false;
            while i < self.order.len() && self.line_ids[self.order[i]] == line {
                let e = self.order[i];
                let nonzero = (q0[e] ^ if self.parity[e] { epsilon } else { 0 }) != 0;
                stores += usize::from(nonzero);
                written |= nonzero;
                i += 1;
            }
            if written && line != self.seal_line {
                lines += 1;
                weighted_lines += u128::from(beta(line));
            }
        }
        Support {
            stores,
            lines,
            weighted_cost: u128::from(alpha) * stores as u128 + weighted_lines,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_tree_group_word_and_line_optima_disagree() {
        // N=9, visible leaf group 4..=9. Each sibling pair has equal deltas,
        // so the three internal edges have correction/parity zero.
        let p = [false, false, false, true, true, true, true, true, true];
        let q = [0, 0, 0, 1, 1, 1, 1, 2, 2];
        let lines = [0, 0, 0, 0, 0, 0, 0, 1, 2];
        let mut opt = Optimizer::new(&p, &lines, 3);
        assert_eq!(opt.word_mode(&q), 1);
        assert_eq!(opt.weighted(&q, 1, |_| 3), 2);
        assert_eq!(
            opt.support(&q, 1, 1, |_| 3),
            Support {
                stores: 3,
                lines: 3,
                weighted_cost: 12
            }
        );
        assert_eq!(
            opt.support(&q, 2, 1, |_| 3),
            Support {
                stores: 5,
                lines: 2,
                weighted_cost: 11
            }
        );
    }

    #[test]
    fn exhaustive_small_support_matches_independent_enumeration() {
        let mut checked = 0_u64;
        for n in 1_usize..=4 {
            for mask in 0..(1 << n) {
                let p: Vec<_> = (0..n).map(|i| mask & (1 << i) != 0).collect();
                for layout in 0..3 {
                    let lines: Vec<_> = (0..n)
                        .map(|i| match layout {
                            0 => 0,
                            1 => i / 2,
                            _ => i,
                        })
                        .collect();
                    for seal in [0, n + 1] {
                        let mut opt = Optimizer::new(&p, &lines, seal);
                        for encoded in 0..4_usize.pow(n as u32) {
                            let q: Vec<_> =
                                (0..n).map(|i| ((encoded >> (2 * i)) & 3) as u16).collect();
                            for alpha in [0, 1, 5] {
                                let beta = |line: usize| (line * 3 + 1) as u64;
                                let mut direct = Vec::new();
                                for epsilon in 1..=3 {
                                    let changed: Vec<_> = (0..n)
                                        .filter(|&i| q[i] != if p[i] { epsilon } else { 0 })
                                        .collect();
                                    let mut written = std::collections::BTreeSet::from([seal]);
                                    for &e in &changed {
                                        written.insert(lines[e]);
                                    }
                                    let cost = u128::from(alpha) * (1 + changed.len()) as u128
                                        + written
                                            .iter()
                                            .map(|&line| u128::from(beta(line)))
                                            .sum::<u128>();
                                    let expected = Support {
                                        stores: 1 + changed.len(),
                                        lines: written.len(),
                                        weighted_cost: cost,
                                    };
                                    assert_eq!(opt.support(&q, epsilon, alpha, beta), expected);
                                    direct.push((cost, epsilon));
                                }
                                direct.sort_unstable();
                                let choice = opt.weighted(&q, alpha, beta);
                                assert_eq!(
                                    opt.support(&q, choice, alpha, beta).weighted_cost,
                                    direct[0].0
                                );
                                let old = opt.word_mode(&q);
                                let old_stores = opt.support(&q, old, 1, |_| 0).stores;
                                assert_eq!(
                                    old_stores,
                                    (1..=3)
                                        .map(|e| opt.support(&q, e, 1, |_| 0).stores)
                                        .min()
                                        .unwrap()
                                );
                                checked += 1;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(checked, 84_240);
    }
}
