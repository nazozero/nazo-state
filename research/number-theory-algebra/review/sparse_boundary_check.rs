//! Finite certificate for a fixed, square, binary encoding boundary.
//! Rust 1.100.0, Edition 2024. No timing code or external dependencies.
//! This checks a mathematical model, not a state-store implementation.
#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug)]
struct Edge {
    u: usize,
    v: usize,
    row: u128,
}

#[derive(Default)]
struct Counts {
    candidates: u64,
    invertible: u64,
    inverse_columns_checked: u64,
}

/// Algebraic path: ordinary Gauss-Jordan elimination of [A | I].
/// It shares no tree, cut, or branch computation with the graph path.
fn rank_and_inverse(rows: &[u128]) -> (usize, Option<Vec<u128>>) {
    let n = rows.len();
    assert!((1..=64).contains(&n));
    let low_mask = (1_u128 << n) - 1;
    let mut work: Vec<u128> = rows
        .iter()
        .enumerate()
        .map(|(i, &row)| {
            assert_eq!(row & !low_mask, 0);
            row | (1_u128 << (n + i))
        })
        .collect();
    let mut rank = 0;
    for col in 0..n {
        let Some(pivot) = (rank..n).find(|&r| work[r] & (1_u128 << col) != 0) else {
            continue;
        };
        work.swap(rank, pivot);
        for r in 0..n {
            if r != rank && work[r] & (1_u128 << col) != 0 {
                work[r] ^= work[rank];
            }
        }
        rank += 1;
    }
    if rank != n {
        return (rank, None);
    }
    for (i, row) in work.iter().enumerate() {
        assert_eq!(row & low_mask, 1_u128 << i);
    }
    (rank, Some(work.into_iter().map(|row| row >> n).collect()))
}

/// Graph path: components by explicit traversal, allowing parallel edges.
fn component_labels(adjacency: &[Vec<(usize, usize)>], skip_ground: bool) -> (Vec<usize>, usize) {
    let mut labels = vec![usize::MAX; adjacency.len()];
    let mut count = 0;
    for start in usize::from(skip_ground)..adjacency.len() {
        if labels[start] != usize::MAX {
            continue;
        }
        labels[start] = count;
        let mut stack = vec![start];
        while let Some(v) = stack.pop() {
            for &(next, _) in &adjacency[v] {
                if (skip_ground && next == 0) || labels[next] != usize::MAX {
                    continue;
                }
                labels[next] = count;
                stack.push(next);
            }
        }
        count += 1;
    }
    (labels, count)
}

fn inspect_two_probe(n: usize, edges: &[Edge], counts: &mut Counts) {
    assert_eq!(edges.len(), n);
    counts.candidates += 1;
    let rows: Vec<u128> = edges.iter().map(|edge| edge.row).collect();
    for &row in &rows {
        assert!((1..=2).contains(&row.count_ones()));
    }
    let (rank, inverse) = rank_and_inverse(&rows);
    let mut adjacency = vec![Vec::new(); n + 1];
    for (id, edge) in edges.iter().enumerate() {
        adjacency[edge.u].push((edge.v, id));
        adjacency[edge.v].push((edge.u, id));
    }
    let (_, components) = component_labels(&adjacency, false);
    assert_eq!(
        rank,
        n + 1 - components,
        "rank formula: n={n}, rows={rows:?}"
    );
    assert_eq!(inverse.is_some(), components == 1);
    let Some(inverse) = inverse else {
        return;
    };
    counts.invertible += 1;

    let (branches, branch_count) = component_labels(&adjacency, true);
    let mut branch_sizes = vec![0_usize; branch_count];
    for &branch in &branches[1..] {
        branch_sizes[branch] += 1;
    }
    let mut block_row_counts = vec![0_usize; branch_count];
    for edge in edges {
        let non_ground = if edge.u == 0 { edge.v } else { edge.u };
        let branch = branches[non_ground];
        if edge.u != 0 && edge.v != 0 {
            assert_eq!(branches[edge.u], branches[edge.v]);
        }
        block_row_counts[branch] += 1;
    }
    assert_eq!(block_row_counts, branch_sizes);
    let one_probe_rows = rows.iter().filter(|row| row.count_ones() == 1).count();
    assert_eq!(one_probe_rows, branch_count);

    let mut max_column_weight = 0;
    let mut total_column_weight = 0;
    for excluded_edge in 0..n {
        // Independently find the side connected to ground after deleting e.
        let mut reachable = vec![false; n + 1];
        reachable[0] = true;
        let mut stack = vec![0];
        while let Some(v) = stack.pop() {
            for &(next, edge_id) in &adjacency[v] {
                if edge_id != excluded_edge && !reachable[next] {
                    reachable[next] = true;
                    stack.push(next);
                }
            }
        }
        let mut cut_indicator = 0_u128;
        let mut inverse_column = 0_u128;
        for vertex in 1..=n {
            if !reachable[vertex] {
                cut_indicator |= 1_u128 << (vertex - 1);
            }
            if inverse[vertex - 1] & (1_u128 << excluded_edge) != 0 {
                inverse_column |= 1_u128 << (vertex - 1);
            }
        }
        assert_eq!(
            inverse_column, cut_indicator,
            "cut identity: n={n}, rows={rows:?}"
        );
        let weight = inverse_column.count_ones() as usize;
        max_column_weight = max_column_weight.max(weight);
        total_column_weight += weight;
        counts.inverse_columns_checked += 1;
    }
    assert_eq!(max_column_weight, *branch_sizes.iter().max().unwrap());
    for t in 1..=n {
        assert_eq!(
            max_column_weight <= t,
            branch_sizes.iter().all(|&size| size <= t)
        );
        if max_column_weight <= t {
            assert!(one_probe_rows >= n.div_ceil(t));
        }
    }

    let mut depth = vec![usize::MAX; n + 1];
    depth[0] = 0;
    let mut queue = std::collections::VecDeque::from([0]);
    while let Some(v) = queue.pop_front() {
        for &(next, _) in &adjacency[v] {
            if depth[next] == usize::MAX {
                depth[next] = depth[v] + 1;
                queue.push_back(next);
            }
        }
    }
    assert_eq!(total_column_weight, depth[1..].iter().sum::<usize>());
}

