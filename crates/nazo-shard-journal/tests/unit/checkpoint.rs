use super::*;

#[test]
fn archive_lock_ends_with_checkpoint_ownership() {
    let path = std::env::temp_dir().join(format!("nazo-archive-lock-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let open = || Archive::open(path.clone(), 2, true);
    let owner = open().unwrap();
    // dup and fork can both retain the same open file description.
    let duplicate = owner.directory.0.try_clone().unwrap();
    assert_eq!(open().err().unwrap().kind(), io::ErrorKind::WouldBlock);
    drop(owner);
    let next = open().unwrap();
    drop(duplicate);
    assert_eq!(open().err().unwrap().kind(), io::ErrorKind::WouldBlock);
    drop(next);
    fs::remove_dir_all(path).unwrap();
}
