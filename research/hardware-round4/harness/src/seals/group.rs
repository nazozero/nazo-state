//! Restricted fixed nine-row/six-leaf group publication kernel. It instantiates
//! #25's proved one-group family, then changes only the kernel-parameter policy.
//! No native-value lifetime, arbitrary keys, topology changes or tag reuse.
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

pub const PARITY: [bool; 9] = [false, false, false, true, true, true, true, true, true];
pub const MODELED_LINE_BYTES: usize = 64;

#[repr(C, align(64))]
struct Line([AtomicU64; 8]);

#[repr(C, align(64))]
pub struct Group {
    lines: [Line; 4],
}

impl Default for Group {
    fn default() -> Self {
        Self {
            lines: std::array::from_fn(|_| Line(std::array::from_fn(|_| AtomicU64::new(0)))),
        }
    }
}

impl Group {
    fn cell(&self, edge: usize) -> &AtomicU64 {
        match edge {
            0..=6 => &self.lines[0].0[edge],
            7 => &self.lines[1].0[0],
            8 => &self.lines[2].0[0],
            9 => &self.lines[3].0[0],
            _ => unreachable!(),
        }
    }

    pub fn actual_line_ids(&self) -> ([usize; 9], usize) {
        let base = self.cell(0) as *const AtomicU64 as usize / MODELED_LINE_BYTES;
        let lines = std::array::from_fn(|e| {
            self.cell(e) as *const AtomicU64 as usize / MODELED_LINE_BYTES - base
        });
        let seal = self.cell(9) as *const AtomicU64 as usize / MODELED_LINE_BYTES - base;
        (lines, seal)
    }

    fn install(&self, e: usize, delta: u16, generation: u32, sealed: bool) {
        let old = self.cell(e).load(SeqCst);
        let base = old as u16 ^ (old >> 16) as u16;
        let next = u64::from(base)
            | (u64::from(delta) << 16)
            | (u64::from(generation) << 32)
            | (u64::from(sealed) << 63);
        self.cell(e).store(next, SeqCst);
    }

    pub fn apply(&self, q0: &[u16; 9], epsilon: u16, generation: u32) -> usize {
        self.apply_observed(q0, epsilon, generation, |_, _| {})
    }

    fn apply_observed(
        &self,
        q0: &[u16; 9],
        epsilon: u16,
        generation: u32,
        mut after_store: impl FnMut(&Self, bool),
    ) -> usize {
        assert_ne!(epsilon, 0);
        assert!((1..=0x7fff_ffff).contains(&generation));
        let mut stores = 0;
        for e in 0..9 {
            let delta = q0[e] ^ if PARITY[e] { epsilon } else { 0 };
            if delta != 0 {
                self.install(e, delta, generation, false);
                stores += 1;
                after_store(self, false);
            }
        }
        self.install(9, epsilon, generation, true);
        after_store(self, true);
        stores + 1
    }

    /// Zero-based visible row. Complete fixed row + double collection, all SC.
    pub fn read(&self, row: usize) -> u16 {
        assert!(row < 9);
        let (edges, len) = match row {
            0 => ([0, 3, 4], 3),
            1 => ([1, 5, 6], 3),
            2 => ([2, 7, 8], 3),
            _ => ([row, 9, 0], 2),
        };
        loop {
            let mut words = [0_u64; 3];
            for i in 0..len {
                words[i] = self.cell(edges[i]).load(SeqCst);
            }
            if (0..len).any(|i| words[i] != self.cell(edges[i]).load(SeqCst)) {
                continue;
            }
            let maximum = words[..len]
                .iter()
                .map(|word| ((word >> 32) as u32) & 0x7fff_ffff)
                .max()
                .unwrap();
            let mut projected = 0;
            let mut residual = 0;
            let mut sealed = false;
            for word in &words[..len] {
                projected ^= *word as u16 ^ (word >> 16) as u16;
                if ((word >> 32) as u32) & 0x7fff_ffff == maximum {
                    residual ^= (word >> 16) as u16;
                    sealed |= word >> 63 != 0;
                }
            }
            return projected ^ if sealed { 0 } else { residual };
        }
    }
}

pub fn corrections(deltas: [u16; 6]) -> [u16; 9] {
    [
        deltas[0] ^ deltas[1],
        deltas[2] ^ deltas[3],
        deltas[4] ^ deltas[5],
        deltas[0],
        deltas[1],
        deltas[2],
        deltas[3],
        deltas[4],
        deltas[5],
    ]
}

