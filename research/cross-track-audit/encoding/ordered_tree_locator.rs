#![forbid(unsafe_code)]
//! Sequential prefix-ordered control. This is not a concurrent protocol.
//! Kept separate from tree_locator.rs so its original source/receipt remain intact.

struct OrderedLocator<const SUM: u64> {
    edges: Vec<u64>,
}

#[derive(Default)]
struct Work {
    label_probes: usize,
    changes: usize,
    scratch_initialized_words: usize,
    scratch_capacity_words: usize,
    parent_steps: usize,
}

fn parent(v: usize) -> usize {
    if v <= 3 { 0 } else { (v - 2) / 2 }
}

impl<const SUM: u64> OrderedLocator<SUM> {
    fn from_labels(labels: &[u64]) -> Self {
        assert!(!labels.is_empty());
        assert_eq!(labels.iter().fold(0, |x, y| x ^ y), SUM);
        let mut edges = labels[1..].to_vec();
        for v in (1..labels.len()).rev() {
            let p = parent(v);
            if p > 0 { edges[p - 1] ^= edges[v - 1]; }
        }
        Self { edges }
    }

    fn read(&self, v: usize) -> (u64, usize) {
        let n = self.edges.len() + 1;
        assert!(v < n);
        let mut value = if v == 0 { SUM } else { self.edges[v - 1] };
        let mut probes = usize::from(v > 0);
        let (first, count) = if v == 0 { (1, 3) } else { (2 * v + 2, 2) };
        for child in first..(first + count).min(n) {
            value ^= self.edges[child - 1];
            probes += 1;
        }
        (value, probes)
    }

    fn swap_ordered<F: FnMut(&Self, usize)>(&mut self, a: usize, b: usize, mut prefix: F) -> Work {
        let (x, qx) = self.read(a);
        let (y, qy) = self.read(b);
        let delta = x ^ y;
        let mut work = Work { label_probes: qx + qy, ..Work::default() };
        if delta == 0 { return work; }
        // Two monotone climbs only discover the path. No encoded cell is written here.
        let (mut u, mut v) = (a, b);
        let (mut left, mut right) = (vec![u], vec![v]);
        while u != v {
            if u > v {
                u = parent(u);
                left.push(u);
            } else {
                v = parent(v);
                right.push(v);
            }
            work.parent_steps += 1;
        }
        work.scratch_initialized_words = left.len() + right.len();
        work.scratch_capacity_words = left.capacity() + right.capacity();
        // First a -> LCA; then LCA -> b. Each completed store is a single prefix.
        for pair in left.windows(2) {
            self.edges[pair[0] - 1] ^= delta;
            work.changes += 1;
            prefix(self, pair[1]);
        }
        for pair in right.windows(2).rev() {
            self.edges[pair[0] - 1] ^= delta;
            work.changes += 1;
            prefix(self, pair[0]);
        }
        work
    }
}

fn permutations<F: FnMut(&[u64])>(x: &mut [u64], k: usize, f: &mut F) {
    if k == x.len() { f(x); }
    else {
        for j in k..x.len() {
            x.swap(k, j);
            permutations(x, k + 1, f);
            x.swap(k, j);
        }
    }
}

// Independent path-length oracle: undirected graph breadth-first search.
fn distances(n: usize) -> Vec<Vec<usize>> {
    let mut graph = vec![Vec::new(); n];
    for v in 1..n {
        graph[v].push(parent(v));
        graph[parent(v)].push(v);
    }
    (0..n).map(|s| {
        let mut d = vec![usize::MAX; n];
        d[s] = 0;
        let mut todo = std::collections::VecDeque::from([s]);
        while let Some(v) = todo.pop_front() {
            for &u in &graph[v] {
                if d[u] == usize::MAX {
                    d[u] = d[v] + 1;
                    todo.push_back(u);
                }
            }
        }
        d
    }).collect()
}

#[derive(Default)]
struct Receipt {
    permutations: u64,
    swaps: u64,
    prefixes: u64,
    label_checks: u64,
    max_boundary: usize,
    max_label_probes: usize,
    max_changes: usize,
    max_scratch_initialized_words: usize,
    max_scratch_capacity_words: usize,
}

