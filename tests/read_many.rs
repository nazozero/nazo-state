use nazo_state::{ByteStore, Change, Codec, MAX_READ_KEYS};
use std::{
    io,
    sync::{Barrier, mpsc},
    thread,
    time::{Duration, Instant},
};

#[test]
fn runtime_native_reads_span_more_than_sixty_four_keys_without_splitting_the_snapshot()
-> io::Result<()> {
    for shards in [1, 65536] {
        let db = ByteStore::new(shards);
        let native = nazo_state::native::Native::new(&db);
        let keys: Vec<_> = (0..257u32).map(|i| i.to_le_bytes()).collect();
        let values: Vec<_> = (0..257u32).map(|i| vec![0xff, (i % 251) as u8]).collect();
        let pairs: Vec<_> = keys
            .iter()
            .zip(&values)
            .map(|(key, value)| (key.as_slice(), value.as_slice()))
            .collect();
        native.mset(&pairs)?;
        let refs: Vec<_> = keys.iter().rev().map(|key| key.as_slice()).collect();
        native.mread(&refs, |rows| {
            assert_eq!(rows.len(), keys.len());
            for (row, expected) in rows.iter().zip(values.iter().rev()) {
                assert_eq!(*row, Some(expected.as_slice()));
            }
        })?;
    }
    Ok(())
}

#[test]
fn all_arities_preserve_positions_at_both_shard_extremes() -> io::Result<()> {
    assert_eq!(MAX_READ_KEYS, 64);
    for shards in [1, 65536] {
        let db = ByteStore::new(shards);
        let keys: Vec<_> = (0..64u64).map(|i| 65535 - 1021 * i).collect();
        for &k in &keys {
            if k % 3 != 0 {
                db.set(&k.to_le_bytes(), &(k + 1).to_le_bytes());
            }
        }
        let bytes: Vec<_> = keys.iter().map(|k| k.to_le_bytes()).collect();
        let refs: Vec<_> = bytes.iter().map(|k| k.as_slice()).collect();
        for n in 0..=MAX_READ_KEYS {
            db.read_many_dyn(&refs[..n], |entries| {
                assert_eq!(entries.len(), n);
                for (v, k) in entries.iter().zip(&keys) {
                    assert_eq!(
                        v.map(|b| u64::decode(b).unwrap()),
                        (k % 3 != 0).then_some(k + 1)
                    );
                }
            })?;
        }
        assert!(
            db.read_many_dyn(&[b"k".as_slice(); MAX_READ_KEYS + 1], |_| panic!(
                "oversized"
            ))
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn repeated_queries_share_borrows_and_callback_panic_releases_guards() {
    let db = ByteStore::new(4);
    db.set(b"one", b"one");
    db.set(b"two", b"two");
    let aborted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        db.read_many_dyn(
            &[b"two", b"one", b"absent", b"two", b"absent", b"one"],
            |v| {
                assert_eq!(v[0], Some(&b"two"[..]));
                assert_eq!(v[1], Some(&b"one"[..]));
                assert!(v[2].is_none() && v[4].is_none());
                assert!(std::ptr::eq(v[0].unwrap(), v[3].unwrap()));
                assert!(std::ptr::eq(v[1].unwrap(), v[5].unwrap()));
                panic!("unwind callback")
            },
        )
        .unwrap()
    }));
    assert!(aborted.is_err());
    assert_eq!(db.insert(b"one", b"new").unwrap(), b"one");
}