fn enumerate_row_sets(
    n: usize,
    possible: &[Edge],
    start: usize,
    selected: &mut Vec<Edge>,
    counts: &mut Counts,
) {
    if selected.len() == n {
        inspect_two_probe(n, selected, counts);
        return;
    }
    let needed = n - selected.len();
    for index in start..=possible.len() - needed {
        selected.push(possible[index]);
        enumerate_row_sets(n, possible, index + 1, selected, counts);
        selected.pop();
    }
}

fn multiply(a: &[u128], b: &[u128]) -> Vec<u128> {
    assert!((1..=64).contains(&b.len()));
    let inner_mask = (1_u128 << b.len()) - 1;
    a.iter()
        .map(|&row| {
            assert_eq!(row & !inner_mask, 0);
            let mut output = 0;
            for (i, &b_row) in b.iter().enumerate() {
                if row & (1_u128 << i) != 0 {
                    output ^= b_row;
                }
            }
            output
        })
        .collect()
}

fn inspect_three_probe(k: usize) -> (usize, usize, usize) {
    let n = 2 * k;
    let identity: Vec<u128> = (0..n).map(|i| 1_u128 << i).collect();
    let mut nilpotent = vec![0_u128; n];
    for (i, row) in nilpotent.iter_mut().take(k).enumerate() {
        *row = (1_u128 << (k + i)) | (1_u128 << (k + (i + 1) % k));
    }
    assert!(multiply(&nilpotent, &nilpotent).iter().all(|&row| row == 0));
    let a: Vec<u128> = identity
        .iter()
        .zip(&nilpotent)
        .map(|(&i, &n)| i ^ n)
        .collect();
    assert_eq!(multiply(&a, &a), identity);
    let (rank, inverse) = rank_and_inverse(&a);
    assert_eq!(rank, n);
    let inverse = inverse.unwrap();
    assert_eq!(a, inverse);
    let max_row = a.iter().map(|row| row.count_ones() as usize).max().unwrap();
    let max_column = (0..n)
        .map(|column| {
            inverse
                .iter()
                .filter(|&&row| row & (1_u128 << column) != 0)
                .count()
        })
        .max()
        .unwrap();
    assert_eq!((max_row, max_column), (3, 3));

    // Undirected variable co-occurrence graph, not the directed graph of N.
    let mut adjacency = vec![Vec::new(); n];
    for (row_id, &row) in a.iter().enumerate() {
        for i in 0..n {
            if row & (1_u128 << i) == 0 {
                continue;
            }
            for j in i + 1..n {
                if row & (1_u128 << j) != 0 {
                    adjacency[i].push((j, row_id));
                    adjacency[j].push((i, row_id));
                }
            }
        }
    }
    let (_, components) = component_labels(&adjacency, false);
    assert_eq!(components, 1);
    (max_row, max_column, components)
}

fn inspect_rectangular_star(n: usize) -> (usize, usize, usize) {
    // A has n rows and n+1 columns: v_i = z_0 XOR z_(i+1).
    let a: Vec<u128> = (0..n).map(|i| 1 | (1_u128 << (i + 1))).collect();
    // B is a right inverse/encoder with a zero stored center.
    let mut b = vec![0_u128];
    b.extend((0..n).map(|i| 1_u128 << i));
    let identity: Vec<u128> = (0..n).map(|i| 1_u128 << i).collect();
    assert_eq!(multiply(&a, &b), identity);
    let max_query = a.iter().map(|row| row.count_ones() as usize).max().unwrap();
    let max_update = (0..n)
        .map(|i| b.iter().filter(|&&row| row & (1_u128 << i) != 0).count())
        .max()
        .unwrap();
    assert_eq!((max_query, max_update), (2, 1));
    let mut adjacency = vec![Vec::new(); n + 1];
    for (row_id, &row) in a.iter().enumerate() {
        let variables: Vec<usize> = (0..=n).filter(|&i| row & (1_u128 << i) != 0).collect();
        assert_eq!(variables.len(), 2);
        adjacency[variables[0]].push((variables[1], row_id));
        adjacency[variables[1]].push((variables[0], row_id));
    }
    let (_, components) = component_labels(&adjacency, false);
    assert_eq!(components, 1);
    (max_query, max_update, components)
}

