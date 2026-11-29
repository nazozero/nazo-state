//! Exact boundary/coboundary correlation witness for Issue #24.
//!
//! See `../../SPARSE-COMPATIBILITY.md` for the parameterized proof and ledger.
//! This is sequential scalar metadata, not a native-value or concurrency engine.

use std::collections::BTreeMap;

/// A horizontal (`axis=0`) or vertical (`axis=1`) edge at a torus site.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Edge {
    pub axis: usize,
    pub site: usize,
}

/// `P` must be prime; tests use 2, 3, 5 and 7. Every scalar is reduced modulo P.
/// Sparse maps remove zero entries and retain current state, never event history.
#[derive(Clone, Debug)]
pub struct TorusFrame<const P: u32> {
    side: usize,
    a: Vec<u32>,
    b: Vec<u32>,
    x_background: BTreeMap<Edge, u32>,
    y_background: BTreeMap<Edge, u32>,
    curl_y: BTreeMap<usize, u32>,
    div_x: BTreeMap<usize, u32>,
    correlation_background: BTreeMap<usize, u32>,
}

impl<const P: u32> TorusFrame<P> {
    pub fn new(side: usize, x_background: &[(Edge, u32)], y_background: &[(Edge, u32)]) -> Self {
        assert!(P >= 2, "P is a supplied prime field modulus");
        assert!(side >= 3);
        let n = side.checked_mul(side).expect("torus size overflows usize");
        let mut state = Self {
            side,
            a: vec![0; n],
            b: vec![0; n],
            x_background: BTreeMap::new(),
            y_background: BTreeMap::new(),
            curl_y: BTreeMap::new(),
            div_x: BTreeMap::new(),
            correlation_background: BTreeMap::new(),
        };
        for &(edge, value) in x_background {
            state.add_native_x(edge, value);
        }
        for &(edge, value) in y_background {
            state.add_native_y(edge, value);
        }
        state
    }

    fn add(x: u32, y: u32) -> u32 {
        ((u64::from(x) + u64::from(y)) % u64::from(P)) as u32
    }

    fn neg(x: u32) -> u32 {
        if x == 0 { 0 } else { P - x }
    }

    fn sub(x: u32, y: u32) -> u32 {
        Self::add(x, Self::neg(y))
    }

    fn mul(x: u32, y: u32) -> u32 {
        ((u64::from(x) * u64::from(y)) % u64::from(P)) as u32
    }

    fn add_entry<K: Ord + Copy>(map: &mut BTreeMap<K, u32>, key: K, delta: u32) {
        if delta == 0 {
            return;
        }
        let new_value = Self::add(map.get(&key).copied().unwrap_or(0), delta);
        if new_value == 0 {
            map.remove(&key);
        } else {
            map.insert(key, new_value);
        }
    }

    fn plus_site(side: usize, site: usize, shift: usize) -> usize {
        let row = (site / side + shift / side) % side;
        let col = (site % side + shift % side) % side;
        row * side + col
    }

    fn minus_site(side: usize, site: usize, shift: usize) -> usize {
        let row = (site / side + side - shift / side) % side;
        let col = (site % side + side - shift % side) % side;
        row * side + col
    }

    fn check_edge(&self, edge: Edge) {
        assert!(edge.axis < 2 && edge.site < self.a.len());
    }

    fn axis_step(&self, axis: usize) -> usize {
        if axis == 0 { 1 } else { self.side }
    }

    /// One supplied face generator: a single potential scalar is modified.
    pub fn add_face(&mut self, site: usize, delta: u32) {
        self.a[site] = Self::add(self.a[site], delta % P);
    }

    /// One supplied vertex generator: a single potential scalar is modified.
    pub fn add_vertex(&mut self, site: usize, delta: u32) {
        self.b[site] = Self::add(self.b[site], delta % P);
    }

