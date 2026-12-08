//! End-to-end invariants common to the physical candidates.
use nazo_core_candidate::{Edit, Engine, Mode};
use std::{
    fs, io,
    path::PathBuf,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        loop {
            let id = ID.fetch_add(1, Ordering::Relaxed);
            let p =
                std::env::temp_dir().join(format!("nazo-adversarial-{}-{id}", std::process::id()));
            match fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("{e}"),
            }
        }
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn number(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes.try_into().unwrap())
}

#[test]
fn rejected_transaction_drops_a_reentrant_result_after_unlock() {
    struct ResultWithDrop(Arc<Engine>, Arc<AtomicBool>);
    impl Drop for ResultWithDrop {
        fn drop(&mut self) {
            let db = self.0.clone();
            let (send, done) = mpsc::channel();
            thread::spawn(move || {
                let observed = db.read(b"key", |v| v == Some(b"v")).unwrap();
                let _ = send.send(observed);
            });
            self.1.store(
                done.recv_timeout(Duration::from_secs(3)) == Ok(true),
                Ordering::SeqCst,
            );
        }
    }
    let db = Arc::new(Engine::with_shards(1));
    db.put_bytes(b"key", b"v", 0).unwrap();
    let readable = Arc::new(AtomicBool::new(false));
    let result = db.transaction(&[b"key"], |_| {
        Ok((vec![], ResultWithDrop(db.clone(), readable.clone())))
    });
    assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::InvalidInput));
    assert!(readable.load(Ordering::SeqCst));
}

#[test]
fn expired_observations_cannot_resurrect_and_duplicate_batch_uses_last_input() {
    let dir = Dir::new();
    let db = Engine::open_with_shards(&dir.0, Mode::Write, 1).unwrap();
    db.put_bytes(b"expired", b"old", 1).unwrap();
    db.put_bytes(b"live", b"old-live", u64::MAX).unwrap();
    let frozen = db.snapshot().unwrap();
    let len_before = fs::metadata(dir.0.join("wal-0000000000000001"))
        .unwrap()
        .len();
    db.transaction(&[b"expired", b"live"], |entries| {
        assert!(entries[0].is_none());
        assert_eq!(entries[1].unwrap().deadline, u64::MAX);
        Ok((vec![Edit::Deadline(0), Edit::Deadline(u64::MAX)], ()))
    })
    .unwrap();
    let len_after = fs::metadata(dir.0.join("wal-0000000000000001"))
        .unwrap()
        .len();
    assert_eq!(len_before, len_after);
    assert_eq!(db.sweep(1, 1).unwrap(), 1);
    let batch: Vec<_> = [
        (b"x".as_slice(), b"1".as_slice()),
        (b"live", b"bad"),
        (b"x", b"2"),
        (b"live", b"final"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_vec(), v.to_vec()))
    .collect();
    db.replace_many(batch).unwrap();
    assert_eq!(
        db.remove_many(vec![b"x".to_vec(), b"x".to_vec(), b"unknown".to_vec()])
            .unwrap(),
        1
    );
    db.checkpoint().unwrap();
    drop(db);
    let reopened = Engine::open_with_shards(&dir.0, Mode::Write, 8).unwrap();
    assert!(reopened.read(b"expired", |v| v.is_none()).unwrap());
    assert!(reopened.read(b"x", |v| v.is_none()).unwrap());
    assert!(reopened.read(b"live", |v| v == Some(b"final")).unwrap());
    assert!(frozen.read(b"expired", |v| v.is_none()));
    assert!(frozen.read(b"live", |v| v == Some(b"old-live")));
}

