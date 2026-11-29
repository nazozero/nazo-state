// Independent fixed S4 audit. Rust 1.100.0 / Edition 2024, standard library only.
// No SAT solver; no repository writes; exact survivor positions are the oracle.
use std::collections::BTreeSet;

type Perm = [u8; 4];
const HOLE: u8 = 3;

fn permutations() -> Vec<Perm> {
    let mut out = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                for d in 0..4 {
                    let p = [a, b, c, d];
                    if p.into_iter().collect::<BTreeSet<_>>().len() == 4 {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn positions(p: Perm) -> Perm {
    let mut inverse = [0; 4];
    for (at, symbol) in p.into_iter().enumerate() {
        inverse[usize::from(symbol)] = at as u8;
    }
    inverse
}

fn partial_positions(p: Perm) -> [u8; 3] {
    let pos = positions(p);
    [pos[0], pos[1], pos[2]]
}

fn swap_hole(p: Perm, r: u8) -> Perm {
    p.map(|s| if s == HOLE { r } else if s == r { HOLE } else { s })
}

fn neighborhood(p: Perm) -> BTreeSet<Perm> {
    let mut out = BTreeSet::from([p]);
    for r in 0..3 {
        out.insert(swap_hole(p, r));
    }
    out
}

fn rho(p: Perm, gap: u8) -> Perm {
    p.map(|s| if s == HOLE { gap } else { s + u8::from(s >= gap) })
}

fn survivor_moves(partial: Perm, full: Perm, gap: u8) -> usize {
    let old = positions(partial);
    let new = positions(full);
    (0_u8..3)
        .filter(|&r| old[usize::from(r)] != new[usize::from(r + u8::from(r >= gap))])
        .count()
}

fn eligible(partial: Perm, full: Perm, gap: u8) -> bool {
    survivor_moves(partial, full, gap) <= 1
}

fn closed(full: &[Perm], partial: &[Perm]) -> bool {
    !full.is_empty()
        && !partial.is_empty()
        && full.iter().all(|&f| (0..4).all(|j| partial.iter().any(|&p| eligible(p, f, j))))
        && partial.iter().all(|&p| (0..4).all(|j| full.iter().any(|&f| eligible(p, f, j))))
}

fn main() {
    let perms = permutations();
    assert_eq!(perms.len(), 24);
    let identity = [0, 1, 2, 3];
    let stars: Vec<_> = perms.iter().copied().map(neighborhood).collect();
    let mut exact_relation_checks = 0;
    for &p in &perms {
        for j in 0..4 {
            let predicted: BTreeSet<_> = neighborhood(p).into_iter().map(|s| rho(s, j)).collect();
            let actual: BTreeSet<_> = perms.iter().copied().filter(|&f| eligible(p, f, j)).collect();
            assert_eq!(actual, predicted);
            assert_eq!(actual.len(), 4);
            exact_relation_checks += perms.len();
        }
    }

    let mut pair_counts = [0; 3];
    let mut triple_counts = [0; 2];
    let mut quadruple_counts = [0; 2];
    let mut pair_gap_identity_checks = 0;
    for a in 0..24 {
        for b in a + 1..24 {
            let common: BTreeSet<_> = stars[a].intersection(&stars[b]).copied().collect();
            let adjacent = stars[a].contains(&perms[b]);
            let distance_two = !adjacent && stars[a].iter().any(|s| neighborhood(*s).contains(&perms[b]));
            assert_eq!(common.len(), if adjacent { 2 } else if distance_two { 1 } else { 0 });
            pair_counts[common.len()] += 1;
            for j in 0..4 {
                let predicted: BTreeSet<_> = common.iter().copied().map(|p| rho(p, j)).collect();
                let actual: BTreeSet<_> = perms.iter().copied().filter(|&f| eligible(perms[a], f, j) && eligible(perms[b], f, j)).collect();
                assert_eq!(actual, predicted);
                pair_gap_identity_checks += 1;
            }
            for c in b + 1..24 {
                let triple: BTreeSet<_> = common.intersection(&stars[c]).copied().collect();
                assert!(triple.len() <= 1);
                triple_counts[triple.len()] += 1;
                for d in c + 1..24 {
                    let count = triple.intersection(&stars[d]).count();
                    assert!(count <= 1);
                    quadruple_counts[count] += 1;
                }
            }
        }
    }
    assert_eq!(pair_counts, [168, 72, 36]);
    assert_eq!(triple_counts, [1928, 96]);
    assert_eq!(quadruple_counts, [10602, 24]);

    println!("{{");
    println!("  \"scope\": \"fixed S4 closed stars and homogeneous full/partial relation only\",");
    println!("  \"sat_solver_used\": false,");
    println!("  \"survivor_relation_checks\": {exact_relation_checks},");
    println!("  \"pair_gap_identity_checks\": {pair_gap_identity_checks},");
    println!("  \"pair_intersections_by_size_0_1_2\": {pair_counts:?},");
    println!("  \"triple_intersections_by_size_0_1\": {triple_counts:?},");
    println!("  \"quadruple_intersections_by_size_0_1\": {quadruple_counts:?},");
    println!("  \"two_full_cases\": [");
    let mut full_feasible = 0;
    let mut extreme_condition_count = 0;
    for (at, &sigma) in perms[1..].iter().enumerate() {
        let full = [identity, sigma];
        let spos = positions(sigma);
        let extreme_left = (0..3).filter(|&i| spos[i] != i as u8 + 1).count();
        let extreme_right = (0..3).filter(|&i| spos[i + 1] != i as u8).count();
        let passes_extreme_conditions = extreme_left <= 2 && extreme_right <= 2;
        extreme_condition_count += usize::from(passes_extreme_conditions);
        let extreme_centers: Vec<_> = perms.iter().copied().filter(|&p| eligible(p, identity, 0) && eligible(p, sigma, 3)).map(partial_positions).collect();
        let partial: Vec<_> = perms.iter().copied().filter(|&p| (0..4).all(|j| full.iter().any(|&f| eligible(p, f, j)))).collect();
        let feasible = closed(&full, &partial);
        let displayed: Vec<_> = partial.iter().copied().map(partial_positions).collect();
        let mut remaining_unique = Vec::new();
        if feasible {
            full_feasible += 1;
            assert_eq!(partial.len(), 2);
            for j in 0..4 {
                let targets: Vec<_> = perms.iter().copied().filter(|f| !full.contains(f) && partial.iter().all(|&p| eligible(p, *f, j))).map(positions).collect();
                remaining_unique.push(targets);
            }
        }
        println!("    {{\"second_full_positions\": {:?}, \"passes_extreme_conditions\": {}, \"extreme_left_centers\": {:?}, \"maximal_partial_positions\": {:?}, \"closed\": {}, \"unique_opposite_targets_outside_F_by_gap\": {:?}}}{}", positions(sigma), passes_extreme_conditions, extreme_centers, displayed, feasible, remaining_unique, if at == 22 { "" } else { "," });
    }
    assert_eq!(full_feasible, 3);
    assert_eq!(extreme_condition_count, 7);
    println!("  ],");
    println!("  \"two_partial_cases\": [");
    let mut partial_feasible = 0;
    let mut max_feasible_full_size = 0;
    for (at, &q) in perms[1..].iter().enumerate() {
        let partial = [identity, q];
        let full: Vec<_> = perms.iter().copied().filter(|&f| (0..4).all(|j| partial.iter().any(|&p| eligible(p, f, j)))).collect();
        let feasible = closed(&full, &partial);
        if feasible {
            partial_feasible += 1;
            max_feasible_full_size = max_feasible_full_size.max(full.len());
        }
        let displayed: Vec<_> = full.iter().copied().map(positions).collect();
        println!("    {{\"second_partial_positions\": {:?}, \"maximal_full_positions\": {:?}, \"closed\": {}}}{}", partial_positions(q), displayed, feasible, if at == 22 { "" } else { "," });
    }
    println!("  ],");
    println!("  \"common_center_subsets\": [");
    let star = [identity, swap_hole(identity, 0), swap_hole(identity, 1), swap_hole(identity, 2)];
    let allowed_full_positions = BTreeSet::from([[0, 3, 1, 2], [0, 1, 3, 2]]);
    let mut center_closed_cases = 0;
    for mask in 1_u32..16 {
        let partial: Vec<_> = star.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, &p)| p).collect();
        let full: Vec<_> = perms.iter().copied().filter(|&f| (0..4).all(|j| partial.iter().any(|&p| eligible(p, f, j)))).collect();
        let displayed: BTreeSet<_> = full.iter().copied().map(positions).collect();
        assert!(displayed.is_subset(&allowed_full_positions));
        let is_closed = closed(&full, &partial);
        if is_closed {
            center_closed_cases += 1;
            assert_eq!(mask, 5);
            assert_eq!(full.len(), 2);
            assert_eq!(partial.len(), 2);
        }
        let pdisplay: Vec<_> = partial.iter().copied().map(partial_positions).collect();
        let fdisplay: Vec<_> = displayed.iter().copied().collect();
        println!("    {{\"mask\": {}, \"partial_positions\": {:?}, \"maximal_full_positions\": {:?}, \"closed\": {}}}{}", mask, pdisplay, fdisplay, is_closed, if mask == 15 { "" } else { "," });
    }
    assert_eq!(center_closed_cases, 1);
    println!("  ],");
    println!("  \"extreme_condition_count\": {extreme_condition_count},");
    println!("  \"closed_common_center_subsets\": {center_closed_cases},");
    println!("  \"two_full_feasible_cases\": {full_feasible},");
    println!("  \"two_partial_feasible_cases\": {partial_feasible},");
    println!("  \"largest_maximal_full_family_in_two_partial_case\": {max_feasible_full_size},");
    println!("  \"all_assertions_passed\": true,");
    println!("  \"full_model_decided\": false");
    println!("}}");
}
