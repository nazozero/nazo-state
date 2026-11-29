#![forbid(unsafe_code)]
//! Independent finite coordinate audit only. No SAT solver or engine code.
use std::collections::BTreeSet;

type P = [u8; 3];
type F = [u8; 4];

fn partials() -> Vec<P> {
    let mut out = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                if a != b && a != c && b != c {
                    out.push([a, b, c]);
                }
            }
        }
    }
    out
}

fn fulls() -> Vec<F> {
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

fn distance(a: &P, b: &P) -> usize {
    a.iter().zip(b).filter(|(x, y)| x != y).count()
}

fn target(full: &F, deleted_rank: usize) -> P {
    assert!(deleted_rank < 4);
    let mut out = [0; 3];
    let mut at = 0;
    for (rank, &position) in full.iter().enumerate() {
        if rank != deleted_rank {
            out[at] = position;
            at += 1;
        }
    }
    out
}

fn centers(a: &P, b: &P, all: &[P]) -> BTreeSet<P> {
    all.iter()
        .copied()
        .filter(|p| distance(p, a) <= 1 && distance(p, b) <= 1)
        .collect()
}

fn deletion_candidates(ranks: &[usize], partial_family: &BTreeSet<P>, all: &[F]) -> BTreeSet<F> {
    all.iter()
        .copied()
        .filter(|f| {
            ranks.iter().all(|&j| {
                let old_positions = target(f, j);
                partial_family
                    .iter()
                    .any(|p| distance(p, &old_positions) <= 1)
            })
        })
        .collect()
}

fn vec_set<const N: usize>(set: &BTreeSet<[u8; N]>) -> Vec<[u8; N]> {
    set.iter().copied().collect()
}

fn main() {
    let all_p = partials();
    let all_f = fulls();
    assert_eq!(all_p.len(), 24);
    assert_eq!(all_f.len(), 24);
    assert_eq!(all_p.iter().copied().collect::<BTreeSet<_>>().len(), 24);
    assert_eq!(all_f.iter().copied().collect::<BTreeSet<_>>().len(), 24);

    let mut pair_records = Vec::new();
    let mut distance_counts = [0_usize; 4];
    for a in &all_p {
        for b in &all_p {
            let common = centers(a, b, &all_p);
            let d = distance(a, b);
            distance_counts[d] += 1;
            if common.len() >= 2 {
                assert!(d <= 1);
            }
            if a != b && d == 1 {
                assert_eq!(common, BTreeSet::from([*a, *b]));
            }
            if a == b {
                assert_eq!(common.len(), 4);
            }
            pair_records.push(format!(
                "{{\"a\":{a:?},\"b\":{b:?},\"distance\":{d},\"common_centers\":{:?}}}",
                vec_set(&common)
            ));
        }
    }

    let mut alternating_records = Vec::new();
    let mut candidate_records = Vec::new();
    for a in &all_f {
        let [s, x, t, y] = *a;
        let allowed_b: Vec<_> = all_f
            .iter()
            .copied()
            .filter(|b| {
                distance(&target(b, 0), &target(a, 3)) <= 1
                    && distance(&target(b, 3), &target(a, 0)) <= 1
            })
            .collect();
        let b = [x, s, y, t];
        assert_eq!(allowed_b, vec![b]);
        let p010 = centers(&target(a, 3), &target(&b, 0), &all_p);
        let p101 = centers(&target(a, 0), &target(&b, 3), &all_p);
        assert_eq!(p010, BTreeSet::from([[s, x, t], [s, y, t]]));
        assert_eq!(p101, BTreeSet::from([[x, t, y], [x, s, y]]));
        alternating_records.push(format!(
            "{{\"A0101\":{a:?},\"eligible_B1010\":{allowed_b:?},\"P010_centers\":{:?},\"P101_centers\":{:?}}}",
            vec_set(&p010), vec_set(&p101)
        ));

        let g0110 = deletion_candidates(&[1, 2], &p010, &all_f);
        let expected0110 = BTreeSet::from([[s, x, y, t], [s, y, x, t]]);
        assert_eq!(g0110, expected0110);
        let g0100 = deletion_candidates(&[2, 3], &p010, &all_f);
        let g0010 = deletion_candidates(&[0, 1], &p010, &all_f);
        let residual0100 = BTreeSet::from([[s, x, t, y], [s, y, t, x]]);
        let residual0010 = BTreeSet::from([[x, s, y, t], [y, s, x, t]]);
        let expected0100 = g0110.union(&residual0100).copied().collect::<BTreeSet<_>>();
        let expected0010 = g0110.union(&residual0010).copied().collect::<BTreeSet<_>>();
        assert_eq!(g0100, expected0100);
        assert_eq!(g0010, expected0010);
        assert_eq!(
            g0100.difference(&g0110).copied().collect::<BTreeSet<_>>(),
            residual0100
        );
        assert_eq!(
            g0010.difference(&g0110).copied().collect::<BTreeSet<_>>(),
            residual0010
        );

        // The full proof separately establishes |F0110|>=2. Only with that
        // premise may BOTH eligible G0110 permutations be marked occupied.
        let mut after_occupied_0100 = g0100.difference(&g0110).copied().collect::<BTreeSet<_>>();
        let mut after_occupied_0010 = g0010.difference(&g0110).copied().collect::<BTreeSet<_>>();
        assert!(after_occupied_0100.remove(a));
        assert!(after_occupied_0010.remove(&b));
        assert_eq!(after_occupied_0100, BTreeSet::from([[s, y, t, x]]));
        assert_eq!(after_occupied_0010, BTreeSet::from([[y, s, x, t]]));

        // Negative control on an inference: local closure with P010 alone
        // does NOT force both G0110 members to be selected. Either individual
        // candidate covers both partial vectors at the two relevant gaps.
        let singleton_local_support = g0110.iter().all(|f| {
            p010.iter()
                .all(|p| [1, 2].iter().all(|&j| distance(p, &target(f, j)) <= 1))
        });
        assert!(singleton_local_support);
        candidate_records.push(format!(
            "{{\"parameters_s_x_t_y\":{a:?},\"M\":{:?},\"G0110_deletion_candidates\":{:?},\"G0100_deletion_candidates\":{:?},\"G0010_deletion_candidates\":{:?},\"remaining_0100_after_G0110_and_A_occupied\":{:?},\"remaining_0010_after_G0110_and_B_occupied\":{:?},\"either_single_G0110_candidate_supports_local_M\":true,\"separate_F0110_multiplicity_premise_required\":true}}",
            vec_set(&p010), vec_set(&g0110), vec_set(&g0100), vec_set(&g0010),
            vec_set(&after_occupied_0100), vec_set(&after_occupied_0010)
        ));
    }

    println!(
        "{{\n\"scope\":\"finite coordinate lemmas only; mathematical composition remains external\",\n\"safe_standard_library_rust\":true,\n\"sat_solver_used\":false,\n\"partial_vector_count\":24,\n\"full_permutation_count\":24,\n\"ordered_partial_pair_checks\":576,\n\"partial_pair_counts_by_hamming_distance\":{distance_counts:?},\n\"alternating_full_checks\":24,\n\"middle_pair_candidate_checks\":24,\n\"all_assertions_passed\":true,\n\"partial_pairs\":[{}],\n\"alternating_records\":[{}],\n\"candidate_records\":[{}]\n}}",
        pair_records.join(",\n"),
        alternating_records.join(",\n"),
        candidate_records.join(",\n")
    );
}
