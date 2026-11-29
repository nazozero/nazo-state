use nazo_state::{Change, Store};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Barrier,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

#[test]
fn native_values_need_neither_clone_nor_serialization() {
    struct Native {
        bytes: Box<[u8]>,
        count: u64,
    }
    let store = Store::new();
    let value = Native {
        bytes: vec![7; 4096].into_boxed_slice(),
        count: 9,
    };
    let ptr = value.bytes.as_ptr();
    assert!(store.insert("a".to_string(), value).is_none());
    store.read("a", |v| {
        let v = v.unwrap();
        assert_eq!(v.bytes.as_ptr(), ptr);
        assert_eq!(v.count, 9);
    });
    let value = store.remove("a").unwrap();
    assert_eq!(value.bytes.as_ptr(), ptr);
    assert!(store.remove("a").is_none());
}

#[test]
fn expired_entries_are_absent_to_every_operation() {
    let store = Store::with_shards(0, 4);
    let past = Instant::now() - Duration::from_secs(1);
    store.insert_until(1, 3, past);
    assert_eq!(store.read(&1, |v| v.copied()), None);
    assert_eq!(store.resident_len(), 1);
    assert_eq!(store.remove(&1), None);
    store.insert_until(1, 3, past);
    assert!(store.insert_if_absent(1, 4, None));
    assert!(!store.insert_if_absent(1, 5, None));
    assert_eq!(store.read(&1, |v| v.copied()), Some(4));
    store.insert_until(2, 8, past);
    store.update(2, |entry| {
        assert!(entry.is_none());
        (Change::set(9), ())
    });
    store.insert_until(3, 10, past);
    store
        .transaction([3, 4], |entries| {
            assert!(entries.iter().all(Option::is_none));
            ([Change::set(11), Change::set(12)], ())
        })
        .unwrap();
    store.insert_until(5, 13, past);
    assert_eq!(store.sweep(usize::MAX).removed, 1);
    assert_eq!(store.resident_len(), 4);
}

#[test]
fn sweep_cannot_remove_renewed_values_and_has_no_timer_backlog() {
    let store = Store::with_shards(1, 1);
    let past = Instant::now() - Duration::from_secs(1);
    let future = Instant::now() + Duration::from_secs(3600);
    for i in 0..10_000 {
        store.insert_until(1, i, past);
        store.insert_until(1, i, future);
    }
    assert_eq!(store.sweep(1).removed, 0);
    assert_eq!(store.resident_len(), 1);
    assert_eq!(store.read(&1, |v| v.copied()), Some(9999));
    assert_eq!(store.sweep(1).examined, 0);
}

#[test]
fn unready_sweep_does_not_wait_for_an_unrelated_callback() {
    for finite in [false, true] {
        let store = Store::with_shards(1, 1);
        if finite {
            store.insert_until(1, 7, Instant::now() + Duration::from_secs(3600));
        } else {
            store.insert(1, 7);
        }
        let (held_tx, held_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (swept_tx, swept_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let store_ref = &store;
            scope.spawn(move || {
                store_ref.update(1, |_| {
                    held_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    (Change::Keep, ())
                });
            });
            held_rx.recv().unwrap();
            scope.spawn(|| swept_tx.send(store.sweep(1)).unwrap());
            let swept = swept_rx.recv_timeout(Duration::from_secs(1));
            release_tx.send(()).unwrap();
            assert_eq!(swept.unwrap().examined, 0);
        });
        assert_eq!(store.read(&1, |v| v.copied()), Some(7));
    }
}

#[test]
fn concurrent_sweeps_and_deadline_changes_keep_exact_native_state() {
    let store = Store::with_shards(0, 4);
    let past = Instant::now() - Duration::from_secs(1);
    let future = Instant::now() + Duration::from_secs(3600);
    std::thread::scope(|scope| {
        for worker in 0..4 {
            let store_ref = &store;
            scope.spawn(move || {
                // Each worker owns its keys, while cleanup competes on every shard.
                for round in 0..1000 {
                    let a = worker * 2;
                    let b = a + 1;
                    store_ref.insert_until(a, round, past);
                    store_ref
                        .transaction([a, b], |entries| {
                            assert!(entries[0].is_none());
                            (
                                [Change::until(round, future), Change::until(round, past)],
                                (),
                            )
                        })
                        .unwrap();
                    assert_eq!(store_ref.read(&a, |v| v.copied()), Some(round));
                    store_ref.sweep(4);
                    assert_eq!(store_ref.read(&a, |v| v.copied()), Some(round));
                    assert_eq!(store_ref.read(&b, |v| v.copied()), None);
                }
            });
        }
        for _ in 0..2 {
            scope.spawn(|| {
                for _ in 0..4000 {
                    store.sweep(4);
                }
            });
        }
    });
    store.sweep(4);
    assert_eq!(store.resident_len(), 4);
    for worker in 0..4 {
        assert_eq!(store.read(&(worker * 2), |v| v.copied()), Some(999));
    }
}

