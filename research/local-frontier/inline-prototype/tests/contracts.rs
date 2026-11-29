use local_frontier_inline::{Change, Store};
use std::collections::{HashMap, hash_map::RandomState};
use std::hash::{BuildHasherDefault, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Default)]
struct CollisionHasher;
impl Hasher for CollisionHasher {
    fn write(&mut self, _: &[u8]) {}
    fn finish(&self) -> u64 {
        0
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

struct Native {
    id: usize,
    bytes: Vec<u8>,
    drops: Arc<Vec<AtomicUsize>>,
}
impl Drop for Native {
    fn drop(&mut self) {
        self.drops[self.id].fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn collisions_growth_and_owned_native_returns_preserve_each_destructor() {
    let drops = Arc::new((0..513).map(|_| AtomicUsize::new(0)).collect::<Vec<_>>());
    {
        let store = Store::with_hasher_and_shards(
            0,
            1,
            1,
            BuildHasherDefault::<CollisionHasher>::default(),
        );
        let mut client = store.participant(0);
        let first = Native {
            id: 0,
            bytes: vec![7; 257],
            drops: drops.clone(),
        };
        let payload_address = first.bytes.as_ptr().addr();
        assert!(client.insert("key-0".to_string(), first).is_none());
        for id in 1..512 {
            client.insert(
                format!("key-{id}"),
                Native {
                    id,
                    bytes: vec![id as u8; 257],
                    drops: drops.clone(),
                },
            );
        }
        assert_eq!(client.resident_len(), 512);
        client.read("key-0", |entry| {
            let value = entry.unwrap();
            assert_eq!(value.bytes.as_ptr().addr(), payload_address);
            assert!(value.bytes.iter().all(|&b| b == 7));
        });
        let old = client
            .insert(
                "key-0".to_string(),
                Native {
                    id: 512,
                    bytes: vec![9; 31],
                    drops: drops.clone(),
                },
            )
            .unwrap();
        assert_eq!(old.id, 0);
        assert_eq!(old.bytes.as_ptr().addr(), payload_address);
        assert_eq!(drops[0].load(Ordering::Relaxed), 0);
        drop(old);
        for id in (1..512).step_by(2) {
            assert_eq!(client.remove(format!("key-{id}").as_str()).unwrap().id, id);
        }
        assert!(client.read("not-present", |value| value.is_none()));
    }
    assert!(drops.iter().all(|count| count.load(Ordering::Relaxed) == 1));
}

#[test]
fn differential_churn_matches_plain_map_under_complete_hash_collisions() {
    let store =
        Store::with_hasher_and_shards(0, 1, 1, BuildHasherDefault::<CollisionHasher>::default());
    let mut client = store.participant(0);
    let mut model = HashMap::new();
    let mut random = 43u64;
    for _ in 0..8000 {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let key = (random >> 20) & 127;
        match (random >> 40) & 3 {
            0 => assert_eq!(client.insert(key, random), model.insert(key, random)),
            1 => assert_eq!(client.remove(&key), model.remove(&key)),
            2 => {
                let expected = match model.entry(key) {
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(random);
                        true
                    }
                    std::collections::hash_map::Entry::Occupied(_) => false,
                };
                assert_eq!(client.insert_if_absent(key, random, None), expected);
            }
            _ => assert_eq!(
                client.read(&key, |value| value.copied()),
                model.get(&key).copied()
            ),
        }
    }
    assert_eq!(client.resident_len(), model.len());
}

#[test]
fn conflicting_native_updates_call_once_without_lost_writes() {
    struct Counter {
        value: usize,
        bytes: Vec<u8>,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for Counter {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }
    let drops = Arc::new(AtomicUsize::new(0));
    let calls = AtomicUsize::new(0);
    let start = Barrier::new(4);
    {
        let store = Store::with_hasher_and_shards(1, 1, 4, RandomState::new());
        store.participant(0).insert(
            1u64,
            Counter {
                value: 0,
                bytes: vec![7; 128],
                drops: drops.clone(),
            },
        );
        std::thread::scope(|scope| {
            for participant in 0..4 {
                let store = &store;
                let drops = &drops;
                let calls = &calls;
                let start = &start;
                scope.spawn(move || {
                    let mut client = store.participant(participant);
                    start.wait();
                    for _ in 0..2000 {
                        client.update(1, |entry| {
                            calls.fetch_add(1, Ordering::Relaxed);
                            let old = entry.unwrap().value;
                            assert_eq!(old.bytes.len(), 128);
                            (
                                Change::set(Counter {
                                    value: old.value + 1,
                                    bytes: vec![7; 128],
                                    drops: drops.clone(),
                                }),
                                (),
                            )
                        });
                    }
                });
            }
        });
        assert_eq!(store.participant(0).read(&1, |v| v.unwrap().value), 8000);
        assert_eq!(calls.load(Ordering::Relaxed), 8000);
    }
    assert_eq!(drops.load(Ordering::Relaxed), 8001);
}

#[test]
fn opposite_order_transactions_are_isolated_from_read_transactions() {
    let store =
        Store::with_hasher_and_shards(2, 2, 3, BuildHasherDefault::<RouteHasher>::default());
    {
        let mut client = store.participant(0);
        client.insert(0u64, 0i64);
        client.insert(1, 0);
    }
    let start = Barrier::new(3);
    std::thread::scope(|scope| {
        for participant in 0..2 {
            let store = &store;
            let start = &start;
            scope.spawn(move || {
                let mut client = store.participant(participant);
                let keys = if participant == 0 { [0, 1] } else { [1, 0] };
                start.wait();
                for _ in 0..2000 {
                    client
                        .transaction(keys, |entries| {
                            let a = *entries[0].unwrap().value;
                            let b = *entries[1].unwrap().value;
                            assert_eq!(a + b, 0);
                            ([Change::set(a + 1), Change::set(b - 1)], ())
                        })
                        .unwrap();
                }
            });
        }
        let mut client = store.participant(2);
        start.wait();
        for _ in 0..4000 {
            client
                .transaction([0, 1], |entries| {
                    assert_eq!(*entries[0].unwrap().value + *entries[1].unwrap().value, 0);
                    ([Change::Keep, Change::Keep], ())
                })
                .unwrap();
        }
    });
    let mut client = store.participant(0);
    assert_eq!(client.read(&0, |v| v.copied()), Some(0));
    assert_eq!(client.read(&1, |v| v.copied()), Some(0));
}

#[test]
fn callback_panics_release_permissions_and_publish_no_staged_changes() {
    let store = Store::with_hasher_and_shards(2, 2, 1, RandomState::new());
    let mut client = store.participant(0);
    client.insert(1, 10);
    client.insert(2, 20);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            client.update(1, |_| -> (Change<i32>, ()) { panic!("update callback") });
        }))
        .is_err()
    );
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _ = client.transaction([1, 2], |_| -> ([Change<i32>; 2], ()) {
                panic!("transaction callback")
            });
        }))
        .is_err()
    );
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            client.read(&1, |_| panic!("read callback"));
        }))
        .is_err()
    );
    assert_eq!(client.insert(1, 11), Some(10));
    assert_eq!(client.remove(&2), Some(20));
    assert!(
        client
            .transaction([1, 1], |_| -> ([Change<i32>; 2], ()) {
                panic!("duplicate callback must not run")
            })
            .is_err()
    );
    assert_eq!(client.transaction([], |_| ([], 7)), Ok(7));
}

