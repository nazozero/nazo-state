use super::*;

#[test]
fn executable_pages_are_relative_to_load_base() {
    let root = tempfile::tempdir().unwrap();
    let proc = root.path();
    fs::write(
        proc.join("maps"),
        "1000-2000 r--p 00000000 01:02 1 /server app\n\
         3000-5000 r-xp 00001000 01:02 1 /server app\n\
         5000-6000 r-xp 00000000 01:02 2 /other\n",
    )
    .unwrap();
    let entries = [0_u64, 0, 0, 1 << 63, 0, 1 << 63];
    let bytes: Vec<_> = entries.into_iter().flat_map(u64::to_ne_bytes).collect();
    fs::write(proc.join("pagemap"), bytes).unwrap();
    assert_eq!(
        resident_pages(proc, Path::new("/server app")).unwrap(),
        HashSet::from([2])
    );
    assert!(resident_pages(proc, Path::new("/unknown")).is_err());
    fs::write(proc.join("pagemap"), [0; 31]).unwrap();
    assert!(resident_pages(proc, Path::new("/server app")).is_err());
}

#[test]
fn only_consistent_neighbours_are_promoted_even_when_addresses_change() {
    let original = Symbols::from([
        ("hot".into(), PAGE),
        ("_Rhelper".into(), 2 * PAGE),
        ("_Rnear".into(), 3 * PAGE),
        ("_Ralias".into(), PAGE),
        ("foreign".into(), 2 * PAGE + 1),
    ]);
    let mut hits = HashSet::new();
    update(&mut hits, &original, &HashSet::from([1, 2, 3]), 0);
    let mut moved = original.clone();
    moved.insert("_Rhelper".into(), 5 * PAGE);
    for trial in 1..TRIALS {
        update(&mut hits, &moved, &HashSet::from([1, 2, 5]), trial);
    }
    let order = promoted(&original, &["hot".into()], &[hits]);
    assert_eq!(order, ["hot", "_Rhelper"]);
}
