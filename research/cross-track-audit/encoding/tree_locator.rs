#![forbid(unsafe_code)]
//! Fixed-member locator labels only; no key map, payload, TTL or concurrency.
//! SUM is a fixed compile-time affine offset. The Vec header and allocation
//! remain real storage costs even though the mathematical array has n-1 words.
use std::collections::VecDeque;

struct TreeLocator<const SUM: u64> {
    edges: Vec<u64>,
}

#[derive(Clone, Copy, Default)]
struct Work {
    label_probes: usize,
    changed_symbols: usize,
}

fn parent(v: usize) -> usize {
    if v <= 3 { 0 } else { (v - 2) / 2 }
}

impl<const SUM: u64> TreeLocator<SUM> {
    fn from_labels(labels: &[u64]) -> Self {
        assert!(!labels.is_empty());
        assert_eq!(labels.iter().fold(0, |a, b| a ^ b), SUM);
        let mut edges = labels[1..].to_vec();
        for v in (1..labels.len()).rev() {
            let p = parent(v);
            if p != 0 {
                edges[p - 1] ^= edges[v - 1];
            }
        }
        Self { edges }
    }

    fn len(&self) -> usize {
        self.edges.len() + 1
    }

    fn read(&self, v: usize) -> (u64, usize) {
        assert!(v < self.len());
        let mut value = if v == 0 { SUM } else { self.edges[v - 1] };
        let mut probes = usize::from(v != 0);
        let (first, count) = if v == 0 { (1, 3) } else { (2 * v + 2, 2) };
        for child in first..(first + count).min(self.len()) {
            value ^= self.edges[child - 1];
            probes += 1;
        }
        (value, probes)
    }

    fn swap(&mut self, mut a: usize, mut b: usize) -> Work {
        let (x, qx) = self.read(a);
        let (y, qy) = self.read(b);
        let delta = x ^ y;
        let mut work = Work { label_probes: qx + qy, changed_symbols: 0 };
        if delta == 0 {
            return work;
        }
        while a != b {
            let v = if a > b { &mut a } else { &mut b };
            self.edges[*v - 1] ^= delta;
            *v = parent(*v);
            work.changed_symbols += 1;
        }
        work
    }
}

// Independent breadth-first distance oracle. It never reads the encoded data
// or follows the repair implementation's larger-index climbing rule.
fn distances(n: usize) -> Vec<Vec<usize>> {
    let mut graph = vec![Vec::new(); n];
    for v in 1..n {
        let p = parent(v);
        graph[v].push(p);
        graph[p].push(v);
    }
    (0..n).map(|start| {
        let mut distance = vec![usize::MAX; n];
        distance[start] = 0;
        let mut queue = VecDeque::from([start]);
        while let Some(v) = queue.pop_front() {
            for &next in &graph[v] {
                if distance[next] == usize::MAX {
                    distance[next] = distance[v] + 1;
                    queue.push_back(next);
                }
            }
        }
        distance
    }).collect()
}

fn permutations<F: FnMut(&[u64])>(values: &mut [u64], k: usize, action: &mut F) {
    if k == values.len() {
        action(values);
    } else {
        for j in k..values.len() {
            values.swap(k, j);
            permutations(values, k + 1, action);
            values.swap(k, j);
        }
    }
}

#[derive(Default)]
struct Receipt {
    permutations: u64,
    swaps: u64,
    label_checks: u64,
    max_query_probes: usize,
    max_swap_probes: usize,
    max_changes: usize,
    changed_symbols_including_restore: u64,
}

fn verify(n: usize) -> Receipt {
    let mut labels: Vec<u64> = (0..n - 1).map(|i| 1u64 << i).collect();
    let sum = labels.iter().fold(0, |a, b| a ^ b);
    labels.push(sum);
    let distance = distances(n);
    let mut receipt = Receipt::default();
    permutations(&mut labels, 0, &mut |values| {
        receipt.permutations += 1;
        let mut code = TreeLocator::<0>::from_labels(values);
        assert_eq!(code.edges.len(), n - 1);
        assert_eq!(code.edges.capacity(), n - 1);
        for (v, value) in values.iter().enumerate() {
            let (actual, probes) = code.read(v);
            assert_eq!(actual, *value);
            assert!(probes <= 3);
            receipt.max_query_probes = receipt.max_query_probes.max(probes);
            receipt.label_checks += 1;
        }
        for (i, row) in distance.iter().enumerate() {
            for (j, expected_distance) in row.iter().enumerate().skip(i + 1) {
                let work = code.swap(i, j);
                receipt.swaps += 1;
                assert_eq!(work.changed_symbols, *expected_distance);
                receipt.max_changes = receipt.max_changes.max(work.changed_symbols);
                receipt.max_swap_probes = receipt.max_swap_probes.max(work.label_probes);
                receipt.changed_symbols_including_restore += work.changed_symbols as u64;
                for (v, value) in values.iter().enumerate() {
                    let expected = if v == i { values[j] } else if v == j { values[i] } else { *value };
                    assert_eq!(code.read(v).0, expected);
                    receipt.label_checks += 1;
                }
                let undo = code.swap(i, j);
                assert_eq!(undo.changed_symbols, *expected_distance);
                receipt.changed_symbols_including_restore += undo.changed_symbols as u64;
                for (v, value) in values.iter().enumerate() {
                    assert_eq!(code.read(v).0, *value);
                    receipt.label_checks += 1;
                }
            }
        }
    });
    assert!(receipt.max_changes <= 2 * (n.ilog2() as usize));
    receipt
}

fn main() {
    println!("{{\"schema\":1,\"scope\":\"fixed-member symbol counts, no hardware timing\",\"vec_header_bytes\":{},\"cases\":[", std::mem::size_of::<TreeLocator<0>>());
    for n in 3..=8 {
        let r = verify(n);
        println!("{{\"n\":{n},\"stored_symbols\":{},\"permutations\":{},\"swap_cases\":{},\"label_checks\":{},\"max_query_probes\":{},\"max_swap_label_probes\":{},\"max_changed_symbols\":{},\"changes_including_restore\":{}}}{}",
                 n-1, r.permutations, r.swaps, r.label_checks, r.max_query_probes,
                 r.max_swap_probes, r.max_changes, r.changed_symbols_including_restore,
                 if n == 8 { "" } else { "," });
    }
    println!("]}}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affine_offset_and_equal_label_swap() {
        let mut code = TreeLocator::<1>::from_labels(&[0, 2, 3]);
        assert_eq!(code.read(0).0, 0);
        code.swap(0, 2);
        assert_eq!(code.read(0).0, 3);
        assert_eq!(code.read(2).0, 0);
        let mut repeated = TreeLocator::<0>::from_labels(&[4, 4, 0]);
        let work = repeated.swap(0, 1);
        assert_eq!(work.changed_symbols, 0);
        assert_eq!(repeated.read(0).0, 4);
        assert_eq!(repeated.read(2).0, 0);
    }

    #[test]
    fn all_four_label_permutations_and_swaps() {
        let r = verify(4);
        assert_eq!(r.permutations, 24);
        assert_eq!(r.swaps, 144);
        assert_eq!(r.max_query_probes, 3);
        assert_eq!(r.max_changes, 2);
    }
}
