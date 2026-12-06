use nazo_state::{Change, MAX_READ_KEYS, Store};
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Routed(u64);

impl Hasher for Routed {
    fn write(&mut self, _bytes: &[u8]) {
        unreachable!("the fixture hashes u64 keys exclusively")
    }

    fn write_u64(&mut self, key: u64) {
        self.0 = (key << 32) | key;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

#[test]
fn all_arities_preserve_positions_at_both_store_shard_extremes() {
    assert_eq!(MAX_READ_KEYS, 64);
    for shards in [1, 65536] {
        let store =
            Store::with_hasher_and_shards(0, shards, BuildHasherDefault::<Routed>::default());
        let keys: Vec<u64> = (0..64).map(|i| 65535 - 1021 * i).collect();
        for key in &keys {
            if key % 3 != 0 {
                store.insert(*key, *key + 1);
            }
        }
        let queries: Vec<_> = keys.iter().collect();
        for end in 0..=MAX_READ_KEYS {
            let mut called = false;
            store
                .read_many_dyn(&queries[..end], |values| {
                    called = true;
                    assert_eq!(values.len(), end);
                    for (&key, value) in keys.iter().zip(values) {
                        assert_eq!(value.copied(), (key % 3 != 0).then_some(key + 1));
                    }
                })
                .unwrap();
            assert!(called);
        }
        let too_many = vec![&keys[0]; MAX_READ_KEYS + 1];
        assert!(
            store
                .read_many_dyn(&too_many, |_| panic!("called for oversize input"))
                .is_err()
        );
    }
}

#[derive(PartialEq, Eq)]
struct Collision(u64);

impl Hash for Collision {
    fn hash<H: Hasher>(&self, state: &mut H) {
        7_u64.hash(state);
    }
}

#[test]
fn duplicate_runs_hash_and_lookup_once_per_distinct_key_then_expand_in_original_order() {
    #[derive(Default)]
    struct Counts {
        hashes: AtomicUsize,
        dedup_eq: AtomicUsize,
        resident_eq: AtomicUsize,
    }
    struct Observed {
        id: u64,
        // A query and a stored key with the same id always compare equal.
        query: bool,
        counts: Arc<Counts>,
    }
    impl Hash for Observed {
        fn hash<H: Hasher>(&self, state: &mut H) {
            if self.query {
                self.counts.hashes.fetch_add(1, Ordering::Relaxed);
            }
            self.id.hash(state);
        }
    }
    impl PartialEq for Observed {
        fn eq(&self, other: &Self) -> bool {
            if self.query && other.query {
                self.counts.dedup_eq.fetch_add(1, Ordering::Relaxed);
            } else if self.query || other.query {
                self.counts.resident_eq.fetch_add(1, Ordering::Relaxed);
            }
            self.id == other.id
        }
    }
    impl Eq for Observed {}

    // One resident per routed shard makes every table lookup perform one
    // resident/query Eq, independently of any input-only deduplication.
    let store = Store::with_hasher_and_shards(64, 64, BuildHasherDefault::<Routed>::default());
    let counts = Arc::new(Counts::default());
    let observed = |id, query| Observed {
        id,
        query,
        counts: Arc::clone(&counts),
    };
    for id in 0..64 {
        store.insert(observed(id, false), id);
    }
    for (ids, expected_unique, expected_dedup) in [
        (vec![1], 1, 0),
        (vec![1, 1], 1, 1),
        (vec![2, 1], 2, 1),
        (vec![1, 1, 2, 2, 3], 3, 6),
        (vec![1; 64], 1, 63),
        ((0..64).collect(), 64, 2016),
    ] {
        counts.hashes.store(0, Ordering::Relaxed);
        counts.dedup_eq.store(0, Ordering::Relaxed);
        counts.resident_eq.store(0, Ordering::Relaxed);
        let queries: Vec<_> = ids.iter().map(|&id| observed(id, true)).collect();
        let borrowed: Vec<_> = queries.iter().collect();
        store
            .read_many_dyn(&borrowed, |values| {
                let actual: Vec<_> = values.iter().map(|value| *value.unwrap()).collect();
                assert_eq!(actual, ids);
            })
            .unwrap();
        assert_eq!(counts.hashes.load(Ordering::Relaxed), expected_unique);
        assert_eq!(counts.resident_eq.load(Ordering::Relaxed), expected_unique);
        assert_eq!(counts.dedup_eq.load(Ordering::Relaxed), expected_dedup);
    }
}

#[test]
fn full_hash_collisions_distinguish_keys_and_return_shared_non_clone_borrows() {
    struct Owner(Box<u64>);
    let store = Store::with_shards(4, 2);
    store.insert(Collision(1), Owner(Box::new(71)));
    store.insert(Collision(2), Owner(Box::new(72)));
    let a = Collision(1);
    let b = Collision(2);
    let another_a = Collision(1);
    let missing = Collision(3);
    let address = store.read(&a, |v| std::ptr::from_ref(v.unwrap()) as usize);
    store
        .read_many_dyn(&[&b, &a, &missing, &another_a, &missing, &b], |values| {
            assert_eq!(
                values.iter().map(|v| v.map(|o| *o.0)).collect::<Vec<_>>(),
                [Some(72), Some(71), None, Some(71), None, Some(72)]
            );
            let a_value = values[1].unwrap();
            assert_eq!(std::ptr::from_ref(a_value) as usize, address);
            assert!(std::ptr::eq(a_value, values[3].unwrap()));
            assert!(std::ptr::eq(values[0].unwrap(), values[5].unwrap()));
        })
        .unwrap();
}

#[test]
fn borrowed_unsized_queries_and_panicking_callback_release_guards() {
    let store = Store::new();
    store.insert(String::from("native"), 7);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        store
            .read_many_dyn(&["native", "miss", "native"], |values| {
                assert_eq!(values, &[Some(&7), None, Some(&7)]);
                panic!("abort read callback")
            })
            .unwrap();
    }));
    assert!(panic.is_err());
    assert_eq!(store.insert(String::from("native"), 8), Some(7));
}