#[test]
fn inverted_transactions_and_snapshot_rotation_preserve_complete_commits() {
    let dir = Dir::new();
    let db = Engine::open_with_shards(&dir.0, Mode::Write, 32).unwrap();
    let keys: [&[u8]; 2] = [b"left", b"right"];
    for key in keys {
        db.put_bytes(key, &0u64.to_le_bytes(), 0).unwrap();
    }
    let frozen = db.snapshot().unwrap();
    let start = Barrier::new(3);
    thread::scope(|s| {
        for order in [keys, [keys[1], keys[0]]] {
            let db = &db;
            let start = &start;
            s.spawn(move || {
                start.wait();
                for _ in 0..500 {
                    db.transaction(&order, |seen| {
                        let a = number(seen[0].unwrap().value);
                        assert_eq!(number(seen[1].unwrap().value), a);
                        let value = (a + 1).to_le_bytes();
                        Ok((
                            vec![Edit::Put(value.to_vec(), 0), Edit::Put(value.to_vec(), 0)],
                            (),
                        ))
                    })
                    .unwrap();
                }
            });
        }
        start.wait();
        for i in 0..140 {
            let snapshot = db.snapshot().unwrap();
            assert_eq!(
                snapshot.read(keys[0], |v| number(v.unwrap())),
                snapshot.read(keys[1], |v| number(v.unwrap()))
            );
            db.read_many(&[keys[0], keys[1], keys[0]], |seen| {
                let value = number(seen[0].unwrap().value);
                assert!(
                    seen.iter()
                        .all(|entry| number(entry.unwrap().value) == value)
                );
            })
            .unwrap();
            if i % 40 == 0 {
                db.checkpoint().unwrap();
            }
        }
    });
    db.durability_barrier().unwrap();
    drop(db);
    let reopened = Engine::open_with_shards(&dir.0, Mode::Sync, 64).unwrap();
    for key in keys {
        assert_eq!(reopened.read(key, |v| number(v.unwrap())).unwrap(), 1000);
        assert_eq!(frozen.read(key, |v| number(v.unwrap())), 0);
    }
}

#[test]
fn panic_in_callback_publishes_nothing_and_runs_once() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let dir = Dir::new();
    let db = Engine::open_with_shards(&dir.0, Mode::Write, 4).unwrap();
    db.put_bytes(b"a", b"a", 0).unwrap();
    let calls = AtomicU64::new(0);
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _: io::Result<()> = db.transaction(&[b"a", b"b"], |seen| {
            calls.fetch_add(1, Ordering::SeqCst);
            assert!(seen[0].is_some() && seen[1].is_none());
            panic!("callback aborted");
        });
    }));
    assert!(result.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    db.put_bytes(b"b", b"ok", 0).unwrap();
    drop(db);
    let reopened = Engine::open_with_shards(&dir.0, Mode::Write, 4).unwrap();
    assert!(reopened.read(b"a", |v| v == Some(b"a")).unwrap());
    assert!(reopened.read(b"b", |v| v == Some(b"ok")).unwrap());
}

#[test]
fn invalid_last_patch_aborts_every_key_and_durable_delta_replays_once() {
    let dir = Dir::new();
    let db = Engine::open_with_shards(&dir.0, Mode::Sync, 1).unwrap();
    let source = vec![127; 512 * 1024];
    db.put_bytes(b"blob", &source, u64::MAX).unwrap();
    db.put_bytes(b"flag", b"old", 0).unwrap();
    db.checkpoint().unwrap();
    let snapshot = db.snapshot().unwrap();
    let log = fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("wal-"))
        .max()
        .unwrap();
    let original = fs::metadata(&log).unwrap().len();
    let bad = db.transaction(&[b"flag", b"blob"], |_| {
        Ok((
            vec![
                Edit::Put(b"new".into(), 0),
                Edit::Patch {
                    offset: usize::MAX,
                    bytes: vec![1],
                },
            ],
            (),
        ))
    });
    assert!(matches!(bad,Err(e) if e.kind()==io::ErrorKind::InvalidInput));
    assert_eq!(fs::metadata(&log).unwrap().len(), original);
    assert!(db.read(b"flag", |v| v == Some(b"old")).unwrap());
    db.transaction(&[b"flag", b"blob"], |_| {
        Ok((
            vec![
                Edit::Put(b"new".into(), 0),
                Edit::Patch {
                    offset: 1000,
                    bytes: vec![3, 4],
                },
            ],
            (),
        ))
    })
    .unwrap();
    assert!(fs::metadata(&log).unwrap().len() - original < 100);
    assert!(snapshot.read(b"blob", |v| v == Some(source.as_slice())));
    drop(db);
    let reopened = Engine::open_with_shards(&dir.0, Mode::Write, 8).unwrap();
    reopened
        .read_many(&[b"flag", b"blob"], |row| {
            assert_eq!(row[0].unwrap().value, b"new");
            let value = row[1].unwrap();
            assert_eq!(value.deadline, u64::MAX);
            assert_eq!(value.value.len(), source.len());
            assert_eq!(&value.value[998..1004], &[127, 127, 3, 4, 127, 127]);
        })
        .unwrap();
}
