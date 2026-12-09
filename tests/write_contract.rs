#![cfg(feature = "persistence")]

use nazo_state::{Change, DurableStore, WriteStore};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "nazo-write-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn fixed_prefix_checkpoint_and_format_interoperate_with_sync() {
    let dir = Directory::new();
    let store = WriteStore::open(&dir.0).unwrap();
    assert_eq!(store.written_prefix().unwrap().sequence(), 0);
    store.insert(vec![0], vec![1]).unwrap();
    let prefix = store.written_prefix().unwrap();
    store.insert(vec![0], vec![2]).unwrap();
    assert_eq!(prefix.sequence(), 1);
    assert_eq!(store.written_prefix().unwrap().sequence(), 2);
    prefix.sync().unwrap();
    store.checkpoint().unwrap();
    // A checkpoint replaces all earlier history only with synchronized state.
    prefix.sync().unwrap();
    assert_eq!(store.written_prefix().unwrap().sequence(), 2);
    store.insert(vec![1], vec![3]).unwrap();
    store.sync().unwrap();
    drop(store);
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[0], |v| v.map(|b| b[0])).unwrap(), Some(2));
    assert_eq!(store.read(&[1], |v| v.map(|b| b[0])).unwrap(), Some(3));
    store.insert(vec![2], vec![4]).unwrap();
    drop(store);
    let store = WriteStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[2], |v| v.map(|b| b[0])).unwrap(), Some(4));
    assert_eq!(store.written_prefix().unwrap().sequence(), 0);
}

#[cfg(unix)]
#[test]
fn checkpoint_reuses_a_clean_root_and_replaces_it_after_a_write() {
    use std::os::unix::fs::MetadataExt;
    let dir = Directory::new();
    let store = WriteStore::open_with_shards(&dir.0, 2).unwrap();
    store.put(b"key", b"one", None).unwrap();
    store.checkpoint().unwrap();
    let path = dir.0.join("state.wal");
    let snapshot = fs::File::open(&path).unwrap();
    let inode = snapshot.metadata().unwrap().ino();
    store.checkpoint().unwrap();
    assert_eq!(fs::metadata(&path).unwrap().ino(), inode);
    store.put(b"key", b"two", None).unwrap();
    store.checkpoint().unwrap();
    assert_ne!(fs::metadata(&path).unwrap().ino(), inode);
    drop(store);
    let reopened = WriteStore::open_with_shards(&dir.0, 2).unwrap();
    reopened
        .read(b"key", |row| assert_eq!(row, Some(b"two".as_slice())))
        .unwrap();
}

#[cfg(all(target_os = "linux", feature = "fixed-clock"))]
#[test]
fn a_finite_extent_image_requires_a_fixed_clock_for_reuse() {
    use nazo_state::FixedClock;
    use std::os::unix::fs::MetadataExt;
    use std::time::{Duration, Instant};
    for fixed in [false, true] {
        let dir = Directory::new();
        drop(DurableStore::open_parallel_with_shards(&dir.0, 2).unwrap());
        let store = if fixed {
            WriteStore::open_with_shards_and_clock(&dir.0, 2, FixedClock::new()).unwrap()
        } else {
            WriteStore::open_with_shards(&dir.0, 2).unwrap()
        };
        store
            .put(
                b"finite",
                b"v",
                Some(Instant::now() + Duration::from_secs(3600)),
            )
            .unwrap();
        store.checkpoint().unwrap();
        let path = dir.0.join("state.wal");
        let first = fs::File::open(&path).unwrap();
        store.checkpoint().unwrap();
        assert_eq!(
            first.metadata().unwrap().ino() == fs::metadata(path).unwrap().ino(),
            fixed
        );
    }
}

