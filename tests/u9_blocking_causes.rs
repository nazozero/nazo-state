//! Deterministic witnesses for the lock scopes used by the actual source.
//!
//! The public API intentionally exposes no try-lock operation. These tests
//! compile the unchanged production modules and add only test-local inspection
//! of their locks. No stand-in store, unsafe layout access or timing threshold
//! is used to infer exclusion. Run with the `u9_` test-name filter so the unit
//! tests contained in the included modules are not repeated.

#![forbid(unsafe_code)]

#[allow(dead_code)]
#[path = "../src/store.rs"]
mod store;
pub use store::{Change, DuplicateKey, EntryRef, PreparedRead, Store, SweepStats};

#[cfg(feature = "persistence")]
#[allow(dead_code)]
#[path = "../src/commit.rs"]
mod commit;
#[cfg(feature = "persistence")]
#[allow(dead_code)]
#[path = "../src/journal.rs"]
mod journal;
#[cfg(feature = "persistence")]
#[allow(dead_code)]
mod durable {
    include!("../src/durable.rs");

    // This helper is compiled only into this integration test. Both guard modes
    // are attempted while a real Serialize callback holds the checkpoint open.
    pub(super) fn shard_admission<K, V>(store: &DurableStore<K, V>) -> Vec<(bool, bool)> {
        store
            .inner
            .shards
            .iter()
            .map(|shard| {
                let read = shard.0.try_read().is_some();
                let write = shard.0.try_write().is_some();
                (read, write)
            })
            .collect()
    }
}

use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

const FAILURE_BOUND: Duration = Duration::from_secs(10);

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

#[derive(Default)]
struct RouteHasher(u64);

impl Hasher for RouteHasher {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = self.0.wrapping_mul(257).wrapping_add(u64::from(*byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }

    fn finish(&self) -> u64 {
        self.0 ^ (self.0 << 32)
    }
}

// Deliberately not Clone. Pointer identity and exact destruction are observable.
struct Native {
    id: usize,
    generation: u64,
    bytes: Vec<u8>,
    drops: Arc<Vec<AtomicUsize>>,
}

impl Native {
    fn new(id: usize, generation: u64, drops: &Arc<Vec<AtomicUsize>>) -> Self {
        Self {
            id,
            generation,
            bytes: vec![id as u8; 257],
            drops: drops.clone(),
        }
    }

