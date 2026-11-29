//! Finite exact-identity oracle for METRIC_MOVES.md. Rust 1.100.0, Edition 2024.
//! No external crates; exhaustive endpoint assignment is independent of the
//! candidate path finder. These abstract line costs are not measured timings.

use std::collections::BTreeMap;

const MODES: usize = 5;
const INF: u64 = u64::MAX;

#[derive(Clone, Copy)]
struct Token {
    class: usize,
    source: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
struct Signature {
    moved: u64,
    distance: u64,
    sources: u64,
    destinations: u64,
}

impl Signature {
    fn dominates(self, other: Self) -> bool {
        self.moved <= other.moved
            && self.distance <= other.distance
            && self.sources & !other.sources == 0
            && self.destinations & !other.destinations == 0
    }
}

#[derive(Default)]
struct Receipt {
    grow_cases: u64,
    grow_admitted: u64,
    grow_rejected: u64,
    exact_endpoints: u64,
    candidate_paths: u64,
    compared_objectives: u64,
    fixed_endpoints: u64,
    fixed_assignments: u64,
    fixed_objectives: u64,
    weighted_permutations: u64,
    finder_prefix_cases: u64,
}

fn metric(n: usize, kind: usize) -> Vec<Vec<u64>> {
    let pos = [0_u64, 1, 4, 10, 11, 30, 50, 51];
    let mut d = vec![vec![0; n]; n];
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            d[i][j] = match kind {
                0 => pos[i].abs_diff(pos[j]),
                1 => 1 << ((usize::BITS - 1) - (i ^ j).leading_zeros()),
                2 => 1 + ((i * 13 + j * 7 + 5) % 17) as u64,
                _ => unreachable!(),
            };
        }
    }
    // Kind 2 becomes a directed shortest-path quasimetric.
    if kind == 2 {
        for k in 0..n {
            for i in 0..n {
                for j in 0..n {
                    d[i][j] = d[i][j].min(d[i][k] + d[k][j]);
                }
            }
        }
    }
    for i in 0..n {
        for j in 0..n {
            for k in 0..n {
                assert!(d[i][k] <= d[i][j] + d[j][k]);
                if kind == 1 {
                    assert!(d[i][k] <= d[i][j].max(d[j][k]));
                }
            }
        }
    }
    d
}

fn signature(tokens: &[Token], dst: &[usize], d: &[Vec<u64>], anchor: Option<usize>) -> Signature {
    let mut moved = 0_u64;
    let mut distance = 0_u64;
    let mut sources = 0_u64;
    let mut destinations = anchor.map_or(0, |x| 1 << x);
    for (token, &to) in tokens.iter().zip(dst) {
        if let Some(from) = token.source {
            if from != to {
                moved += 1;
                distance += d[from][to];
                sources |= 1 << from;
                destinations |= 1 << to;
            }
        } else {
            destinations |= 1 << to;
        }
    }
    Signature {
        moved,
        distance,
        sources,
        destinations,
    }
}

fn costs(tokens: &[Token], dst: &[usize], d: &[Vec<u64>], anchor: Option<usize>) -> [u64; MODES] {
    let Signature {
        moved,
        distance,
        sources,
        destinations,
    } = signature(tokens, dst, d, anchor);
    let mut source_fee = 0;
    let mut destination_fee = 0;
    let mut union_fee = 0;
    for i in 0..d.len() {
        if sources & (1 << i) != 0 {
            source_fee += i as u64 + 1;
        }
        if destinations & (1 << i) != 0 {
            destination_fee += 2 * i as u64 + 1;
        }
        if (sources | destinations) & (1 << i) != 0 {
            union_fee += (i * i + 1) as u64;
        }
    }
    [
        distance,
        distance + source_fee + destination_fee,
        distance + source_fee + destination_fee + 8 * moved,
        source_fee + destination_fee + union_fee,
        distance + union_fee,
    ]
}

fn absorb(best: &mut [u64; MODES], value: [u64; MODES]) {
    for i in 0..MODES {
        best[i] = best[i].min(value[i]);
    }
}

struct Exact<'a> {
    tokens: &'a [Token],
    capacities: &'a [usize],
    metric: &'a [Vec<u64>],
    anchor: usize,
    best: [u64; MODES],
    endpoints: u64,
    signatures: Vec<Signature>,
}

