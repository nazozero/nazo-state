//! Exact fixed sparse-code decoder by minimum cut. Finite research prototype.
//! Rust 1.100.0, Edition 2024. No engine or CPU-performance claim.
#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::io::{self, BufRead, Write};

fn endpoints(mask: u64, h: usize) -> (usize, usize) {
    assert!(mask > 0 && mask < (1 << h) && mask.count_ones() <= 2);
    let first = mask.trailing_zeros() as usize + 1;
    let rest = mask & (mask - 1);
    if rest == 0 {
        (0, first)
    } else {
        (first, rest.trailing_zeros() as usize + 1)
    }
}

fn representative(parent: &mut [usize], mut v: usize) -> usize {
    while parent[v] != v {
        parent[v] = parent[parent[v]];
        v = parent[v];
    }
    v
}

fn minimum_cut(mut capacity: Vec<Vec<u64>>, source: usize, sink: usize) -> (u64, Vec<bool>) {
    let n = capacity.len();
    let mut flow = 0;
    loop {
        let mut previous = vec![usize::MAX; n];
        previous[source] = source;
        let mut queue = VecDeque::from([source]);
        while let Some(u) = queue.pop_front() {
            for (v, prev) in previous.iter_mut().enumerate() {
                if *prev == usize::MAX && capacity[u][v] != 0 {
                    *prev = u;
                    queue.push_back(v);
                }
            }
        }
        if previous[sink] == usize::MAX {
            return (flow, previous.iter().map(|&p| p != usize::MAX).collect());
        }
        let mut amount = u64::MAX;
        let mut v = sink;
        while v != source {
            let u = previous[v];
            amount = amount.min(capacity[u][v]);
            v = u;
        }
        v = sink;
        while v != source {
            let u = previous[v];
            capacity[u][v] -= amount;
            capacity[v][u] += amount;
            v = u;
        }
        flow += amount;
    }
}

fn decoder(
    h: usize,
    target: u64,
    hint_costs: &[u64],
    forbidden: &[u64],
    allowed: &[(u64, u64)],
) -> Option<(u64, u64)> {
    // The executable verifies finite instances; the theorem does not use h<=12.
    assert!((1..=12).contains(&h) && hint_costs.len() == h);
    let mut parent: Vec<_> = (0..=h).collect();
    for &mask in forbidden {
        let (a, b) = endpoints(mask, h);
        let a = representative(&mut parent, a);
        let b = representative(&mut parent, b);
        parent[a] = b;
    }
    let mut roots = Vec::new();
    let mut component = Vec::new();
    for v in 0..=h {
        let root = representative(&mut parent, v);
        let index = if let Some(i) = roots.iter().position(|&r| r == root) {
            i
        } else {
            roots.push(root);
            roots.len() - 1
        };
        component.push(index);
    }
    let (u, v) = endpoints(target, h);
    let (u, v) = (component[u], component[v]);
    if u == v {
        return None;
    }
    let total = hint_costs
        .iter()
        .chain(allowed.iter().map(|(_, cost)| cost))
        .sum::<u64>();
    assert!(total < 1_000_000_000, "bounded verification capacities");
    let pin = total + 1;
    let source = roots.len();
    let sink = source + 1;
    let mut answer = None;
    for (one, zero) in [(u, v), (v, u)] {
        if one == component[0] {
            continue;
        }
        let mut capacity = vec![vec![0; sink + 1]; sink + 1];
        for i in 1..=h {
            capacity[component[i]][sink] += hint_costs[i - 1];
        }
        for &(mask, cost) in allowed {
            let (a, b) = endpoints(mask, h);
            let (a, b) = (component[a], component[b]);
            if a != b {
                capacity[a][b] += cost;
                capacity[b][a] += cost;
            }
        }
        capacity[source][one] += pin;
        capacity[zero][sink] += pin;
        capacity[component[0]][sink] += pin;
        let (cost, reachable) = minimum_cut(capacity, source, sink);
        assert!(cost < pin && !reachable[component[0]]);
        let mut q = 0;
        for i in 1..=h {
            if reachable[component[i]] {
                q |= 1 << (i - 1);
            }
        }
        if answer.is_none_or(|(old, _)| cost < old) {
            answer = Some((cost, q));
        }
    }
    answer
}

fn list(text: &str) -> Vec<u64> {
    if text.is_empty() {
        Vec::new()
    } else {
        text.split(',').map(|s| s.parse().unwrap()).collect()
    }
}

fn main() {
    let input = io::stdin();
    let mut output = io::BufWriter::new(io::stdout().lock());
    for line in input.lock().lines() {
        let line = line.unwrap();
        let parts: Vec<_> = line.split('|').collect();
        assert_eq!(parts.len(), 5);
        let h = parts[0].parse().unwrap();
        let target = parts[1].parse().unwrap();
        let hint_costs = list(parts[2]);
        let forbidden = list(parts[3]);
        let allowed: Vec<_> = if parts[4].is_empty() {
            Vec::new()
        } else {
            parts[4]
                .split(',')
                .map(|s| {
                    let (mask, cost) = s.split_once(':').unwrap();
                    (mask.parse().unwrap(), cost.parse().unwrap())
                })
                .collect()
        };
        match decoder(h, target, &hint_costs, &forbidden, &allowed) {
            Some((cost, q)) => writeln!(output, "{cost},{q}").unwrap(),
            None => writeln!(output, "none").unwrap(),
        }
    }
}