    /// Exact arbitrary x-edge fallback. Work depends on current y-background support.
    pub fn add_native_x(&mut self, edge: Edge, delta: u32) {
        self.check_edge(edge);
        let delta = delta % P;
        if delta == 0 {
            return;
        }
        for (&other, &value) in &self.y_background {
            if edge.axis == other.axis {
                let shift = Self::minus_site(self.side, other.site, edge.site);
                Self::add_entry(
                    &mut self.correlation_background,
                    shift,
                    Self::mul(delta, value),
                );
            }
        }
        Self::add_entry(&mut self.x_background, edge, delta);
        let head = Self::plus_site(self.side, edge.site, self.axis_step(edge.axis));
        Self::add_entry(&mut self.div_x, head, delta);
        Self::add_entry(&mut self.div_x, edge.site, Self::neg(delta));
    }

    /// Exact arbitrary y-edge fallback. The current x background includes any earlier delta.
    pub fn add_native_y(&mut self, edge: Edge, delta: u32) {
        self.check_edge(edge);
        let delta = delta % P;
        if delta == 0 {
            return;
        }
        for (&other, &value) in &self.x_background {
            if edge.axis == other.axis {
                let shift = Self::minus_site(self.side, edge.site, other.site);
                Self::add_entry(
                    &mut self.correlation_background,
                    shift,
                    Self::mul(value, delta),
                );
            }
        }
        Self::add_entry(&mut self.y_background, edge, delta);
        let previous = Self::minus_site(
            self.side,
            edge.site,
            if edge.axis == 0 { self.side } else { 1 },
        );
        let (positive, negative) = if edge.axis == 0 {
            (edge.site, previous)
        } else {
            (previous, edge.site)
        };
        Self::add_entry(&mut self.curl_y, positive, delta);
        Self::add_entry(&mut self.curl_y, negative, Self::neg(delta));
    }

    /// Exact original x-edge coordinate: background plus two adjacent potentials.
    pub fn x(&self, edge: Edge) -> u32 {
        self.check_edge(edge);
        let previous = Self::minus_site(
            self.side,
            edge.site,
            if edge.axis == 0 { self.side } else { 1 },
        );
        let potential = if edge.axis == 0 {
            Self::sub(self.a[edge.site], self.a[previous])
        } else {
            Self::sub(self.a[previous], self.a[edge.site])
        };
        Self::add(
            self.x_background.get(&edge).copied().unwrap_or(0),
            potential,
        )
    }

    /// Exact original y-edge coordinate: background plus two endpoint potentials.
    pub fn y(&self, edge: Edge) -> u32 {
        self.check_edge(edge);
        let head = Self::plus_site(self.side, edge.site, self.axis_step(edge.axis));
        Self::add(
            self.y_background.get(&edge).copied().unwrap_or(0),
            Self::sub(self.b[head], self.b[edge.site]),
        )
    }

    /// All translated correlations are supported without scanning the update history.
    pub fn correlation(&self, shift: usize) -> u32 {
        assert!(shift < self.a.len());
        let mut result = self
            .correlation_background
            .get(&shift)
            .copied()
            .unwrap_or(0);
        for (&site, &value) in &self.curl_y {
            let at = Self::minus_site(self.side, site, shift);
            result = Self::add(result, Self::mul(value, self.a[at]));
        }
        for (&site, &value) in &self.div_x {
            let at = Self::plus_site(self.side, site, shift);
            result = Self::add(result, Self::mul(value, self.b[at]));
        }
        result
    }

