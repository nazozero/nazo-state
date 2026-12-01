use nazo_state::{Change, Store};
use std::cell::Cell;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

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

// Deliberately not Clone: buffer identity and exact native destruction matter.
struct Native {
    id: usize,
    bytes: Vec<u8>,
    drops: Option<Arc<Vec<AtomicUsize>>>,
    blocked: Option<(mpsc::Sender<()>, Arc<Gate>)>,
    #[cfg(feature = "persistence")]
    fail_serialization: bool,
}

impl Native {
    fn new(id: usize, drops: &Arc<Vec<AtomicUsize>>) -> Self {
        Self {
            id,
            bytes: vec![id as u8; 257],
            drops: Some(drops.clone()),
            blocked: None,
            #[cfg(feature = "persistence")]
            fail_serialization: false,
        }
    }

    fn check(&self) {
        assert_eq!(self.bytes.len(), 257);
        assert!(self.bytes.iter().all(|&byte| byte == self.id as u8));
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        if let Some((entered, gate)) = self.blocked.take() {
            let _ = entered.send(());
            gate.wait();
        }
        if let Some(drops) = &self.drops {
            // Count completion, so a returned transaction cannot hide pending Drop.
            drops[self.id].fetch_add(1, Ordering::Release);
        }
    }
}

fn counters(count: usize) -> Arc<Vec<AtomicUsize>> {
    Arc::new((0..count).map(|_| AtomicUsize::new(0)).collect())
}

fn assert_dropped_once(drops: &[AtomicUsize]) {
    for (id, count) in drops.iter().enumerate() {
        assert_eq!(count.load(Ordering::Acquire), 1, "native identity {id}");
    }
}

#[derive(Default)]
struct RouteHasher(u64);

impl Hasher for RouteHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = self.0.wrapping_mul(257).wrapping_add(u64::from(byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }

    fn finish(&self) -> u64 {
        self.0 ^ (self.0 << 32)
    }
}

#[test]
fn guard_storage_preserves_declared_key_order_and_releases_on_unwind() {
    fn exercise<const N: usize>(shards: usize, keys: [u64; N]) {
        let state =
            Store::with_hasher_and_shards(8, shards, BuildHasherDefault::<RouteHasher>::default());
        for &key in &keys {
            state.insert(key, key + 10);
        }
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = state.transaction(keys, |_| -> ([Change<u64>; N], ()) {
                panic!("abort before publication")
            });
        }));
        assert!(outcome.is_err());
        let old = state
            .transaction(keys, |entries| {
                let old = entries.map(|entry| *entry.unwrap().value);
                (old.map(|value| Change::set(value + 1)), old)
            })
            .unwrap();
        assert_eq!(old, keys.map(|key| key + 10));
        for key in keys {
            assert_eq!(state.read(&key, |value| value.copied()), Some(key + 11));
        }
    }

    for shards in [1, 4] {
        exercise(shards, []);
        exercise(shards, [2]);
        exercise(shards, [3, 1]);
        exercise(shards, [3, 1, 2]);
    }
}

