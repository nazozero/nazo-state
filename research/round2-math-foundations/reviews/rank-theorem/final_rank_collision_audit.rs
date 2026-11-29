// Independent finite check of the final alternating-word collision lemma only.
// No SAT solver and no search over representation families.
#![forbid(unsafe_code)]
type Full = [u8; 4];
type Partial = [u8; 3];

fn fulls() -> Vec<Full> {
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

fn deleted(f: Full, rank: usize) -> Partial {
    let mut p = [0; 3];
    let mut at = 0;
    for (i, pos) in f.into_iter().enumerate() {
        if i != rank {
            p[at] = pos;
            at += 1;
        }
    }
    p
}

fn near(a: Partial, b: Partial) -> bool {
    a.into_iter().zip(b).filter(|(x, y)| x != y).count() <= 1
}

fn main() {
    let all = fulls();
    assert_eq!(all.len(), 24);
    let partial: Vec<_> = all.iter().copied().map(|f| deleted(f, 3)).collect();
    let mut tested_pairs = 0;
    let mut accepted_pairs = 0;
    let mut rows = Vec::new();
    for &a in &all {
        let mut per_a = 0;
        for &b in &all {
            tested_pairs += 1;
            let p: Vec<_> = partial.iter().copied().filter(|&p| near(p, deleted(a, 3)) && near(p, deleted(b, 0))).collect();
            let q: Vec<_> = partial.iter().copied().filter(|&q| near(q, deleted(a, 0)) && near(q, deleted(b, 3))).collect();
            if p.len() < 2 || q.len() < 2 {
                continue;
            }
            per_a += 1;
            accepted_pairs += 1;
            let [s, x, t, y] = a;
            assert_eq!(b, [x, s, y, t]);
            assert_eq!(p.len(), 2);
            assert_eq!(q.len(), 2);
            assert!(p.contains(&[s, x, t]) && p.contains(&[s, y, t]));
            let h: Vec<_> = all.iter().copied().filter(|&f| p.iter().any(|&p| near(p, deleted(f, 1))) && p.iter().any(|&p| near(p, deleted(f, 2)))).collect();
            assert_eq!(h.len(), 2);
            assert!(h.contains(&[s, x, y, t]) && h.contains(&[s, y, x, t]));
            let m: Vec<_> = all.iter().copied().filter(|&f| p.iter().any(|&p| near(p, deleted(f, 2))) && p.iter().any(|&p| near(p, deleted(f, 3)))).collect();
            assert_eq!(m.len(), 4);
            assert!(m.contains(&a));
            assert!(h.iter().all(|f| m.contains(f)));
            assert!(!h.contains(&a));
            let remaining: Vec<_> = m.iter().copied().filter(|f| !h.contains(f) && *f != a).collect();
            assert_eq!(remaining, vec![[s, y, t, x]]);
            rows.push(format!("    {{\"A_0101\": {:?}, \"B_1010\": {:?}, \"forced_P_010\": {:?}, \"forced_F_0110\": {:?}, \"four_F_0100_candidates\": {:?}, \"remaining_F_0100_after_visible_conflicts\": {:?}}}", a, b, p, h, m, remaining));
        }
        assert_eq!(per_a, 1);
    }
    assert_eq!(tested_pairs, 576);
    assert_eq!(accepted_pairs, 24);
    println!("{{\n  \"scope\": \"final alternating-word geometry under previously proved multiplicity assumptions\",\n  \"sat_solver_used\": false,\n  \"representation_families_enumerated\": false,\n  \"full_pairs_checked\": {tested_pairs},\n  \"pairs_satisfying_both_common_center_requirements\": {accepted_pairs},\n  \"rows\": [\n{}\n  ],\n  \"all_assertions_passed\": true\n}}", rows.join(",\n"));
}
