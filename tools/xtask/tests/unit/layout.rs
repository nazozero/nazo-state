use super::*;

#[test]
fn counters_use_max_per_function_and_sum_duplicate_symbols() {
    let record = "file;symbol\n# Func Hash:\n21\n# Num Counters:\n2\n# Counter Values:\n5\n3\n";
    let mut hits = Counts::new();
    counts(&record.repeat(2), &mut hits).unwrap();
    assert_eq!(hits["symbol"], 10);
    counts(
        &format!(
            "{record}{}",
            record.replace("symbol", "cold").replace("5\n3", "0\n0")
        ),
        &mut hits,
    )
    .unwrap();
    assert!(!hits.contains_key("cold"));
    for invalid in ["", "# Counter Values:", record.trim_end_matches("3\n")] {
        assert!(counts(invalid, &mut Counts::new()).is_err());
    }
}

#[test]
fn only_incremental_point_hits_rank_ahead_of_startup_and_aliases_are_unique() {
    let mut profiles: Vec<Counts> = ZONES
        .iter()
        .map(|&name| Counts::from([(name.to_owned(), 1)]))
        .collect();
    profiles[0].insert("startup".into(), 1);
    profiles[0].insert("point".into(), 2);
    profiles[1].insert("point".into(), 1);
    profiles[2].insert("alias".into(), 2);
    let mut symbols: Symbols = ZONES
        .iter()
        .enumerate()
        .map(|(i, &name)| (name.into(), i as u64))
        .collect();
    symbols.insert("alias.llvm.123".into(), symbols["startup"]);
    let sequence = rank(&symbols, &profiles).unwrap();
    assert_eq!(sequence, ZONES);
    verify(&sequence, &symbols).unwrap();
    profiles[3].clear();
    assert!(rank(&symbols, &profiles).is_err());
}

#[test]
fn linker_verification_failure_uses_compiled_binary() {
    let p1 = PathBuf::from("p1");
    let order = ["a".into(), "b".into()];
    for symbols in [
        Symbols::from([("a".into(), 2), ("b".into(), 1)]),
        Symbols::from([("a".into(), 1), ("b".into(), 1)]),
        Symbols::from([("a".into(), 1)]),
    ] {
        let result = verify(&order, &symbols).map(|_| PathBuf::from("p2"));
        assert_eq!(select(p1.clone(), result).unwrap(), p1);
    }
}

#[test]
fn training_start_failure_is_not_a_linker_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let failure = training::run(
        &dir.path().join("missing-server"),
        dir.path(),
        "point",
        None,
    )
    .unwrap_err();
    assert!(select("p1".into(), Err(failure)).is_err());
}
