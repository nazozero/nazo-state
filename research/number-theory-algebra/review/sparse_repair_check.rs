//! C8: finite certificate for inserting a binary row while preserving old values.
//! Rust 1.100.0, Edition 2024, no dependencies, no unsafe, no timing claims.
//! Storage coordinates are labelled. Old logical-row permutations are quotiented.
#![forbid(unsafe_code)]

use std::fmt::Write as _;

#[derive(Clone, Copy, Debug)]
struct Edge {
    u: usize,
    v: usize,
    row: u128,
}

fn edge(u: usize, v: usize) -> Edge {
    assert!(u < v && v <= 64);
    let row = if u == 0 { 0 } else { 1_u128 << (u - 1) } | (1_u128 << (v - 1));
    Edge { u, v, row }
}

fn parity(row: u128, vector: u128) -> usize {
    (row & vector).count_ones() as usize % 2
}

/// Pure algebra path: rectangular Gaussian elimination, no graph information.
fn rank(rows: &[u128], m: usize) -> usize {
    assert!((1..=64).contains(&m));
    let mask = (1_u128 << m) - 1;
    assert!(rows.iter().all(|&row| row & !mask == 0));
    let mut work = rows.to_vec();
    let mut rank = 0;
    for column in 0..m {
        let Some(pivot) = (rank..work.len()).find(|&r| work[r] & (1_u128 << column) != 0) else {
            continue;
        };
        work.swap(rank, pivot);
        for r in rank + 1..work.len() {
            if work[r] & (1_u128 << column) != 0 {
                work[r] ^= work[rank];
            }
        }
        rank += 1;
    }
    rank
}

struct Components {
    labels: Vec<usize>,
    variable_masks: Vec<u128>,
}

/// Independent graph path: traversal of the explicitly given endpoint graph.
fn components(m: usize, edges: &[Edge]) -> Components {
    let mut adjacency = vec![Vec::new(); m + 1];
    for e in edges {
        assert!(e.v <= m);
        adjacency[e.u].push(e.v);
        adjacency[e.v].push(e.u);
    }
    let mut labels = vec![usize::MAX; m + 1];
    let mut variable_masks = Vec::new();
    for start in 0..=m {
        if labels[start] != usize::MAX {
            continue;
        }
        let id = variable_masks.len();
        let mut mask = 0_u128;
        let mut stack = vec![start];
        labels[start] = id;
        while let Some(vertex) = stack.pop() {
            if vertex != 0 {
                mask |= 1_u128 << (vertex - 1);
            }
            for &next in &adjacency[vertex] {
                if labels[next] == usize::MAX {
                    labels[next] = id;
                    stack.push(next);
                }
            }
        }
        variable_masks.push(mask);
    }
    Components {
        labels,
        variable_masks,
    }
}

/// Returns (minimum changed coordinates, one witness), or infeasible.
fn predicted_repair(c: &Components, appended: Edge, delta: usize) -> Option<(usize, u128)> {
    assert!(delta <= 1);
    if delta == 0 {
        return Some((0, 0));
    }
    let left = c.labels[appended.u];
    let right = c.labels[appended.v];
    if left == right {
        return None;
    }
    let ground = c.labels[0];
    let chosen = if left == ground {
        right
    } else if right == ground {
        left
    } else if c.variable_masks[left].count_ones() <= c.variable_masks[right].count_ones() {
        left
    } else {
        right
    };
    let mask = c.variable_masks[chosen];
    Some((mask.count_ones() as usize, mask))
}

/// Enumerates every vector, using only algebraic dot products to filter it.
fn brute_kernel(rows: &[u128], m: usize) -> Vec<u128> {
    assert!(m <= 6);
    (0..1_u128 << m)
        .filter(|&u| rows.iter().all(|&row| parity(row, u) == 0))
        .collect()
}