#[test]
fn snapshot_holds_every_read_guard_and_allows_shared_reads() {
    for (shards, order) in [(1, [1u8, 2]), (4, [1, 2]), (4, [2, 1])] {
        let db = ByteStore::new(shards);
        for k in order {
            db.set(&[k], &[k + 10]);
        }
        let keys = order.map(|i| [i]);
        let refs = keys.each_ref().map(|k| k.as_slice());
        let begin = Barrier::new(3);
        let (attempt, attempts) = mpsc::channel();
        let (done, result) = mpsc::channel();
        let (share, shared) = mpsc::channel();
        let (proceed, started) = mpsc::channel();
        thread::scope(|s| {
            let db = &db;
            let refs = &refs;
            s.spawn(move || {
                started.recv().unwrap();
                db.read_many_dyn(refs, |_| share.send(()).unwrap()).unwrap();
            });
            for k in order {
                let (begin, attempt, done) = (&begin, attempt.clone(), done.clone());
                s.spawn(move || {
                    begin.wait();
                    attempt.send(k).unwrap();
                    db.set(&[k], &[k + 100]);
                    done.send(k).unwrap();
                });
            }
            db.read_many_dyn(refs, |values| {
                // Exercise a concurrent shared read before queuing writers, since
                // a fair lock may hand off to a queued writer first.
                proceed.send(()).unwrap();
                let read = shared.recv_timeout(Duration::from_secs(2));
                begin.wait();
                assert_ne!(attempts.recv().unwrap(), attempts.recv().unwrap());
                assert!(read.is_ok());
                assert_eq!(
                    result.recv_timeout(Duration::from_millis(25)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                );
                for (&k, val) in order.iter().zip(values) {
                    assert_eq!(val.unwrap(), &[k + 10]);
                }
            })
            .unwrap();
            assert_ne!(result.recv().unwrap(), result.recv().unwrap());
        });
    }
}

#[test]
fn waiting_snapshots_check_expiration_after_admission_and_keep_one_clock_sample() {
    for n in [1, 2, 3, 64] {
        let db = ByteStore::new(1);
        let until = Instant::now() + Duration::from_millis(30);
        db.put(b"k", b"old", Some(until)).unwrap();
        let (held, acquired) = mpsc::channel();
        let (attempt, attempted) = mpsc::channel();
        thread::scope(|s| {
            let db = &db;
            s.spawn(move || {
                db.update(b"x", |_| {
                    held.send(()).unwrap();
                    attempted.recv().unwrap();
                    thread::sleep(
                        until.saturating_duration_since(Instant::now()) + Duration::from_millis(2),
                    );
                    (Change::Keep, ())
                })
                .unwrap()
            });
            acquired.recv().unwrap();
            attempt.send(()).unwrap();
            db.read_many_dyn(&vec![b"k".as_slice(); n], |v| {
                assert!(v.iter().all(Option::is_none))
            })
            .unwrap();
        });
    }
    let db = ByteStore::new(8);
    let deadline = Instant::now() + Duration::from_millis(50);
    let keys: Vec<_> = (0..64u64).map(u64::to_le_bytes).collect();
    for k in &keys {
        db.put(k, b"value", Some(deadline)).unwrap();
    }
    let refs: Vec<_> = keys.iter().map(|k| k.as_slice()).collect();
    loop {
        let alive = db
            .read_many_dyn(&refs, |values| {
                let alive = values[0].is_some();
                assert!(values.iter().all(|v| v.is_some() == alive));
                alive
            })
            .unwrap();
        if !alive {
            break;
        }
    }
}
#[cfg(feature = "persistence")]
#[test]
fn sync_borrows_skip_journal_writes_and_respect_failure_and_reopen() {
    use nazo_state::DurableStore;
    use std::path::PathBuf;
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Temp(std::env::temp_dir().join(format!("nazo-dynamic-read-{}", std::process::id())));
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&dir.0).unwrap());
    let store = DurableStore::open_with_shards(&dir.0, 4).unwrap();
    store
        .insert(b"present".to_vec(), b"payload".to_vec())
        .unwrap();
    store
        .insert_until(b"expired".to_vec(), b"old".to_vec(), Instant::now())
        .unwrap();
    let wal = dir.0.join("state.wal");
    let before = std::fs::read(&wal).unwrap();
    let old = store
        .read(b"present", |v| v.unwrap().as_ptr() as usize)
        .unwrap();
    store
        .read_many_dyn(
            &[b"missing", b"present", b"expired", b"present"],
            |values| {
                assert_eq!(values[1].unwrap(), b"payload");
                assert_eq!(values[1].unwrap().as_ptr() as usize, old);
                assert!(std::ptr::eq(values[1].unwrap(), values[3].unwrap()));
                assert!(values[0].is_none() && values[2].is_none());
            },
        )
        .unwrap();
    assert_eq!(before, std::fs::read(&wal).unwrap());
    assert_eq!(
        store
            .read_many_dyn(&[b"present".as_slice(); MAX_READ_KEYS + 1], |_| panic!(
                "oversize"
            ))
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
        store.read_many_dyn(&[] as &[&[u8]], |_| {
            start.send(()).unwrap();
            assert!(finished.recv_timeout(Duration::from_secs(3)).unwrap());
        })
    });
    assert!(completion.is_err());
    for query in [
        &[][..],
        &[b"present".as_slice()][..],
        &[b"present".as_slice(), b"missing".as_slice()][..],
    ] {
        assert!(
            store
                .read_many_dyn(query, |_| panic!("callback on poisoned store"))
                .is_err()
        );
    }
    drop(store);
    let reopened = DurableStore::open_with_shards(&dir.0, 4).unwrap();
    reopened
        .read_many_dyn(&[b"present", b"expired"], |vs| {
            assert_eq!(vs[0].unwrap(), b"payload");
            assert!(vs[1].is_none());
        })
        .unwrap();
}