#[test]
fn concurrent_transactions_barriers_and_retirement_preserve_atomic_state() {
    let dir = Directory::new();
    let store = WriteStore::open(&dir.0).unwrap();
    for k in 0..8 {
        store.insert(vec![k], vec![0]).unwrap();
    }
    std::thread::scope(|scope| {
        for caller in 0..4 {
            let s = &store;
            scope.spawn(move || {
                for _ in 0..100 {
                    s.transaction([[caller * 2], [caller * 2 + 1]], |v| {
                        let a = v[0].unwrap().value[0] + 1;
                        let b = v[1].unwrap().value[0] + 1;
                        ([Change::set(vec![a]), Change::set(vec![b])], ())
                    })
                    .unwrap();
                }
            });
        }
        let s = &store;
        scope.spawn(move || {
            for _ in 0..12 {
                s.sync().unwrap();
                s.checkpoint().unwrap();
            }
        });
        let s = &store;
        scope.spawn(move || {
            for _ in 0..1000 {
                s.read_many_dyn(&[&[0], &[1], &[2], &[3], &[4], &[5], &[6], &[7]], |v| {
                    for pair in v.as_chunks::<2>().0 {
                        assert_eq!(pair[0], pair[1]);
                    }
                })
                .unwrap();
            }
        });
    });
    store.sync().unwrap();
    drop(store);
    let store = WriteStore::open(&dir.0).unwrap();
    for k in 0..8 {
        assert_eq!(store.read(&[k], |v| v.map(|b| b[0])).unwrap(), Some(100));
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "the Linux Write acceptance runner supplies the syscall gates"]
fn checkpoint_failure_fences_inflight_write_barrier() {
    use std::os::unix::fs::symlink;
    let dir = PathBuf::from(std::env::var_os("NAZO_WRITE_DIR").unwrap());
    let (wal, temp) = match std::env::var("NAZO_WRITE_PHASE").unwrap().as_str() {
        "barrier-single" => (dir.join("state.wal"), "checkpoint.tmp"),
        "barrier-parallel" => {
            drop(DurableStore::open_parallel_with_shards(&dir, 2).unwrap());
            let wal = fs::read_dir(&dir)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|p| p.extension().is_some_and(|ext| ext == "write"))
                .unwrap();
            (wal, "prefix.tmp")
        }
        phase => panic!("unexpected phase {phase}"),
    };
    let store = WriteStore::open_with_shards(&dir, 2).unwrap();
    store.insert(vec![0], vec![1]).unwrap();
    let root = fs::read(dir.join("state.wal")).unwrap();
    symlink(wal.file_name().unwrap(), dir.join("barrier-target")).unwrap();
    symlink(temp, dir.join("checkpoint-target")).unwrap();
    fs::write(dir.join("armed"), []).unwrap();

    let checkpoint_gate = dir.join("checkpoint-gate");
    let barrier_gate = dir.join("barrier-gate");
    std::thread::scope(|scope| {
        let checkpoint = scope.spawn(|| store.checkpoint());
        fs::File::open(&checkpoint_gate).unwrap();
        let barrier = scope.spawn(|| store.sync());
        fs::File::open(&barrier_gate).unwrap();
        // Both syscalls are in flight. Fail preparation and observe the fence
        // before the successful sync on the published descriptor can return.
        fs::OpenOptions::new()
            .write(true)
            .open(checkpoint_gate)
            .unwrap();
        let checkpoint_result = checkpoint.join().unwrap();
        let fenced = store.written_prefix().is_err();
        fs::OpenOptions::new()
            .write(true)
            .open(barrier_gate)
            .unwrap();
        let result = barrier.join().unwrap();
        assert_eq!(checkpoint_result.unwrap_err().raw_os_error(), Some(5)); // Linux EIO
        assert!(fenced);
        assert!(
            result.is_err(),
            "in-flight barrier reported success after the fence"
        );
    });
    assert!(store.insert(vec![1], vec![2]).is_err());
    assert_eq!(fs::read(dir.join("state.wal")).unwrap(), root);
    fs::remove_file(dir.join("armed")).unwrap();
    drop(store);
    let reopened = WriteStore::open_with_shards(&dir, 2).unwrap();
    assert_eq!(reopened.read(&[0], |v| v.map(|b| b[0])).unwrap(), Some(1));
    assert!(reopened.read(&[1], |v| v.is_none()).unwrap());
}