#[test]
fn callback_panic_leaves_all_values_unchanged() {
    let store = Store::new();
    store.insert(1, 10);
    store.insert(2, 20);
    assert!(
        catch_unwind(AssertUnwindSafe(
            || store.update(1, |_| -> (Change<i32>, ()) { panic!("update failed") })
        ))
        .is_err()
    );
    assert!(
        catch_unwind(AssertUnwindSafe(|| store.transaction(
            [1, 2],
            |_| -> ([Change<i32>; 2], ()) {
                let _staged = Change::set(42);
                panic!("transaction failed")
            }
        )))
        .is_err()
    );
    assert_eq!(store.read(&1, |v| v.copied()), Some(10));
    assert_eq!(store.read(&2, |v| v.copied()), Some(20));
    store.insert(1, 11);
    assert_eq!(store.read(&1, |v| v.copied()), Some(11));
}

#[test]
fn duplicate_transaction_keys_are_rejected_before_callback() {
    let store = Store::<u64, u64>::new();
    assert!(
        store
            .transaction([1, 1], |_| -> ([Change<u64>; 2], ()) {
                panic!("must not run")
            })
            .is_err()
    );
    assert_eq!(store.transaction([], |_| ([], 7)), Ok(7));
}

#[test]
fn updates_execute_once_and_do_not_lose_writes() {
    let store = Store::new();
    store.insert(1, 0usize);
    let calls = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..5000 {
                    store.update(1, |entry| {
                        calls.fetch_add(1, Ordering::Relaxed);
                        (Change::set(*entry.unwrap().value + 1), ())
                    });
                }
            });
        }
    });
    assert_eq!(store.read(&1, |v| v.copied()), Some(40_000));
    assert_eq!(calls.load(Ordering::Relaxed), 40_000);
}