    /// Preserve all logical values while moving one face coefficient into X.
    /// Only curl_y's current support determines changed background correlations.
    pub fn transfer_face_to_background(&mut self, site: usize, delta: u32) {
        assert!(site < self.a.len());
        let delta = delta % P;
        if delta == 0 {
            return;
        }
        for (&at, &value) in &self.curl_y {
            let shift = Self::minus_site(self.side, at, site);
            Self::add_entry(
                &mut self.correlation_background,
                shift,
                Self::mul(delta, value),
            );
        }
        let east = Self::plus_site(self.side, site, 1);
        let north = Self::plus_site(self.side, site, self.side);
        for (edge, increment) in [
            (Edge { axis: 0, site }, delta),
            (
                Edge {
                    axis: 1,
                    site: east,
                },
                delta,
            ),
            (
                Edge {
                    axis: 0,
                    site: north,
                },
                Self::neg(delta),
            ),
            (Edge { axis: 1, site }, Self::neg(delta)),
        ] {
            Self::add_entry(&mut self.x_background, edge, increment);
        }
        self.a[site] = Self::sub(self.a[site], delta);
        // C^T B=0: div_x does not change, even when both factors have moved.
    }

    /// Preserve all logical values while moving one vertex coefficient into Y.
    pub fn transfer_vertex_to_background(&mut self, site: usize, delta: u32) {
        assert!(site < self.b.len());
        let delta = delta % P;
        if delta == 0 {
            return;
        }
        for (&at, &value) in &self.div_x {
            let shift = Self::minus_site(self.side, site, at);
            Self::add_entry(
                &mut self.correlation_background,
                shift,
                Self::mul(delta, value),
            );
        }
        for axis in 0..2 {
            let previous = Self::minus_site(self.side, site, self.axis_step(axis));
            Self::add_entry(
                &mut self.y_background,
                Edge {
                    axis,
                    site: previous,
                },
                delta,
            );
            Self::add_entry(
                &mut self.y_background,
                Edge { axis, site },
                Self::neg(delta),
            );
        }
        self.b[site] = Self::sub(self.b[site], delta);
        // B^T C=0: curl_y does not change.
    }