/// A second exhaustive pass covers every candidate repair in that exact kernel.
fn brute_minima(kernel: &[u128], appended: u128) -> [Option<(usize, u128)>; 2] {
    let mut minima = [None, None];
    for &u in kernel {
        let delta = parity(appended, u);
        let weight = u.count_ones() as usize;
        if minima[delta].is_none_or(|(old_weight, _)| weight < old_weight) {
            minima[delta] = Some((weight, u));
        }
    }
    minima
}

#[derive(Clone, Default)]
struct Counts {
    row_sets: u64,
    independent_row_sets: u64,
    all_vectors_filtered: u64,
    kernel_vectors: u64,
    appended_rows: u64,
    rank_increasing_appends: u64,
    dependent_appends: u64,
    residual_cases: u64,
    kernel_candidate_pairs: u64,
}

impl Counts {
    fn add(&mut self, other: &Self) {
        self.row_sets += other.row_sets;
        self.independent_row_sets += other.independent_row_sets;
        self.all_vectors_filtered += other.all_vectors_filtered;
        self.kernel_vectors += other.kernel_vectors;
        self.appended_rows += other.appended_rows;
        self.rank_increasing_appends += other.rank_increasing_appends;
        self.dependent_appends += other.dependent_appends;
        self.residual_cases += other.residual_cases;
        self.kernel_candidate_pairs += other.kernel_candidate_pairs;
    }

    fn json(&self) -> String {
        format!(
            "{{\"row_sets\":{},\"independent_row_sets\":{},\"all_vectors_filtered\":{},\"kernel_vectors\":{},\"appended_rows\":{},\"rank_increasing_appends\":{},\"dependent_appends\":{},\"residual_cases\":{},\"kernel_candidate_pairs\":{}}}",
            self.row_sets,
            self.independent_row_sets,
            self.all_vectors_filtered,
            self.kernel_vectors,
            self.appended_rows,
            self.rank_increasing_appends,
            self.dependent_appends,
            self.residual_cases,
            self.kernel_candidate_pairs,
        )
    }
}

fn repair_json(repair: Option<(usize, u128)>) -> String {
    match repair {
        Some((weight, vector)) => format!("{{\"weight\":{weight},\"vector\":{vector}}}"),
        None => "null".into(),
    }
}

fn witness_json(m: usize, rows: &[u128], appended: Edge, delta: usize) -> String {
    let old_edges: Vec<Edge> = rows
        .iter()
        .map(|&row| {
            let variables: Vec<usize> = (1..=m)
                .filter(|&vertex| row & (1_u128 << (vertex - 1)) != 0)
                .collect();
            match variables.as_slice() {
                &[v] => edge(0, v),
                &[u, v] => edge(u, v),
                _ => panic!("non-incidence row"),
            }
        })
        .collect();
    let c = components(m, &old_edges);
    let graph = predicted_repair(&c, appended, delta);
    let brute = brute_minima(&brute_kernel(rows, m), appended.row)[delta];
    assert_eq!(graph.map(|x| x.0), brute.map(|x| x.0));
    format!(
        "{{\"m\":{m},\"old_rows\":{rows:?},\"appended_endpoints\":[{},{}],\"appended_row\":{},\"delta\":{delta},\"graph\":{},\"brute\":{}}}",
        appended.u,
        appended.v,
        appended.row,
        repair_json(graph),
        repair_json(brute),
    )
}

struct SizeResult {
    by_old_rows: Vec<Counts>,
    positive_cost_histogram: Vec<u64>,
    first_witness_by_positive_cost: Vec<Option<String>>,
}

