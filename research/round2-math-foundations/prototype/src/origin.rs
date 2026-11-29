#![forbid(unsafe_code)]
//! Finite existence experiment, not a production dictionary or a benchmark.
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::rc::Rc;
use varisat::{CnfFormula, ExtendFormula, Lit, ProofFormat, Solver};
use varisat_checker::{CheckedProofStep, Checker, CheckerData, ProofProcessor};

type State = Vec<i16>;
const EMPTY: i16 = -1;

fn visible(s: &[i16]) -> State {
    s.iter()
        .map(|&k| if k == EMPTY { EMPTY } else { k / 2 })
        .collect()
}

fn states(m: usize, u: usize) -> Vec<State> {
    fn visit(at: usize, s: &mut State, used: u32, keys: usize, out: &mut Vec<State>) {
        if at == s.len() {
            out.push(s.clone());
            return;
        }
        s[at] = EMPTY;
        visit(at + 1, s, used, keys, out);
        for k in 0..keys {
            if used & (1 << k) == 0 {
                s[at] = k as i16;
                visit(at + 1, s, used | (1 << k), keys, out);
            }
        }
    }
    let mut out = Vec::new();
    visit(0, &mut vec![EMPTY; m], 0, 2 * u, &mut out);
    out
}

fn requests(s: &[i16], u: usize) -> Vec<(bool, i16)> {
    let mut out = Vec::new();
    for k in 0..2 * u as i16 {
        if s.contains(&k) {
            out.push((false, k));
        } else if s.contains(&EMPTY) {
            out.push((true, k));
        }
    }
    out
}

fn successors(s: &[i16], insert: bool, key: i16, moves: usize) -> BTreeSet<State> {
    let mut out = BTreeSet::new();
    if insert {
        for hole in 0..s.len() {
            if s[hole] != EMPTY {
                continue;
            }
            let mut direct = s.to_vec();
            direct[hole] = key;
            out.insert(direct);
            if moves == 1 {
                for from in 0..s.len() {
                    if s[from] == EMPTY {
                        continue;
                    }
                    let mut moved = s.to_vec();
                    moved[hole] = moved[from];
                    moved[from] = EMPTY;
                    for put in 0..s.len() {
                        if moved[put] == EMPTY {
                            let mut after = moved.clone();
                            after[put] = key;
                            out.insert(after);
                        }
                    }
                }
            }
        }
    } else {
        let mut erased = s.to_vec();
        erased[s.iter().position(|&k| k == key).unwrap()] = EMPTY;
        out.insert(erased.clone());
        if moves == 1 {
            for from in 0..s.len() {
                if erased[from] == EMPTY {
                    continue;
                }
                for to in 0..s.len() {
                    if erased[to] == EMPTY {
                        let mut moved = erased.clone();
                        moved[to] = moved[from];
                        moved[from] = EMPTY;
                        out.insert(moved);
                    }
                }
            }
        }
    }
    out
}

fn keyset(s: &[i16]) -> BTreeSet<i16> {
    s.iter().copied().filter(|&k| k != EMPTY).collect()
}

