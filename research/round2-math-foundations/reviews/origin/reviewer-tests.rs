
#[cfg(test)]
mod independent_review_tests {
    use super::*;
    // Faithful copy of the original checker wrapper before the phase guard.
    #[derive(Default)]
    struct LegacyContradiction { empty: bool }
    impl ProofProcessor for LegacyContradiction {
        fn process_step(&mut self, step: &CheckedProofStep<'_>, _: CheckerData<'_, '_>) -> Result<()> {
            match step {
                CheckedProofStep::AtClause { clause, .. } | CheckedProofStep::AddClause { clause, .. }
                    if clause.is_empty() => self.empty = true,
                CheckedProofStep::FailedAssumptions { failed_core, .. }
                    if failed_core.is_empty() => self.empty = true,
                _ => {}
            }
            Ok(())
        }
    }
    fn legacy_check(formula: &CnfFormula, path: &Path) -> Result<()> {
        let mut contradiction=LegacyContradiction::default();
        {
            let mut checker=Checker::new();
            checker.add_processor(&mut contradiction);
            checker.add_formula(formula)?;
            checker.check_proof(File::open(path)?)?;
        }
        ensure!(contradiction.empty,"valid prefix without contradiction");
        Ok(())
    }
    #[test]
    fn reviewer_reproduces_forgery_and_checks_guard() {
        let instance=encode(4,2,0,false); // Known SAT by dedicated key positions.
        for name in ["new_empty_axiom", "conflicting_new_unit_axioms"] {
            let p=Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{name}.proof"));
            let legacy=legacy_check(&instance.formula,&p);
            let guarded=check_proof(&instance.formula,&p);
            println!("{name}: legacy={legacy:?}, guarded={guarded:?}");
            assert!(legacy.is_ok(),"the original wrapper demonstrably accepted the forgery");
            assert!(guarded.is_err(),"the guarded wrapper must reject the forgery");
        }
        for name in ["ended_empty_prefix", "truncated_new_empty_axiom"] {
            let p=Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("{name}.proof"));
            assert!(legacy_check(&instance.formula,&p).is_err());
            assert!(check_proof(&instance.formula,&p).is_err());
        }
    }
    #[test]
    fn reviewer_nontrivial_unsat_trace_is_accepted() {
        let x=Lit::from_dimacs(1);
        let y=Lit::from_dimacs(2);
        let mut f=CnfFormula::new();
        for c in [[x,y],[x,!y],[!x,y],[!x,!y]] { f.add_clause(&c); }
        let mut bytes=Vec::new();
        {
            let mut solver=Solver::new();
            solver.write_proof(&mut bytes,ProofFormat::Varisat);
            solver.add_formula(&f);
            assert!(!solver.solve().unwrap());
            solver.close_proof().unwrap();
        }
        let p=Path::new(env!("CARGO_MANIFEST_DIR")).join("nontrivial_valid.proof");
        fs::write(&p,&bytes).unwrap();
        println!("legitimate nontrivial trace: {} bytes, {}",bytes.len(),check_proof(&f,&p).unwrap());
    }
    #[test]
    fn reviewer_full_target_action_equivalence() {
        let all=states(4,4);
        let mut grouped=BTreeMap::<BTreeSet<i16>,Vec<State>>::new();
        for s in &all { grouped.entry(keyset(s)).or_default().push(s.clone()); }
        let mut checked=0u64;
        for d in 0..=1 {
            for s in &all {
                let before=keyset(s);
                // Independent legal operations, without calling requests().
                for k in 0i16..8 {
                    let deleting=before.contains(&k);
                    if !deleting && before.len()==4 { continue; }
                    let mut wanted=before.clone();
                    if deleting { wanted.remove(&k); } else { wanted.insert(k); }
                    let independent:BTreeSet<_>=grouped[&wanted].iter().filter(|after| {
                        before.intersection(&wanted).filter(|&&survivor| {
                            s.iter().position(|&x|x==survivor)!=after.iter().position(|&x|x==survivor)
                        }).count()<=d
                    }).cloned().collect();
                    assert_eq!(successors(s,!deleting,k,d),independent);
                    checked+=1;
                }
            }
        }
        assert_eq!(checked,40848);
        println!("exhaustively checked {checked} target-instance action neighborhoods");
    }
}
