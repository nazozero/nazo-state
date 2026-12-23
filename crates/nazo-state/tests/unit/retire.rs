use super::*;
use std::{fs, io, os::fd::AsRawFd};

#[test]
fn only_unlinked_large_files_are_advised_and_failure_still_closes() -> io::Result<()> {
    let path = std::env::temp_dir().join(format!("nazo-retire-{}", std::process::id()));
    let file = File::create_new(&path)?;
    file.set_len(LARGE_FILE)?;
    retire_file(file.try_clone()?, |_, _, _| panic!("still linked"));
    fs::remove_file(&path)?;
    file.set_len(LARGE_FILE - 1)?;
    retire_file(file.try_clone()?, |_, _, _| panic!("small file"));
    file.set_len(LARGE_FILE + 1)?;
    let fd = format!("/proc/self/fd/{}", file.as_raw_fd());
    let deleted = fs::read_link(&fd)?;
    let mut calls = 0;
    retire_file(file, |_, offset, len| {
        assert_eq!(offset, calls * RETIRE_CHUNK as u64);
        assert_eq!(len, RETIRE_CHUNK as u64);
        calls += 1;
        calls < 2
    });
    assert_eq!(calls, 2);
    assert_ne!(fs::read_link(fd).ok(), Some(deleted));
    Ok(())
}