// This checker does not use requests(), successors(), or the CNF generator.
fn verify(m: usize, u: usize, moves: usize, selected: &[State]) -> Result<Value> {
    ensure!(
        (2..=4).contains(&m) && (1..=4).contains(&u) && moves <= 1,
        "outside bounded model"
    );
    ensure!(selected.contains(&vec![EMPTY; m]), "missing empty state");
    let mut projections = BTreeSet::new();
    let mut by_keys = BTreeMap::<BTreeSet<i16>, Vec<&State>>::new();
    for s in selected {
        ensure!(s.len() == m, "wrong slot count");
        ensure!(
            s.iter()
                .all(|&k| k == EMPTY || (0..2 * u as i16).contains(&k)),
            "invalid key"
        );
        let keys = keyset(s);
        ensure!(
            keys.len() == s.iter().filter(|&&k| k != EMPTY).count(),
            "duplicate key"
        );
        ensure!(
            projections.insert(visible(s)),
            "ambiguous decoder or duplicate state"
        );
        by_keys.entry(keys).or_default().push(s);
    }
    let mut obligations = 0;
    let mut max_moves = 0;
    for s in selected {
        let before = keyset(s);
        for key in 0..2 * u as i16 {
            let deleting = before.contains(&key);
            if !deleting && before.len() == m {
                continue;
            }
            let mut wanted = before.clone();
            if deleting {
                wanted.remove(&key);
            } else {
                wanted.insert(key);
            }
            let mut best = None;
            for after in by_keys.get(&wanted).into_iter().flatten() {
                let changed = before
                    .intersection(&wanted)
                    .filter(|&&survivor| {
                        s.iter().position(|&k| k == survivor)
                            != after.iter().position(|&k| k == survivor)
                    })
                    .count();
                if changed <= moves {
                    best = Some(best.map_or(changed, |old: usize| old.min(changed)));
                }
            }
            let Some(changed) = best else {
                bail!("closure failure at {s:?}, key {key}, delete {deleting}");
            };
            max_moves = max_moves.max(changed);
            obligations += 1;
        }
    }
    Ok(json!({"verified":true,"selected_states":selected.len(),
        "operations_verified":obligations,"max_survivor_moves_needed":max_moves,
        "method":"independent keyset/position closure checker"}))
}

struct Instance {
    states: Vec<State>,
    formula: CnfFormula,
    stats: Value,
}

fn encode(m: usize, u: usize, moves: usize, canonical: bool) -> Instance {
    let all = states(m, u);
    let indices: BTreeMap<_, _> = all
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, s)| (s, i))
        .collect();
    let mut groups = BTreeMap::<State, Vec<usize>>::new();
    for (i, s) in all.iter().enumerate() {
        groups.entry(visible(s)).or_default().push(i);
    }
    let mut formula = CnfFormula::new();
    let lits: Vec<_> = (0..all.len()).map(|_| formula.new_lit()).collect();
    let mut clauses = 0usize;
    let mut add = |clause: &[Lit]| {
        formula.add_clause(clause);
        clauses += 1;
    };
    add(&[lits[indices[&vec![EMPTY; m]]]]);
    let mut uniqueness = 0usize;
    for group in groups.values() {
        for (i, &left) in group.iter().enumerate() {
            for &right in &group[i + 1..] {
                add(&[!lits[left], !lits[right]]);
                uniqueness += 1;
            }
        }
    }
    let mut closure = 0usize;
    for (i, s) in all.iter().enumerate() {
        for (insert, key) in requests(s, u) {
            let mut clause = vec![!lits[i]];
            for after in successors(s, insert, key, moves) {
                clause.push(lits[indices[&after]]);
            }
            add(&clause);
            closure += 1;
        }
    }
    if canonical {
        for key in 0..2 {
            let mut singleton = vec![EMPTY; m];
            singleton[key] = key as i16;
            add(&[lits[indices[&singleton]]]);
        }
    }
    Instance {
        stats: json!({"states":all.len(),"visible_patterns":groups.len(),
        "decoder_pair_clauses":uniqueness,"closure_clauses":closure,"clauses":clauses,
        "canonical_singletons":canonical}),
        states: all,
        formula,
    }
}

// Rank is a mathematical representative only. Concrete transitions are encoded
// before this projection, so normalization cannot erase survivor identity.
fn rank_normalize(s: &[i16]) -> State {
    let residues: BTreeSet<_> = s.iter().filter(|&&k| k != EMPTY).map(|&k| k / 2).collect();
    let ranks: BTreeMap<_, _> = residues
        .into_iter()
        .enumerate()
        .map(|(i, q)| (q, i as i16))
        .collect();
    s.iter()
        .map(|&k| {
            if k == EMPTY {
                EMPTY
            } else {
                2 * ranks[&(k / 2)] + k % 2
            }
        })
        .collect()
}

