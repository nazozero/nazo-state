//! Exhaustive 23-case audit of the two-full-layout homogeneous rank subsystem.
//! Rust 1.100.0, Edition 2024, std only, no unsafe, no SAT solver or search tree.
//! A full permutation maps increasing residue ranks to positions. Partial
//! arrays list positions of their three old exact identities in rank order.

type Full = [usize; 4];
type Partial = [usize; 3];

fn permutations() -> Vec<Full> {
    let mut out = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                for d in 0..4 {
                    if a != b && a != c && a != d && b != c && b != d && c != d {
                        out.push([a, b, c, d]);
                    }
                }
            }
        }
    }
    out
}

fn distance(full: Full, gap: usize, partial: Partial) -> usize {
    (0..3)
        .filter(|&r| partial[r] != full[r + usize::from(r >= gap)])
        .count()
}

fn main() {
    let all = permutations();
    assert_eq!(all.len(), 24);
    let partials: Vec<Partial> = all.iter().map(|p| [p[0], p[1], p[2]]).collect();
    let identity = [0, 1, 2, 3];
    let mut feasible_count = 0;
    let mut extreme_condition_count = 0;
    println!("{{");
    println!("  \"scope\": \"homogeneous rank-distinct full/partial subsystem at m=4,d=1\",");
    println!("  \"sat_solver_used\": false,");
    println!("  \"full_identity_fixed_by_position_symmetry\": [0,1,2,3],");
    println!("  \"cases\": [");
    for (case_index, &second) in all.iter().filter(|&&p| p != identity).enumerate() {
        let fulls = [identity, second];
        let candidates: Vec<Partial> = partials
            .iter()
            .copied()
            .filter(|&p| (0..4).all(|gap| fulls.iter().any(|&f| distance(f, gap, p) <= 1)))
            .collect();
        let mut missing = Vec::new();
        for (full_index, &full) in fulls.iter().enumerate() {
            for gap in 0..4 {
                if !candidates.iter().any(|&p| distance(full, gap, p) <= 1) {
                    missing.push([full_index, gap]);
                }
            }
        }
        let feasible = missing.is_empty();
        let extreme_conditions = (0..3).any(|i| second[i] == i + 1)
            && (1..4).any(|i| second[i] == i - 1);
        extreme_condition_count += usize::from(extreme_conditions);
        let expected = matches!(second, [0, 1, 3, 2] | [0, 2, 1, 3] | [1, 0, 2, 3]);
        assert_eq!(feasible, expected);
        assert!(!feasible || extreme_conditions);
        let mut unique_opposite_candidates: Vec<Vec<Full>> = Vec::new();
        if feasible {
            feasible_count += 1;
            assert_eq!(candidates.len(), 2);
            let expected_partials = match second {
                [0, 1, 3, 2] => vec![[0, 2, 3], [0, 3, 2]],
                [0, 2, 1, 3] => vec![[0, 1, 3], [0, 2, 3]],
                [1, 0, 2, 3] => vec![[0, 1, 3], [1, 0, 3]],
                _ => unreachable!(),
            };
            assert_eq!(candidates, expected_partials);
            for gap in 0..4 {
                let targets: Vec<_> = all
                    .iter()
                    .copied()
                    .filter(|f| !fulls.contains(f))
                    .filter(|&f| candidates.iter().all(|&p| distance(f, gap, p) <= 1))
                    .collect();
                if second == [0, 2, 1, 3] {
                    assert_eq!(targets.is_empty(), gap == 1 || gap == 2);
                } else {
                    assert!(targets.is_empty());
                }
                unique_opposite_candidates.push(targets);
            }
        }
        println!("    {{\"second_full\": {second:?}, \"passes_extreme_overlap_conditions\": {extreme_conditions}, \"maximal_partial_family\": {candidates:?}, \"missing_full_deletion_obligations\": {missing:?}, \"feasible_two_full_core\": {feasible}, \"possible_unique_opposite_home_full_targets_by_gap\": {unique_opposite_candidates:?}}}{}", if case_index == 22 { "" } else { "," });
    }
    assert_eq!(extreme_condition_count, 7);
    assert_eq!(feasible_count, 3);
    println!("  ],");
    println!("  \"relative_permutations_checked\": 23,");
    println!("  \"permutations_passing_human_extreme_conditions\": {extreme_condition_count},");
    println!("  \"feasible_two_full_cores\": {feasible_count},");
    println!("  \"all_assertions_passed\": true,");
    println!("  \"full_model_decided\": false");
    println!("}}");
}
