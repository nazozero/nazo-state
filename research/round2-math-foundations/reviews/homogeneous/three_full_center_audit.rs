//! Bounded independent audit of a proposed seven-layout five-word group.
//! Full vectors map sorted residue ranks to physical slots; partial vectors
//! preserve the three old identities. No complete-model SAT search is used.
#![forbid(unsafe_code)]
type Full = [usize; 4];
type Partial = [usize; 3];

fn permutations() -> Vec<Full> {
    let mut v = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                for d in 0..4 {
                    if a != b && a != c && a != d && b != c && b != d && c != d {
                        v.push([a, b, c, d]);
                    }
                }
            }
        }
    }
    v
}

fn close(f: Full, j: usize, p: Partial) -> bool {
    (0..3)
        .filter(|&i| p[i] != f[i + usize::from(i >= j)])
        .count()
        <= 1
}

fn eligible(all: &[Full], partial: &[Partial]) -> Vec<Full> {
    all.iter()
        .copied()
        .filter(|&f| (0..4).all(|j| partial.iter().any(|&p| close(f, j, p))))
        .collect()
}

fn covers(full: &[Full], partial: &[Partial]) -> bool {
    partial
        .iter()
        .all(|&p| (0..4).all(|j| full.iter().any(|&f| close(f, j, p))))
}

fn main() {
    let all = permutations();
    assert_eq!(all.len(), 24);
    let partials: Vec<Partial> = all.iter().map(|p| [p[0], p[1], p[2]]).collect();
    let identity = [0, 1, 2];
    println!(
        "{{\"scope\":\"homogeneous three-full family with all four single-opposite words unique\",\"sat_used\":false,\"two_partial_cases\":["
    );
    let mut pair_max = 0;
    let mut three_full_pair_solutions = 0;
    for (index, &other) in partials.iter().filter(|&&p| p != identity).enumerate() {
        let ps = [identity, other];
        let fs = eligible(&all, &ps);
        pair_max = pair_max.max(fs.len());
        let mut found = Vec::new();
        for a in 0..fs.len() {
            for b in a + 1..fs.len() {
                for c in b + 1..fs.len() {
                    let chosen = [fs[a], fs[b], fs[c]];
                    if covers(&chosen, &ps) {
                        found.push(chosen);
                    }
                }
            }
        }
        three_full_pair_solutions += found.len();
        println!(
            "{{\"second_partial\":{other:?},\"eligible_full\":{fs:?},\"closed_three_full_subsets\":{found:?}}}{}",
            if index == 22 { "" } else { "," }
        );
    }
    println!(
        "],\"max_full_eligible_for_two_partials\":{pair_max},\"three_full_pair_solutions\":{three_full_pair_solutions},\"unique_center_cases\":["
    );
    // All closed star neighbors of center (0,1,2; hole=3).
    let neighbors = [[0, 1, 2], [3, 1, 2], [0, 3, 2], [0, 1, 3]];
    // If all four opposite words are unique and >=3 partials share a common
    // center, these are their forced full completions. They cannot belong to F.
    let forbidden = [[3, 0, 1, 2], [0, 3, 1, 2], [0, 1, 3, 2], [0, 1, 2, 3]];
    let mut total = 0;
    for omitted in 0..=4 {
        let ps: Vec<_> = neighbors
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(i, p)| (i != omitted).then_some(p))
            .collect();
        let all_eligible = eligible(&all, &ps);
        let maximal_covers = covers(&all_eligible, &ps);
        let fs: Vec<_> = all_eligible
            .iter()
            .copied()
            .filter(|f| !forbidden.contains(f))
            .collect();
        let mut found = Vec::new();
        for a in 0..fs.len() {
            for b in a + 1..fs.len() {
                for c in b + 1..fs.len() {
                    let chosen = [fs[a], fs[b], fs[c]];
                    if covers(&chosen, &ps) {
                        found.push(chosen);
                    }
                }
            }
        }
        total += found.len();
        println!(
            "{{\"omitted_center_neighbor\":{omitted},\"partials\":{ps:?},\"all_eligible_full\":{all_eligible:?},\"maximal_deletion_family_covers_all_partial_insertions\":{maximal_covers},\"eligible_avoiding_four_forced_opposites\":{fs:?},\"closed_three_full_subsets\":{found:?}}}{}",
            if omitted == 4 { "" } else { "," }
        );
    }
    println!("],\"center_three_full_solutions\":{total},\"full_model_decided\":false}}");
}