/// Exact alpha=1, beta=3 optimizer for this fixed physical layout, over every
/// six-leaf request. Tail candidates dominate: equal nonzero tails have weight
/// eight; distinct tails disable line 0's bonus and have weight four each.
/// An outside first-four label can only tie at four, when all four agree.
/// The special tie check preserves the generic optimizer's minimum-label rule,
/// so timing comparisons do not silently change the selected write support.
#[inline]
pub fn fused_weighted(deltas: &[u16; 6]) -> u16 {
    if deltas[4] == deltas[5] && deltas[4] != 0 {
        return deltas[4];
    }
    let first_four_count = |candidate| {
        u8::from(candidate == deltas[0])
            + u8::from(candidate == deltas[1])
            + u8::from(candidate == deltas[2])
            + u8::from(candidate == deltas[3])
    };
    let mut best_value = 1_u16;
    let mut best_score = 0_u8;
    if deltas[4] != 0 || deltas[5] != 0 {
        for &candidate in &deltas[4..] {
            if candidate == 0 {
                continue;
            }
            let score = 4 + first_four_count(candidate);
            if score > best_score || (score == best_score && candidate < best_value) {
                best_score = score;
                best_value = candidate;
            }
        }
        if best_score == 4
            && deltas[0] != 0
            && deltas[0] < best_value
            && deltas[0] == deltas[1]
            && deltas[0] == deltas[2]
            && deltas[0] == deltas[3]
        {
            return deltas[0];
        }
        return best_value;
    }
    // Both tails are zero. A possible line-0 bonus belongs to the sole label
    // when all four agree, so it cannot change the first-four word mode.
    for &candidate in &deltas[..4] {
        if candidate == 0 {
            continue;
        }
        let score = first_four_count(candidate);
        if score > best_score || (score == best_score && candidate < best_value) {
            best_score = score;
            best_value = candidate;
        }
    }
    best_value
}

#[cfg(test)]
mod tests {
    use super::super::gauge::Optimizer;
    use super::*;

    #[test]
    fn layout_uses_observed_addresses() {
        let group = Group::default();
        assert_eq!(size_of::<Group>(), 256);
        assert_eq!(align_of::<Group>(), 64);
        assert_eq!(group.actual_line_ids(), ([0, 0, 0, 0, 0, 0, 0, 1, 2], 3));
    }

    #[test]
    fn every_split_state_matches_direct_atomic_group_specification() {
        for policy in ["word", "weighted", "fused"] {
            let group = Group::default();
            let (lines, seal) = group.actual_line_ids();
            let mut optimizer = Optimizer::new(&PARITY, &lines, seal);
            let mut expected = [0; 9];
            // All 4^6 two-bit requests, in one sequence: old generations persist.
            for encoded in 0..4096_u32 {
                let deltas = std::array::from_fn(|i| ((encoded >> (2 * i)) & 3) as u16);
                if deltas == [0; 6] {
                    continue;
                }
                let q = corrections(deltas);
                let epsilon = match policy {
                    "weighted" => optimizer.weighted(&q, 1, |_| 3),
                    "fused" => fused_weighted(&deltas),
                    _ => optimizer.word_mode(&q),
                };
                let old = expected;
                for i in 0..6 {
                    expected[i + 3] ^= deltas[i];
                }
                let count = group.apply_observed(&q, epsilon, encoded + 1, |image, committed| {
                    let direct = if committed { expected } else { old };
                    for (row, wanted) in direct.into_iter().enumerate() {
                        assert_eq!(
                            image.read(row),
                            wanted,
                            "request={encoded}, policy={policy}, committed={committed}, row={row}"
                        );
                    }
                });
                assert_eq!(count, optimizer.support(&q, epsilon, 1, |_| 3).stores);
            }
        }
    }

    #[test]
    fn fused_sufficient_statistic_matches_generic_for_every_two_bit_request() {
        let group = Group::default();
        let (lines, seal) = group.actual_line_ids();
        let mut optimizer = Optimizer::new(&PARITY, &lines, seal);
        for encoded in 0..4096_u32 {
            let deltas = std::array::from_fn(|i| ((encoded >> (2 * i)) & 3) as u16);
            let q = corrections(deltas);
            let generic = optimizer.weighted(&q, 1, |_| 3);
            let fused = fused_weighted(&deltas);
            assert_eq!(fused, generic, "request={encoded}");
            assert_eq!(
                optimizer.support(&q, fused, 1, |_| 3).weighted_cost,
                (1..=3)
                    .map(|e| optimizer.support(&q, e, 1, |_| 3).weighted_cost)
                    .min()
                    .unwrap()
            );
        }
        // Full-width labels exercise high bits and the same equality partitions.
        for deltas in [
            [0, 0, 0, 0, 0, 0],
            [u16::MAX, 1, 255, 256, 32768, 0],
            [32768, 32768, 32768, 32768, u16::MAX, u16::MAX],
            [1, 1, 1, 1, u16::MAX, 32768],
            [7, 7, 7, 7, 0, 9],
        ] {
            let q = corrections(deltas);
            assert_eq!(fused_weighted(&deltas), optimizer.weighted(&q, 1, |_| 3));
        }
    }
}