impl Exact<'_> {
    fn visit(&mut self, idx: usize, masks: &mut [u8], counts: &mut [usize], dst: &mut [usize]) {
        if idx == self.tokens.len() {
            assert_eq!(counts, self.capacities);
            self.endpoints += 1;
            self.signatures
                .push(signature(self.tokens, dst, self.metric, Some(self.anchor)));
            absorb(
                &mut self.best,
                costs(self.tokens, dst, self.metric, Some(self.anchor)),
            );
            return;
        }
        let bit = 1_u8 << self.tokens[idx].class;
        for to in 0..masks.len() {
            if masks[to] & bit == 0 && counts[to] < self.capacities[to] {
                masks[to] |= bit;
                counts[to] += 1;
                dst[idx] = to;
                self.visit(idx + 1, masks, counts, dst);
                counts[to] -= 1;
                masks[to] ^= bit;
            }
        }
    }
}

struct Paths<'a> {
    tokens: &'a [Token],
    old: &'a [u8],
    metric: &'a [Vec<u64>],
    q: usize,
    anchor: usize,
    best: [u64; MODES],
    paths: u64,
    signatures: Vec<Signature>,
}

impl Paths<'_> {
    fn visit(
        &mut self,
        carried: usize,
        used_classes: u8,
        used_blocks: u64,
        dst: &mut [usize],
        depth: usize,
    ) {
        let class = self.tokens[carried].class;
        for to in 0..self.old.len() {
            if used_blocks & (1 << to) != 0 || self.old[to] & (1 << class) != 0 {
                continue;
            }
            let saved = dst[carried];
            dst[carried] = to;
            if to == self.anchor {
                assert!(depth < self.q);
                self.paths += 1;
                self.signatures
                    .push(signature(self.tokens, dst, self.metric, Some(self.anchor)));
                absorb(
                    &mut self.best,
                    costs(self.tokens, dst, self.metric, Some(self.anchor)),
                );
            } else {
                for next_class in 0..self.q {
                    if self.old[to] & (1 << next_class) != 0
                        && used_classes & (1 << next_class) == 0
                    {
                        let donor = self
                            .tokens
                            .iter()
                            .position(|token| token.source == Some(to) && token.class == next_class)
                            .unwrap();
                        self.visit(
                            donor,
                            used_classes | (1 << next_class),
                            used_blocks | (1 << to),
                            dst,
                            depth + 1,
                        );
                    }
                }
            }
            dst[carried] = saved;
        }
    }
}

fn compare_grow(
    old: &[u8],
    q: usize,
    anchor: usize,
    inserted: usize,
    d: &[Vec<u64>],
    receipt: &mut Receipt,
) -> [u64; MODES] {
    assert!((old[anchor].count_ones() as usize) < q);
    let mut tokens = Vec::new();
    for (source, &mask) in old.iter().enumerate() {
        for class in 0..q {
            if mask & (1 << class) != 0 {
                tokens.push(Token {
                    class,
                    source: Some(source),
                });
            }
        }
    }
    tokens.push(Token {
        class: inserted,
        source: None,
    });
    let mut capacities: Vec<usize> = old.iter().map(|mask| mask.count_ones() as usize).collect();
    capacities[anchor] += 1;
    let mut exact = Exact {
        tokens: &tokens,
        capacities: &capacities,
        metric: d,
        anchor,
        best: [INF; MODES],
        endpoints: 0,
        signatures: Vec::new(),
    };
    exact.visit(
        0,
        &mut vec![0; old.len()],
        &mut vec![0; old.len()],
        &mut vec![0; tokens.len()],
    );
    let mut path = Paths {
        tokens: &tokens,
        old,
        metric: d,
        q,
        anchor,
        best: [INF; MODES],
        paths: 0,
        signatures: Vec::new(),
    };
    let mut destination: Vec<usize> = tokens
        .iter()
        .map(|token| token.source.unwrap_or(0))
        .collect();
    path.visit(tokens.len() - 1, 1 << inserted, 0, &mut destination, 0);
    assert_eq!(
        exact.best, path.best,
        "q={q} masks={old:?} anchor={anchor} inserted={inserted}"
    );
    for &original in &exact.signatures {
        assert!(
            path.signatures
                .iter()
                .any(|&candidate| candidate.dominates(original)),
            "no line-subset shortcut for q={q} masks={old:?} anchor={anchor} inserted={inserted} signature={original:?}"
        );
    }
    receipt.grow_cases += 1;
    receipt.grow_admitted += u64::from(exact.endpoints != 0);
    receipt.grow_rejected += u64::from(exact.endpoints == 0);
    receipt.exact_endpoints += exact.endpoints;
    receipt.candidate_paths += path.paths;
    receipt.compared_objectives += MODES as u64;
    exact.best
}