#[test]
fn expiration_renewal_and_cleanup_match_baseline_contract() {
    let store = Store::with_hasher_and_shards(8, 1, 1, RandomState::new());
    let mut client = store.participant(0);
    let past = Instant::now() - Duration::from_secs(1);
    let future = Instant::now() + Duration::from_secs(3600);
    client.insert_until(1, 7, past);
    assert_eq!(client.read(&1, |v| v.copied()), None);
    assert_eq!(client.remove(&1), None);
    client.insert_until(1, 8, past);
    assert!(client.insert_if_absent(1, 9, None));
    assert!(!client.insert_if_absent(1, 10, None));
    client.insert_until(2, 2, past);
    client
        .transaction([1, 2], |entries| {
            assert_eq!(*entries[0].unwrap().value, 9);
            assert!(entries[1].is_none());
            ([Change::until(11, future), Change::set(12)], ())
        })
        .unwrap();
    for value in 0..1000 {
        client.insert_until(3, value, past);
        client.insert_until(3, value, future);
    }
    assert_eq!(client.sweep(1).removed, 0);
    assert_eq!(client.sweep(1).examined, 0);
    client.insert_until(4, 4, past);
    assert_eq!(client.sweep(1).removed, 1);
    assert_eq!(client.read(&3, |v| v.copied()), Some(999));
    assert_eq!(client.resident_len(), 3);
}

