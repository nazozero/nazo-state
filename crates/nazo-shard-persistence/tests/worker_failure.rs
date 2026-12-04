//! Failure inside a host-provided table must wake synchronous maintenance
//! callers and preserve exclusive file ownership until that instance closes.
use nazo_shard_persistence::{
    Config, Engine, EngineWith, MemoryShard, Mode, ShardState, SnapshotRow, WriteError,
};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static CLEANUPS: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct PanickingCleanup(MemoryShard);

impl ShardState for PanickingCleanup {
    fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.0.get(key)
    }

    fn apply(&mut self, key: Arc<[u8]>, value: Option<Arc<Vec<u8>>>) {
        self.0.apply(key, value);
    }

    fn begin_snapshot(&mut self) {
        self.0.begin_snapshot();
    }

    fn snapshot_chunk(&mut self, limit: usize, out: &mut Vec<SnapshotRow>) -> bool {
        self.0.snapshot_chunk(limit, out)
    }

    fn end_snapshot(&mut self) -> impl Send + 'static {
        CLEANUPS.fetch_add(1, Ordering::Relaxed);
        panic!("host shard cleanup failed");
    }
}

#[test]
#[ignore = "child entry point; parent bounds the time spent waiting on a failed worker"]
fn cleanup_panic_child() {
    let path = PathBuf::from(std::env::var_os("NAZO_TEST_CLEANUP_DIR").unwrap());
    let cfg = Config {
        shards: 1,
        mode: Mode::SnapshotOnly,
        snapshot_interval: Duration::from_secs(3600),
        ..Config::default()
    };
    let engine = EngineWith::<PanickingCleanup>::open_with_state(&path, cfg.clone()).unwrap();
    engine.try_put(b"held".to_vec(), vec![41]).unwrap();

    assert!(engine.flush_shard(0).is_err());
    assert_eq!(CLEANUPS.load(Ordering::Relaxed), 1);
    engine.read(b"held", |v| assert_eq!(v, Some([41].as_slice())));
    assert_eq!(engine.try_delete(b"held".to_vec()), Err(WriteError::Failed));
    assert!(matches!(
        Engine::open(&path, cfg.clone()),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock
    ));
    assert!(engine.close().is_err());
    assert_eq!(CLEANUPS.load(Ordering::Relaxed), 1);
    let reopened = Engine::open(&path, cfg).unwrap();
    // The disk publication completed before the host callback panicked.
    reopened.read(b"held", |v| assert_eq!(v, Some([41].as_slice())));
    reopened.close().unwrap();
}

#[test]
fn panicking_cleanup_releases_the_waiter_and_keeps_the_failed_shard_lock() {
    let mut suffix = 0u32;
    let path = loop {
        let candidate = std::env::temp_dir().join(format!(
            "nazo-worker-failure-{}-{suffix}",
            std::process::id()
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => suffix += 1,
            Err(e) => panic!("create test directory: {e}"),
        }
    };
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--ignored", "cleanup_panic_child"])
        .env("NAZO_TEST_CLEANUP_DIR", &path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            fs::remove_dir_all(&path).unwrap();
            panic!("flush_shard or close did not return after worker cleanup panicked");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let output = child.wait_with_output().unwrap();
    fs::remove_dir_all(&path).unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