fn inspect(m: usize, selected: &[Edge], possible: &[Edge], result: &mut SizeResult) {
    let n = selected.len();
    let count = &mut result.by_old_rows[n];
    count.row_sets += 1;
    let rows: Vec<u128> = selected.iter().map(|e| e.row).collect();
    let old_rank = rank(&rows, m);
    if old_rank != n {
        return;
    }
    count.independent_row_sets += 1;
    let c = components(m, selected);
    assert_eq!(c.variable_masks.len(), m + 1 - n);
    let kernel = brute_kernel(&rows, m);
    assert_eq!(kernel.len(), 1 << (m - n));
    count.all_vectors_filtered += 1 << m;
    count.kernel_vectors += kernel.len() as u64;
    for &appended in possible {
        count.appended_rows += 1;
        count.kernel_candidate_pairs += kernel.len() as u64;
        let mut augmented_rows = rows.clone();
        augmented_rows.push(appended.row);
        let new_rank = rank(&augmented_rows, m);
        let different = c.labels[appended.u] != c.labels[appended.v];
        assert_eq!(new_rank, n + usize::from(different));
        if different {
            count.rank_increasing_appends += 1;
        } else {
            count.dependent_appends += 1;
        }
        let brute = brute_minima(&kernel, appended.row);
        for (delta, &actual) in brute.iter().enumerate() {
            count.residual_cases += 1;
            let predicted = predicted_repair(&c, appended, delta);
            assert_eq!(
                predicted.map(|x| x.0),
                actual.map(|x| x.0),
                "minimum mismatch: m={m}, rows={rows:?}, appended={appended:?}, delta={delta}"
            );
            if let Some((weight, u)) = predicted {
                assert_eq!(u.count_ones() as usize, weight);
                assert!(rows.iter().all(|&row| parity(row, u) == 0));
                assert_eq!(parity(appended.row, u), delta);
            }
        }
        assert_eq!(brute[0], Some((0, 0)));
        if let Some((weight, _)) = brute[1] {
            assert!(different && weight > 0);
            result.positive_cost_histogram[weight] += 1;
            if result.first_witness_by_positive_cost[weight].is_none() {
                result.first_witness_by_positive_cost[weight] =
                    Some(witness_json(m, &rows, appended, 1));
            }
        } else {
            assert!(!different);
        }
    }
}

fn enumerate(
    m: usize,
    target: usize,
    possible: &[Edge],
    start: usize,
    selected: &mut Vec<Edge>,
    result: &mut SizeResult,
) {
    if selected.len() == target {
        inspect(m, selected, possible, result);
        return;
    }
    let needed = target - selected.len();
    for index in start..=possible.len() - needed {
        selected.push(possible[index]);
        enumerate(m, target, possible, index + 1, selected, result);
        selected.pop();
    }
}

fn binomial(n: usize, k: usize) -> u64 {
    (0..k).fold(1_u64, |result, i| result * (n - i) as u64 / (i + 1) as u64)
}

fn finite_sizes() -> (String, Counts) {
    let mut sizes = Vec::new();
    let mut all = Counts::default();
    for m in 1..=6 {
        let possible: Vec<Edge> = (0..=m)
            .flat_map(|u| (u + 1..=m).map(move |v| edge(u, v)))
            .collect();
        assert_eq!(possible.len(), m * (m + 1) / 2);
        let mut result = SizeResult {
            by_old_rows: vec![Counts::default(); m + 1],
            positive_cost_histogram: vec![0; m + 1],
            first_witness_by_positive_cost: vec![None; m + 1],
        };
        let mut selected = Vec::new();
        for n in 0..=m {
            enumerate(m, n, &possible, 0, &mut selected, &mut result);
            assert_eq!(result.by_old_rows[n].row_sets, binomial(possible.len(), n));
        }
        let mut total = Counts::default();
        for count in &result.by_old_rows {
            total.add(count);
        }
        assert_eq!(
            total.appended_rows,
            total.independent_row_sets * possible.len() as u64
        );
        assert_eq!(
            total.appended_rows,
            total.rank_increasing_appends + total.dependent_appends
        );
        assert_eq!(total.residual_cases, 2 * total.appended_rows);
        assert_eq!(
            result.positive_cost_histogram.iter().sum::<u64>(),
            total.rank_increasing_appends
        );
        assert!(
            result.first_witness_by_positive_cost[1..]
                .iter()
                .all(Option::is_some)
        );
        all.add(&total);
        let by_n = result
            .by_old_rows
            .iter()
            .enumerate()
            .map(|(n, c)| format!("{{\"n\":{n},\"counts\":{}}}", c.json()))
            .collect::<Vec<_>>()
            .join(",");
        let witnesses = result
            .first_witness_by_positive_cost
            .iter()
            .map(|w| w.as_deref().unwrap_or("null"))
            .collect::<Vec<_>>()
            .join(",");
        sizes.push(format!(
            "{{\"m\":{m},\"possible_appended_rows\":{},\"total\":{},\"by_old_row_count\":[{by_n}],\"positive_cost_histogram\":{:?},\"first_witness_by_positive_cost\":[{witnesses}]}}",
            possible.len(), total.json(), result.positive_cost_histogram,
        ));
    }
    (format!("[{}]", sizes.join(",")), all)
}

