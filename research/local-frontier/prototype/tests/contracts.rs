//! Independent ordinary-contract tests. These check native ownership and
//! observable schedules rather than counting a model's internal transitions.
use local_frontier_research::{Change, DuplicateKey, Mode, Store};
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(8);
const MODES: [Mode; 3] = [Mode::Projected, Mode::Scoped, Mode::Locked];

#[derive(Default)]
struct CollisionHash;

impl Hasher for CollisionHash {
    fn write(&mut self, _: &[u8]) {}
    fn finish(&self) -> u64 {
        0
    }
}

#[derive(Default)]
struct RoutedHash(u64);

impl Hasher for RoutedHash {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = self.0.wrapping_mul(257).wrapping_add(u64::from(byte));
        }
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
    fn finish(&self) -> u64 {
        self.0.rotate_left(32)
    }
}

#[derive(Default)]
struct Ledger {
    created: AtomicUsize,
    deaths: Mutex<Vec<usize>>,
}

impl Ledger {
    fn assert_all_dead(&self) {
        let deaths = self.deaths.lock().unwrap();
        assert_eq!(deaths.len(), self.created.load(Ordering::SeqCst));
        assert_eq!(
            deaths.iter().copied().collect::<HashSet<_>>().len(),
            deaths.len()
        );
    }

    fn is_dead(&self, id: usize) -> bool {
        self.deaths.lock().unwrap().contains(&id)
    }

    fn live(&self) -> usize {
        self.created.load(Ordering::SeqCst) - self.deaths.lock().unwrap().len()
    }
}

// Deliberately non-Clone, with an owned buffer whose real bytes are inspected.
struct Native {
    id: usize,
    payload: Vec<u8>,
    ledger: Arc<Ledger>,
}

impl Native {
    fn new(ledger: &Arc<Ledger>) -> Self {
        let id = ledger.created.fetch_add(1, Ordering::SeqCst);
        Self {
            id,
            payload: vec![id as u8; 67 + id % 11],
            ledger: Arc::clone(ledger),
        }
    }

    fn check(&self) -> usize {
        assert!(self.payload.iter().all(|&byte| byte == self.id as u8));
        self.id
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.check();
        self.ledger.deaths.lock().unwrap().push(self.id);
    }
}

#[test]
fn arbitrary_keys_complete_collisions_native_churn_and_growth() {
    for mode in MODES {
        let ledger = Arc::new(Ledger::default());
        {
            let store = Store::with_hasher_and_shards(
                0,
                4,
                1,
                BuildHasherDefault::<CollisionHash>::default(),
                mode,
            );
            let mut client = store.participant(0);
            let count = 257;
            let mut expected = Vec::new();
            for key in 0..count {
                let value = Native::new(&ledger);
                expected.push(Some(value.id));
                assert!(client.insert(format!("exact-key-{key}"), value).is_none());
            }
            for round in 0..7 {
                for key in (0..count).filter(|key| (key + round) % 3 == 0) {
                    let name = format!("exact-key-{key}");
                    let old = client.remove(name.as_str()).unwrap();
                    assert_eq!(Some(old.check()), expected[key]);
                    assert_eq!(
                        client.read(name.as_str(), |value| value.map(Native::check)),
                        None
                    );
                    drop(old);
                    let value = Native::new(&ledger);
                    expected[key] = Some(value.id);
                    assert!(client.insert(name, value).is_none());
                }
                for (key, &id) in expected.iter().enumerate() {
                    let name = format!("exact-key-{key}");
                    assert_eq!(
                        client.read(name.as_str(), |value| value.map(Native::check)),
                        id
                    );
                }
                assert_eq!(
                    client.read("same-hash-but-absent", |value| value.map(Native::check)),
                    None
                );
            }
            // Drop a fully populated native map as well as all individually
            // removed values; exact destruction must cover both ownership paths.
        }
        ledger.assert_all_dead();
    }
}