fn rank_encode(m: usize, moves: usize, canonical: bool) -> Instance {
    let concrete = encode(m, m, moves, canonical);
    let normalized: Vec<_> = concrete
        .states
        .iter()
        .map(|s| rank_normalize(s))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let indices: BTreeMap<_, _> = normalized
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, s)| (s, i))
        .collect();
    let variable_map: Vec<_> = concrete
        .states
        .iter()
        .map(|s| indices[&rank_normalize(s)])
        .collect();
    let mut formula = CnfFormula::new();
    let literals: Vec<_> = (0..normalized.len()).map(|_| formula.new_lit()).collect();
    // Keep every concrete clause, in its original order. No transition is
    // regenerated and no duplicate or tautological clause is removed.
    for clause in concrete.formula.iter() {
        let substituted: Vec<_> = clause
            .iter()
            .map(|lit| {
                let mapped = literals[variable_map[lit.var().index()]];
                if lit.is_positive() { mapped } else { !mapped }
            })
            .collect();
        formula.add_clause(&substituted);
    }
    let normalized_visible = normalized
        .iter()
        .map(|s| visible(s))
        .collect::<BTreeSet<_>>()
        .len();
    Instance {
        stats: json!({"states":normalized.len(),"visible_patterns":normalized_visible,
            "clauses":formula.iter().count(),"canonical_singletons":canonical,
            "concrete_states":concrete.states.len(),"concrete_counts":concrete.stats,
            "encoding":"concrete clauses with exact-rank variable substitution; no clause deduplication",
            "rank_equivariant":true,"finite_alphabet_bound":m}),
        states: normalized,
        formula,
    }
}

// These clauses are consequences of the rank-coupled inductive family, not a
// restriction to one representation per logical keyset. Keep the entire base
// formula unchanged and append only the reviewed necessary conditions.
fn rank_cuts_encode(m: usize, moves: usize, canonical: bool) -> Instance {
    let mut instance = rank_encode(m, moves, canonical);
    let base_clauses = instance.formula.iter().count();
    let mut by_keyset = BTreeMap::<BTreeSet<i16>, Vec<Lit>>::new();
    for (i, state) in instance.states.iter().enumerate() {
        by_keyset
            .entry(keyset(state))
            .or_default()
            .push(Lit::from_dimacs((i + 1) as isize));
    }
    // Starting at empty, legal insertions can build every exact keyset.
    for group in by_keyset.values() {
        instance.formula.add_clause(group);
    }
    let coverage = by_keyset.len();
    let mut full_multiplicity = 0;
    let mut partial_multiplicity = 0;
    if m > 2 * moves + 1 {
        for occupancy in [m, m - 1] {
            for home in 0..2 {
                let homogeneous: BTreeSet<_> =
                    (0..occupancy).map(|q| (2 * q + home) as i16).collect();
                let group = &by_keyset[&homogeneous];
                // OR(G excluding x) for each x means at least two active
                // layouts. Extreme insertions prove the full-state bound;
                // extreme deletions prove the (m-1)-state bound. Both require
                // rank membership coupling and m > 2*d+1.
                for omitted in 0..group.len() {
                    let clause: Vec<_> = group
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &lit)| (i != omitted).then_some(lit))
                        .collect();
                    instance.formula.add_clause(&clause);
                    if occupancy == m {
                        full_multiplicity += 1;
                    } else {
                        partial_multiplicity += 1;
                    }
                }
            }
        }
    }
    instance.stats["base_clauses"] = json!(base_clauses);
    instance.stats["coverage_cut_clauses"] = json!(coverage);
    instance.stats["full_homogeneous_multiplicity_cut_clauses"] = json!(full_multiplicity);
    instance.stats["partial_homogeneous_multiplicity_cut_clauses"] = json!(partial_multiplicity);
    instance.stats["homogeneous_multiplicity_cut_clauses"] =
        json!(full_multiplicity + partial_multiplicity);
    instance.stats["homogeneous_multiplicity_condition"] = json!(m > 2 * moves + 1);
    instance.stats["clauses"] = json!(instance.formula.iter().count());
    instance.stats["encoding"] = json!(
        "rank substitution plus derived coverage and full/partial homogeneous multiplicity clauses"
    );
    instance.stats["encoding_variant"] = json!("rank_coverage_full_partial_multiplicity_v1");
    instance
}

