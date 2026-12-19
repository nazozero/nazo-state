use super::*;

#[cfg(test)]
#[test]
fn partial_ordered_write_fences_on_ticket_exhaustion() {
    let dir = std::env::temp_dir().join(format!(
        "nazo-prefix-ordered-overflow-{}",
        std::process::id()
    ));
    let (path, lock) = crate::journal::lock_directory(&dir).unwrap();
    let prefix = Prefix::open_locked(path, lock, |_, _, _| Ok(())).unwrap();
    prefix.s.lock().issued = u64::MAX - 2;
    let committer = crate::route::Committer::<false>::Parallel(Box::new(prefix));
    assert!(
        committer
            .append_ordered(vec![vec![0; HEAD + 1]; 2])
            .is_err()
    );
    assert!(committer.is_failed());
    drop(committer);
    std::fs::remove_dir_all(dir).unwrap();
}