#[test]
fn paused_borrow_blocks_its_shard_and_allows_unrelated_shard() {
    let store =
        Store::with_hasher_and_shards(3, 2, 3, BuildHasherDefault::<RouteHasher>::default());
    {
        let mut client = store.participant(0);
        for key in 0..3u64 {
            client.insert(key, vec![key as u8; 64]);
        }
    }
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (started_tx, started_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let store = &store;
        scope.spawn(move || {
            let mut client = store.participant(0);
            client.read(&0, |value| {
                let value = value.unwrap();
                entered_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                assert!(value.iter().all(|&v| v == 0));
            });
        });
        entered_rx.recv().unwrap();
        scope.spawn(|| {
            let mut client = store.participant(1);
            started_tx.send(()).unwrap();
            client.insert(2, vec![9; 64]);
            done_tx.send(()).unwrap();
        });
        started_rx.recv().unwrap();
        assert!(matches!(
            done_rx.recv_timeout(Duration::from_millis(25)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        assert_eq!(
            store.participant(2).insert(1, vec![8; 64]).unwrap(),
            vec![1; 64]
        );
        release_tx.send(()).unwrap();
        done_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    });
}

#[test]
fn waiting_read_checks_expiration_after_admission() {
    let store = Store::with_hasher_and_shards(2, 1, 2, RandomState::new());
    {
        let mut client = store.participant(0);
        client.insert_until(1, 7, Instant::now() + Duration::from_millis(60));
        client.insert(2, 0);
    }
    let (entered_tx, entered_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            store.participant(0).update(2, |_| {
                entered_tx.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(110));
                (Change::Keep, ())
            });
        });
        entered_rx.recv().unwrap();
        assert_eq!(store.participant(1).read(&1, |v| v.copied()), None);
    });
}

#[test]
fn native_drop_runs_after_gate_reopens() {
    struct BlockingDrop {
        signal: Option<mpsc::Sender<()>>,
        release: Arc<(Mutex<bool>, Condvar)>,
    }
    impl Drop for BlockingDrop {
        fn drop(&mut self) {
            if let Some(signal) = self.signal.take() {
                signal.send(()).unwrap();
                let (lock, changed) = &*self.release;
                let mut done = lock.lock().unwrap();
                while !*done {
                    done = changed.wait(done).unwrap();
                }
            }
        }
    }
    let store = Store::with_hasher_and_shards(2, 1, 2, RandomState::new());
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let (dropping_tx, dropping_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    store.participant(0).insert(
        1,
        BlockingDrop {
            signal: Some(dropping_tx),
            release: release.clone(),
        },
    );
    std::thread::scope(|scope| {
        scope.spawn(|| {
            store.participant(0).update(1, |_| {
                (
                    Change::set(BlockingDrop {
                        signal: None,
                        release: release.clone(),
                    }),
                    (),
                )
            });
        });
        dropping_rx.recv().unwrap();
        scope.spawn(|| {
            store.participant(1).insert(
                2,
                BlockingDrop {
                    signal: None,
                    release: release.clone(),
                },
            );
            done_tx.send(()).unwrap();
        });
        let completed_before_release = done_rx.recv_timeout(Duration::from_secs(2)).is_ok();
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        assert!(
            completed_before_release,
            "native Drop kept the shard closed"
        );
    });
}

#[test]
fn participant_is_exclusive_and_reusable_after_release() {
    let store = Store::<u64, u64>::with_hasher_and_shards(1, 1, 1, RandomState::new());
    let mut first = store.participant(0);
    first.insert(1, 7);
    assert!(catch_unwind(AssertUnwindSafe(|| store.participant(0))).is_err());
    drop(first);
    assert_eq!(store.participant(0).remove(&1), Some(7));
}