    fn check(&self) {
        assert_eq!(self.bytes.len(), 257);
        assert!(self.bytes.iter().all(|byte| *byte == self.id as u8));
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.check();
        self.drops[self.id].fetch_add(1, Ordering::Release);
    }
}

#[test]
fn u9_read_transaction_excludes_selected_shards_and_preserves_native_pair() {
    let drops: Arc<Vec<_>> = Arc::new((0..5).map(|_| AtomicUsize::new(0)).collect());
    let state = Store::<u64, Native, BuildHasherDefault<RouteHasher>>::with_hasher_and_shards(
        4,
        4,
        BuildHasherDefault::default(),
    );
    state.insert(0, Native::new(0, 0, &drops));
    state.insert(1, Native::new(1, 0, &drops));
    state.insert(2, Native::new(4, 0, &drops));
    let original = [0, 1].map(|key| state.read(&key, |v| v.unwrap().bytes.as_ptr().addr()));
    let replacements = [Native::new(2, 1, &drops), Native::new(3, 1, &drops)];
    let replacement_addresses = replacements.each_ref().map(|v| v.bytes.as_ptr().addr());
    let gate = Arc::new(Gate::default());
    let borrow_finished = AtomicBool::new(false);
    let read_callbacks = AtomicUsize::new(0);
    let write_callbacks = AtomicUsize::new(0);
    let (entered_tx, entered_rx) = mpsc::channel();
    let (writer_started_tx, writer_started_rx) = mpsc::channel();

    std::thread::scope(|scope| {
        let _release_on_failure = ReleaseOnDrop(gate.clone());
        let reader = scope.spawn(|| {
            state
                .transaction([0, 1], |entries| {
                    read_callbacks.fetch_add(1, Ordering::Relaxed);
                    let values = entries.map(|entry| entry.unwrap().value);
                    assert_eq!(values.map(|v| v.generation), [0, 0]);
                    entered_tx.send(()).unwrap();
                    gate.wait();
                    for (index, value) in values.into_iter().enumerate() {
                        value.check();
                        assert_eq!(value.bytes.as_ptr().addr(), original[index]);
                        assert_eq!(drops[index].load(Ordering::Acquire), 0);
                    }
                    borrow_finished.store(true, Ordering::Release);
                    ([Change::Keep, Change::Keep], [0, 0])
                })
                .unwrap()
        });
        entered_rx.recv_timeout(FAILURE_BOUND).unwrap();

        // The real transaction callback is entered after its complete lock set.
        // These synchronous try-lock results prove exclusion, without waiting
        // for a competing API call to time out or guessing its scheduling point.
        let admission: Vec<_> = state
            .shards
            .iter()
            .map(|shard| {
                let read = shard.0.try_read().is_some();
                let write = shard.0.try_write().is_some();
                (read, write)
            })
            .collect();
        assert_eq!(
            admission,
            [(false, false), (false, false), (true, true), (true, true)],
            "a Keep-only transaction must exclude exactly its selected shards"
        );
        let unrelated = state.read(&2, |value| {
            assert!(!gate.is_released());
            let value = value.unwrap();
            value.check();
            value.id
        });
        assert_eq!(unrelated, 4);

        let state_ref = &state;
        let borrow_finished_ref = &borrow_finished;
        let write_callbacks_ref = &write_callbacks;
        let writer = scope.spawn(move || {
            writer_started_tx.send(()).unwrap();
            state_ref
                .transaction([1, 0], |entries| {
                    write_callbacks_ref.fetch_add(1, Ordering::Relaxed);
                    assert!(
                        borrow_finished_ref.load(Ordering::Acquire),
                        "writer entered before the borrowed pair's last access"
                    );
                    assert_eq!(entries.map(|e| e.unwrap().value.generation), [0, 0]);
                    let [first, second] = replacements;
                    ([Change::set(second), Change::set(first)], ())
                })
                .unwrap();
        });
        writer_started_rx.recv_timeout(FAILURE_BOUND).unwrap();
        // The started notification is NOT used as proof of a blocked syscall.
        // Exclusion was established directly above while the callback was held.
        gate.release();
        assert_eq!(reader.join().unwrap(), [0, 0]);
        writer.join().unwrap();
    });

    assert_eq!(read_callbacks.load(Ordering::Relaxed), 1);
    assert_eq!(write_callbacks.load(Ordering::Relaxed), 1);
    assert_eq!(drops[0].load(Ordering::Acquire), 1);
    assert_eq!(drops[1].load(Ordering::Acquire), 1);
    let observed = state
        .transaction([0, 1], |entries| {
            let values = entries.map(|e| e.unwrap().value);
            for (index, value) in values.into_iter().enumerate() {
                value.check();
                assert_eq!(value.bytes.as_ptr().addr(), replacement_addresses[index]);
            }
            ([Change::Keep, Change::Keep], values.map(|v| v.generation))
        })
        .unwrap();
    assert_eq!(observed, [1, 1]);
    for (key, expected) in [(0, 2), (1, 3), (2, 4)] {
        let owned = state.remove(&key).unwrap();
        owned.check();
        assert_eq!(owned.id, expected);
        drop(owned);
    }
    drop(state);
    for (id, count) in drops.iter().enumerate() {
        assert_eq!(count.load(Ordering::Acquire), 1, "native identity {id}");
    }
}

#[cfg(feature = "persistence")]
mod persistence {
    use super::*;
    use crate::durable::DurableStore;
    use serde::{Deserialize, Serialize, Serializer};
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            let root = std::env::var_os("NAZO_TEST_DIRECTORY")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            Self(root.join(format!(
                "nazo-u9-blocking-{}-{}",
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

    struct SerializationControl {
        armed: AtomicBool,
        entered: mpsc::Sender<()>,
        gate: Arc<Gate>,
    }

    #[derive(Deserialize)]
    struct PersistedNative {
        id: u64,
        bytes: Vec<u8>,
        #[serde(skip)]
        control: Option<Arc<SerializationControl>>,
    }

    impl Serialize for PersistedNative {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            if let Some(control) = &self.control
                && control.armed.swap(false, Ordering::SeqCst)
            {
                control.entered.send(()).unwrap();
                control.gate.wait();
            }
            (&self.id, &self.bytes).serialize(serializer)
        }
    }

    #[test]
    fn u9_checkpoint_encoding_excludes_every_shard_and_unrelated_reads() {
        let directory = Directory::new();
        let state =
            DurableStore::<u64, PersistedNative>::open_with_shards(&directory.0, 16).unwrap();
        let gate = Arc::new(Gate::default());
        let (entered_tx, entered_rx) = mpsc::channel();
        let control = Arc::new(SerializationControl {
            armed: AtomicBool::new(false),
            entered: entered_tx,
            gate: gate.clone(),
        });
        state
            .insert(
                0,
                PersistedNative {
                    id: 7,
                    bytes: vec![7; 64],
                    control: Some(control.clone()),
                },
            )
            .unwrap();
        state
            .insert(
                1,
                PersistedNative {
                    id: 8,
                    bytes: vec![8; 64],
                    control: None,
                },
            )
            .unwrap();
        control.armed.store(true, Ordering::SeqCst);
        let (reader_started_tx, reader_started_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let _release_on_failure = ReleaseOnDrop(gate.clone());
            let checkpoint = scope.spawn(|| state.checkpoint());
            entered_rx.recv_timeout(FAILURE_BOUND).unwrap();
            assert_eq!(
                crate::durable::shard_admission(&state),
                vec![(false, false); 16],
                "baseline checkpoint excludes ordinary readers on all shards"
            );
            let reader = scope.spawn(|| {
                reader_started_tx.send(()).unwrap();
                state
                    .read(&1, |value| {
                        assert!(
                            gate.is_released(),
                            "unrelated read entered a paused exclusive snapshot"
                        );
                        let value = value.unwrap();
                        assert_eq!(value.bytes, vec![8; 64]);
                        value.id
                    })
                    .unwrap()
            });
            reader_started_rx.recv_timeout(FAILURE_BOUND).unwrap();
            gate.release();
            assert_eq!(reader.join().unwrap(), 8);
            checkpoint.join().unwrap().unwrap();
        });
        drop(state);
        let recovered = DurableStore::<u64, PersistedNative>::open(&directory.0).unwrap();
        for (key, expected) in [(0, 7), (1, 8)] {
            assert_eq!(
                recovered.read(&key, |value| value.unwrap().id).unwrap(),
                expected
            );
            assert!(
                recovered
                    .read(&key, |value| value
                        .unwrap()
                        .bytes
                        .iter()
                        .all(|b| *b == expected as u8))
                    .unwrap()
            );
        }
    }
}