#[test]
fn pair_preserves_input_order_on_one_or_two_shards_and_holds_every_guard_through_callback() {
    use std::sync::mpsc;
    for (shards, order) in [(1, [1, 2]), (4, [1, 2]), (4, [2, 1])] {
        let store =
            Store::with_hasher_and_shards(4, shards, BuildHasherDefault::<Routed>::default());
        for key in order {
            store.insert(key, key + 10_u64);
        }
        let begin = Barrier::new(3);
        let (attempt, attempts) = mpsc::channel();
        let (completed, completions) = mpsc::channel();
        thread::scope(|s| {
            for key in order {
                let store = &store;
                let begin = &begin;
                let attempt = attempt.clone();
                let completed = completed.clone();
                s.spawn(move || {
                    begin.wait();
                    attempt.send(key).unwrap();
                    store.update(key, |_| (Change::set(key + 100), ()));
                    completed.send(key).unwrap();
                });
            }
            store
                .read_many_dyn(&order.each_ref(), |values| {
                    begin.wait();
                    assert_ne!(attempts.recv().unwrap(), attempts.recv().unwrap());
                    assert_eq!(
                        completions.recv_timeout(Duration::from_millis(25)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    );
                    assert_eq!(values[0].copied(), Some(order[0] + 10));
                    assert_eq!(values[1].copied(), Some(order[1] + 10));
                })
                .unwrap();
            assert_ne!(completions.recv().unwrap(), completions.recv().unwrap());
        });
        store
            .read_many_dyn(&order.each_ref(), |vs| {
                assert_eq!(vs[0].copied(), Some(order[0] + 100));
                assert_eq!(vs[1].copied(), Some(order[1] + 100));
            })
            .unwrap();
    }
}

#[test]
fn readers_never_see_torn_epochs_during_reverse_order_cross_shard_transactions() {
    let store = Store::with_hasher_and_shards(8, 8, BuildHasherDefault::<Routed>::default());
    store.insert(1_u64, 0);
    store.insert(6, 0);
    let start = Barrier::new(3);
    thread::scope(|s| {
        s.spawn(|| {
            start.wait();
            for epoch in 1..=4096 {
                store
                    .transaction([6, 1], |_| ([Change::set(epoch), Change::set(epoch)], ()))
                    .unwrap();
            }
        });
        for order in [[&1, &6, &1], [&6, &1, &6]] {
            let store = &store;
            let start = &start;
            s.spawn(move || {
                start.wait();
                for _ in 0..4096 {
                    store
                        .read_many_dyn(&order, |values| {
                            let epoch = values[0].unwrap();
                            assert!(values.iter().all(|value| *value == Some(epoch)));
                        })
                        .unwrap();
                }
            });
        }
    });
}

#[test]
fn active_callback_permits_shared_readers_and_unrelated_writers() {
    use std::sync::mpsc;
    let store = Store::with_hasher_and_shards(8, 8, BuildHasherDefault::<Routed>::default());
    for key in 0..4_u64 {
        store.insert(key, key);
    }
    let (locked, lock_acquired) = mpsc::sync_channel(0);
    let (release, resume_reader) = mpsc::channel();
    let (finished, result) = mpsc::channel();
    thread::scope(|s| {
        let reader_store = &store;
        s.spawn(move || {
            reader_store
                .read_many_dyn(&[&0, &1, &0], |values| {
                    locked.send(()).unwrap();
                    resume_reader.recv().unwrap();
                    assert_eq!(values, &[Some(&0), Some(&1), Some(&0)]);
                })
                .unwrap();
        });
        lock_acquired.recv().unwrap();
        s.spawn(|| {
            store
                .read_many_dyn(&[&1, &0], |values| {
                    assert_eq!(values, &[Some(&1), Some(&0)])
                })
                .unwrap();
            finished.send("reader").unwrap();
        });
        s.spawn(|| {
            store.insert(3, 7);
            finished.send("writer").unwrap();
        });
        let a = result.recv_timeout(Duration::from_secs(3));
        let b = result.recv_timeout(Duration::from_secs(3));
        release.send(()).unwrap();
        assert_ne!(a.unwrap(), b.unwrap());
    });
}

struct SlowKey {
    id: u64,
    // Only query operands have a clock. Their identity is solely their id.
    delay_second_lookup: Option<(Instant, Arc<AtomicUsize>)>,
}

impl Hash for SlowKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

impl PartialEq for SlowKey {
    fn eq(&self, other: &Self) -> bool {
        if self.id != other.id {
            return false;
        }
        let clock = match (&self.delay_second_lookup, &other.delay_second_lookup) {
            (Some(clock), None) | (None, Some(clock)) => Some(clock),
            _ => None,
        };
        if let Some((deadline, comparisons)) = clock
            && comparisons.fetch_add(1, Ordering::SeqCst) == 1
        {
            thread::sleep(
                deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(2),
            );
        }
        true
    }
}

impl Eq for SlowKey {}

#[test]
fn records_with_equal_exclusive_deadlines_cannot_split_during_lookup() {
    check_equal_deadlines(2);
}

#[test]
fn general_read_equal_exclusive_deadlines_cannot_split_during_lookup() {
    check_equal_deadlines(3);
}

fn check_equal_deadlines(width: usize) {
    let store = Store::with_hasher_and_shards(2, 2, BuildHasherDefault::<Routed>::default());
    let compares = Arc::new(AtomicUsize::new(0));
    let deadline = Instant::now() + Duration::from_millis(80);
    for id in 0..2 {
        store.insert_until(
            SlowKey {
                id,
                delay_second_lookup: None,
            },
            id,
            deadline,
        );
    }
    let queries = [0, 1].map(|id| SlowKey {
        id,
        delay_second_lookup: Some((deadline, Arc::clone(&compares))),
    });
    let keys = [&queries[0], &queries[1], &queries[0]];
    let values = store
        .read_many_dyn(&keys[..width], |vs| (vs[0].copied(), vs[1].copied()))
        .unwrap();
    assert!(matches!(values, (Some(0), Some(1)) | (None, None)));
    assert!(compares.load(Ordering::SeqCst) >= 2);
    assert!(Instant::now() >= deadline);
    store
        .read_many_dyn(&keys[..width], |vs| assert!(vs.iter().all(Option::is_none)))
        .unwrap();
}

#[test]
fn comparison_after_waiting_for_writer_cannot_revive_older_ttl_state() {
    check_clock_after_waiting_for_writer(2);
}

#[test]
fn general_read_after_waiting_for_writer_cannot_revive_older_ttl_state() {
    check_clock_after_waiting_for_writer(3);
}

fn check_clock_after_waiting_for_writer(width: usize) {
    use std::sync::mpsc;
    let store = Store::with_hasher_and_shards(4, 4, BuildHasherDefault::<Routed>::default());
    store.insert(2_u64, 0);
    let deadline = Instant::now() + Duration::from_millis(80);
    store.insert_until(1, 42, deadline);
    let (locked, lock_acquired) = mpsc::sync_channel(0);
    let (started, read_started) = mpsc::sync_channel(0);
    thread::scope(|s| {
        let writer_store = &store;
        s.spawn(move || {
            writer_store.update(2, |_| {
                locked.send(()).unwrap();
                read_started.recv().unwrap();
                thread::sleep(
                    deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(2),
                );
                (Change::set(1), ())
            })
        });
        lock_acquired.recv().unwrap();
        started.send(()).unwrap();
        store
            .read_many_dyn(&[&1, &2, &1][..width], |values| {
                assert_eq!(values, &[None, Some(&1), None][..width])
            })
            .unwrap();
    });
}

#[cfg(feature = "persistence")]
#[test]
fn sync_borrows_skip_journal_writes_and_respect_failure_and_reopen() {
    use nazo_state::DurableStore;
    use serde::{Deserialize, Serialize};
    use std::path::PathBuf;

    #[derive(Serialize, Deserialize)]
    struct Owner(String);

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Temp(std::env::temp_dir().join(format!("nazo-dynamic-read-{}", std::process::id())));
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::<u8, u8>::open(&dir.0).unwrap());
    let store = DurableStore::<String, Owner>::open_with_shards(&dir.0, 4).unwrap();
    store
        .insert("present".into(), Owner("native".into()))
        .unwrap();
    store
        .insert_until("expired".into(), Owner("old".into()), Instant::now())
        .unwrap();
    let wal = dir.0.join("state.wal");
    let before = std::fs::read(&wal).unwrap();
    let old = store
        .read("present", |v| std::ptr::from_ref(v.unwrap()) as usize)
        .unwrap();
    store
        .read_many_dyn(&["missing", "present", "expired", "present"], |values| {
            assert_eq!(values[1].unwrap().0, "native");
            assert_eq!(std::ptr::from_ref(values[1].unwrap()) as usize, old);
            assert!(std::ptr::eq(values[1].unwrap(), values[3].unwrap()));
            assert!(values[0].is_none() && values[2].is_none());
        })
        .unwrap();
    assert_eq!(before, std::fs::read(&wal).unwrap());
    assert_eq!(
        store
            .read_many_dyn(&["present"; MAX_READ_KEYS + 1], |_| panic!("oversize"))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidInput
    );
    std::fs::create_dir(dir.0.join("checkpoint.tmp")).unwrap();
    // A zero-key read holds no shard. Force the real checkpoint I/O failure
    // after its callback has begun, before the required final health check.
    let completion = thread::scope(|s| {
        let (start, started) = std::sync::mpsc::channel();
        let (finish, finished) = std::sync::mpsc::channel();
        let sync_store = &store;
        s.spawn(move || {
            started.recv_timeout(Duration::from_secs(3)).unwrap();
            finish.send(sync_store.checkpoint().is_err()).unwrap();
        });
        store.read_many_dyn(&[] as &[&str], |_| {
            start.send(()).unwrap();
            assert!(finished.recv_timeout(Duration::from_secs(3)).unwrap());
        })
    });
    assert!(completion.is_err());
    for query in [&[][..], &["present"][..], &["present", "missing"][..]] {
        assert!(
            store
                .read_many_dyn(query, |_| panic!("callback on poisoned store"))
                .is_err()
        );
    }
    drop(store);
    let reopened = DurableStore::<String, Owner>::open_with_shards(&dir.0, 4).unwrap();
    reopened
        .read_many_dyn(&["present", "expired"], |vs| {
            assert_eq!(vs[0].unwrap().0, "native");
            assert!(vs[1].is_none());
        })
        .unwrap();
}
