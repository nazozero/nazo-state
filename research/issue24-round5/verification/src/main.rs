//! Independent finite check of the fixed-overwrite theorem, over GF(2).
//! The oracle enumerates possible output transcripts, not matrix factorizations.
#![forbid(unsafe_code)]

fn span(generators: &[u8]) -> Vec<u8> {
    let mut out = vec![0];
    for &g in generators {
        let old = out.clone();
        for v in old {
            if !out.contains(&(v ^ g)) {
                out.push(v ^ g);
            }
        }
    }
    out.sort_unstable();
    out
}

fn coordinates(mask: u8, n: usize) -> Vec<u8> {
    (0..n)
        .filter(|&i| mask & (1 << i) != 0)
        .map(|i| 1 << i)
        .collect()
}

fn subspaces(n: usize) -> Vec<Vec<u8>> {
    let mut spaces = vec![vec![0]];
    let mut bases = vec![vec![]];
    let mut i = 0;
    while i < spaces.len() {
        for g in 1..1 << n {
            if spaces[i].contains(&g) {
                continue;
            }
            let mut basis = bases[i].clone();
            basis.push(g);
            let values = span(&basis);
            if !spaces.contains(&values) {
                spaces.push(values);
                bases.push(basis);
            }
        }
        i += 1;
    }
    bases
}

fn apply(columns: &[u8], vector: u8) -> u8 {
    columns.iter().enumerate().fold(0, |v, (i, &c)| {
        v ^ if vector & (1 << i) != 0 { c } else { 0 }
    })
}

fn observe(rows: &[u8], vector: u8) -> u8 {
    rows.iter().enumerate().fold(0, |v, (i, &r)| {
        v | (((r & vector).count_ones() as u8 & 1) << i)
    })
}

fn rows(columns: &[u8], n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| {
            columns
                .iter()
                .enumerate()
                .fold(0, |v, (j, c)| v | (((c >> i) & 1) << j))
        })
        .collect()
}

fn matrix(code: usize, n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| ((code >> (n * i)) & ((1 << n) - 1)) as u8)
        .collect()
}

struct Case<'a> {
    n: usize,
    u: &'a [u8],
    c: &'a [u8],
    l: &'a [u8],
    read: u8,
    overwrite: u8,
}

impl Case<'_> {
    fn conditions(&self) -> [bool; 3] {
        let mut out = self.u.to_vec();
        out.extend(coordinates(self.overwrite, self.n));
        let output_span = span(&out);
        let mut input = self.c.to_vec();
        input.extend(coordinates(self.read, self.n));
        let input_span = span(&input);
        let mut completed = self.l.to_vec();
        for (j, column) in completed.iter_mut().enumerate() {
            if self.overwrite & (1 << j) != 0 {
                *column ^= 1 << j;
            }
        }
        [
            self.l.iter().all(|col| output_span.contains(col)),
            rows(&completed, self.n)
                .iter()
                .all(|row| input_span.contains(row)),
            self.c
                .iter()
                .all(|row| input_span.contains(&(row & self.overwrite))),
        ]
    }

    fn truth_table_exists(&self) -> bool {
        // For each p and observation fiber, enumerate a single assignment and
        // controller change whose logical result AND retained cache agree for
        // every indistinguishable input. Computations may be nonlinear.
        let max_raw = 1 << self.n;
        let write_basis = coordinates(self.overwrite, self.n);
        for p in 0..1 << self.u.len() {
            let mut seen = Vec::new();
            for representative in 0..max_raw {
                let observation = (observe(self.c, representative), representative & self.read);
                if seen.contains(&observation) {
                    continue;
                }
                seen.push(observation);
                let fiber: Vec<u8> = (0..max_raw)
                    .filter(|&r| (observe(self.c, r), r & self.read) == observation)
                    .collect();
                let mut found = false;
                'candidate: for change in 0..1 << self.u.len() {
                    'assignment: for assigned in 0..1 << write_basis.len() {
                        let new_cells = apply(&write_basis, assigned);
                        let mut cached_output = None;
                        for &r in &fiber {
                            let x = r ^ apply(self.u, p);
                            let next_r = (r & !self.overwrite) ^ new_cells;
                            let next_x = next_r ^ apply(self.u, p ^ change);
                            let next_cache = observe(self.c, next_r);
                            if next_x != x ^ apply(self.l, x)
                                || cached_output.is_some_and(|old| old != next_cache)
                            {
                                continue 'assignment;
                            }
                            cached_output = Some(next_cache);
                        }
                        found = true;
                        break 'candidate;
                    }
                }
                if !found {
                    return false;
                }
            }
        }
        true
    }
}

fn main() {
    let mut checked = 0u64;
    let mut accepted = 0u64;
    let mut cache_only_obstructions = 0u64;
    let mut blind_overwrite_escapes = 0u64;
    for n in 1..=2 {
        let bases = subspaces(n);
        for u in &bases {
            for c in &bases {
                for code in 0..1 << (n * n) {
                    let l = matrix(code, n);
                    for read in 0..1 << n {
                        for overwrite in 0..1 << n {
                            let case = Case {
                                n,
                                u,
                                c,
                                l: &l,
                                read,
                                overwrite,
                            };
                            let conditions = case.conditions();
                            let predicted = conditions.iter().all(|&x| x);
                            let observed = case.truth_table_exists();
                            assert_eq!(
                                predicted, observed,
                                "n={n} U={u:?} C={c:?} L={l:?} I={read} J={overwrite}"
                            );
                            checked += 1;
                            accepted += u64::from(observed);
                            cache_only_obstructions +=
                                u64::from(conditions[0] && conditions[1] && !conditions[2]);
                            let mut information = c.clone();
                            information.extend(coordinates(read, n));
                            let information = span(&information);
                            let old_row_bound =
                                rows(&l, n).iter().all(|row| information.contains(row));
                            blind_overwrite_escapes += u64::from(observed && !old_row_bound);
                        }
                    }
                }
            }
        }
    }
    assert!(cache_only_obstructions > 0);
    assert!(blind_overwrite_escapes > 0);
    println!(
        "{{\"field\":\"GF(2)\",\"max_dimension\":2,\"cases\":{checked},\"accepted\":{accepted},\"cache_only_obstructions\":{cache_only_obstructions},\"blind_overwrite_escapes\":{blind_overwrite_escapes}}}"
    );
}
