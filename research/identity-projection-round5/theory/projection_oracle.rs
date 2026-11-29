//! Independent finite oracle for the projection-closure note.
//! rustc +1.100.0 --edition 2024 -O projection_oracle.rs -o /tmp/projection_oracle
use std::collections::VecDeque;

const R: usize = 3;
const C: usize = 2;
const S: usize = R * C;

#[derive(Debug)]
struct Search {
    path: Option<Vec<usize>>,
    reached: u8,
}

fn search(slots: &[u8; S], incoming: u8) -> Search {
    let mut queue = VecDeque::new();
    let mut reached = incoming;
    let mut via = [None; R];
    for r in 0..R {
        if incoming & (1 << r) != 0 {
            queue.push_back(r);
        }
    }
    while let Some(r) = queue.pop_front() {
        if let Some(s) = (r * C..(r + 1) * C).find(|&s| slots[s] == 0) {
            let mut path = vec![s];
            let mut current = r;
            while let Some(slot) = via[current] {
                path.push(slot);
                current = slot / C;
            }
            return Search {
                path: Some(path),
                reached,
            };
        }
        for (s, &mask) in slots.iter().enumerate().skip(r * C).take(C) {
            for t in 0..R {
                if mask & (1 << t) != 0 && reached & (1 << t) == 0 {
                    reached |= 1 << t;
                    via[t] = Some(s);
                    queue.push_back(t);
                }
            }
        }
    }
    Search {
        path: None,
        reached,
    }
}

// No graph or BFS here: exhaust all legal assignments by a capacity DP.
fn exact_moves(slots: &[u8; S], incoming: u8) -> Option<u8> {
    const BASE: usize = C + 1;
    const STATES: usize = BASE * BASE * BASE;
    let mut dp = [u8::MAX; STATES];
    dp[0] = 0;
    let entries = slots
        .iter()
        .enumerate()
        .filter(|(_, e)| **e != 0)
        .map(|(s, &e)| (e, Some(s / C)))
        .chain(std::iter::once((incoming, None)));
    for (e, original) in entries {
        let mut next = [u8::MAX; STATES];
        for (state, &cost) in dp.iter().enumerate() {
            if cost == u8::MAX {
                continue;
            }
            let mut weight = 1;
            for r in 0..R {
                if e & (1 << r) != 0 && (state / weight) % BASE < C {
                    let increment = u8::from(original.is_some_and(|old| old != r));
                    next[state + weight] = next[state + weight].min(cost + increment);
                }
                weight *= BASE;
            }
        }
        dp = next;
    }
    dp.into_iter().min().filter(|&x| x != u8::MAX)
}

fn verify_layout(slots: &[u8; S], cases: &mut u64, failed: &mut u64, two_moves: &mut u64) {
    for incoming in 1..8 {
        let found = search(slots, incoming);
        let optimal = exact_moves(slots, incoming);
        *cases += 1;
        match found.path {
            Some(path) => {
                let moves = path.len() - 1;
                assert_eq!(optimal, Some(moves as u8));
                assert!(moves < R);
                if moves == 2 {
                    *two_moves += 1;
                }
                let mut next = *slots;
                let mut hole = path[0];
                assert_eq!(next[hole], 0);
                for &source in &path[1..] {
                    assert_ne!(next[source], 0);
                    assert_ne!(next[source] & (1 << (hole / C)), 0);
                    next[hole] = next[source];
                    next[source] = 0;
                    hole = source;
                }
                assert_ne!(incoming & (1 << (hole / C)), 0);
                next[hole] = incoming;
                for (s, e) in next.into_iter().enumerate() {
                    assert!(e == 0 || e & (1 << (s / C)) != 0);
                }
                for e in 1..8 {
                    assert_eq!(
                        next.iter().filter(|&&x| x == e).count(),
                        slots.iter().filter(|&&x| x == e).count() + usize::from(e == incoming)
                    );
                }
            }
            None => {
                *failed += 1;
                assert_eq!(optimal, None);
                assert_eq!(incoming & !found.reached, 0);
                for r in 0..R {
                    if found.reached & (1 << r) == 0 {
                        continue;
                    }
                    for &e in &slots[r * C..(r + 1) * C] {
                        assert_ne!(e, 0);
                        assert_eq!(e & !found.reached, 0);
                    }
                }
            }
        }
    }
}

