#![cfg(all(feature = "persistence", target_os = "linux"))]

use nazo_state::DurableStore;
use std::io::Write;
use std::path::PathBuf;

/// The companion runner injects one real parent-directory fsync failure and
/// verifies that retry synchronizes that same parent before any successful ACK.
#[test]
#[ignore = "entrypoint for tools/acceptance/check_directory_sync.py"]
fn retry_open_after_parent_sync_failure() {
    let path = PathBuf::from(std::env::var_os("NAZO_DIRECTORY_RETRY_PATH").unwrap());
    let error = DurableStore::<u64, u64>::open(&path).err().unwrap();
    assert_eq!(error.raw_os_error(), Some(5), "expected injected EIO");
    assert!(path.parent().unwrap().exists(), "mkdir must precede EIO");
    {
        let store = DurableStore::<u64, u64>::open(&path).unwrap();
        store.insert(1, 7).unwrap();
        let mut log = std::fs::OpenOptions::new()
            .append(true)
            .open(std::env::var_os("NAZO_DIRECTORY_SYNC_LOG").unwrap())
            .unwrap();
        writeln!(log, "ack").unwrap();
    }
    let store = DurableStore::<u64, u64>::open(&path).unwrap();
    assert_eq!(store.read(&1, |value| value.copied()).unwrap(), Some(7));
}