fn verify(n: usize) -> Receipt {
    let mut labels: Vec<u64> = (0..n - 1).map(|i| 1u64 << i).collect();
    labels.push(labels.iter().fold(0, |x, y| x ^ y));
    let distance = distances(n);
    let mut r = Receipt::default();
    permutations(&mut labels, 0, &mut |values| {
        r.permutations += 1;
        let mut code = OrderedLocator::<0>::from_labels(values);
        for (a, row) in distance.iter().enumerate() {
            for (b, &d) in row.iter().enumerate().skip(a + 1) {
                let delta = values[a] ^ values[b];
                let mut local_prefixes = 0;
                let work = code.swap_ordered(a, b, |state, frontier| {
                    local_prefixes += 1;
                    let mut boundary = 0;
                    for (v, &original) in values.iter().enumerate() {
                        let expected = original ^ if (v == a) ^ (v == frontier) { delta } else { 0 };
                        let (actual, probes) = state.read(v);
                        assert!(probes <= 3);
                        assert_eq!(actual, expected);
                        boundary += usize::from(actual != original);
                        r.label_checks += 1;
                    }
                    assert_eq!(boundary, 2);
                    r.max_boundary = r.max_boundary.max(boundary);
                    r.prefixes += 1;
                });
                assert_eq!(work.changes, d);
                assert_eq!(work.parent_steps, d);
                assert_eq!(local_prefixes, d);
                assert_eq!(work.scratch_initialized_words, d + 2);
                r.swaps += 1;
                r.max_changes = r.max_changes.max(d);
                r.max_label_probes = r.max_label_probes.max(work.label_probes);
                r.max_scratch_initialized_words = r.max_scratch_initialized_words.max(work.scratch_initialized_words);
                r.max_scratch_capacity_words = r.max_scratch_capacity_words.max(work.scratch_capacity_words);
                for (v, &original) in values.iter().enumerate() {
                    let expected = if v == a { values[b] } else if v == b { values[a] } else { original };
                    assert_eq!(code.read(v).0, expected);
                    r.label_checks += 1;
                }
                let undo = code.swap_ordered(a, b, |_, _| {});
                assert_eq!(undo.changes, d);
                for (v, &original) in values.iter().enumerate() {
                    assert_eq!(code.read(v).0, original);
                    r.label_checks += 1;
                }
            }
        }
    });
    r
}

fn main() {
    // Affine offset is fixed in the type; no hidden per-instance SUM word.
    let mut affine = OrderedLocator::<1>::from_labels(&[0, 2, 3]);
    affine.swap_ordered(0, 2, |_, _| {});
    assert_eq!(affine.read(0).0, 3);
    assert_eq!(affine.read(2).0, 0);
    let mut equal = OrderedLocator::<0>::from_labels(&[4, 4, 0]);
    let work = equal.swap_ordered(0, 1, |_, _| panic!("equal labels must not write"));
    assert_eq!(work.changes, 0);
    assert_eq!(work.scratch_capacity_words, 0);
    // Preserve the former two-ended schedule as a scope-negative control.
    // In the fixed tree n<=4 has diameter<=2, so n=5 is the first possible case.
    let originals = [1, 2, 4, 8, 15];
    let mut former = OrderedLocator::<0>::from_labels(&originals);
    let delta = originals[2] ^ originals[4];
    let (mut a, mut b) = (2, 4);
    for _ in 0..2 {
        let v = if a > b { &mut a } else { &mut b };
        former.edges[*v - 1] ^= delta;
        *v = parent(*v);
    }
    let boundary: Vec<usize> = (0..5).filter(|&v| former.read(v).0 != originals[v]).collect();
    assert_eq!(boundary, [0, 1, 2, 4]);
    assert_eq!((0..5).map(|v| former.read(v).0).collect::<Vec<_>>(), [10, 9, 15, 8, 4]);
    println!("{{\"schema\":1,\"scope\":\"sequential ordered prefixes; no concurrent publication or timing\",\"scratch_vec_headers_bytes\":{},\"usize_bytes\":{},\"two_ended_negative_control\":{{\"n\":5,\"swap\":[2,4],\"written_child_edges\":[4,2],\"boundary\":[0,1,2,4],\"labels_before\":[1,2,4,8,15],\"labels_intermediate\":[10,9,15,8,4]}},\"cases\":[", 2 * std::mem::size_of::<Vec<usize>>(), std::mem::size_of::<usize>());
    for n in 3..=8 {
        let r = verify(n);
        println!("{{\"n\":{n},\"permutations\":{},\"swap_cases\":{},\"prefix_states\":{},\"label_checks\":{},\"max_boundary\":{},\"max_swap_label_probes\":{},\"max_changed_symbols\":{},\"max_scratch_initialized_words\":{},\"max_scratch_capacity_words\":{}}}{}", r.permutations, r.swaps, r.prefixes, r.label_checks, r.max_boundary, r.max_label_probes, r.max_changes, r.max_scratch_initialized_words, r.max_scratch_capacity_words, if n == 8 { "" } else { "," });
    }
    println!("]}}");
}