fn binomial(n: usize, k: usize) -> usize {
    (0..k).fold(1, |acc, i| acc * (n - i) / (i + 1))
}

// The selected normalized shapes are expanded to every concrete [m] embedding.
// The existing checker then evaluates actual exact-key positions, independently
// of the CNF and successor generator. Per-shape binomial counts check that no
// order-preserving embedding was omitted by the concrete enumeration.
fn verify_rank(m: usize, moves: usize, selected: &[State]) -> Result<Value> {
    ensure!(
        (2..=4).contains(&m) && moves <= 1,
        "outside bounded rank model"
    );
    let mut shapes = BTreeSet::new();
    let mut projections = BTreeSet::new();
    for s in selected {
        ensure!(s.len() == m, "wrong normalized slot count");
        ensure!(
            s.iter()
                .all(|&k| k == EMPTY || (0..2 * m as i16).contains(&k)),
            "invalid normalized exact key"
        );
        ensure!(
            keyset(s).len() == s.iter().filter(|&&k| k != EMPTY).count(),
            "duplicate normalized exact key"
        );
        ensure!(
            rank_normalize(s) == *s,
            "certificate state is not rank normalized"
        );
        ensure!(shapes.insert(s.clone()), "duplicate normalized state");
        ensure!(
            projections.insert(visible(s)),
            "ambiguous normalized decoder"
        );
    }
    let lifted: Vec<_> = states(m, m)
        .into_iter()
        .filter(|s| shapes.contains(&rank_normalize(s)))
        .collect();
    let mut embedding_counts = BTreeMap::<State, usize>::new();
    for s in &lifted {
        *embedding_counts.entry(rank_normalize(s)).or_default() += 1;
    }
    for s in &shapes {
        let ranks = s
            .iter()
            .filter(|&&k| k != EMPTY)
            .map(|&k| k / 2)
            .collect::<BTreeSet<_>>()
            .len();
        ensure!(
            embedding_counts.get(s).copied().unwrap_or(0) == binomial(m, ranks),
            "incomplete concrete embeddings"
        );
    }
    let concrete_verification = verify(m, m, moves, &lifted)?;
    Ok(json!({"verified":true,"rank_equivariant":true,
        "normalized_states":selected.len(),"lifted_states":lifted.len(),
        "normalized_decoder_invariant":true,"all_order_preserving_embeddings_verified":true,
        "finite_alphabet_bound":m,"concrete_verification":concrete_verification,
        "method":"normalized decoder plus complete finite lift and independent keyset/position closure"}))
}

fn certificate_scope(input: &Value) -> Result<bool> {
    match input["model"].get("representation") {
        None => Ok(false), // Historical finite certificates predate this field.
        Some(Value::String(kind)) if kind == "finite_alphabet" => Ok(false),
        Some(Value::String(kind)) if kind == "uniform_rank_equivariant" => Ok(true),
        Some(other) => bail!("unknown representation scope: {other}"),
    }
}

fn encoding_variant(rank: bool, cuts: bool) -> &'static str {
    if cuts {
        "rank_coverage_full_partial_multiplicity_v1"
    } else if rank {
        "rank_substitution_v1"
    } else {
        "finite_concrete_v1"
    }
}

fn certificate_cuts(input: &Value, rank: bool) -> Result<bool> {
    match input["model"].get("encoding_variant") {
        None => Ok(false), // Historical certificates use their original formula.
        Some(Value::String(kind)) if *kind == encoding_variant(rank, false) => Ok(false),
        Some(Value::String(kind)) if rank && *kind == encoding_variant(true, true) => Ok(true),
        Some(other) => bail!("unknown or mismatched encoding variant: {other}"),
    }
}