fn grow_family(receipt: &mut Receipt) {
    for n in 1_usize..=4 {
        for q in 1_usize..=3 {
            for code in 0..(1_usize << (n * q)) {
                let old: Vec<u8> = (0..n)
                    .map(|i| ((code >> (i * q)) & ((1 << q) - 1)) as u8)
                    .collect();
                // This explicit finite budget keeps identity enumeration small.
                if old.iter().map(|x| x.count_ones()).sum::<u32>() > 5 {
                    continue;
                }
                for anchor in 0..n {
                    if old[anchor].count_ones() as usize == q {
                        continue;
                    }
                    for inserted in 0..q {
                        for kind in 0..3 {
                            compare_grow(&old, q, anchor, inserted, &metric(n, kind), receipt);
                        }
                    }
                }
            }
        }
    }
}

struct FixedBucket {
    all_best: [u64; MODES],
    minimum_best: [u64; MODES],
    all: Vec<Signature>,
    minimum: Vec<Signature>,
}

struct Fixed<'a> {
    tokens: &'a [Token],
    old_counts: &'a [usize],
    metric: &'a [Vec<u64>],
    endpoints: BTreeMap<Vec<usize>, FixedBucket>,
    assignments: u64,
}

impl Fixed<'_> {
    fn visit(&mut self, idx: usize, counts: &mut [usize], dst: &mut [usize]) {
        if idx == self.tokens.len() {
            self.assignments += 1;
            let minimum_movers: usize = self
                .old_counts
                .iter()
                .zip(counts.iter())
                .map(|(&x, &y)| x.saturating_sub(y))
                .sum();
            let moved = self
                .tokens
                .iter()
                .zip(dst.iter())
                .filter(|(token, dest)| token.source.unwrap() != **dest)
                .count();
            let pair = self
                .endpoints
                .entry(counts.to_vec())
                .or_insert(FixedBucket {
                    all_best: [INF; MODES],
                    minimum_best: [INF; MODES],
                    all: Vec::new(),
                    minimum: Vec::new(),
                });
            let value = costs(self.tokens, dst, self.metric, None);
            let sig = signature(self.tokens, dst, self.metric, None);
            pair.all.push(sig);
            absorb(&mut pair.all_best, value);
            if moved == minimum_movers {
                absorb(&mut pair.minimum_best, value);
                pair.minimum.push(sig);
            }
            return;
        }
        for to in 0..counts.len() {
            if counts[to] == 2 {
                continue;
            }
            counts[to] += 1;
            dst[idx] = to;
            self.visit(idx + 1, counts, dst);
            counts[to] -= 1;
        }
    }
}

fn fixed_family(receipt: &mut Receipt) {
    for n in 1_usize..=4 {
        for mut code in 0..3_usize.pow(n as u32) {
            let mut old = Vec::new();
            for _ in 0..n {
                old.push(code % 3);
                code /= 3;
            }
            if old.iter().sum::<usize>() > 6 {
                continue;
            }
            let mut tokens = Vec::new();
            for (source, &count) in old.iter().enumerate() {
                for _ in 0..count {
                    tokens.push(Token {
                        class: 0,
                        source: Some(source),
                    });
                }
            }
            for kind in 0..3 {
                let d = metric(n, kind);
                let mut checker = Fixed {
                    tokens: &tokens,
                    old_counts: &old,
                    metric: &d,
                    endpoints: BTreeMap::new(),
                    assignments: 0,
                };
                checker.visit(0, &mut vec![0; n], &mut vec![0; tokens.len()]);
                for (end, pair) in &checker.endpoints {
                    assert_eq!(
                        pair.all_best, pair.minimum_best,
                        "fixed {old:?}->{end:?} metric {kind}"
                    );
                    for &original in &pair.all {
                        assert!(
                            pair.minimum
                                .iter()
                                .any(|&candidate| candidate.dominates(original)),
                            "no fixed line-subset shortcut for {old:?}->{end:?} metric {kind} signature={original:?}"
                        );
                    }
                }
                receipt.fixed_endpoints += checker.endpoints.len() as u64;
                receipt.fixed_objectives += (MODES * checker.endpoints.len()) as u64;
                receipt.fixed_assignments += checker.assignments;
            }
        }
    }
}

fn permutations(dst: &mut [usize], start: usize, visit: &mut impl FnMut(&[usize])) {
    if start == dst.len() {
        visit(dst);
        return;
    }
    for i in start..dst.len() {
        dst.swap(start, i);
        permutations(dst, start + 1, visit);
        dst.swap(start, i);
    }
}

