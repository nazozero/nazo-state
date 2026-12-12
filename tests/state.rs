use nazo_state::{ByteStore, Change, Codec, TypedStore};
use std::collections::HashMap;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc, Barrier,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

#[test]
fn expired_entries_are_absent_to_every_operation() -> io::Result<()> {
    let db = ByteStore::new(4);
    let past = Some(Instant::now() - Duration::from_secs(1));
    db.put(b"a", b"old", past)?;
    assert_eq!(db.resident_len(), 1);
    db.read_entry_no_expire_at(b"a", Instant::now(), |entry| {
        assert!(entry.is_none());
    });
    assert_eq!(db.resident_len(), 1);
    assert!(db.get_owned(b"a").is_none());
    // A business read passively reclaims an expired physical row; the
    // observation-only routing lookup above deliberately leaves it resident.
    assert_eq!(db.resident_len(), 0);
    assert!(db.remove(b"a").is_none());
    db.put(b"a", b"old", past)?;
    db.update_borrowed(b"a", |entry| {
        assert!(entry.is_none());
        (Change::set(&b"new"[..]), ())
    })?;
    db.put(b"b", b"expired", past)?;
    db.transaction([b"b", b"c"], |entries| {
        assert!(entries.iter().all(Option::is_none));
        ([Change::set(vec![1]), Change::set(vec![2])], ())
    })?;
    db.put(b"d", b"gone", past)?;
    assert_eq!(db.sweep_budget(usize::MAX).removed, 1);
    assert_eq!(db.resident_len(), 3);
    Ok(())
}

#[test]
fn renewed_values_leave_no_timer_backlog_and_idle_sweeps_skip_locked_shards() -> io::Result<()> {
    for deadline in [None, Some(Instant::now() + Duration::from_secs(3600))] {
        let db = ByteStore::new(1);
        for i in 0..10_000u64 {
            db.put(b"k", &i.to_le_bytes(), Some(Instant::now()))?;
            db.put(b"k", &i.to_le_bytes(), deadline)?;
        }
        assert_eq!(db.sweep_budget(1).removed, 0);
        assert_eq!(db.resident_len(), 1);
        let (held, acquired) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (done, result) = mpsc::channel();
        std::thread::scope(|scope| {
            let db = &db;
            scope.spawn(move || {
                db.update(b"k", |e| {
                    assert_eq!(u64::decode(e.unwrap().value).unwrap(), 9999);
                    held.send(()).unwrap();
                    wait.recv().unwrap();
                    (Change::Keep, ())
                })
                .unwrap()
            });
            acquired.recv().unwrap();
            scope.spawn(|| done.send(db.sweep_budget(1)).unwrap());
            let stats = result.recv_timeout(Duration::from_secs(1));
            release.send(()).unwrap();
            assert_eq!(stats.unwrap().examined, 0);
        });
    }
    Ok(())
}

#[test]
fn concurrent_sweeps_and_deadline_changes_keep_exact_state() {
    let db = TypedStore::<u64, u64>::from_bytes(Arc::new(ByteStore::new(4)));
    let past = Instant::now();
    let future = past + Duration::from_secs(3600);
    std::thread::scope(|s| {
        for worker in 0..4u64 {
            let db = &db;
            s.spawn(move || {
                let first = worker * 2;
                let second = first + 1;
                for round in 0..1000u64 {
                    db.raw()
                        .put(&first.to_le_bytes(), &round.to_le_bytes(), Some(past))
                        .unwrap();
                    db.transaction([&first, &second], |entries| {
                        assert!(entries[0].is_none());
                        Ok((
                            [Change::until(round, future), Change::until(round, past)],
                            (),
                        ))
                    })
                    .unwrap();
                    db.raw().sweep_budget(4);
                    assert_eq!(db.read(&first, |v| v).unwrap(), Some(round));
                    assert_eq!(db.read(&second, |v| v).unwrap(), None);
                }
            });
        }
        for _ in 0..2 {
            s.spawn(|| {
                for _ in 0..4000 {
                    db.raw().sweep_budget(4);
                }
            });
        }
    });
    db.raw().sweep_budget(4);
    assert_eq!(db.raw().resident_len(), 4);
}

#[test]
fn rejected_duplicate_and_panicking_transactions_publish_nothing() -> io::Result<()> {
    let db = ByteStore::new(4);
    db.set(b"a", b"old");
    assert!(
        db.transaction([b"a", b"a"], |_| -> ([Change<Vec<u8>>; 2], ()) {
            panic!("duplicate")
        })
        .is_err()
    );
    assert_eq!(db.transaction([], |_| ([], 7))?, 7);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _: io::Result<()> = db.transaction([b"a", b"b"], |_| panic!("abort"));
        }))
        .is_err()
    );
    assert_eq!(db.get_owned(b"a").unwrap(), b"old");
    assert!(!db.contains_key(b"b"));
    Ok(())
}

