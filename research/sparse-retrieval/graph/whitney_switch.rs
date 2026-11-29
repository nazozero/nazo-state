//! Sequential two-terminal recoding construction for Issue #27.
//! rustc +1.100.0 --edition=2024 -D warnings whitney_switch.rs
//! Scalars model XOR metadata, not arbitrary native Rust payloads.
#![forbid(unsafe_code)]

#[derive(Clone, Copy)]
struct Edge {
    ends: [usize; 2],
    switched_side: bool,
}

struct State {
    edges: Vec<Edge>,
    raw: Vec<u64>,
    hints: Vec<u64>,
    side_start: usize,
    side_len: usize,
    orientation: bool,
}

impl State {
    fn new(p: usize, r: usize) -> Self {
        assert!(p >= 1 && r >= 1);
        let side_len = 1 + p + 2 * r;
        let mut edges = Vec::new();
        for side in 0..2 {
            let hub = 2 + side * side_len;
            let mut push = |a, b| {
                edges.push(Edge {
                    ends: [a, b],
                    switched_side: side == 1,
                });
            };
            push(0, hub);
            push(1, hub);
            for i in 0..p {
                let leaf = hub + 1 + i;
                push(0, leaf);
                push(leaf, hub);
            }
            for i in 0..r {
                let a = hub + 1 + p + 2 * i;
                let b = a + 1;
                push(hub, a);
                push(a, b);
                push(b, hub);
            }
        }
        let m = edges.len();
        Self {
            edges,
            raw: vec![0; m],
            hints: vec![0; 2 + 2 * side_len],
            side_start: 2 + side_len,
            side_len,
            orientation: false,
        }
    }

    fn endpoints(&self, index: usize) -> [usize; 2] {
        let edge = self.edges[index];
        edge.ends.map(|v| {
            if self.orientation && edge.switched_side && v < 2 {
                1 - v
            } else {
                v
            }
        })
    }

    fn overwrite(&mut self, index: usize, value: u64) {
        let delta = self.raw[index] ^ value;
        let [a, b] = self.endpoints(index);
        self.raw[index] = value;
        self.hints[a] ^= delta;
        self.hints[b] ^= delta;
    }

    fn switch(&mut self) -> usize {
        // side_len hint reads form z, then two terminal hint reads are needed
        // for the two read-modify-writes. No raw values are read or copied.
        let z = self.hints[self.side_start..self.side_start + self.side_len]
            .iter()
            .fold(0, |acc, value| acc ^ value);
        self.hints[0] ^= z;
        self.hints[1] ^= z;
        self.orientation = !self.orientation;
        self.side_len
    }

    fn assert_invariant(&self) {
        let mut recomputed = vec![0; self.hints.len()];
        for (index, &value) in self.raw.iter().enumerate() {
            let [a, b] = self.endpoints(index);
            recomputed[a] ^= value;
            recomputed[b] ^= value;
        }
        assert_eq!(self.hints, recomputed);
    }

    fn read_from_vertex(&self, target: usize, vertex: usize) -> (u64, usize) {
        assert!(self.endpoints(target).contains(&vertex));
        let mut value = self.hints[vertex];
        let mut probes = 1;
        // This verification prototype scans m edge descriptors. The theorem
        // counts data-cell probes separately; it does not call this O(probes)
        // CPU work or claim free routing.
        for index in 0..self.edges.len() {
            if index != target && self.endpoints(index).contains(&vertex) {
                value ^= self.raw[index];
                probes += 1;
            }
        }
        (value, probes)
    }

    fn verify_queries(&self, expected_worst: usize) -> usize {
        let mut worst = 0;
        for target in 0..self.edges.len() {
            let [a, b] = self.endpoints(target);
            let left = self.read_from_vertex(target, a);
            let right = self.read_from_vertex(target, b);
            assert_eq!(left.0, self.raw[target]);
            assert_eq!(right.0, self.raw[target]);
            worst = worst.max(left.1.min(right.1));
        }
        assert_eq!(worst, expected_worst);
        self.edges.len() * 2
    }
}

fn main() {
    let mut updates = 0;
    let mut switches = 0;
    let mut queries = 0;
    let mut z_hint_reads_for_switches = 0;
    let mut digest = 0_u64;
    for p in 1..=8 {
        for r in 1..=4 {
            let mut state = State::new(p, r);
            let n = state.hints.len();
            let m = state.raw.len();
            assert_eq!(n, 4 + 2 * p + 4 * r);
            assert_eq!(m, 4 * p + 4 + 6 * r);
            for i in 0..m {
                let value = (i as u64 + 1)
                    .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                    .rotate_left((p + r) as u32);
                state.overwrite(i, value);
                updates += 1;
            }
            for step in 0..(4 * m) {
                let index = (7 * step + 3) % m;
                let value =
                    state.raw[index] ^ (step as u64 + 1).wrapping_mul(0xd6e8_feb8_6659_fd93);
                state.overwrite(index, value);
                updates += 1;
                state.assert_invariant();
                z_hint_reads_for_switches += state.switch();
                switches += 1;
                state.assert_invariant();
                let bound = if state.orientation {
                    p + 2
                } else {
                    p + 2 + p.min(2 * r)
                };
                queries += state.verify_queries(bound);
                digest = digest.rotate_left(1) ^ state.hints[step % n];
            }
        }
    }
    let terminal_hint_reads = 2 * switches;
    let total_hint_reads = z_hint_reads_for_switches + terminal_hint_reads;
    println!(
        "{{\"status\":\"passed\",\"families\":32,\"overwrites\":{updates},\"switches\":{switches},\"endpoint_queries\":{queries},\"switch_z_hint_reads\":{z_hint_reads_for_switches},\"switch_terminal_hint_reads\":{terminal_hint_reads},\"switch_total_hint_reads\":{total_hint_reads},\"hint_writes_per_switch\":2,\"orientation_field_reads_per_switch\":1,\"orientation_field_writes_per_switch\":1,\"orientation_physical_bytes\":1,\"digest\":\"{digest:016x}\",\"scope\":\"sequential scalar construction; not timing or independent optimality proof\"}}"
    );
}
