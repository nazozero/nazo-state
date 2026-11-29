//! Native lifetime and transaction-contract regressions for the small controls.
//! Timeouts are failure bounds for positive progress witnesses, not proofs that
//! a competing thread has reached an internal lock instruction.

use nazo_state::Change;
use std::hash::{BuildHasherDefault, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, mpsc};
use std::time::Duration;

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

#[derive(Default)]
struct CollisionHasher;

impl Hasher for CollisionHasher {
    fn write(&mut self, _: &[u8]) {}
    fn finish(&self) -> u64 {
        0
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

struct Native {
    id: usize,
    bytes: Vec<u8>,
    name: String,
    drops: Arc<Vec<AtomicUsize>>,
    block: Option<(mpsc::Sender<()>, Arc<Gate>)>,
}

impl Native {
    fn new(id: usize, drops: &Arc<Vec<AtomicUsize>>) -> Self {
        Self {
            id,
            bytes: vec![(id as u8).wrapping_add(1); 257],
            name: format!("native-{id}"),
            drops: drops.clone(),
            block: None,
        }
    }

    fn check(&self) {
        assert_eq!(self.name, format!("native-{}", self.id));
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
        self.drops[self.id].fetch_add(1, Ordering::Relaxed);
        if let Some((entered, gate)) = self.block.take() {
            let _ = entered.send(());
            gate.wait();
        }
    }
}

fn drop_counts(count: usize) -> Arc<Vec<AtomicUsize>> {
    Arc::new((0..count).map(|_| AtomicUsize::new(0)).collect())
}

fn check_all_dropped_once(drops: &[AtomicUsize]) {
    for (id, count) in drops.iter().enumerate() {
        assert_eq!(count.load(Ordering::Relaxed), 1, "native id {id}");
    }
}

macro_rules! contract_suite {
    ($module:ident, $store:path) => {
        mod $module {
            use super::*;
            use $store as Store;

            fn store<V>(
                capacity: usize,
                shards: usize,
            ) -> Store<u64, V, BuildHasherDefault<RouteHasher>> {
                Store::with_hasher_and_shards(
                    capacity,
                    shards,
                    BuildHasherDefault::<RouteHasher>::default(),
                )
            }

            #[test]
            fn owned_remove_follows_last_borrow_and_another_shard_progresses() {
                let drops = drop_counts(3);
                let state = store(2, 2);
                state.insert(0, Native::new(0, &drops));
                state.insert(1, Native::new(1, &drops));
                let payload = state.read(&0, |value| value.unwrap().bytes.as_ptr().addr());
                let last_borrow_use = AtomicBool::new(false);
                let release = Arc::new(Gate::default());
                let (entered_tx, entered_rx) = mpsc::channel();
                let (remover_started_tx, remover_started_rx) = mpsc::channel();
                let (removed_tx, removed_rx) = mpsc::channel();
                let (unrelated_tx, unrelated_rx) = mpsc::channel();
                std::thread::scope(|scope| {
                    let _release_on_failure = ReleaseOnDrop(release.clone());
                    scope.spawn(|| {
                        state.read(&0, |value| {
                            let value = value.unwrap();
                            value.check();
                            entered_tx.send(()).unwrap();
                            release.wait();
                            value.check();
                            assert_eq!(value.bytes.as_ptr().addr(), payload);
                            assert_eq!(drops[0].load(Ordering::Relaxed), 0);
                            last_borrow_use.store(true, Ordering::Release);
                        });
                    });
                    entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    scope.spawn(|| {
                        remover_started_tx.send(()).unwrap();
                        let owned = state.remove(&0).unwrap();
                        let borrow_finished = last_borrow_use.load(Ordering::Acquire);
                        removed_tx.send((borrow_finished, owned)).unwrap();
                    });
                    remover_started_rx
                        .recv_timeout(Duration::from_secs(5))
                        .unwrap();
                    // This is a different physical shard, and completes while
                    // the scoped reader is deliberately retained.
                    scope.spawn(|| {
                        let old = state.insert(1, Native::new(2, &drops)).unwrap();
                        assert_eq!(old.id, 1);
                        drop(old);
                        unrelated_tx.send(()).unwrap();
                    });
                    let unrelated_progressed =
                        unrelated_rx.recv_timeout(Duration::from_secs(5)).is_ok();
                    release.release();
                    assert!(unrelated_progressed, "a different shard did not progress");
                    let (borrow_finished, owned) =
                        removed_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    assert!(
                        borrow_finished,
                        "owned V escaped before the callback's final access"
                    );
                    assert_eq!(owned.id, 0);
                    assert_eq!(owned.bytes.as_ptr().addr(), payload);
                    owned.check();
                    drop(owned);
                });
                drop(state);
                check_all_dropped_once(&drops);
            }

            #[test]
            fn rejected_candidate_drop_does_not_keep_its_shard_locked() {
                let drops = drop_counts(4);
                let state = store(2, 2);
                state.insert(0, Native::new(0, &drops));
                state.insert(2, Native::new(1, &drops));
                let release = Arc::new(Gate::default());
                let (dropping_tx, dropping_rx) = mpsc::channel();
                let (progress_tx, progress_rx) = mpsc::channel();
                let mut rejected = Native::new(2, &drops);
                rejected.block = Some((dropping_tx, release.clone()));
                std::thread::scope(|scope| {
                    let _release_on_failure = ReleaseOnDrop(release.clone());
                    let state_ref = &state;
                    scope.spawn(move || {
                        assert!(!state_ref.insert_if_absent(0, rejected, None));
                    });
                    dropping_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    scope.spawn(|| {
                        let old = state.insert(2, Native::new(3, &drops)).unwrap();
                        assert_eq!(old.id, 1);
                        drop(old);
                        progress_tx.send(()).unwrap();
                    });
                    let progressed = progress_rx.recv_timeout(Duration::from_secs(5)).is_ok();
                    release.release();
                    assert!(progressed, "rejected native Drop retained the shard lock");
                });
                assert_eq!(state.read(&0, |value| value.unwrap().id), 0);
                drop(state);
                check_all_dropped_once(&drops);
            }

            #[test]
            fn all_transaction_guards_release_before_retired_native_drop() {
                let drops = drop_counts(5);
                let state = store(2, 2);
                let release = Arc::new(Gate::default());
                let (dropping_tx, dropping_rx) = mpsc::channel();
                let (progress_tx, progress_rx) = mpsc::channel();
                let mut first = Native::new(0, &drops);
                first.block = Some((dropping_tx, release.clone()));
                state.insert(0, first);
                state.insert(1, Native::new(1, &drops));
                std::thread::scope(|scope| {
                    let _release_on_failure = ReleaseOnDrop(release.clone());
                    scope.spawn(|| {
                        state
                            .transaction([0, 1], |_| {
                                ([Change::set(Native::new(2, &drops)), Change::Delete], ())
                            })
                            .unwrap();
                    });
                    dropping_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    scope.spawn(|| {
                        state
                            .transaction([1, 0], |entries| {
                                assert!(entries[0].is_none());
                                assert_eq!(entries[1].unwrap().value.id, 2);
                                (
                                    [
                                        Change::set(Native::new(3, &drops)),
                                        Change::set(Native::new(4, &drops)),
                                    ],
                                    (),
                                )
                            })
                            .unwrap();
                        progress_tx.send(()).unwrap();
                    });
                    let progressed = progress_rx.recv_timeout(Duration::from_secs(5)).is_ok();
                    release.release();
                    assert!(
                        progressed,
                        "at least one transaction guard survived into retired Drop"
                    );
                });
                drop(state);
                check_all_dropped_once(&drops);
            }

            #[test]
            fn staged_native_panic_releases_all_guards_without_publication() {
                let drops = drop_counts(5);
                let state = store(2, 2);
                state.insert(0, Native::new(0, &drops));
                state.insert(1, Native::new(1, &drops));
                let calls = AtomicUsize::new(0);
                let result = catch_unwind(AssertUnwindSafe(|| {
                    let _ = state.transaction([1, 0], |_| -> ([Change<Native>; 2], ()) {
                        calls.fetch_add(1, Ordering::Relaxed);
                        let _private_staged_owner = Change::set(Native::new(2, &drops));
                        panic!("staged transaction callback panic");
                    });
                }));
                assert!(result.is_err());
                assert_eq!(calls.load(Ordering::Relaxed), 1);
                assert_eq!(drops[2].load(Ordering::Relaxed), 1);
                assert_eq!(drops[0].load(Ordering::Relaxed), 0);
                assert_eq!(drops[1].load(Ordering::Relaxed), 0);
                state
                    .transaction([0, 1], |entries| {
                        assert_eq!(entries[0].unwrap().value.id, 0);
                        assert_eq!(entries[1].unwrap().value.id, 1);
                        (
                            [
                                Change::set(Native::new(3, &drops)),
                                Change::set(Native::new(4, &drops)),
                            ],
                            (),
                        )
                    })
                    .unwrap();
                drop(state);
                check_all_dropped_once(&drops);
            }

            #[test]
            fn duplicate_empty_same_shard_and_large_declared_sets() {
                let state = store(0, 16);
                let empty_calls = AtomicUsize::new(0);
                assert_eq!(
                    state.transaction([], |_| {
                        empty_calls.fetch_add(1, Ordering::Relaxed);
                        ([], 7)
                    }),
                    Ok(7)
                );
                assert_eq!(empty_calls.load(Ordering::Relaxed), 1);
                assert!(
                    state
                        .transaction([7, 7], |_| -> ([Change<u64>; 2], ()) {
                            panic!("duplicate callback must not run");
                        })
                        .is_err()
                );
                let keys: [u64; 257] = std::array::from_fn(|i| i as u64);
                state
                    .transaction(keys, |entries| {
                        assert!(entries.iter().all(Option::is_none));
                        (std::array::from_fn(|i| Change::set(i as u64)), ())
                    })
                    .unwrap();
                // All three distinct keys deliberately occupy one shard.
                state
                    .transaction([32, 0, 16], |entries| {
                        assert_eq!(entries.map(|value| *value.unwrap().value), [32, 0, 16]);
                        ([Change::set(320), Change::set(10), Change::Delete], ())
                    })
                    .unwrap();
                state
                    .transaction(keys, |entries| {
                        for (i, entry) in entries.iter().enumerate() {
                            let expected = match i {
                                0 => Some(10),
                                16 => None,
                                32 => Some(320),
                                _ => Some(i as u64),
                            };
                            assert_eq!(entry.map(|value| *value.value), expected);
                        }
                        (std::array::from_fn(|_| Change::Keep), ())
                    })
                    .unwrap();
            }

            #[test]
            fn exact_collision_transactions_keep_native_identity_and_drops() {
                let drops = drop_counts(65);
                let state = Store::with_hasher_and_shards(
                    0,
                    16,
                    BuildHasherDefault::<CollisionHasher>::default(),
                );
                for id in 0..64 {
                    state.insert(format!("key-{id}"), Native::new(id, &drops));
                }
                state
                    .transaction(["key-63".to_string(), "key-0".to_string()], |entries| {
                        assert_eq!(entries[0].unwrap().value.id, 63);
                        assert_eq!(entries[1].unwrap().value.id, 0);
                        ([Change::Delete, Change::set(Native::new(64, &drops))], ())
                    })
                    .unwrap();
                for id in 1..63 {
                    state.read(format!("key-{id}").as_str(), |value| {
                        let value = value.unwrap();
                        assert_eq!(value.id, id);
                        value.check();
                    });
                }
                assert!(state.read("key-63", |value| value.is_none()));
                let owned = state.remove("key-0").unwrap();
                assert_eq!(owned.id, 64);
                drop(owned);
                drop(state);
                check_all_dropped_once(&drops);
            }

            #[test]
            fn native_pair_updates_are_once_only_atomic_and_fully_reclaimed() {
                struct Version {
                    version: usize,
                    bytes: Box<[u8]>,
                    name: String,
                    drops: Arc<AtomicUsize>,
                }
                impl Version {
                    fn new(version: usize, drops: &Arc<AtomicUsize>) -> Self {
                        Self {
                            version,
                            bytes: vec![version as u8; 128].into_boxed_slice(),
                            name: version.to_string(),
                            drops: drops.clone(),
                        }
                    }
                    fn check(&self) {
                        assert_eq!(self.name, self.version.to_string());
                        assert!(self.bytes.iter().all(|&byte| byte == self.version as u8));
                    }
                }
                impl Drop for Version {
                    fn drop(&mut self) {
                        self.check();
                        self.drops.fetch_add(1, Ordering::Relaxed);
                    }
                }
                let drops = Arc::new(AtomicUsize::new(0));
                let state = store(2, 4);
                state.insert(0, Version::new(0, &drops));
                state.insert(1, Version::new(0, &drops));
                let calls = AtomicUsize::new(0);
                let start = Barrier::new(3);
                std::thread::scope(|scope| {
                    for reversed in [false, true] {
                        let state = &state;
                        let start = &start;
                        let calls = &calls;
                        let drops = &drops;
                        scope.spawn(move || {
                            let keys = if reversed { [1, 0] } else { [0, 1] };
                            start.wait();
                            for _ in 0..1000 {
                                state
                                    .transaction(keys, |entries| {
                                        calls.fetch_add(1, Ordering::Relaxed);
                                        let values = entries.map(|entry| entry.unwrap().value);
                                        for value in values {
                                            value.check();
                                        }
                                        assert_eq!(values[0].version, values[1].version);
                                        let next = values[0].version + 1;
                                        (
                                            [
                                                Change::set(Version::new(next, drops)),
                                                Change::set(Version::new(next, drops)),
                                            ],
                                            (),
                                        )
                                    })
                                    .unwrap();
                            }
                        });
                    }
                    start.wait();
                    for _ in 0..2000 {
                        state
                            .transaction([0, 1], |entries| {
                                let values = entries.map(|entry| entry.unwrap().value);
                                for value in values {
                                    value.check();
                                }
                                assert_eq!(
                                    values[0].version, values[1].version,
                                    "fractured pair observation"
                                );
                                ([Change::Keep, Change::Keep], ())
                            })
                            .unwrap();
                    }
                });
                assert_eq!(calls.load(Ordering::Relaxed), 2000);
                assert_eq!(state.read(&0, |value| value.unwrap().version), 2000);
                assert_eq!(state.read(&1, |value| value.unwrap().version), 2000);
                drop(state);
                assert_eq!(drops.load(Ordering::Relaxed), 4002);
            }
        }
    };
}

contract_suite!(stack, minimum_coordination_controls::stack::Store);
contract_suite!(fair, minimum_coordination_controls::fair::Store);