#[test]
fn concurrent_claim_consume_and_updates_are_exactly_once() {
    let db = TypedStore::<u64, u64>::from_bytes(Arc::new(ByteStore::default()));
    let start = Barrier::new(16);
    let claims = AtomicUsize::new(0);
    let takes = AtomicUsize::new(0);
    let calls = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for i in 0..16u64 {
            let (db, start, claims, takes, calls) = (&db, &start, &claims, &takes, &calls);
            scope.spawn(move || {
                start.wait();
                if db
                    .update(&1, |v| {
                        Ok(if v.is_none() {
                            (Change::set(i), true)
                        } else {
                            (Change::Keep, false)
                        })
                    })
                    .unwrap()
                {
                    claims.fetch_add(1, Ordering::Relaxed);
                }
                start.wait();
                if db.raw().take(&1u64.to_le_bytes()).is_some() {
                    takes.fetch_add(1, Ordering::Relaxed);
                }
                for _ in 0..2500 {
                    db.update(&2, |v| {
                        calls.fetch_add(1, Ordering::Relaxed);
                        Ok((Change::set(v.map_or(1, |e| e.value + 1)), ()))
                    })
                    .unwrap();
                }
            });
        }
    });
    assert_eq!(claims.load(Ordering::Relaxed), 1);
    assert_eq!(takes.load(Ordering::Relaxed), 1);
    assert_eq!(calls.load(Ordering::Relaxed), 40_000);
    assert_eq!(db.read(&2, |v| v).unwrap(), Some(40_000));
}

#[test]
fn opposite_order_transactions_are_isolated_from_read_transactions() {
    let db = TypedStore::<u64, i64>::from_bytes(Arc::new(ByteStore::new(8)));
    db.set(&1, &0).unwrap();
    db.set(&2, &0).unwrap();
    std::thread::scope(|scope| {
        for keys in [[1, 2], [2, 1]] {
            let db = &db;
            scope.spawn(move || {
                for _ in 0..5000 {
                    db.transaction(keys.each_ref(), |[a, b]| {
                        Ok((
                            [
                                Change::set(a.unwrap().value + 1),
                                Change::set(b.unwrap().value - 1),
                            ],
                            (),
                        ))
                    })
                    .unwrap();
                }
            });
        }
        scope.spawn(|| {
            for _ in 0..5000 {
                db.transaction([&1, &2], |[a, b]| {
                    assert_eq!(a.unwrap().value + b.unwrap().value, 0);
                    Ok(([Change::Keep, Change::Keep], ()))
                })
                .unwrap();
            }
        });
    });
    assert_eq!(db.read(&1, |v| v).unwrap(), Some(0));
    assert_eq!(db.read(&2, |v| v).unwrap(), Some(0));
}

#[test]
fn deterministic_transactions_match_a_sequential_model_through_growth_deletion_and_expiry() {
    let past = Instant::now();
    let future = past + Duration::from_secs(3600);
    for shards in [1, 4] {
        let db = TypedStore::<u64, u64>::from_bytes(Arc::new(ByteStore::new(shards)));
        let mut model = HashMap::new();
        let mut random = 0x1234_5678_9abc_def0u64;
        let mut calls = 0;
        for i in 0..2048 {
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            let span = if i < 256 { 32 } else { 512 };
            let keys: [_; 4] = std::array::from_fn(|i| random.wrapping_add(i as u64 * 13) % span);
            let modes: [_; 4] = std::array::from_fn(|i| (random >> (i * 8)) % 5);
            db.transaction(keys.each_ref(), |entries| {
                calls += 1;
                for (e, k) in entries.into_iter().zip(keys) {
                    assert_eq!(e.map(|e| e.value), model.get(&k).copied().flatten());
                }
                Ok((
                    modes.map(|m| match m {
                        0 => Change::Keep,
                        1 => Change::Delete,
                        2 => Change::until(random, past),
                        3 => Change::until(random, future),
                        _ => Change::set(random),
                    }),
                    (),
                ))
            })
            .unwrap();
            for (&k, m) in keys.iter().zip(modes) {
                match m {
                    0 => {}
                    1 => {
                        model.remove(&k);
                    }
                    2 => {
                        model.insert(k, None);
                    }
                    _ => {
                        model.insert(k, Some(random));
                    }
                }
                assert_eq!(
                    db.read(&k, |v| v).unwrap(),
                    model.get(&k).copied().flatten()
                );
                if model.get(&k) == Some(&None) {
                    model.remove(&k);
                }
            }
            assert_eq!(db.raw().resident_len(), model.len());
        }
        assert_eq!(calls, 2048);
    }
}