fn main() {
    let mut summaries = Vec::new();
    let mut total = Counts::default();
    for n in 1..=6 {
        let mut possible = Vec::new();
        for j in 1..=n {
            possible.push(Edge {
                u: 0,
                v: j,
                row: 1_u128 << (j - 1),
            });
        }
        for j in 1..=n {
            for k in j + 1..=n {
                possible.push(Edge {
                    u: j,
                    v: k,
                    row: (1_u128 << (j - 1)) | (1_u128 << (k - 1)),
                });
            }
        }
        let mut counts = Counts::default();
        enumerate_row_sets(n, &possible, 0, &mut Vec::new(), &mut counts);
        total.candidates += counts.candidates;
        total.invertible += counts.invertible;
        total.inverse_columns_checked += counts.inverse_columns_checked;
        summaries.push((n, counts));
    }
    let mut duplicate_fixtures = Counts::default();
    for n in 2..=6 {
        let repeated = vec![Edge { u: 0, v: 1, row: 1 }; n];
        inspect_two_probe(n, &repeated, &mut duplicate_fixtures);
    }
    assert_eq!(duplicate_fixtures.invertible, 0);

    let mut shears = Vec::new();
    for k in 3..=32 {
        shears.push((k, inspect_three_probe(k)));
    }
    let mut stars = Vec::new();
    for n in 1..=63 {
        stars.push((n, inspect_rectangular_star(n)));
    }

    println!("{{");
    println!("  \"schema_version\": 1,");
    println!("  \"kind\": \"finite_mathematical_certificate_not_benchmark\",");
    println!("  \"all_assertions_passed\": true,");
    println!(
        "  \"two_probe_scope\": \"All distinct nonzero row sets with row support at most two, n=1..6; row permutations are quotiented out and storage columns remain labelled. Repeated rows cannot be invertible.\","
    );
    println!("  \"two_probe_cases\": [");
    for (i, (n, counts)) in summaries.iter().enumerate() {
        let comma = if i + 1 == summaries.len() { "" } else { "," };
        println!(
            "    {{\"n\": {n}, \"candidate_row_sets\": {}, \"invertible\": {}, \"inverse_columns_compared_with_graph_cuts\": {}}}{comma}",
            counts.candidates, counts.invertible, counts.inverse_columns_checked
        );
    }
    println!("  ],");
    println!(
        "  \"two_probe_totals\": {{\"candidate_row_sets\": {}, \"invertible\": {}, \"inverse_columns_compared_with_graph_cuts\": {}}},",
        total.candidates, total.invertible, total.inverse_columns_checked
    );
    println!(
        "  \"additional_repeated_row_fixtures\": {},",
        duplicate_fixtures.candidates
    );
    println!(
        "  \"two_probe_properties\": [\"rank_equals_n_plus_one_minus_components\", \"inverse_columns_equal_cut_indicators\", \"maximum_column_weight_equals_largest_ground_branch\", \"independent_square_branch_blocks\", \"one_probe_rows_at_least_ceil_n_over_t\", \"inverse_nonzeros_equal_sum_of_vertex_depths\"],"
    );
    println!("  \"three_probe_cases\": [");
    for (i, (k, (max_row, max_column, components))) in shears.iter().enumerate() {
        let comma = if i + 1 == shears.len() { "" } else { "," };
        println!(
            "    {{\"k\": {k}, \"n\": {}, \"max_query_support\": {max_row}, \"max_inverse_column_support\": {max_column}, \"variable_coupling_components\": {components}}}{comma}",
            2 * k
        );
    }
    println!("  ],");
    println!(
        "  \"three_probe_properties\": [\"N_squared_zero\", \"A_squared_identity\", \"Gaussian_inverse_equals_A\", \"row_and_inverse_column_support_at_most_three\", \"connected_undirected_variable_coupling_graph\"],"
    );
    println!("  \"rectangular_star_cases\": [");
    for (i, (n, (max_query, max_update, components))) in stars.iter().enumerate() {
        let comma = if i + 1 == stars.len() { "" } else { "," };
        println!(
            "    {{\"logical_values\": {n}, \"stored_cells\": {}, \"max_query_support\": {max_query}, \"max_encoder_column_support\": {max_update}, \"variable_coupling_components\": {components}}}{comma}",
            n + 1
        );
    }
    println!("  ],");
    println!(
        "  \"rectangular_star_properties\": [\"A_times_B_identity\", \"two_query_support\", \"one_leaf_write_per_delta\", \"connected_variable_coupling_graph\"]"
    );
    println!("}}");
}