#[test]
fn replaced_and_deleted_values_drop_after_all_shards_unlock_before_return() {
    let drops = counters(3);
    let state = Store::<u64, Native, BuildHasherDefault<RouteHasher>>::with_hasher_and_shards(
        2,
        2,
        BuildHasherDefault::default(),
    );
    let release = Arc::new(Gate::default());
    let (dropping_tx, dropping_rx) = mpsc::channel();
    let (progress_tx, progress_rx) = mpsc::channel();
    let mut original = Native::new(0, &drops);
    original.blocked = Some((dropping_tx, release.clone()));
    state.insert(0, original);
    state.insert(1, Native::new(1, &drops));
    let replacement = Native::new(2, &drops);
    let replacement_address = replacement.bytes.as_ptr().addr();
    std::thread::scope(|scope| {
        let _release_on_failure = ReleaseOnDrop(release.clone());
        let state_ref = &state;
        let drops_ref = &drops;
        scope.spawn(move || {
            state_ref
                .transaction([0, 1], |entries| {
                    assert_eq!(
                        entries.map(|entry| entry.map(|e| e.value.id)),
                        [Some(0), Some(1)]
                    );
                    ([Change::set(replacement), Change::Delete], ())
                })
                .unwrap();
            assert_eq!(drops_ref[0].load(Ordering::Acquire), 1);
            assert_eq!(drops_ref[1].load(Ordering::Acquire), 1);
        });
        dropping_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        scope.spawn(|| {
            // A transaction needs both original guards, so positive completion
            // proves all affected shards are available while old V is in Drop.
            let observed = state
                .transaction([0, 1], |entries| {
                    let value = entries[0].unwrap().value;
                    value.check();
                    assert_eq!(value.bytes.as_ptr().addr(), replacement_address);
                    (
                        [Change::Keep, Change::Keep],
                        entries.map(|entry| entry.map(|e| e.value.id)),
                    )
                })
                .unwrap();
            progress_tx.send(observed).unwrap();
        });
        let progressed = progress_rx.recv_timeout(Duration::from_secs(5));
        release.release();
        assert_eq!(progressed.unwrap(), [Some(2), None]);
    });
    drop(state);
    assert_dropped_once(&drops);
}

#[derive(PartialEq, Eq)]
struct Colliding(u64);

impl Hash for Colliding {
    fn hash<H: Hasher>(&self, state: &mut H) {
        0_u64.hash(state);
    }
}

#[test]
fn colliding_mixed_transaction_preserves_owners_through_growth_and_deletion() {
    let drops = counters(12);
    let state = Store::with_shards(0, 1);
    let past = Instant::now() - Duration::from_secs(1);
    for (key, id) in [(1, 0), (2, 1), (3, 2), (4, 3), (9, 4), (10, 5), (11, 6)] {
        let value = Native::new(id, &drops);
        if key == 3 {
            state.insert_until(Colliding(key), value, past);
        } else {
            state.insert(Colliding(key), value);
        }
    }
    let [added, replacement, renewed, second_added, third_added] =
        [7, 8, 9, 10, 11].map(|id| Native::new(id, &drops));
    let expected = [
        (0, 7, added.bytes.as_ptr().addr()),
        (1, 8, replacement.bytes.as_ptr().addr()),
        (3, 9, renewed.bytes.as_ptr().addr()),
        (5, 10, second_added.bytes.as_ptr().addr()),
        (6, 11, third_added.bytes.as_ptr().addr()),
    ];
    let deadline = Instant::now() + Duration::from_secs(60);
    let callbacks = Cell::new(0);
    let result = state
        .transaction([0, 1, 2, 3, 4, 5, 6, 12].map(Colliding), |entries| {
            callbacks.set(callbacks.get() + 1);
            assert_eq!(
                entries.map(|entry| entry.map(|e| e.value.id)),
                [None, Some(0), Some(1), None, Some(3), None, None, None]
            );
            (
                [
                    Change::set(added),
                    Change::set(replacement),
                    Change::Delete,
                    Change::until(renewed, deadline),
                    Change::Keep,
                    Change::set(second_added),
                    Change::set(third_added),
                    Change::Delete,
                ],
                23,
            )
        })
        .unwrap();
    assert_eq!((callbacks.get(), result), (1, 23));
    for id in 0..3 {
        assert_eq!(drops[id].load(Ordering::Acquire), 1);
    }
    for (key, id, address) in expected {
        let owned = state.remove(&Colliding(key)).unwrap();
        owned.check();
        assert_eq!(owned.id, id);
        assert_eq!(owned.bytes.as_ptr().addr(), address);
        drop(owned);
    }
    assert!(state.read(&Colliding(2), |value| value.is_none()));
    assert!(state.read(&Colliding(12), |value| value.is_none()));
    for (key, id) in [(4, 3), (9, 4), (10, 5), (11, 6)] {
        assert_eq!(state.read(&Colliding(key), |value| value.unwrap().id), id);
    }
    drop(state);
    assert_dropped_once(&drops);
}