fn positive_class(rank: bool, cuts: bool) -> &'static str {
    if cuts {
        "rank_cuts_feasible_witness_verified"
    } else if rank {
        "rank_equivariant_feasible_witness_verified"
    } else {
        "finite_feasible_witness_verified"
    }
}

fn negative_class(rank: bool, cuts: bool) -> &'static str {
    if cuts {
        "rank_cuts_unsat_with_checked_proof"
    } else if rank {
        "rank_equivariant_unsat_with_checked_proof"
    } else {
        "finite_unsat_with_checked_proof"
    }
}

#[derive(Default)]
struct Contradiction {
    empty: bool,
    steps: u64,
    proof_phase: Rc<Cell<bool>>,
}
impl ProofProcessor for Contradiction {
    fn process_step(&mut self, step: &CheckedProofStep<'_>, _: CheckerData<'_, '_>) -> Result<()> {
        self.steps += 1;
        match step {
            // Native Varisat proofs can add *input axioms*. Once the expected
            // CNF has been loaded, permit only already-known duplicates or
            // verified inference steps, never new input clauses.
            CheckedProofStep::AddClause { .. } if self.proof_phase.get() => {
                bail!("proof attempted to add an input axiom outside the expected CNF");
            }
            CheckedProofStep::Assumptions { assumptions } if !assumptions.is_empty() => {
                bail!("proof used assumptions not present in the expected CNF");
            }
            CheckedProofStep::AtClause { clause: [], .. } => self.empty = true,
            CheckedProofStep::FailedAssumptions {
                failed_core: [], ..
            } => self.empty = true,
            _ => {}
        }
        Ok(())
    }
}

fn check_proof(formula: &CnfFormula, path: &Path) -> Result<Value> {
    let mut contradiction = Contradiction::default();
    let proof_phase = contradiction.proof_phase.clone();
    {
        let mut checker = Checker::new();
        checker.add_processor(&mut contradiction);
        checker.add_formula(formula)?;
        proof_phase.set(true);
        checker.check_proof(File::open(path)?)?;
    }
    ensure!(
        contradiction.empty,
        "valid proof prefix without checked contradiction"
    );
    Ok(json!({"verified":true,"checker":"varisat-checker 0.2.2",
        "checked_steps":contradiction.steps,"checked_empty_clause":true,
        "input_axioms_frozen_before_proof":true,"additional_assumptions_allowed":false}))
}

fn write_json(path: &Path, value: &Value) -> Result<()> {
    let mut f = File::create(path)?;
    serde_json::to_writer_pretty(&mut f, value)?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    Ok(())
}