fn layouts(
    s: usize,
    state: &mut [u8; S],
    count: &mut u64,
    cases: &mut u64,
    failed: &mut u64,
    two: &mut u64,
) {
    if s == S {
        *count += 1;
        verify_layout(state, cases, failed, two);
        return;
    }
    for e in 0..8 {
        if e == 0 || e & (1 << (s / C)) != 0 {
            state[s] = e;
            layouts(s + 1, state, count, cases, failed, two);
        }
    }
}

fn maximum_placed(counts: &[u8; 8], capacity: usize) -> usize {
    let base = capacity + 1;
    let mut possible = vec![false; base.pow(3)];
    possible[0] = true;
    for (e, &count) in counts.iter().enumerate().skip(1) {
        for _ in 0..count {
            // Leaving this record unmatched is permitted.
            let mut next = possible.clone();
            for (state, &yes) in possible.iter().enumerate() {
                if !yes {
                    continue;
                }
                let mut weight = 1;
                for r in 0..R {
                    if e & (1 << r) != 0 && (state / weight) % base < capacity {
                        next[state + weight] = true;
                    }
                    weight *= base;
                }
            }
            possible = next;
        }
    }
    possible
        .into_iter()
        .enumerate()
        .filter(|(_, yes)| *yes)
        .map(|(mut s, _)| {
            let mut sum = 0;
            for _ in 0..R {
                sum += s % base;
                s /= base;
            }
            sum
        })
        .max()
        .unwrap()
}

fn verify_counts(counts: &[u8; 8], number: &mut u64) {
    let n: usize = counts.iter().map(|&x| usize::from(x)).sum();
    for capacity in [1, 2] {
        let mut deficiency = 0;
        for a in 0..8_usize {
            let restricted: usize = counts
                .iter()
                .enumerate()
                .filter(|&(e, _)| e & !a == 0)
                .map(|(_, &v)| usize::from(v))
                .sum();
            deficiency =
                deficiency.max(restricted.saturating_sub(capacity * a.count_ones() as usize));
        }
        assert_eq!(n - maximum_placed(counts, capacity), deficiency);
        *number += 1;
    }
}

fn counts(e: usize, remaining: u8, state: &mut [u8; 8], cases: &mut u64) {
    if e == 8 {
        verify_counts(state, cases);
        return;
    }
    for n in 0..=remaining {
        state[e] = n;
        counts(e + 1, remaining - n, state, cases);
    }
}

fn future_window() -> u64 {
    let mut cases = 0;
    for t in 1..=6_usize {
        for b0 in 0..=3_usize {
            let width = b0 + t + 1;
            for h in 0..1_usize << width {
                let tag = (h >> b0) & ((1 << t) - 1);
                for d in 0..t {
                    assert_eq!((tag >> d) & 1, (h >> (b0 + d)) & 1);
                    let parent = h & ((1 << (b0 + d)) - 1);
                    let child = parent | (((tag >> d) & 1) << (b0 + d));
                    assert_eq!(child, h & ((1 << (b0 + d + 1)) - 1));
                    cases += 1;
                }
                let hidden = h ^ (1 << (b0 + t));
                assert_eq!((hidden >> b0) & ((1 << t) - 1), tag);
                assert_ne!((hidden >> (b0 + t)) & 1, (h >> (b0 + t)) & 1);
            }
        }
    }
    cases
}

fn main() {
    let (mut n, mut cases, mut failed, mut two) = (0, 0, 0, 0);
    layouts(0, &mut [0; S], &mut n, &mut cases, &mut failed, &mut two);
    assert_eq!(n, 15_625);
    assert_eq!(cases, 109_375);
    assert!(two > 0);
    let mut hall = 0;
    counts(1, 8, &mut [0; 8], &mut hall);
    assert_eq!(hall, 12_870);
    let refinement = future_window();
    println!(
        "{{\"layouts\":{n},\"incoming_requests\":{cases},\"failed_cuts\":{failed},\"tight_two_move_requests\":{two},\"hall_count_capacity_cases\":{hall},\"refinement_routes\":{refinement},\"status\":\"passed\"}}"
    );
}