#[test]
fn concurrent_claim_and_consume_have_one_winner() {
    let store = Store::new();
    let start = Barrier::new(16);
    let winners: usize = std::thread::scope(|s| {
        let handles: Vec<_> = (0..16)
            .map(|i| {
                let start = &start;
                let store = &store;
                s.spawn(move || {
                    start.wait();
                    usize::from(store.insert_if_absent(1, i, None))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).sum()
    });
    assert_eq!(winners, 1);
    let winners: usize = std::thread::scope(|s| {
        let handles: Vec<_> = (0..16)
            .map(|_| {
                s.spawn(|| {
                    start.wait();
                    usize::from(store.remove(&1).is_some())
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).sum()
    });
    assert_eq!(winners, 1);
}

#[test]
fn opposite_order_transactions_are_isolated_from_read_transactions() {
    let store = Store::new();
    store.insert(1, 0i64);
    store.insert(2, 0i64);
    std::thread::scope(|s| {
        for reverse in [false, true] {
            let store = &store;
            s.spawn(move || {
                for _ in 0..5000 {
                    let keys = if reverse { [2, 1] } else { [1, 2] };
                    store
                        .transaction(keys, |e| {
                            (
                                [
                                    Change::set(*e[0].unwrap().value + 1),
                                    Change::set(*e[1].unwrap().value - 1),
                                ],
                                (),
                            )
                        })
                        .unwrap();
                }
            });
        }
        s.spawn(|| {
            for _ in 0..5000 {
                store
                    .transaction([1, 2], |e| {
                        assert_eq!(*e[0].unwrap().value + *e[1].unwrap().value, 0);
                        ([Change::Keep, Change::Keep], ())
                    })
                    .unwrap();
            }
        });
    });
    assert_eq!(store.read(&1, |v| v.copied()), Some(0));
    assert_eq!(store.read(&2, |v| v.copied()), Some(0));
}

#[test]
fn waiting_reads_check_expiry_after_acquiring_the_lock() {
    let store = Store::with_shards(1, 1);
    let deadline = Instant::now() + Duration::from_millis(40);
    store.insert_until(1, 7, deadline);
    let (ready_tx, ready_rx) = mpsc::channel();
    std::thread::scope(|s| {
        s.spawn(|| {
            store.update(1, |_| {
                ready_tx.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(70));
                (Change::Keep, ())
            })
        });
        ready_rx.recv().unwrap();
        assert_eq!(store.read(&1, |v| v.copied()), None);
    });
}

#[derive(Default)]
struct CollisionHasher;
impl Hasher for CollisionHasher {
    fn finish(&self) -> u64 {
        0
    }
    fn write(&mut self, _: &[u8]) {}
}

#[test]
fn hash_collisions_preserve_key_identity() {
    let store =
        Store::with_hasher_and_shards(0, 8, BuildHasherDefault::<CollisionHasher>::default());
    for k in 0..128 {
        store.insert(k, k * 2);
    }
    for k in 0..128 {
        assert_eq!(store.read(&k, |v| v.copied()), Some(k * 2));
    }
    store
        .transaction([1, 2], |_| ([Change::Delete, Change::set(99)], ()))
        .unwrap();
    assert_eq!(store.remove(&1), None);
    assert_eq!(store.remove(&2), Some(99));
}

#[test]
fn deterministic_operations_match_a_sequential_model_across_growth() {
    let store = Store::with_shards(0, 4);
    let mut model = HashMap::new();
    let mut random = 0x1234_5678_9abc_def0u64;
    for _ in 0..50_000 {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        let key = random % 1024;
        match (random >> 24) % 4 {
            0 => {
                assert_eq!(store.insert(key, random), model.insert(key, random));
            }
            1 => {
                assert_eq!(store.remove(&key), model.remove(&key));
            }
            2 => {
                let expected =
                    if let std::collections::hash_map::Entry::Vacant(e) = model.entry(key) {
                        e.insert(random);
                        true
                    } else {
                        false
                    };
                assert_eq!(store.insert_if_absent(key, random, None), expected);
            }
            _ => {
                assert_eq!(store.read(&key, |v| v.copied()), model.get(&key).copied());
            }
        }
    }
    assert_eq!(store.resident_len(), model.len());
    for k in 0..1024 {
        assert_eq!(store.read(&k, |v| v.copied()), model.get(&k).copied());
    }
}

#[test]
fn transactions_match_a_model_through_growth_deletion_and_expiry() {
    fn check<S: std::hash::BuildHasher>(hasher: S, shards: usize) {
        let store = Store::with_hasher_and_shards(0, shards, hasher);
        let mut model = HashMap::<u64, (u64, bool)>::new();
        let past = Instant::now() - Duration::from_secs(1);
        let future = Instant::now() + Duration::from_secs(3600);
        let mut random = 0x1234_5678_9abc_def0u64;
        let mut callbacks = 0;
        for step in 0..1024 {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let key_space = if step < 256 { 32 } else { 512 };
            let keys: [_; 4] =
                std::array::from_fn(|i| random.wrapping_add(i as u64 * 13) % key_space);
            let modes: [_; 4] = std::array::from_fn(|i| (random >> (i * 8)) % 5);
            let expected = keys.map(|key| {
                model
                    .get(&key)
                    .and_then(|&(value, expired)| (!expired).then_some(value))
            });
            let changes = std::array::from_fn(|i| match modes[i] {
                0 => Change::Keep,
                1 => Change::Delete,
                2 => Change::until(random, past),
                3 => Change::until(random, future),
                _ => Change::set(random),
            });
            store
                .transaction(keys, |entries| {
                    callbacks += 1;
                    assert_eq!(entries.map(|entry| entry.map(|e| *e.value)), expected);
                    (changes, ())
                })
                .unwrap();
            for (i, key) in keys.into_iter().enumerate() {
                match modes[i] {
                    0 => {}
                    1 => {
                        model.remove(&key);
                    }
                    mode => {
                        model.insert(key, (random, mode == 2));
                    }
                }
            }
            assert_eq!(store.resident_len(), model.len());
            for key in keys {
                assert_eq!(
                    store.read(&key, |v| v.copied()),
                    model
                        .get(&key)
                        .and_then(|&(value, expired)| (!expired).then_some(value))
                );
            }
        }
        assert_eq!(callbacks, 1024);
    }
    for shards in [1, 4] {
        check(
            BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default(),
            shards,
        );
        check(BuildHasherDefault::<CollisionHasher>::default(), shards);
    }
}

#[test]
fn transaction_replacement_and_deletion_drop_after_all_shards_unlock() {
    use std::sync::Arc;
    struct Value {
        number: u64,
        drops: Arc<AtomicUsize>,
        blocked: Option<(Arc<Barrier>, Arc<Barrier>)>,
    }
    impl Drop for Value {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
            if let Some((entered, release)) = &self.blocked {
                entered.wait();
                release.wait();
            }
        }
    }
    let store = Store::with_shards(0, 4);
    let drops = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let value = |number, blocked| Value {
        number,
        drops: drops.clone(),
        blocked,
    };
    store.insert(1, value(10, Some((entered.clone(), release.clone()))));
    store.insert(2, value(20, None));
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            store
                .transaction([1, 2, 3], |_| {
                    (
                        [
                            Change::set(value(11, None)),
                            Change::Delete,
                            Change::set(value(30, None)),
                        ],
                        (),
                    )
                })
                .unwrap();
        });
        entered.wait();
        scope.spawn(|| {
            let observed = store
                .transaction([1, 2, 3], |entries| {
                    (
                        [Change::Keep, Change::Keep, Change::Keep],
                        entries.map(|entry| entry.map(|e| e.value.number)),
                    )
                })
                .unwrap();
            done_tx.send(observed).unwrap();
        });
        let observed = done_rx.recv_timeout(Duration::from_secs(1));
        release.wait();
        assert_eq!(observed.unwrap(), [Some(11), None, Some(30)]);
    });
    assert_eq!(drops.load(Ordering::Relaxed), 2);
    drop(store);
    assert_eq!(drops.load(Ordering::Relaxed), 4);
}