fn fixtures() -> String {
    let mut fixtures = Vec::new();
    for m in [2, 4, 6] {
        let k = m / 2;
        let rows: Vec<u128> = (1..k).chain(k + 1..m).map(|u| edge(u, u + 1).row).collect();
        assert_eq!(rows.len(), m - 2);
        let c = brute_minima(&brute_kernel(&rows, m), edge(1, k + 1).row)[1].unwrap();
        assert_eq!(c.0, k);
        fixtures.push(format!(
            "{{\"kind\":\"balanced_free_components\",\"before_redundancy\":2,\"after_redundancy\":1,\"witness\":{}}}",
            witness_json(m, &rows, edge(1, k + 1), 1),
        ));
    }
    for m in 1..=6 {
        let rows: Vec<u128> = (1..m).map(|u| edge(u, u + 1).row).collect();
        let c = brute_minima(&brute_kernel(&rows, m), edge(0, 1).row)[1].unwrap();
        assert_eq!(c.0, m);
        fixtures.push(format!(
            "{{\"kind\":\"ground_anchor_path\",\"before_redundancy\":1,\"after_redundancy\":0,\"witness\":{}}}",
            witness_json(m, &rows, edge(0, 1), 1),
        ));
    }
    for m in 2..=6 {
        let rows: Vec<u128> = (2..=m).map(|v| edge(1, v).row).collect();
        for (row_index, vertex) in (2..=m).enumerate() {
            let leaf_update = 1_u128 << (vertex - 1);
            for (i, &row) in rows.iter().enumerate() {
                assert_eq!(parity(row, leaf_update), usize::from(i == row_index));
            }
        }
        assert_eq!(
            brute_minima(&brute_kernel(&rows, m), edge(0, 1).row)[1]
                .unwrap()
                .0,
            m
        );
        fixtures.push(format!(
            "{{\"kind\":\"stored_center_star_anchor\",\"one_write_old_point_updates_checked\":{},\"witness\":{}}}",
            m - 1, witness_json(m, &rows, edge(0, 1), 1),
        ));
    }
    fixtures.push(format!(
        "{{\"kind\":\"new_cycle_edge_inconsistent\",\"witness\":{}}}",
        witness_json(3, &[edge(1, 2).row, edge(2, 3).row], edge(1, 3), 1),
    ));
    fixtures.push(format!(
        "{{\"kind\":\"new_cycle_edge_consistent_but_dependent\",\"witness\":{}}}",
        witness_json(3, &[edge(1, 2).row, edge(2, 3).row], edge(1, 3), 0),
    ));
    format!("[{}]", fixtures.join(","))
}