#[test]
fn once_called_updates_and_transactions_do_not_publish_on_callback_panic() {
    for mode in MODES {
        let store = Store::with_hasher_and_shards(
            0,
            4,
            1,
            BuildHasherDefault::<RoutedHash>::default(),
            mode,
        );
        let mut client = store.participant(0);
        client.insert(0u64, 7u64);
        client.insert(1u64, 9u64);
        let calls = AtomicUsize::new(0);
        let result = client.update(0, |entry| {
            calls.fetch_add(1, Ordering::SeqCst);
            (Change::set(*entry.unwrap().value + 1), 31)
        });
        assert_eq!(result, 31);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let failed = catch_unwind(AssertUnwindSafe(|| {
            client.transaction([0, 1], |entries| -> ([Change<u64>; 2], ()) {
                assert_eq!(*entries[0].unwrap().value, 8);
                assert_eq!(*entries[1].unwrap().value, 9);
                calls.fetch_add(1, Ordering::SeqCst);
                panic!("deliberate staged callback panic");
            })
        }));
        assert!(failed.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(client.read(&0, |value| value.copied()), Some(8));
        assert_eq!(client.read(&1, |value| value.copied()), Some(9));
        assert_eq!(
            client.transaction([0, 0], |_| -> ([Change<u64>; 2], ()) {
                panic!("duplicate keys must be rejected before callback")
            }),
            Err(DuplicateKey)
        );
        assert_eq!(client.transaction([], |_| ([], 99)), Ok(99));

        let result = client
            .transaction([1, 0], |entries| {
                calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(*entries[0].unwrap().value, 9);
                assert_eq!(*entries[1].unwrap().value, 8);
                ([Change::set(90), Change::set(80)], 42)
            })
            .unwrap();
        assert_eq!(result, 42);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }
}

#[test]
fn projected_paused_value_does_not_block_other_key_in_same_shard() {
    let ledger = Arc::new(Ledger::default());
    {
        let store = Store::with_hasher_and_shards(
            0,
            1,
            3,
            BuildHasherDefault::<CollisionHash>::default(),
            Mode::Projected,
        );
        {
            let mut client = store.participant(0);
            client.insert(String::from("held"), Native::new(&ledger));
            client.insert(String::from("other"), Native::new(&ledger));
        }
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        thread::scope(|scope| {
            let reader_store = &store;
            scope.spawn(move || {
                let mut client = reader_store.participant(0);
                client.read("held", |value| {
                    let value = value.unwrap();
                    let id = value.check();
                    entered_tx.send(id).unwrap();
                    release_rx.recv().unwrap();
                    assert_eq!(value.check(), id);
                });
            });
            let held_id = entered_rx.recv_timeout(TIMEOUT).unwrap();
            scope.spawn(|| {
                let mut client = store.participant(1);
                let old = client
                    .insert(String::from("other"), Native::new(&ledger))
                    .unwrap();
                drop(old);
                done_tx.send(()).unwrap();
            });
            let progress = done_rx.recv_timeout(TIMEOUT);
            assert!(!ledger.is_dead(held_id));
            release_tx.send(()).unwrap();
            assert!(
                progress.is_ok(),
                "unrelated same-shard update waited on projected borrow"
            );
        });
    }
    ledger.assert_all_dead();
}

#[test]
fn projected_replacement_publishes_but_waits_for_exact_borrow_before_owned_return() {
    let ledger = Arc::new(Ledger::default());
    {
        let store = Store::with_hasher_and_shards(
            0,
            1,
            4,
            BuildHasherDefault::<CollisionHash>::default(),
            Mode::Projected,
        );
        let initial = Native::new(&ledger);
        let old_id = initial.id;
        {
            let mut client = store.participant(0);
            client.insert(1u64, initial);
            client.insert(2, Native::new(&ledger));
        }
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (returned_tx, returned_rx) = mpsc::channel();
        let (observed_tx, observed_rx) = mpsc::channel();
        thread::scope(|scope| {
            let reader_store = &store;
            scope.spawn(move || {
                let mut client = reader_store.participant(0);
                client.read(&1, |value| {
                    let value = value.unwrap();
                    assert_eq!(value.check(), old_id);
                    entered_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    assert_eq!(value.check(), old_id);
                });
            });
            entered_rx.recv_timeout(TIMEOUT).unwrap();
            scope.spawn(|| {
                let mut client = store.participant(1);
                let old = client.insert(1, Native::new(&ledger)).unwrap();
                returned_tx.send(old).unwrap();
            });
            scope.spawn(|| {
                let mut client = store.participant(2);
                let until = Instant::now() + TIMEOUT;
                while Instant::now() < until {
                    let current = client.read(&1, |value| value.unwrap().check());
                    if current != old_id {
                        observed_tx.send(current).unwrap();
                        return;
                    }
                    thread::yield_now();
                }
            });
            let publication = observed_rx.recv_timeout(TIMEOUT);
            let premature_return = returned_rx.try_recv();
            let prematurely_dead = ledger.is_dead(old_id);
            // The old projected reader and its replacement's pending death stay
            // alive throughout 4,096 complete same-shard unrelated updates.
            // Retained native state must be two current values plus exactly
            // that one old value, independent of update history length.
            let history_counts_valid = if publication.is_ok() {
                let mut client = store.participant(3);
                let mut valid = ledger.live() == 3;
                for _ in 0..4_096 {
                    client.update(2, |entry| {
                        entry.unwrap().value.check();
                        (Change::set(Native::new(&ledger)), ())
                    });
                    valid &= ledger.live() == 3;
                }
                valid
            } else {
                false
            };
            // Release even on assertion failure so the negative witness does
            // not leave the test's own reader parked forever.
            release_tx.send(()).unwrap();
            assert!(
                publication.is_ok(),
                "new state not visible while old native borrow remains"
            );
            assert!(matches!(premature_return, Err(mpsc::TryRecvError::Empty)));
            assert!(!prematurely_dead);
            assert!(
                history_counts_valid,
                "native retention grew with unrelated history"
            );
            let old = returned_rx.recv_timeout(TIMEOUT).unwrap();
            assert_eq!(old.check(), old_id);
            drop(old);
            assert!(ledger.is_dead(old_id));
            assert_eq!(ledger.live(), 2);
        });
    }
    ledger.assert_all_dead();
}

#[test]
fn conflicting_writers_and_cross_shard_transactions_preserve_pairs() {
    for mode in MODES {
        let store = Store::with_hasher_and_shards(
            2,
            4,
            6,
            BuildHasherDefault::<RoutedHash>::default(),
            mode,
        );
        {
            let mut client = store.participant(0);
            client.insert(0u64, 0u64);
            client.insert(1u64, 0u64);
        }
        let start = Barrier::new(5);
        let calls = AtomicUsize::new(0);
        thread::scope(|scope| {
            for writer in 0..4 {
                let store = &store;
                let start = &start;
                let calls = &calls;
                scope.spawn(move || {
                    let mut client = store.participant(writer);
                    start.wait();
                    for round in 0..500 {
                        let keys = if (writer + round) % 2 == 0 {
                            [0, 1]
                        } else {
                            [1, 0]
                        };
                        client
                            .transaction(keys, |entries| {
                                calls.fetch_add(1, Ordering::SeqCst);
                                let a = *entries[0].unwrap().value;
                                let b = *entries[1].unwrap().value;
                                assert_eq!(a, b);
                                ([Change::set(a + 1), Change::set(b + 1)], ())
                            })
                            .unwrap();
                    }
                });
            }
            scope.spawn(|| {
                let mut client = store.participant(4);
                start.wait();
                for _ in 0..1_000 {
                    client
                        .transaction([0, 1], |entries| {
                            assert_eq!(*entries[0].unwrap().value, *entries[1].unwrap().value);
                            ([Change::Keep, Change::Keep], ())
                        })
                        .unwrap();
                }
            });
        });
        assert_eq!(calls.load(Ordering::SeqCst), 2_000);
        let mut client = store.participant(0);
        assert_eq!(client.read(&0, |value| value.copied()), Some(2_000));
        assert_eq!(client.read(&1, |value| value.copied()), Some(2_000));
    }
}

#[test]
fn expired_entries_are_absent_from_update_read_remove_and_transaction() {
    for mode in MODES {
        let store = Store::with_hasher_and_shards(
            2,
            4,
            1,
            BuildHasherDefault::<RoutedHash>::default(),
            mode,
        );
        let mut client = store.participant(0);
        let expired = Instant::now();
        client.update(0u64, |_| (Change::until(10u64, expired), ()));
        assert_eq!(client.read(&0, |value| value.copied()), None);
        assert_eq!(client.remove(&0), None);
        client.update(0, |_| (Change::until(11, expired), ()));
        client.update(1, |_| (Change::until(12, expired), ()));
        client
            .transaction([0, 1], |entries| {
                assert!(entries.iter().all(Option::is_none));
                ([Change::set(20), Change::set(21)], ())
            })
            .unwrap();
        assert_eq!(client.read(&0, |value| value.copied()), Some(20));
        assert_eq!(client.read(&1, |value| value.copied()), Some(21));
        client.update(0, |_| (Change::until(22, expired), ()));
        client.update(0, |entry| {
            assert!(entry.is_none());
            (Change::set(23), ())
        });
        assert_eq!(client.remove(&0), Some(23));
    }
}

#[test]
fn renewal_and_sweep_consume_only_current_native_owners() {
    for mode in MODES {
        let ledger = Arc::new(Ledger::default());
        {
            let store = Store::with_hasher_and_shards(
                0,
                1,
                1,
                BuildHasherDefault::<CollisionHash>::default(),
                mode,
            );
            let mut client = store.participant(0);
            let due = Instant::now();
            let original = Native::new(&ledger);
            let old_id = original.id;
            client.insert_until(0u64, original, due);
            assert_eq!(client.resident_len(), 1);
            let live = Native::new(&ledger);
            let live_id = live.id;
            assert!(client.insert(0, live).is_none());
            assert!(ledger.is_dead(old_id));
            assert_eq!(client.sweep(1).removed, 0);
            assert_eq!(
                client.read(&0, |value| value.map(Native::check)),
                Some(live_id)
            );
            assert!(!ledger.is_dead(live_id));
            for key in 1..=31u64 {
                client.insert_until(key, Native::new(&ledger), due);
            }
            assert_eq!(client.sweep(0).removed, 0);
            assert_eq!(client.sweep(1).removed, 31);
            assert_eq!(client.resident_len(), 1);
            assert_eq!(client.sweep(1).removed, 0);
        }
        ledger.assert_all_dead();
    }
}

#[test]
fn native_staged_births_are_destroyed_on_callback_unwind() {
    for mode in MODES {
        let ledger = Arc::new(Ledger::default());
        {
            let store = Store::with_hasher_and_shards(
                0,
                2,
                1,
                BuildHasherDefault::<RoutedHash>::default(),
                mode,
            );
            let mut client = store.participant(0);
            let first = Native::new(&ledger);
            let first_id = first.id;
            let second = Native::new(&ledger);
            let second_id = second.id;
            client.insert(0u64, first);
            client.insert(1u64, second);
            let failed = catch_unwind(AssertUnwindSafe(|| {
                client.transaction([0, 1], |entries| -> ([Change<Native>; 2], ()) {
                    assert_eq!(entries[0].unwrap().value.check(), first_id);
                    assert_eq!(entries[1].unwrap().value.check(), second_id);
                    let _private_a = Change::set(Native::new(&ledger));
                    let _private_b = Change::set(Native::new(&ledger));
                    panic!("private native births must unwind before publication");
                })
            }));
            assert!(failed.is_err());
            assert_eq!(
                client.read(&0, |value| value.map(Native::check)),
                Some(first_id)
            );
            assert_eq!(
                client.read(&1, |value| value.map(Native::check)),
                Some(second_id)
            );
            assert_eq!(ledger.deaths.lock().unwrap().len(), 2);
        }
        ledger.assert_all_dead();
    }
}

struct SlowDrop {
    entered: Option<mpsc::Sender<()>>,
    release: Option<Arc<Mutex<mpsc::Receiver<()>>>>,
}

impl Drop for SlowDrop {
    fn drop(&mut self) {
        if let Some(entered) = &self.entered {
            entered.send(()).unwrap();
            self.release
                .as_ref()
                .unwrap()
                .lock()
                .unwrap()
                .recv()
                .unwrap();
        }
    }
}

#[test]
fn slow_native_drop_holds_no_directory_gate() {
    for mode in MODES {
        let store = Store::with_hasher_and_shards(
            2,
            1,
            3,
            BuildHasherDefault::<CollisionHash>::default(),
            mode,
        );
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (read_tx, read_rx) = mpsc::channel();
        {
            let mut client = store.participant(0);
            client.insert(
                0u64,
                SlowDrop {
                    entered: Some(entered_tx),
                    release: Some(Arc::new(Mutex::new(release_rx))),
                },
            );
            client.insert(
                1,
                SlowDrop {
                    entered: None,
                    release: None,
                },
            );
        }
        thread::scope(|scope| {
            scope.spawn(|| {
                let mut client = store.participant(0);
                client.update(0, |_| (Change::Delete, ()));
            });
            let reached_drop = entered_rx.recv_timeout(TIMEOUT);
            if reached_drop.is_ok() {
                scope.spawn(|| {
                    let mut client = store.participant(1);
                    client.read(&1, |value| assert!(value.is_some()));
                    read_tx.send(()).unwrap();
                });
            }
            let progress = if reached_drop.is_ok() {
                read_rx.recv_timeout(TIMEOUT)
            } else {
                Err(mpsc::RecvTimeoutError::Disconnected)
            };
            release_tx.send(()).unwrap();
            assert!(reached_drop.is_ok(), "retirement never reached Drop");
            assert!(progress.is_ok(), "native Drop retained directory gate");
        });
    }
}