#[cfg(feature = "persistence")]
mod persistence {
    use super::*;
    use nazo_state::DurableStore;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;

    impl Serialize for Native {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            if self.fail_serialization {
                return Err(serde::ser::Error::custom(
                    "injected staged-value encoding error",
                ));
            }
            (self.id, &self.bytes).serialize(serializer)
        }
    }

    impl<'de> Deserialize<'de> for Native {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let (id, bytes) = Deserialize::deserialize(deserializer)?;
            Ok(Self {
                id,
                bytes,
                drops: None,
                blocked: None,
                fail_serialization: false,
            })
        }
    }

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            let root = std::env::var_os("NAZO_TEST_DIRECTORY")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            Self(root.join(format!(
                "nazo-round8-retirement-{}-{}",
                std::process::id(),
                NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
            )))
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn failed_encoding_drops_only_staged_values_and_keeps_the_transaction_unpublished() {
        let directory = Directory::new();
        let drops = counters(6);
        let state = DurableStore::<u64, Native>::open_with_shards(&directory.0, 2).unwrap();
        state.insert(0, Native::new(0, &drops)).unwrap();
        state.insert(1, Native::new(1, &drops)).unwrap();
        state.insert(2, Native::new(2, &drops)).unwrap();
        let wal_before = std::fs::metadata(directory.0.join("state.wal"))
            .unwrap()
            .len();
        let original_addresses = [0, 1, 2].map(|key| {
            state
                .read(&key, |value| value.unwrap().bytes.as_ptr().addr())
                .unwrap()
        });
        let first = Native::new(3, &drops);
        let mut unencodable = Native::new(4, &drops);
        unencodable.fail_serialization = true;
        let callbacks = Cell::new(0);
        let result = state.transaction([0, 3, 2], |entries| {
            callbacks.set(callbacks.get() + 1);
            assert_eq!(
                entries.map(|entry| entry.map(|e| e.value.id)),
                [Some(0), None, Some(2)]
            );
            (
                [Change::set(first), Change::set(unencodable), Change::Delete],
                (),
            )
        });
        assert!(result.is_err());
        assert_eq!(callbacks.get(), 1);
        assert_eq!(
            std::fs::metadata(directory.0.join("state.wal"))
                .unwrap()
                .len(),
            wal_before
        );
        for (key, address) in [0, 1, 2].into_iter().zip(original_addresses) {
            state
                .read(&key, |value| {
                    let value = value.unwrap();
                    value.check();
                    assert_eq!(value.id, key as usize);
                    assert_eq!(value.bytes.as_ptr().addr(), address);
                })
                .unwrap();
            assert_eq!(drops[key as usize].load(Ordering::Acquire), 0);
        }
        assert!(state.read(&3, |value| value.is_none()).unwrap());
        assert_eq!(drops[3].load(Ordering::Acquire), 1);
        assert_eq!(drops[4].load(Ordering::Acquire), 1);
        // An encoding error wrote no WAL and does not poison subsequent commits.
        state
            .transaction([1, 2], |_| {
                ([Change::set(Native::new(5, &drops)), Change::Delete], ())
            })
            .unwrap();
        drop(state);
        assert_dropped_once(&drops);
        let reopened = DurableStore::<u64, Native>::open_with_shards(&directory.0, 2).unwrap();
        for (key, expected) in [(0, Some(0)), (1, Some(5)), (2, None), (3, None)] {
            assert_eq!(
                reopened.read(&key, |value| value.map(|v| v.id)).unwrap(),
                expected
            );
        }
        drop(reopened);
        assert_dropped_once(&drops);
    }
}
