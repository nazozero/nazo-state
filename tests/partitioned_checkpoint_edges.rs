#![cfg(feature = "worker-wal")]

//! Cold-path protocol witnesses for control/lane initialization and checkpoint
//! failure. These use public APIs and real file operations, not simulated ACKs.

use nazo_state::DurableStore;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
type Store = DurableStore<u64, Vec<u8>>;

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self(root.join(format!(
            "nazo-parallel-checkpoint-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open(path: &Path) -> Store {
    Store::open_partitioned_with_shards(path, 16).unwrap()
}

fn value(version: u8) -> Vec<u8> {
    vec![version; 4096]
}

fn stage_history(store: &Store) {
    store.insert(1, value(10)).unwrap();
    store.insert(2, value(20)).unwrap();
    store.checkpoint().unwrap();
    store.insert(1, value(11)).unwrap();
    store.remove(2).unwrap();
    store.insert(3, value(30)).unwrap();
}

fn verify_history(store: &Store) {
    assert_eq!(store.read(&1, |v| v.cloned()).unwrap(), Some(value(11)));
    assert_eq!(store.read(&2, |v| v.cloned()).unwrap(), None);
    assert_eq!(store.read(&3, |v| v.cloned()).unwrap(), Some(value(30)));
    assert_eq!(store.resident_len().unwrap(), 2);
}

#[test]
fn lost_control_file_must_not_reinitialize_a_checkpointed_database() {
    let directory = Directory::new();
    let store = open(&directory.0);
    store.insert(1, value(7)).unwrap();
    store.checkpoint().unwrap();
    drop(store);
    let control = directory.0.join("state.wal");
    fs::remove_file(&control).unwrap();
    assert!(Store::open_partitioned_with_shards(&directory.0, 16).is_err());
    assert!(!control.exists(), "missing authority must not be recreated");
}

#[test]
fn lost_control_payload_must_not_reinitialize_a_checkpointed_database() {
    let directory = Directory::new();
    let store = open(&directory.0);
    store.insert(1, value(7)).unwrap();
    store.checkpoint().unwrap();
    drop(store);
    let control = directory.0.join("state.wal");
    // Deliberate corruption, not a legal completed-sync crash outcome. Both
    // cleaned lanes still need to prove that an acknowledged history existed.
    OpenOptions::new()
        .write(true)
        .open(&control)
        .unwrap()
        .set_len(8)
        .unwrap();
    assert!(Store::open_partitioned_with_shards(&directory.0, 16).is_err());
    assert_eq!(fs::metadata(control).unwrap().len(), 8);
}

#[test]
fn older_valid_control_is_rejected_after_newer_lane_cleanup() {
    let directory = Directory::new();
    let store = open(&directory.0);
    store.insert(1, value(1)).unwrap();
    store.checkpoint().unwrap();
    let control = directory.0.join("state.wal");
    let previous = fs::read(&control).unwrap();
    store.insert(1, value(2)).unwrap();
    store.checkpoint().unwrap();
    drop(store);
    fs::write(&control, &previous).unwrap();
    assert!(Store::open_partitioned_with_shards(&directory.0, 16).is_err());
    assert_eq!(fs::read(control).unwrap(), previous);
}

#[test]
fn failed_initial_control_publish_reuses_only_unacknowledged_lane_headers() {
    let directory = Directory::new();
    let obstacle = directory.0.join("checkpoint.tmp");
    fs::create_dir_all(&obstacle).unwrap();
    assert!(Store::open_partitioned_with_shards(&directory.0, 16).is_err());
    let old_headers: Vec<_> = (0..4)
        .map(|lane| fs::read(directory.0.join(format!("lane-{lane}/state.wal"))).unwrap())
        .collect();
    fs::remove_dir(&obstacle).unwrap();
    let store = open(&directory.0);
    for (lane, old) in old_headers.into_iter().enumerate() {
        assert_eq!(
            fs::read(directory.0.join(format!("lane-{lane}/state.wal"))).unwrap(),
            old
        );
    }
    store.insert(9, value(9)).unwrap();
    drop(store);
    assert_eq!(
        open(&directory.0).read(&9, |v| v.cloned()).unwrap(),
        Some(value(9))
    );
}

#[test]
fn failed_control_snapshot_keeps_previous_snapshot_and_acknowledged_lane_history() {
    let directory = Directory::new();
    let store = open(&directory.0);
    stage_history(&store);
    let obstacle = directory.0.join("checkpoint.tmp");
    fs::create_dir(&obstacle).unwrap();
    assert!(store.checkpoint().is_err());
    assert!(store.read(&1, |_| ()).is_err());
    assert!(store.insert(4, value(40)).is_err());
    drop(store);
    fs::remove_dir(obstacle).unwrap();
    verify_history(&open(&directory.0));
}

#[test]
fn lane_cleanup_failure_keeps_new_authoritative_snapshot_and_allows_reopen() {
    for failed_lane in 0..4 {
        let directory = Directory::new();
        let store = open(&directory.0);
        stage_history(&store);
        let obstacle = directory
            .0
            .join(format!("lane-{failed_lane}/checkpoint.tmp"));
        fs::create_dir(&obstacle).unwrap();
        assert!(store.checkpoint().is_err());
        assert!(store.read(&1, |_| ()).is_err());
        assert!(store.insert(4, value(40)).is_err());
        drop(store);
        // Failure in lane 0 leaves all old logs; failure in lane 1 leaves one
        // cleared log. The already durable snapshot/cutoff covers every prefix.
        fs::remove_dir(obstacle).unwrap();
        let reopened = open(&directory.0);
        verify_history(&reopened);
        reopened.insert(4, value(40)).unwrap();
        reopened.checkpoint().unwrap();
        drop(reopened);
        let again = open(&directory.0);
        assert_eq!(again.read(&1, |v| v.cloned()).unwrap(), Some(value(11)));
        assert_eq!(again.read(&2, |v| v.cloned()).unwrap(), None);
        assert_eq!(again.read(&3, |v| v.cloned()).unwrap(), Some(value(30)));
        assert_eq!(again.read(&4, |v| v.cloned()).unwrap(), Some(value(40)));
    }
}

#[test]
fn incompatible_named_formats_refuse_without_rewriting_existing_data() {
    let legacy = Directory::new();
    let old = Store::open_with_shards(&legacy.0, 16).unwrap();
    old.insert(1, value(7)).unwrap();
    drop(old);
    let bytes = fs::read(legacy.0.join("state.wal")).unwrap();
    assert!(Store::open_partitioned_with_shards(&legacy.0, 16).is_err());
    assert_eq!(fs::read(legacy.0.join("state.wal")).unwrap(), bytes);
    assert!(!legacy.0.join("lane-0").exists());

    let partitioned = Directory::new();
    let newer = open(&partitioned.0);
    newer.insert(1, value(8)).unwrap();
    drop(newer);
    let bytes = fs::read(partitioned.0.join("state.wal")).unwrap();
    assert!(Store::open_with_shards(&partitioned.0, 16).is_err());
    assert_eq!(fs::read(partitioned.0.join("state.wal")).unwrap(), bytes);
    assert_eq!(
        open(&partitioned.0).read(&1, |v| v.cloned()).unwrap(),
        Some(value(8))
    );
}

#[test]
fn missing_fourth_lane_is_rejected_before_new_frames_can_be_written() {
    let directory = Directory::new();
    let store = open(&directory.0);
    store.insert(1, value(9)).unwrap();
    drop(store);
    let missing = directory.0.join("lane-3/state.wal");
    fs::remove_file(&missing).unwrap();
    assert!(Store::open_partitioned_with_shards(&directory.0, 16).is_err());
    assert!(!missing.exists());
}