fn write_cnf(path: &Path, formula: &CnfFormula) -> Result<()> {
    let mut f = BufWriter::new(File::create(path)?);
    writeln!(
        f,
        "p cnf {} {}",
        formula.var_count(),
        formula.iter().count()
    )?;
    for clause in formula.iter() {
        for lit in clause {
            write!(f, "{} ", lit.to_dimacs())?;
        }
        writeln!(f, "0")?;
    }
    f.flush()?;
    f.get_ref().sync_all()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).is_some_and(|s| s == "check") {
        let input: Value = serde_json::from_slice(&fs::read(&args[2])?)?;
        let m = input["model"]["slots"].as_u64().unwrap() as usize;
        let u = input["model"]["residues"].as_u64().unwrap() as usize;
        let d = input["model"]["moves"].as_u64().unwrap() as usize;
        ensure!(
            (2..=4).contains(&m) && (1..=4).contains(&u) && d <= 1,
            "outside bounded model"
        );
        let rank = certificate_scope(&input)?;
        let cuts = certificate_cuts(&input, rank)?;
        ensure!(!rank || u == m, "rank model requires u=m");
        if input["classification"] == positive_class(rank, cuts) {
            let selected: Vec<State> = serde_json::from_value(input["selected_states"].clone())?;
            let verification = if rank {
                verify_rank(m, d, &selected)?
            } else {
                verify(m, u, d, &selected)?
            };
            println!("{verification}");
        } else if input["classification"] == negative_class(rank, cuts) {
            let canonical = input["counts"]["canonical_singletons"].as_bool().unwrap();
            let instance = if cuts {
                rank_cuts_encode(m, d, canonical)
            } else if rank {
                rank_encode(m, d, canonical)
            } else {
                encode(m, u, d, canonical)
            };
            let p = Path::new(&args[2]).with_extension("proof");
            println!("{}", check_proof(&instance.formula, &p)?);
        } else {
            bail!("result does not contain a completed finite certificate");
        }
        return Ok(());
    }
    ensure!(
        args.len() == 6 || args.len() == 7,
        "usage: origin solve|witness|cnf|rank-solve|rank-witness|rank-cnf|rank-cuts-solve|rank-cuts-witness|rank-cuts-cnf m u moves output [canonical] | origin check result.json"
    );
    ensure!(
        matches!(
            args[1].as_str(),
            "solve"
                | "witness"
                | "cnf"
                | "rank-solve"
                | "rank-witness"
                | "rank-cnf"
                | "rank-cuts-solve"
                | "rank-cuts-witness"
                | "rank-cuts-cnf"
        ),
        "expected solve, witness, cnf or rank-prefixed version"
    );
    ensure!(args.len() == 6 || args[6] == "canonical", "unknown option");
    let rank = args[1].starts_with("rank-");
    let cuts = args[1].starts_with("rank-cuts-");
    let action = args[1]
        .strip_prefix("rank-cuts-")
        .or_else(|| args[1].strip_prefix("rank-"))
        .unwrap_or(&args[1]);
    let proof_enabled = action == "solve";
    let m: usize = args[2].parse()?;
    let u: usize = args[3].parse()?;
    let d: usize = args[4].parse()?;
    ensure!(
        (2..=4).contains(&m) && (1..=4).contains(&u) && d <= 1,
        "outside preregistered finite scope"
    );
    ensure!(!rank || u == m, "rank model requires u=m");
    let canonical = args.get(6).is_some_and(|s| s == "canonical");
    let output = Path::new(&args[5]);
    let proof_path = output.with_extension("proof");
    let instance = if cuts {
        rank_cuts_encode(m, d, canonical)
    } else if rank {
        rank_encode(m, d, canonical)
    } else {
        encode(m, u, d, canonical)
    };
    if action == "cnf" {
        write_cnf(output, &instance.formula)?;
        println!("{}", instance.stats);
        return Ok(());
    }
    let model = json!({"slots":m,"residues":u,"moves":d,"explicit_origin_bits":0,
        "key_encoding":"2*residue+home; empty=-1","opaque_payload_identity_preserved":true,
        "representation":if rank { "uniform_rank_equivariant" } else { "finite_alphabet" },
        "encoding_variant":encoding_variant(rank, cuts)});
    write_json(
        output,
        &json!({"model":model,"counts":instance.stats,
        "classification":"search_started_no_verdict","solver":"varisat 0.2.2",
        "mode":args[1],"negative_proof_enabled":proof_enabled}),
    )?;
    eprintln!("encoded {}", instance.stats);
    let mut solver = Solver::new();
    if proof_enabled {
        solver.write_proof(
            BufWriter::new(File::create(&proof_path)?),
            ProofFormat::Varisat,
        );
    }
    solver.add_formula(&instance.formula);
    let sat = solver.solve()?;
    if proof_enabled {
        solver.close_proof()?;
    }
    let mut report = json!({"model":model,"counts":instance.stats,"solver":"varisat 0.2.2",
        "mode":args[1],"negative_proof_enabled":proof_enabled,
        "scope":if rank { "uniform rank-equivariant inductive representation families only; no unrestricted impossibility, efficiency or novelty claim" } else { "finite existence only; no general dictionary, efficiency or novelty claim" }});
    if sat {
        let chosen: BTreeSet<_> = solver
            .model()
            .unwrap()
            .iter()
            .filter(|lit| lit.is_positive())
            .map(|lit| lit.var().index())
            .collect();
        let selected: Vec<_> = instance
            .states
            .into_iter()
            .enumerate()
            .filter(|(i, _)| chosen.contains(i))
            .map(|(_, s)| s)
            .collect();
        report["verification"] = if rank {
            verify_rank(m, d, &selected)?
        } else {
            verify(m, u, d, &selected)?
        };
        report["selected_states"] = json!(selected);
        report["classification"] = json!(positive_class(rank, cuts));
        // The compact satisfying assignment is the complete necessary certificate.
        if proof_enabled {
            fs::remove_file(&proof_path)?;
        }
    } else if proof_enabled {
        report["verification"] = check_proof(&instance.formula, &proof_path)?;
        report["classification"] = json!(negative_class(rank, cuts));
        report["proof_file"] = json!(proof_path.file_name().unwrap().to_str().unwrap());
    } else {
        report["classification"] = json!("solver_reported_unsat_without_certificate_no_verdict");
        report["accepted_mathematical_verdict"] = json!(false);
    }
    write_json(output, &report)?;
    report.as_object_mut().unwrap().remove("selected_states");
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rank_normalization_preserves_home_positions_and_order_only() {
        assert_eq!(rank_normalize(&[14, EMPTY, 7, 6]), vec![2, EMPTY, 1, 0]);
        assert_eq!(rank_normalize(&[26, EMPTY, 3, 2]), vec![2, EMPTY, 1, 0]);
        assert_eq!(rank_normalize(&[EMPTY; 4]), vec![EMPTY; 4]);
        assert!(
            verify_rank(4, 1, &[vec![2, EMPTY, EMPTY, EMPTY]])
                .unwrap_err()
                .to_string()
                .contains("not rank normalized")
        );
        assert!(
            verify_rank(
                4,
                1,
                &[vec![0, EMPTY, EMPTY, EMPTY], vec![1, EMPTY, EMPTY, EMPTY]]
            )
            .unwrap_err()
            .to_string()
            .contains("ambiguous normalized decoder")
        );
    }

    #[test]
    fn certificate_scopes_are_explicit_and_disjoint() {
        assert!(!certificate_scope(&json!({"model":{}})).unwrap());
        assert!(
            certificate_scope(&json!({"model":{"representation":"uniform_rank_equivariant"}}))
                .unwrap()
        );
        assert!(certificate_scope(&json!({"model":{"representation":true}})).is_err());
        assert!(certificate_scope(&json!({"model":{"representation":"unknown"}})).is_err());
        assert_ne!(positive_class(false, false), positive_class(true, false));
        assert_ne!(positive_class(true, false), positive_class(true, true));
        assert_ne!(negative_class(false, false), negative_class(true, false));
        assert_ne!(negative_class(true, false), negative_class(true, true));
    }

    #[test]
    fn cut_variant_dispatch_requires_rank_scope() {
        assert!(!certificate_cuts(&json!({"model":{}}), true).unwrap());
        assert!(
            certificate_cuts(
                &json!({"model":{"encoding_variant":"rank_coverage_full_partial_multiplicity_v1"}}),
                true
            )
            .unwrap()
        );
        assert!(
            certificate_cuts(
                &json!({"model":{"encoding_variant":"rank_coverage_full_partial_multiplicity_v1"}}),
                false
            )
            .is_err()
        );
        assert!(certificate_cuts(&json!({"model":{"encoding_variant":true}}), true).is_err());
        assert!(certificate_cuts(&json!({"model":{"encoding_variant":"unknown"}}), true).is_err());
    }

    #[test]
    fn proof_must_be_bound_to_expected_input_and_contradiction() {
        fn produce(clauses: &[&[Lit]]) -> Vec<u8> {
            let mut bytes = Vec::new();
            {
                let mut solver = Solver::new();
                solver.write_proof(&mut bytes, ProofFormat::Varisat);
                for clause in clauses {
                    solver.add_clause(clause);
                }
                let _ = solver.solve().unwrap();
                solver.close_proof().unwrap();
            }
            bytes
        }
        let x = Lit::from_dimacs(1);
        let sat = produce(&[&[x]]);
        let unsat = produce(&[&[x], &[!x]]);
        let mut expected_sat = CnfFormula::new();
        expected_sat.add_clause(&[x]);
        let mut expected_unsat = CnfFormula::new();
        expected_unsat.add_clause(&[x]);
        expected_unsat.add_clause(&[!x]);
        let path =
            std::env::temp_dir().join(format!("nazo-round2-proof-{}.proof", std::process::id()));
        fs::write(&path, &sat).unwrap();
        assert!(
            check_proof(&expected_sat, &path).is_err(),
            "SAT transcript is not an UNSAT certificate"
        );
        fs::write(&path, &unsat).unwrap();
        assert!(
            check_proof(&expected_sat, &path).is_err(),
            "foreign input axiom must be rejected"
        );
        assert!(
            check_proof(&expected_unsat, &path).is_ok(),
            "actual contradiction must pass"
        );
        fs::write(&path, &unsat[..unsat.len() / 2]).unwrap();
        assert!(
            check_proof(&expected_unsat, &path).is_err(),
            "truncated proof must fail"
        );
        // Here contradiction is not already present by unit propagation while
        // preloading the input; the proof must actually derive it.
        let y = Lit::from_dimacs(2);
        let nonunit_clauses: [&[Lit]; 4] = [&[x, y], &[x, !y], &[!x, y], &[!x, !y]];
        let nonunit_proof = produce(&nonunit_clauses);
        let mut nonunit_formula = CnfFormula::new();
        for clause in nonunit_clauses {
            nonunit_formula.add_clause(clause);
        }
        fs::write(&path, nonunit_proof).unwrap();
        assert!(
            check_proof(&nonunit_formula, &path).is_ok(),
            "derived nonunit contradiction must pass"
        );
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn counts_match_independent_combinatorics() {
        for (m, u, total, vis, rows) in [
            (2, 3, 43, 16, 138),
            (4, 2, 209, 63, 836),
            (4, 3, 1045, 217, 5550),
            (4, 4, 3393, 557, 20424),
        ] {
            let model = encode(m, u, 1, false);
            assert_eq!(model.states.len(), total);
            assert_eq!(model.stats["visible_patterns"], json!(vis));
            assert_eq!(model.stats["closure_clauses"], json!(rows));
        }
    }
    #[test]
    fn action_generator_matches_independent_position_definition() {
        let all = states(4, 3);
        let mut groups = BTreeMap::<BTreeSet<i16>, Vec<State>>::new();
        for s in &all {
            groups.entry(keyset(s)).or_default().push(s.clone());
        }
        for d in 0..=1 {
            for s in &all {
                for (insert, k) in requests(s, 3) {
                    let before = keyset(s);
                    let mut wanted = before.clone();
                    if insert {
                        wanted.insert(k);
                    } else {
                        wanted.remove(&k);
                    }
                    let exact: BTreeSet<_> = groups[&wanted]
                        .iter()
                        .filter(|after| {
                            before
                                .intersection(&wanted)
                                .filter(|&&survivor| {
                                    s.iter().position(|&x| x == survivor)
                                        != after.iter().position(|&x| x == survivor)
                                })
                                .count()
                                <= d
                        })
                        .cloned()
                        .collect();
                    assert_eq!(successors(s, insert, k, d), exact);
                }
            }
        }
    }
    #[test]
    fn rejected_ambiguous_and_nonclosed_witnesses() {
        assert!(verify(2, 1, 1, &[vec![-1, -1], vec![0, -1], vec![1, -1]]).is_err());
        assert!(verify(2, 1, 1, &[vec![-1, -1]]).is_err());
    }
    #[test]
    fn dedicated_key_slots_are_valid() {
        let selected: Vec<_> = (0..16)
            .map(|mask| {
                (0..4)
                    .map(|k| if mask & (1 << k) != 0 { k } else { -1 })
                    .collect()
            })
            .collect();
        assert!(verify(4, 2, 0, &selected).is_ok());
    }
}
