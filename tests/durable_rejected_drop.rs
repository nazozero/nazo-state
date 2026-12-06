#![cfg(feature = "persistence")]
//! Copy into the patched candidate checkout's tests/ directory for validation.
//! The journal smoke test uses the host filesystem; it is not power-loss proof.

use nazo_state::DurableStore;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self(root.join(format!(
            "nazo-round7-durable-drop-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Gate {
    released: Mutex<bool>,
    changed: Condvar,
}

impl Gate {
    fn wait(&self) {
        let mut released = self.released.lock().unwrap();
        while !*released {
            released = self.changed.wait(released).unwrap();
        }
    }

    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.changed.notify_all();
    }
}

struct ReleaseOnDrop(Arc<Gate>);

impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release();
    }
}

#[derive(Serialize, Deserialize)]
struct Native {
    id: usize,
    bytes: Vec<u8>,
    name: String,
    #[serde(skip)]
    drops: Option<Arc<Vec<AtomicUsize>>>,
    #[serde(skip)]
    block: Option<(mpsc::Sender<()>, Arc<Gate>)>,
    #[serde(skip)]
    finished: Option<Arc<AtomicBool>>,
}

impl Native {
    fn new(id: usize, drops: &Arc<Vec<AtomicUsize>>) -> Self {
        Self {
            id,
            bytes: vec![(id as u8).wrapping_add(1); 257],
            name: format!("durable-native-{id}"),
            drops: Some(drops.clone()),
            block: None,
            finished: None,
        }
    }

    fn check(&self) {
        assert_eq!(self.name, format!("durable-native-{}", self.id));
        assert_eq!(self.bytes.len(), 257);
        assert!(
            self.bytes
                .iter()
                .all(|&byte| byte == (self.id as u8).wrapping_add(1))
        );
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.check();
        if let Some(drops) = &self.drops {
            drops[self.id].fetch_add(1, Ordering::Relaxed);
        }
        if let Some((entered, release)) = self.block.take() {
            let _ = entered.send(());
            release.wait();
        }
        if let Some(finished) = &self.finished {
            finished.store(true, Ordering::Release);
        }
    }
}

#[test]
fn rejected_durable_candidate_drops_after_shard_release_and_never_enters_wal() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::<u8, u8>::open(&directory.0).unwrap());
    let drops = Arc::new((0..5).map(|_| AtomicUsize::new(0)).collect::<Vec<_>>());
    let state = DurableStore::<u64, Native>::open_with_shards(&directory.0, 1).unwrap();
    assert!(state.insert(0, Native::new(0, &drops)).unwrap().is_none());
    assert!(state.insert(1, Native::new(1, &drops)).unwrap().is_none());
    assert!(
        state
            .insert_if_absent(2, Native::new(4, &drops), None)
            .unwrap()
    );
    let wal_bytes = std::fs::metadata(directory.0.join("state.wal"))
        .unwrap()
        .len();
    let release = Arc::new(Gate::default());
    let (dropping_tx, dropping_rx) = mpsc::channel();
    let (progress_tx, progress_rx) = mpsc::channel();
    let finished = Arc::new(AtomicBool::new(false));
    let mut rejected = Native::new(2, &drops);
    rejected.finished = Some(finished.clone());
    rejected.block = Some((dropping_tx, release.clone()));
    std::thread::scope(|scope| {
        let _release_on_failure = ReleaseOnDrop(release.clone());
        let state_ref = &state;
        scope.spawn(move || {
            assert!(!state_ref.insert_if_absent(0, rejected, None).unwrap());
            assert!(
                finished.load(Ordering::Acquire),
                "Ok(false) returned before candidate Drop finished"
            );
        });
        dropping_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // No other mutation has started. The rejected value must not be logged.
        assert_eq!(
            std::fs::metadata(directory.0.join("state.wal"))
                .unwrap()
                .len(),
            wal_bytes
        );
        scope.spawn(|| {
            state
                .read(&0, |value| {
                    let value = value.unwrap();
                    assert_eq!(value.id, 0);
                    value.check();
                })
                .unwrap();
            let old = state.insert(1, Native::new(3, &drops)).unwrap().unwrap();
            assert_eq!(old.id, 1);
            drop(old);
            progress_tx.send(()).unwrap();
        });
        let progressed = progress_rx.recv_timeout(Duration::from_secs(5)).is_ok();
        release.release();
        assert!(
            progressed,
            "rejected durable candidate Drop kept its shard locked"
        );
    });
    drop(state);
    for (id, count) in drops.iter().enumerate() {
        assert_eq!(count.load(Ordering::Relaxed), 1, "original native id {id}");
    }
    let recovered = DurableStore::<u64, Native>::open_with_shards(&directory.0, 1).unwrap();
    for (key, id) in [(0, 0), (1, 3), (2, 4)] {
        recovered
            .read(&key, |value| {
                let value = value.unwrap();
                assert_eq!(value.id, id);
                value.check();
                assert!(value.drops.is_none());
                assert!(value.block.is_none());
            })
            .unwrap();
    }
    drop(recovered);
    // Replayed native values have no instrumentation owner; the original
    // in-memory instances were already each destroyed exactly once.
    for count in drops.iter() {
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }
}