fn tight_insert_sequences() -> String {
    let mut sequences = Vec::new();
    for exponent in 0..=6 {
        let m = 1 << exponent;
        let mut old_edges = Vec::new();
        let mut old_values = Vec::new();
        let mut z = 0_u128;
        let mut changed_per_variable = vec![0_usize; m];
        let mut operations = Vec::new();
        let mut free_changes = 0;
        let mut grounded_changes = 0;
        let mut append = |appended: Edge, grounded: bool| {
            let target = parity(appended.row, z) ^ 1;
            let c = components(m, &old_edges);
            let (weight, u) = predicted_repair(&c, appended, 1).unwrap();
            if grounded {
                grounded_changes += weight;
            } else {
                free_changes += weight;
            }
            z ^= u;
            for (index, count) in changed_per_variable.iter_mut().enumerate() {
                if u & (1_u128 << index) != 0 {
                    *count += 1;
                }
            }
            for (edge, &value) in old_edges.iter().zip(&old_values) {
                assert_eq!(parity(edge.row, z), value);
            }
            assert_eq!(parity(appended.row, z), target);
            old_edges.push(appended);
            old_values.push(target);
            assert_eq!(
                rank(&old_edges.iter().map(|e| e.row).collect::<Vec<_>>(), m),
                old_edges.len()
            );
            operations.push(format!(
                "{{\"endpoints\":[{},{}],\"row\":{},\"target\":{target},\"delta\":1,\"grounded_merge\":{grounded},\"repair_vector\":{u},\"changed_coordinates\":{weight},\"state_after\":{z}}}",
                appended.u, appended.v, appended.row,
            ));
        };
        for level in 0..exponent {
            let width = 1 << level;
            for start in (0..m).step_by(2 * width) {
                append(edge(start + 1, start + width + 1), false);
            }
        }
        append(edge(0, 1), true);
        assert_eq!(old_edges.len(), m);
        assert_eq!(free_changes, m * exponent / 2);
        assert_eq!(grounded_changes, m);
        assert!(
            changed_per_variable
                .iter()
                .all(|&count| count <= exponent + 1)
        );
        assert_eq!(
            changed_per_variable.iter().sum::<usize>(),
            free_changes + grounded_changes
        );
        sequences.push(format!(
            "{{\"m\":{m},\"log2_m\":{exponent},\"free_free_changes\":{free_changes},\"grounded_changes\":{grounded_changes},\"total_changes\":{},\"changed_per_variable\":{changed_per_variable:?},\"operations\":[{}]}}",
            free_changes + grounded_changes, operations.join(","),
        ));
    }
    format!("[{}]", sequences.join(","))
}

fn main() {
    let (sizes, total) = finite_sizes();
    let fixtures = fixtures();
    let sequences = tight_insert_sequences();
    let mut output = String::new();
    writeln!(&mut output, "{{").unwrap();
    writeln!(&mut output, "\"schema_version\":1,").unwrap();
    writeln!(
        &mut output,
        "\"kind\":\"finite_mathematical_certificate_not_benchmark\","
    )
    .unwrap();
    writeln!(&mut output, "\"status\":\"all_assertions_passed\",").unwrap();
    writeln!(&mut output, "\"field\":\"F2\",").unwrap();
    writeln!(
        &mut output,
        "\"coverage\":\"M=1..6; every distinct row set of size n=0..M, retaining all independent sets; every nonzero row of weight one or two as appended candidate, including dependent candidates; delta=0 and 1; labelled columns and old-row permutation quotient\","
    )
    .unwrap();
    writeln!(
        &mut output,
        "\"method\":\"Gaussian rank; exhaustive filtering of every u in F2^M by Au=0; exhaustive minimum over that kernel for each appended row and residual; separate graph traversal and component-size formula\","
    )
    .unwrap();
    writeln!(&mut output, "\"timings_collected\":false,").unwrap();
    writeln!(&mut output, "\"totals\":{},", total.json()).unwrap();
    writeln!(&mut output, "\"sizes\":{sizes},").unwrap();
    writeln!(&mut output, "\"explicit_fixtures\":{fixtures},").unwrap();
    writeln!(&mut output, "\"tight_insert_sequences\":{sequences}").unwrap();
    writeln!(&mut output, "}}").unwrap();
    print!("{output}");
}
