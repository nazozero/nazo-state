//! Public contracts for demand admission, eviction and snapshot ownership.
#![cfg(all(feature = "disk", any(unix, windows)))]

use nazo_state::{DiskStore, TypedBackend, native::NativeBackend};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Barrier;
use std::{env, fs, process, thread, time::Instant};

fn with_store(
    limit: usize,
    run: impl FnOnce(DiskStore, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let dir = env::temp_dir().join(format!("nazo-tier-{}-{limit}", process::id()));
    fs::create_dir(&dir)?;
    run(DiskStore::open_tiered(&dir, limit)?, &dir)?;
    fs::remove_dir_all(dir)
}

#[test]
fn reads_promote_once_and_repeated_hits_survive_a_cold_admission() -> io::Result<()> {
    with_store(8, |store, _| {
        store.native_put_many(&[(b"a", b"aaaa"), (b"b", b"bbbb"), (b"c", b"cccc")])?;
        assert_eq!(store.cached_bytes(), 0);
        store.native_read_many(&[b"a", b"b", b"a"], |rows| {
            assert!(std::ptr::eq(rows[0].unwrap(), rows[2].unwrap()));
            assert_eq!(store.cached_bytes(), 8);
            store.native_read(b"c", |v| assert_eq!(v.unwrap(), b"cccc"))?;
            // A's second reference gave it a second chance. Holding the original
            // snapshot keeps its address pinned even if it were to be evicted.
            store.native_read(b"a", |v| {
                assert!(std::ptr::eq(rows[0].unwrap(), v.unwrap()))
            })?;
            store.native_read(b"b", |v| {
                assert!(!std::ptr::eq(rows[1].unwrap(), v.unwrap()))
            })
        })??;
        assert_eq!(store.cached_bytes(), 8);
        Ok(())
    })
}

#[test]
fn writes_keep_hot_keys_coherent_and_large_values_bypass_admission() -> io::Result<()> {
    with_store(12, |store, _| {
        store.put_bytes(b"k", b"old")?;
        store.read_bytes(b"k", |old| {
            store.native_put_many(&[(b"k", b"middle"), (b"k", b"newest")])?;
            assert_eq!(store.cached_bytes(), 6);
            store.read_bytes(b"k", |v| assert_eq!(v.unwrap(), b"newest"))?;
            assert_eq!(old.unwrap(), b"old");
            store.put_bytes(b"k", &[1; 1024])?;
            store.read_bytes(b"k", |v| assert_eq!(v.unwrap(), &[1; 1024]))
        })??;
        assert_eq!(store.cached_bytes(), 0);
        store.put_bytes(b"k", b"live")?;
        store.read_bytes(b"k", |v| assert_eq!(v.unwrap(), b"live"))?;
        assert_eq!(store.cached_bytes(), 4);
        store.expire_bytes(b"k", Some(Instant::now()))?;
        assert_eq!(store.cached_bytes(), 0);
        store.read_bytes(b"k", |v| assert!(v.is_none()))?;
        store.put_bytes(b"k", b"again")?;
        store.read_bytes(b"k", |v| assert_eq!(v.unwrap(), b"again"))?;
        assert!(store.delete_bytes(b"k")?);
        assert_eq!(store.cached_bytes(), 0);
        Ok(())
    })
}

#[test]
fn compaction_and_reopen_isolate_file_generations() -> io::Result<()> {
    with_store(4096, |store, dir| {
        store.put_bytes(b"old", &[5; 4096])?;
        store.read_bytes(b"old", |snapshot| {
            store.put_bytes(b"new", &[6; 4096])?;
            store.delete_bytes(b"old")?;
            store.compact()?;
            assert_eq!(store.cached_bytes(), 0);
            store.read_bytes(b"new", |v| assert_eq!(v.unwrap(), &[6; 4096]))?;
            assert_eq!(store.cached_bytes(), 4096);
            assert_eq!(snapshot.unwrap(), &[5; 4096]);
            Ok::<_, io::Error>(())
        })??;
        drop(store);
        for limit in [0, 4096] {
            let store = DiskStore::open_tiered(dir, limit)?;
            assert_eq!(store.cached_bytes(), 0);
            store.read_bytes(b"new", |v| assert_eq!(v.unwrap(), &[6; 4096]))?;
            assert_eq!(store.cached_bytes(), limit);
        }
        Ok(())
    })
}

#[test]
fn owned_replacements_transfer_heat_only_from_resident_values() -> io::Result<()> {
    with_store(512 * 1024, |store, _| {
        let typed =
            nazo_state::TypedStore::<str, Vec<u8>, _>::from_bytes(std::sync::Arc::new(store));
        let key = "longer-than-the-inline-handle-size";
        typed.set(key, &vec![7; 512 * 1024])?;
        typed.set_owned(key, vec![1])?;
        assert_eq!(typed.raw().cached_bytes(), 0);
        typed.read(key, |row| assert_eq!(row.unwrap(), &[1]))?;
        typed.set_owned(key, vec![2, 3])?;
        assert_eq!(typed.raw().cached_bytes(), 2);
        typed.read(key, |row| assert_eq!(row.unwrap(), &[2, 3]))?;
        Ok(())
    })
}

#[test]
fn a_corrupt_cold_value_cannot_enter_the_cache() -> io::Result<()> {
    with_store(64, |store, dir| {
        store.put_bytes(b"k", b"corrupt-me")?;
        let path = dir.join("state.wal");
        let bytes = fs::read(&path)?;
        let at = bytes.windows(10).position(|v| v == b"corrupt-me").unwrap();
        let mut file = fs::OpenOptions::new().write(true).open(path)?;
        file.seek(SeekFrom::Start(at as u64))?;
        file.write_all(b"x")?;
        let err = store
            .read_bytes(b"k", |_| panic!("corrupt data"))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(store.cached_bytes(), 0);
        Ok(())
    })
}

#[test]
fn concurrent_reads_and_variable_sized_replacements_stay_within_budget() -> io::Result<()> {
    with_store(256, |store, _| {
        let keys: Vec<_> = (0..16).map(|i| [i]).collect();
        let pairs: Vec<_> = keys.iter().map(|k| (k.as_slice(), &[0; 32][..])).collect();
        store.native_put_many(&pairs)?;
        let start = Barrier::new(5);
        thread::scope(|scope| {
            for worker in 0..4 {
                let (keys, start, store) = (&keys, &start, &store);
                scope.spawn(move || {
                    start.wait();
                    for i in 0..300 {
                        let j = (i * (worker + 1)) % keys.len();
                        store
                            .native_read(&keys[j], |v| {
                                let v = v.unwrap();
                                assert!(v.iter().all(|&byte| byte == v[0]));
                            })
                            .unwrap();
                        assert!(store.cached_bytes() <= 256);
                    }
                });
            }
            start.wait();
            for n in 1..=32 {
                store
                    .native_put(&keys[n % keys.len()], &vec![n as u8; n * 9])
                    .unwrap();
            }
        });
        for key in keys {
            store.delete_bytes(&key)?;
        }
        assert_eq!(store.cached_bytes(), 0);
        Ok(())
    })
}

#[test]
fn hot_snapshot_outlives_a_concurrent_commit_and_cache_purge() -> io::Result<()> {
    use std::{sync::mpsc::channel, time::Duration};

    with_store(1024, |store, _| {
        store.put_bytes(b"k", &[1; 1024])?;
        store.read_bytes(b"k", |_| ())?;
        let (ready, wait) = channel();
        let (updated, done) = channel();
        let timeout = Duration::from_secs(5);
        thread::scope(|scope| {
            let writer = &store;
            scope.spawn(move || {
                wait.recv_timeout(timeout).unwrap();
                writer.put_bytes(b"k", &[2; 1024]).unwrap();
                updated.send(()).unwrap();
            });
            store.read_bytes(b"k", |old| {
                ready.send(()).unwrap();
                done.recv_timeout(timeout).unwrap();
                assert_eq!(store.cached_bytes(), 1024);
                store.read_bytes(b"k", |v| assert_eq!(v.unwrap(), &[2; 1024]))?;
                store.purge_cache()?;
                assert_eq!(store.cached_bytes(), 0);
                assert_eq!(old.unwrap(), &[1; 1024]);
                Ok::<_, io::Error>(())
            })?
        })?;
        store.read_bytes(b"k", |v| assert_eq!(v.unwrap(), &[2; 1024]))?;
        assert_eq!(store.cached_bytes(), 1024);
        Ok(())
    })
}

#[test]
fn natural_expiry_evicts_lazily_and_recreated_keys_start_cold() -> io::Result<()> {
    with_store(32, |store, _| {
        store.native_put_many(&[(b"gone", b"first"), (b"reuse", b"second")])?;
        store.native_read_many(&[b"gone", b"reuse"], |_| ())?;
        assert_eq!(store.cached_bytes(), 11);
        let deadline = Instant::now() + std::time::Duration::from_millis(25);
        store.expire_bytes(b"gone", Some(deadline))?;
        store.expire_bytes(b"reuse", Some(deadline))?;
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        store.read_bytes(b"gone", |v| assert!(v.is_none()))?;
        store.put_bytes(b"reuse", b"fresh")?;
        assert_eq!(store.cached_bytes(), 0);
        store.read_bytes(b"reuse", |v| assert_eq!(v.unwrap(), b"fresh"))?;
        assert_eq!(store.cached_bytes(), 5);
        Ok(())
    })
}
