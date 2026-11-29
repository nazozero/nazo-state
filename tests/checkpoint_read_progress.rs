#![cfg(feature = "persistence")]
//! Gate actual serialization, not a replacement checkpoint implementation.
//! Timeouts bound failed progress witnesses; they are not performance thresholds.

use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeStruct};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self(root.join(format!(
            "nazo-checkpoint-read-{}-{}",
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
    fn is_released(&self) -> bool {
        *self.released.lock().unwrap()
    }
}
struct ReleaseOnDrop(Arc<Gate>);
impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release();
    }
}

struct Control {
    block_once: AtomicBool,
    fail_once: AtomicBool,
    serializations: AtomicUsize,
    entered: mpsc::Sender<()>,
    gate: Arc<Gate>,
}
impl Control {
    fn new() -> (Arc<Self>, mpsc::Receiver<()>) {
        let (entered, receiver) = mpsc::channel();
        (
            Arc::new(Self {
                block_once: AtomicBool::new(false),
                fail_once: AtomicBool::new(false),
                serializations: AtomicUsize::new(0),
                entered,
                gate: Arc::new(Gate::default()),
            }),
            receiver,
        )
    }
}

#[derive(Deserialize)]
struct Native {
    id: u64,
    #[serde(skip)]
    control: Option<Arc<Control>>,
}
impl Native {
    fn plain(id: u64) -> Self {
        Self { id, control: None }
    }
}
impl Serialize for Native {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some(control) = &self.control {
            control.serializations.fetch_add(1, Ordering::SeqCst);
            if control.block_once.swap(false, Ordering::SeqCst) {
                control.entered.send(()).unwrap();
                control.gate.wait();
            }
            if control.fail_once.swap(false, Ordering::SeqCst) {
                return Err(serde::ser::Error::custom("injected encoding error"));
            }
        }
        let mut value = serializer.serialize_struct("Native", 1)?;
        value.serialize_field("id", &self.id)?;
        value.end()
    }
}

#[test]
fn paused_checkpoint_permits_reads_but_excludes_mutations() {
    for shards in [1, 16] {
        let directory = Directory::new();
        let state = DurableStore::<u64, Native>::open_with_shards(&directory.0, shards).unwrap();
        let (control, entered) = Control::new();
        state
            .insert(
                0,
                Native {
                    id: 7,
                    control: Some(control.clone()),
                },
            )
            .unwrap();
        state.insert(1, Native::plain(8)).unwrap();
        state
            .insert_until(2, Native::plain(9), Instant::now() - Duration::from_secs(1))
            .unwrap();
        control.block_once.store(true, Ordering::SeqCst);
        std::thread::scope(|scope| {
            let _release_on_failure = ReleaseOnDrop(control.gate.clone());
            let checkpoint = scope.spawn(|| state.checkpoint());
            entered.recv_timeout(Duration::from_secs(5)).unwrap();
            let (reader_tx, reader_rx) = mpsc::channel();
            let state_ref = &state;
            let reader = scope.spawn(move || {
                assert_eq!(state_ref.read(&0, |v| v.unwrap().id).unwrap(), 7);
                assert_eq!(
                    state_ref.prepare_read(&1).read(|v| v.unwrap().id).unwrap(),
                    8
                );
                assert!(state_ref.read(&2, |v| v.is_none()).unwrap());
                reader_tx.send(()).unwrap();
            });
            let writer = scope.spawn(|| {
                state.update(1, |_| {
                    assert!(
                        control.gate.is_released(),
                        "writer entered a paused snapshot"
                    );
                    (Change::set(Native::plain(10)), ())
                })
            });
            let progressed = reader_rx.recv_timeout(Duration::from_secs(5)).is_ok();
            control.gate.release();
            assert!(progressed, "checkpoint blocked ordinary or prepared reads");
            reader.join().unwrap();
            checkpoint.join().unwrap().unwrap();
            writer.join().unwrap().unwrap();
        });
        drop(state);
        let recovered =
            DurableStore::<u64, Native>::open_with_shards(&directory.0, shards).unwrap();
        assert_eq!(recovered.read(&0, |v| v.unwrap().id).unwrap(), 7);
        assert_eq!(recovered.read(&1, |v| v.unwrap().id).unwrap(), 10);
        assert!(recovered.read(&2, |v| v.is_none()).unwrap());
    }
}

#[test]
fn concurrent_checkpoints_remain_serialized() {
    let directory = Directory::new();
    let state = DurableStore::<u64, Native>::open_with_shards(&directory.0, 4).unwrap();
    let (control, entered) = Control::new();
    state
        .insert(
            0,
            Native {
                id: 42,
                control: Some(control.clone()),
            },
        )
        .unwrap();
    let before = control.serializations.load(Ordering::SeqCst);
    control.block_once.store(true, Ordering::SeqCst);
    std::thread::scope(|scope| {
        let _release_on_failure = ReleaseOnDrop(control.gate.clone());
        let first = scope.spawn(|| state.checkpoint());
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        let (attempted_tx, attempted_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let state_ref = &state;
        let second = scope.spawn(move || {
            attempted_tx.send(()).unwrap();
            let result = state_ref.checkpoint();
            done_tx.send(()).unwrap();
            result
        });
        attempted_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // The first checkpoint holds all guards while serializing. The second
        // must not begin another snapshot (plain read guards fail this control).
        let finished_early = done_rx.recv_timeout(Duration::from_millis(100)).is_ok();
        let encodings = control.serializations.load(Ordering::SeqCst);
        control.gate.release();
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();
        assert!(
            !finished_early,
            "second checkpoint overtook the paused first one"
        );
        assert_eq!(encodings, before + 1);
    });
    drop(state);
    let recovered = DurableStore::<u64, Native>::open(&directory.0).unwrap();
    assert_eq!(recovered.read(&0, |v| v.unwrap().id).unwrap(), 42);
}

#[test]
fn encoding_error_releases_checkpoint_guards_without_poisoning() {
    let directory = Directory::new();
    let state = DurableStore::<u64, Native>::open_with_shards(&directory.0, 4).unwrap();
    let (control, _) = Control::new();
    state
        .insert(
            0,
            Native {
                id: 12,
                control: Some(control.clone()),
            },
        )
        .unwrap();
    control.fail_once.store(true, Ordering::SeqCst);
    assert!(state.checkpoint().is_err());
    assert_eq!(state.read(&0, |v| v.unwrap().id).unwrap(), 12);
    state.insert(1, Native::plain(13)).unwrap();
    state.checkpoint().unwrap();
    drop(state);
    let recovered = DurableStore::<u64, Native>::open(&directory.0).unwrap();
    assert_eq!(recovered.read(&0, |v| v.unwrap().id).unwrap(), 12);
    assert_eq!(recovered.read(&1, |v| v.unwrap().id).unwrap(), 13);
}