// Linux syscall faults are activated only by the external runner. Keeping this
// separate prevents preload/environment state from leaking into concurrent tests.
#[test]
#[ignore]
fn write_fault_worker() {
    let dir = PathBuf::from(std::env::var_os("NAZO_WRITE_DIR").unwrap());
    let phase = std::env::var("NAZO_WRITE_PHASE").unwrap();
    let store = WriteStore::open(&dir).unwrap();
    if phase == "reopen" {
        let expected: u8 = std::env::var("NAZO_WRITE_EXPECT").unwrap().parse().unwrap();
        assert_eq!(
            store.read(&[0], |v| v.map(|b| b[0])).unwrap(),
            Some(expected)
        );
        assert_eq!(
            store.read(&[1], |v| v.map(|b| b[0])).unwrap(),
            Some(expected)
        );
        store.insert(vec![2], vec![3]).unwrap();
        store.sync().unwrap();
        println!("RECOVERED {expected}");
        return;
    }
    store
        .transaction([[0], [1]], |_| {
            ([Change::set(vec![1]), Change::set(vec![1])], ())
        })
        .unwrap();
    store.sync().unwrap();
    fs::copy(dir.join("state.wal"), dir.join("synced-prefix")).unwrap();
    fs::write(dir.join("armed"), b"1").unwrap();
    let result = store.transaction([[0], [1]], |_| {
        ([Change::set(vec![2]), Change::set(vec![2])], ())
    });
    let result = if phase.contains("sync") {
        result.unwrap();
        assert_eq!(store.read(&[0], |v| v.map(|b| b[0])).unwrap(), Some(2));
        fs::write(dir.join("published"), b"2").unwrap();
        store.sync()
    } else if phase.contains("checkpoint") {
        result.unwrap();
        store.checkpoint()
    } else {
        result
    };
    if phase.starts_with("kill") || phase == "ack" || phase == "short-ok" || phase == "eintr-ok" {
        result.unwrap();
        fs::write(dir.join("ack"), b"2").unwrap();
        if phase == "short-ok" || phase == "eintr-ok" {
            return;
        }
        loop {
            std::thread::park();
        }
    }
    assert!(result.is_err(), "fault was not injected");
    assert!(
        store
            .read(&[0], |_| panic!("poison read callback"))
            .is_err()
    );
    assert!(
        store
            .update([0], |_| -> (Change<Vec<u8>>, ()) {
                panic!("poison write callback")
            })
            .is_err()
    );
    assert!(
        store
            .transaction([[0], [1]], |_| -> ([Change<Vec<u8>>; 2], ()) {
                panic!("poison transaction")
            })
            .is_err()
    );
    assert!(store.written_prefix().is_err());
    assert!(store.sync().is_err());
    assert!(store.checkpoint().is_err());
    println!("POISON {:?}", result.unwrap_err().kind());
}