    /// Current exact nonzero support, excluding index/allocator overhead.
    pub fn support_sizes(&self) -> [usize; 5] {
        [
            self.x_background.len(),
            self.y_background.len(),
            self.curl_y.len(),
            self.div_x.len(),
            self.correlation_background.len(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::{Edge, TorusFrame};
    use std::collections::BTreeSet;

    fn sum<const P: u32>(x: u32, y: u32) -> u32 {
        (x + y) % P
    }

    fn add_raw<const P: u32>(values: &mut [u32], n: usize, edge: Edge, delta: u32) {
        let at = edge.axis * n + edge.site;
        values[at] = sum::<P>(values[at], delta % P);
    }

    // Independent explicit oriented square, not the implementation's x() formula.
    fn face_raw<const P: u32>(side: usize, x: &mut [u32], site: usize, delta: u32) {
        let n = side * side;
        let row = site / side;
        let col = site % side;
        let east = row * side + (col + 1) % side;
        let north = ((row + 1) % side) * side + col;
        let delta = delta % P;
        let negative = (P - delta) % P;
        for (edge, value) in [
            (Edge { axis: 0, site }, delta),
            (
                Edge {
                    axis: 1,
                    site: east,
                },
                delta,
            ),
            (
                Edge {
                    axis: 0,
                    site: north,
                },
                negative,
            ),
            (Edge { axis: 1, site }, negative),
        ] {
            add_raw::<P>(x, n, edge, value);
        }
    }

    fn vertex_raw<const P: u32>(side: usize, y: &mut [u32], site: usize, delta: u32) {
        let n = side * side;
        let row = site / side;
        let col = site % side;
        let delta = delta % P;
        for (axis, previous) in [
            (0, row * side + (col + side - 1) % side),
            (1, ((row + side - 1) % side) * side + col),
        ] {
            add_raw::<P>(
                y,
                n,
                Edge {
                    axis,
                    site: previous,
                },
                delta,
            );
            add_raw::<P>(y, n, Edge { axis, site }, (P - delta) % P);
        }
    }

    fn check_all<const P: u32>(frame: &TorusFrame<P>, x: &[u32], y: &[u32]) {
        let side = frame.side;
        let n = side * side;
        for axis in 0..2 {
            for site in 0..n {
                let edge = Edge { axis, site };
                assert_eq!(frame.x(edge), x[axis * n + site]);
                assert_eq!(frame.y(edge), y[axis * n + site]);
            }
        }
        for shift in 0..n {
            let mut direct = 0;
            for axis in 0..2 {
                for row in 0..side {
                    for col in 0..side {
                        let other_row = (row + shift / side) % side;
                        let other_col = (col + shift % side) % side;
                        let left = x[axis * n + row * side + col];
                        let right = y[axis * n + other_row * side + other_col];
                        direct = (direct + left * right) % P;
                    }
                }
            }
            assert_eq!(frame.correlation(shift), direct, "shift {shift}");
        }
        let [kx, ky, sp, sq, sc] = frame.support_sizes();
        assert!(sp <= n.min(2 * ky));
        assert!(sq <= n.min(2 * kx));
        assert!(sc <= n.min(kx * ky));
        assert!(frame.x_background.values().all(|v| *v != 0));
        assert!(frame.y_background.values().all(|v| *v != 0));
        assert!(frame.curl_y.values().all(|v| *v != 0));
        assert!(frame.div_x.values().all(|v| *v != 0));
        assert!(frame.correlation_background.values().all(|v| *v != 0));
    }

    fn mixed_updates<const P: u32>() {
        for side in [3, 4, 5] {
            let n = side * side;
            let mut frame = TorusFrame::<P>::new(side, &[], &[]);
            let mut x = vec![0; 2 * n];
            let mut y = vec![0; 2 * n];
            for step in 0..72 {
                let site = (step * 7 + 2) % n;
                let other = (step * 11 + 1) % n;
                let delta = (step as u32 * 3 + step as u32 / 2 + 1) % (P - 1) + 1;
                let epsilon = (step as u32 * 5 + step as u32 / 3 + 2) % (P - 1) + 1;
                let edge = Edge {
                    axis: step % 2,
                    site,
                };
                let other_edge = Edge {
                    axis: step % 2,
                    site: other,
                };
                match step % 6 {
                    0 => {
                        frame.add_face(site, delta);
                        face_raw::<P>(side, &mut x, site, delta);
                    }
                    1 => {
                        frame.add_vertex(site, delta);
                        vertex_raw::<P>(side, &mut y, site, delta);
                    }
                    2 => {
                        frame.add_native_x(edge, delta);
                        add_raw::<P>(&mut x, n, edge, delta);
                    }
                    3 => {
                        frame.add_native_y(edge, delta);
                        add_raw::<P>(&mut y, n, edge, delta);
                    }
                    4 => {
                        frame.add_face(site, delta);
                        frame.add_vertex(other, epsilon);
                        face_raw::<P>(side, &mut x, site, delta);
                        vertex_raw::<P>(side, &mut y, other, epsilon);
                    }
                    _ => {
                        frame.add_native_x(edge, delta);
                        frame.add_native_y(other_edge, epsilon);
                        add_raw::<P>(&mut x, n, edge, delta);
                        add_raw::<P>(&mut y, n, other_edge, epsilon);
                    }
                }
                check_all(&frame, &x, &y);
            }
        }
    }

    #[test]
    fn all_observations_survive_both_fast_paths_and_general_fallbacks() {
        mixed_updates::<2>();
        mixed_updates::<3>();
        mixed_updates::<5>();
        mixed_updates::<7>();
    }

    #[test]
    fn local_frame_transfers_preserve_all_original_observations() {
        for side in [3, 4] {
            let n = side * side;
            let mut frame = TorusFrame::<5>::new(
                side,
                &[
                    (Edge { axis: 0, site: 0 }, 2),
                    (
                        Edge {
                            axis: 1,
                            site: n - 1,
                        },
                        3,
                    ),
                ],
                &[
                    (Edge { axis: 1, site: 1 }, 1),
                    (
                        Edge {
                            axis: 0,
                            site: n / 2,
                        },
                        4,
                    ),
                ],
            );
            for site in 0..n {
                frame.add_face(site, (site as u32 + 1) % 5);
                frame.add_vertex(site, (site as u32 * 3 + 2) % 5);
            }
            let x: Vec<_> = (0..2 * n)
                .map(|i| {
                    frame.x(Edge {
                        axis: i / n,
                        site: i % n,
                    })
                })
                .collect();
            let y: Vec<_> = (0..2 * n)
                .map(|i| {
                    frame.y(Edge {
                        axis: i / n,
                        site: i % n,
                    })
                })
                .collect();
            let curl_before = frame.curl_y.clone();
            let div_before = frame.div_x.clone();
            for site in 0..n {
                for delta in 1..5 {
                    frame.transfer_face_to_background(site, delta);
                    check_all(&frame, &x, &y);
                    frame.transfer_vertex_to_background(site, delta);
                    check_all(&frame, &x, &y);
                    assert_eq!(frame.curl_y, curl_before);
                    assert_eq!(frame.div_x, div_before);
                }
            }
        }
    }

    #[test]
    fn cancelled_background_events_leave_no_defect_history() {
        let mut frame = TorusFrame::<7>::new(3, &[], &[]);
        frame.add_face(2, 4);
        frame.add_vertex(5, 2);
        for step in 0..90 {
            let edge = Edge {
                axis: step % 2,
                site: step % 9,
            };
            frame.add_native_x(edge, 3);
            frame.add_native_y(edge, 5);
            frame.add_native_x(edge, 4);
            frame.add_native_y(edge, 2);
            assert_eq!(frame.support_sizes(), [0; 5]);
        }
        assert_eq!(frame.a.len() + frame.b.len(), 18);
        for shift in 0..9 {
            assert_eq!(frame.correlation(shift), 0);
        }
    }

    #[test]
    fn zero_local_defects_do_not_erase_topological_background_pairing() {
        let horizontal: Vec<_> = (0..9).map(|site| (Edge { axis: 0, site }, 1)).collect();
        let frame = TorusFrame::<5>::new(3, &horizontal, &horizontal);
        assert!(frame.curl_y.is_empty());
        assert!(frame.div_x.is_empty());
        for shift in 0..9 {
            assert_eq!(frame.correlation(shift), 4);
        }
    }

    fn canonical_quotient(vector: &[u32], modulus: u32) -> Vec<u32> {
        let anchor = vector[vector.len() - 1];
        vector[..vector.len() - 1]
            .iter()
            .map(|value| (value + modulus - anchor) % modulus)
            .collect()
    }

    #[test]
    fn exact_quotient_neighbors_force_one_write_redundancy() {
        for modulus in [2, 3, 5, 7] {
            for n in 3..=7 {
                // Translation invariance makes the degree independent of the chosen state.
                let start: Vec<u32> = (0..n).map(|i| (i as u32 * 3 + 1) % modulus).collect();
                let zero = canonical_quotient(&start, modulus);
                let mut single = BTreeSet::new();
                let mut paired = BTreeSet::new();
                for site in 0..n {
                    for delta in 1..modulus {
                        let mut next = start.clone();
                        next[site] = (next[site] + delta) % modulus;
                        let next = canonical_quotient(&next, modulus);
                        assert_ne!(next, zero);
                        single.insert(next.clone());
                        paired.insert((next.clone(), zero.clone()));
                        paired.insert((zero.clone(), next));
                    }
                }
                assert_eq!(single.len(), n * (modulus as usize - 1));
                assert_eq!(paired.len(), 2 * n * (modulus as usize - 1));
                assert!(single.len() > (n - 1) * (modulus as usize - 1));
                assert!(paired.len() > (2 * n - 1) * (modulus as usize - 1));
            }
        }
    }
}
