#[cfg(test)]
#[test]
fn f4_ready_short_across_two_transactions() {
    let dir = std::path::PathBuf::from(std::env::var("VEC_DB").unwrap());
    let arm = std::path::PathBuf::from(std::env::var("VEC_ARM").unwrap());
    let success = std::env::var("VEC_MODE").unwrap()=="short";
    let frames: Vec<_> = [b"one".as_slice(), b"two"].into_iter().map(|op|{
        let mut bytes = frame_header(op).to_vec();
        bytes.extend_from_slice(op);
        bytes
    }).collect();
    let mut db = Journal::open(&dir, |_| Ok(())).unwrap();
    std::fs::write(&arm, []).unwrap();
    let ret=db.append_ready(&frames);
    assert_eq!(ret.is_ok(),success);
    if !success {
        assert_eq!(ret.unwrap_err().raw_os_error(),Some(5));
        assert_eq!(std::fs::metadata(dir.join("state.wal")).unwrap().len(),8+23+7);
        assert!(db.append_ready(&frames).is_err());
    }
    drop(db);
    std::fs::remove_file(arm).unwrap();
    let mut observed=Vec::new();
    let _db=Journal::open(&dir,|bytes|{observed.push(bytes.to_vec());Ok(())}).unwrap();
    let expect: Vec<_>=if success {vec![b"one".to_vec(),b"two".to_vec()]} else {vec![b"one".to_vec()]};
    assert_eq!(observed,expect);
    assert_eq!(std::fs::metadata(dir.join("state.wal")).unwrap().len(),8+23*(if success {2} else {1}));
}