#[test]
fn prepared_reads_remain_store_bound_through_growth_expiry_and_reinsertion() {
    let db = ByteStore::new(1);
    let other = ByteStore::new(1);
    let prepared = db.prepare_read(b"k");
    let value = || prepared.read(|v| v.map(|b| b[0]));
    assert_eq!(value(), None);
    db.set(b"k", &[7]);
    other.set(b"k", &[99]);
    for i in 0..10000u64 {
        db.set(&i.to_le_bytes(), b"grow");
    }
    assert_eq!(value(), Some(7));
    db.set(b"k", &[8]);
    assert_eq!(value(), Some(8));
    db.put(b"k", &[9], Some(Instant::now())).unwrap();
    assert_eq!(value(), None);
    db.sweep_budget(1);
    assert_eq!(value(), None);
    db.set(b"k", &[10]);
    assert_eq!(value(), Some(10));
    assert!(db.delete(b"k").unwrap());
    assert_eq!(value(), None);
}

#[test]
fn sweep_visits_only_banks_that_may_own_a_deadline() -> io::Result<()> {
    let db = ByteStore::new(1);
    for i in 0..1024u32 {
        db.set(&i.to_le_bytes(), b"x");
    }
    let due = Instant::now();
    // Retire a compact deadline before its published wakeup.
    db.put(b"short", b"x", Some(due))?;
    db.set(b"short", b"x");
    assert_eq!(db.sweep_budget(1).examined, 0);

    // The two key lengths occupy disjoint tables even in the same shard.
    // A wakeup for either one must leave the other table alone.
    let long = b"a long key that is packed";
    let later = due + Duration::from_secs(3600);
    db.put(long, b"long", Some(later))?;
    db.put(b"heap", &[7; 256], Some(due))?;
    let stats = db.sweep_budget(1);
    assert_eq!((stats.examined, stats.removed), (1, 1));
    assert_eq!(db.expiration(long), Some(Some(later)));
    db.put(b"heap", &[7; 256], Some(later))?;
    db.expire(long, Some(due))?;
    let stats = db.sweep_budget(1);
    assert_eq!((stats.examined, stats.removed), (1, 1));
    assert_eq!(db.expiration(b"heap"), Some(Some(later)));

    // Heap and packed long-key rows keep their deadlines directly.
    db.put(b"heap", &[7; 256], Some(due))?;
    db.put(b"a long key that is packed", b"x", Some(due))?;
    let stats = db.sweep_budget(1);
    assert_eq!((stats.examined, stats.removed), (2, 2));
    assert_eq!(db.resident_len(), 1025);

    db.put(b"short", b"x", Some(due))?;
    db.put(b"short", b"x", Some(later))?;
    assert_eq!(db.sweep_budget(1).examined, 0);
    assert_eq!(db.expiration(b"short"), Some(Some(later)));

    db.put(b"short", b"x", Some(due))?;
    let stats = db.sweep_budget(1);
    // The compact directory identifies its single due slot among 1,025 rows.
    assert_eq!((stats.examined, stats.removed), (1, 1));
    assert_eq!(db.resident_len(), 1024);
    assert_eq!(
        db.get_owned(&42u32.to_le_bytes()).as_deref(),
        Some(&b"x"[..])
    );
    Ok(())
}

#[test]
fn compact_expiry_skips_heap_until_a_heap_deadline_is_due() -> io::Result<()> {
    let db = ByteStore::new(1);
    for i in 0..1024u32 {
        db.set(&i.to_le_bytes(), &[3; 144]);
    }
    let due = Instant::now();
    let future = due + Duration::from_secs(3600);
    db.put(b"future", &[5; 144], Some(future))?;
    for _ in 0..2 {
        db.put(b"tiny", b"x", Some(due))?;
        let stats = db.sweep_budget(1);
        assert_eq!((stats.examined, stats.removed), (1, 1));
    }
    assert_eq!(db.expiration(b"future"), Some(Some(future)));
    let key = 4u32.to_le_bytes();
    db.update_borrowed(&key, |_| (Change::until(&[6; 144][..], due), ()))?;
    assert_eq!(db.sweep_budget(1).removed, 1);
    db.transaction([key.as_slice(), b"other"], |_| {
        ([Change::until(vec![7; 144], due), Change::Keep], ())
    })?;
    assert_eq!(db.sweep_budget(1).removed, 1);
    db.put(b"tiny", b"x", Some(due))?;
    let stats = db.sweep_budget(1);
    assert_eq!((stats.examined, stats.removed), (1, 1));
    assert!(db.expire(b"future", Some(due))?);
    assert_eq!(db.sweep_budget(1).removed, 1);
    assert_eq!(db.resident_len(), 1023);
    Ok(())
}