fn weighted_controls(receipt: &mut Receipt) {
    for n in 2_usize..=9 {
        let mut best = INF;
        let mut multiplicity = 0;
        let mut witness = Vec::new();
        let mut dst: Vec<usize> = (1..=n).collect();
        permutations(&mut dst, 0, &mut |a| {
            receipt.weighted_permutations += 1;
            let c = a
                .iter()
                .enumerate()
                .map(|(i, &to)| ((n - i) * i.abs_diff(to)) as u64)
                .sum();
            if c < best {
                best = c;
                multiplicity = 1;
                witness = a.to_vec();
            } else if c == best {
                multiplicity += 1;
            }
        });
        assert_eq!(best, (n * (n + 1) / 2) as u64);
        assert_eq!(multiplicity, 1);
        assert_eq!(witness, (1..=n).collect::<Vec<_>>());
        assert!(best < (n * n) as u64);
    }
    let ultra = [[0, 1, 10], [1, 0, 10], [10, 10, 0]];
    for i in 0..3 {
        for j in 0..3 {
            for k in 0..3 {
                assert!(ultra[i][k] <= ultra[i][j].max(ultra[j][k]));
            }
        }
    }
    assert_eq!(100 * ultra[0][1] + ultra[1][2], 110);
    assert_eq!(100 * ultra[0][2], 1000);
}

fn finder_controls(receipt: &mut Receipt) {
    for k in 1_usize..=64 {
        let start = -(k as i64 + 2);
        let far = -(k as i64 + 1);
        let near_min = (1..=k as i64)
            .map(|middle| start.abs_diff(middle) + middle.unsigned_abs())
            .min()
            .unwrap();
        let far_cost = start.abs_diff(far) + far.unsigned_abs();
        assert_eq!(near_min, k as u64 + 4);
        assert_eq!(far_cost, k as u64 + 2);
        assert!(far.unsigned_abs() > k as u64);
        receipt.finder_prefix_cases += 1;
        if k <= 2 {
            let mut old = vec![0b010];
            let mut positions = vec![start];
            for middle in 1..=k as i64 {
                old.push(0b101);
                positions.push(middle);
            }
            old.push(0b101);
            positions.push(far);
            old.push(0b011);
            positions.push(0);
            let n = old.len();
            let d: Vec<Vec<u64>> = positions
                .iter()
                .map(|&a| positions.iter().map(|&b| a.abs_diff(b)).collect())
                .collect();
            assert_eq!(compare_grow(&old, 3, n - 1, 0, &d, receipt)[0], far_cost);
        }
    }
}

fn main() {
    let mut r = Receipt::default();
    fixed_family(&mut r);
    grow_family(&mut r);
    weighted_controls(&mut r);
    finder_controls(&mut r);
    println!(
        "{{\n  \"schema\": 1,\n  \"status\": \"passed\",\n  \"model\": \"exact identities; abstract metrics and physical-block line activation; not timing data\",\n  \"metrics\": [\"nonuniform line\", \"dyadic ultrametric\", \"directed shortest-path quasimetric\"],\n  \"objectives\": [\"distance\", \"distance+source+destination\", \"distance+source+destination+8byte_moves\", \"source+destination+union\", \"distance+union\"],\n  \"fixed_endpoint_scope\": \"N=1..4, occupancy per block=0..2, <=6 exact survivors, one class\",\n  \"fixed_count_endpoints\": {},\n  \"fixed_exact_assignments\": {},\n  \"fixed_objective_comparisons\": {},\n  \"grow_scope\": \"N=1..4, q=1..3, <=5 exact old survivors; every mask/anchor/insert class; plus K=1,2 finder controls\",\n  \"grow_metric_cases\": {},\n  \"grow_admitted\": {},\n  \"grow_rejected\": {},\n  \"grow_exact_endpoints\": {},\n  \"grow_candidate_paths\": {},\n  \"grow_objective_comparisons\": {},\n  \"weighted_line_scope\": \"n=2..9; all final identity permutations; unique all-moving optimum\",\n  \"weighted_permutations\": {},\n  \"weighted_ultrametric_control\": {{\"direct\": 1000, \"chain\": 110}},\n  \"nearest_anchor_prefix_parameters\": {},\n  \"world_priority_established\": false\n}}",
        r.fixed_endpoints,
        r.fixed_assignments,
        r.fixed_objectives,
        r.grow_cases,
        r.grow_admitted,
        r.grow_rejected,
        r.exact_endpoints,
        r.candidate_paths,
        r.compared_objectives,
        r.weighted_permutations,
        r.finder_prefix_cases
    );
}
