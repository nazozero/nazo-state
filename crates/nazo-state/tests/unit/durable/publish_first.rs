use super::*;
#[test]
fn rejects_an_existing_extent_generation_before_recovery() {
    let dir = std::env::temp_dir().join(format!("nazo-early-extent-{}", std::process::id()));
    let extent = PersistentStore::<true>::open_parallel_with_shards(&dir, 4).unwrap();
    extent.put(b"key", b"kept", None).unwrap();
    drop(extent);
    let before = std::fs::read(dir.join("state.wal")).unwrap();
    assert!(
        matches!(PublishFirstStore::<false>::open(&dir),Err(e) if e.kind()==io::ErrorKind::Unsupported)
    );
    assert_eq!(std::fs::read(dir.join("state.wal")).unwrap(), before);
    let db = PersistentStore::<true>::open_with_shards(&dir, 4).unwrap();
    db.read(b"key", |v| assert_eq!(v, Some(b"kept".as_slice())))
        .unwrap();
    drop(db);
    std::fs::remove_dir_all(dir).unwrap();
}