#[test]
fn runtime_key_transaction_has_one_durable_recovery_boundary() -> std::io::Result<()> {
    use std::io::{self, ErrorKind};

    let dir = Directory::new();
    let wal = dir.0.join("state.wal");
    let keys: [&[u8]; 3] = [b"third", b"first", b"second"];
    // Seed the ordinary WAL explicitly, including on Linux.
    {
        let seed = WriteStore::open_with_shards(&dir.0, 4)?;
        for key in keys {
            seed.put(key, key, None)?;
        }
        seed.durability_barrier()?;
    }
    let before = fs::read(&wal)?;
    let store = DurableStore::open_with_shards(&dir.0, 4)?;

    let bad_count = store.transaction_dyn(&keys, |_| Ok((vec![Change::Delete], ())));
    assert_eq!(bad_count.unwrap_err().kind(), ErrorKind::InvalidInput);
    let duplicate = store.transaction_dyn::<()>(&[keys[0], keys[0]], |_| {
        panic!("duplicate transaction invoked edit")
    });
    assert_eq!(duplicate.unwrap_err().kind(), ErrorKind::InvalidInput);
    let too_many = vec![keys[0]; nazo_state::MAX_WRITE_KEYS + 1];
    let limit =
        store.transaction_dyn::<()>(&too_many, |_| panic!("oversized transaction invoked edit"));
    assert_eq!(limit.unwrap_err().kind(), ErrorKind::InvalidInput);
    let rejected = store.transaction_dyn::<()>(&keys, |_| Err(io::Error::other("rejected")));
    assert_eq!(rejected.unwrap_err().kind(), ErrorKind::Other);
    assert_eq!(fs::read(&wal)?, before);
    store.read_many_dyn(&keys, |rows| assert_eq!(rows, &keys.map(Some)))?;
    store.transaction_dyn(&keys, |entries| {
        assert_eq!(
            entries
                .iter()
                .map(|row| row.unwrap().value)
                .collect::<Vec<_>>(),
            keys
        );
        Ok((
            vec![
                Change::set(b"updated".to_vec()),
                Change::Delete,
                Change::Keep,
            ],
            (),
        ))
    })?;
    drop(store);
    let after = fs::read(&wal)?;
    assert!(after.starts_with(&before));
    assert!(after.len() > before.len());

    // Simulate every possible torn suffix of this one append, not only
    // frame boundaries. No partial write set may become visible on reopen.
    let cuts = dir.0.join("cuts");
    fs::create_dir(&cuts)?;
    for end in before.len()..=after.len() {
        fs::write(cuts.join("state.wal"), &after[..end])?;
        let opened = WriteStore::open_with_shards(&cuts, 4)?;
        opened.read_many_dyn(&keys, |rows| {
            if end == after.len() {
                assert_eq!(
                    rows,
                    &[
                        Some(b"updated".as_slice()),
                        None,
                        Some(b"second".as_slice())
                    ]
                );
            } else {
                assert_eq!(rows, &keys.map(Some), "torn WAL cut at byte {end}");
            }
        })?;
    }
    Ok(())
}

#[test]
fn atomic_deadline_edit_borrows_predecessor_and_recovers_only_complete_frames()
-> std::io::Result<()> {
    use nazo_state::TransactionEdit;
    use std::time::{Duration, Instant};
    let dir = Directory::new();
    let large = vec![7; 256 * 1024];
    let keys: [&[u8]; 2] = [b"expires", b"witness"];
    let wal = dir.0.join("state.wal");
    {
        let seed = WriteStore::open_with_shards(&dir.0, 4)?;
        seed.put(
            keys[0],
            &large,
            Some(Instant::now() + Duration::from_secs(3600)),
        )?;
        seed.put(keys[1], b"before", None)?;
        seed.durability_barrier()?;
    }
    let before = fs::metadata(&wal)?.len() as usize;
    {
        let db = DurableStore::open_with_shards(&dir.0, 4)?;
        db.transaction_edits(&keys, |_| {
            Ok((
                vec![
                    TransactionEdit::Expiration(None),
                    Change::set(b"after".to_vec()).into(),
                ],
                (),
            ))
        })?;
    }
    let complete = fs::read(&wal)?;
    assert!((1..256).contains(&(complete.len() - before)));
    for cut in before..=complete.len() {
        let reopen = Directory::new();
        fs::create_dir_all(&reopen.0)?;
        fs::write(reopen.0.join("state.wal"), &complete[..cut])?;
        let db = WriteStore::open_with_shards(&reopen.0, 4)?;
        db.transaction_dyn(&keys, |rows| {
            assert_eq!(rows[0].unwrap().value, large);
            let committed = cut == complete.len();
            assert_eq!(rows[0].unwrap().expires_at.is_none(), committed);
            assert_eq!(
                rows[1].unwrap().value,
                if committed {
                    b"after".as_slice()
                } else {
                    b"before"
                }
            );
            Ok((vec![Change::Keep, Change::Keep], ()))
        })?;
    }
    Ok(())
}