#[test]
fn expiration_drops_values_after_releasing_the_shard() {
    struct Value {
        blocked: Option<(std::sync::Arc<Barrier>, std::sync::Arc<Barrier>)>,
    }
    impl Drop for Value {
        fn drop(&mut self) {
            if let Some((entered, release)) = &self.blocked {
                entered.wait();
                release.wait();
            }
        }
    }
    let store = Store::with_shards(1, 1);
    let entered = std::sync::Arc::new(Barrier::new(2));
    let release = std::sync::Arc::new(Barrier::new(2));
    store.insert_until(
        1,
        Value {
            blocked: Some((entered.clone(), release.clone())),
        },
        Instant::now(),
    );
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::scope(|s| {
        s.spawn(|| store.sweep(1));
        entered.wait();
        s.spawn(|| {
            store.insert(2, Value { blocked: None });
            done_tx.send(()).unwrap();
        });
        let completed_while_drop_blocked = done_rx.recv_timeout(Duration::from_secs(1)).is_ok();
        release.wait();
        assert!(
            completed_while_drop_blocked,
            "expired Drop retained the shard lock"
        );
    });
}

#[test]
fn prepared_reads_follow_growth_replacement_expiry_and_reinsertion() {
    let store = Store::with_shards(0, 1);
    let other = Store::with_shards(0, 1);
    let key = "stable";
    let prepared = store.prepare_read(key);
    assert_eq!(prepared.read(|v| v.copied()), None);
    store.insert(key.to_string(), 7);
    other.insert(key.to_string(), 99);
    for i in 0..10_000 {
        store.insert(format!("grow-{i}"), i);
    }
    assert_eq!(prepared.read(|v| v.copied()), Some(7));
    store.insert(key.to_string(), 8);
    assert_eq!(prepared.read(|v| v.copied()), Some(8));
    store.insert_until(key.to_string(), 9, Instant::now());
    assert_eq!(prepared.read(|v| v.copied()), None);
    store.sweep(1);
    assert_eq!(prepared.read(|v| v.copied()), None);
    store.insert(key.to_string(), 10);
    assert_eq!(prepared.read(|v| v.copied()), Some(10));
    assert_eq!(store.remove(key), Some(10));
    assert_eq!(prepared.read(|v| v.copied()), None);
}

#[test]
fn prepared_queries_hash_once_without_bypassing_collision_checks() {
    use std::hash::Hash;
    use std::sync::Arc;
    struct Key {
        id: usize,
        calls: Arc<AtomicUsize>,
    }
    impl PartialEq for Key {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }
    impl Eq for Key {}
    impl Hash for Key {
        fn hash<H: Hasher>(&self, hasher: &mut H) {
            self.calls.fetch_add(1, Ordering::Relaxed);
            self.id.hash(hasher);
        }
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let store =
        Store::with_hasher_and_shards(0, 1, BuildHasherDefault::<CollisionHasher>::default());
    store.insert(
        Key {
            id: 1,
            calls: calls.clone(),
        },
        7,
    );
    store.insert(
        Key {
            id: 2,
            calls: calls.clone(),
        },
        9,
    );
    let query = Key {
        id: 1,
        calls: calls.clone(),
    };
    let prepared = store.prepare_read(&query);
    let after_prepare = calls.load(Ordering::Relaxed);
    for _ in 0..100 {
        assert_eq!(prepared.read(|v| v.copied()), Some(7));
    }
    assert_eq!(calls.load(Ordering::Relaxed), after_prepare);
}
