use super::{DiskStore, File, WAL_NAME, fs, io};
use crate::{
    Change, TransactionEdit,
    native::{Native, NativeBackend},
};

struct CheckUnlocked<'a>(&'a DiskStore);
impl Drop for CheckUnlocked<'_> {
    fn drop(&mut self) {
        assert!(self.0.state.try_write().is_some());
    }
}

#[test]
fn append_failure_fences_reads_and_writes_until_recovery() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-disk-fence-{}", std::process::id()));
    {
        let store = DiskStore::open(&dir)?;
        let db = Native::new(&store);
        db.set(b"k", b"first")?;
        assert!(
            store
                .native_transaction(&[b"absent"], |_| {
                    Ok((
                        vec![TransactionEdit::Expiration(None)],
                        CheckUnlocked(&store),
                    ))
                })
                .is_err()
        );
        store.state.write().writer = File::open(dir.join(WAL_NAME))?;
        assert!(
            store
                .native_update(b"k", |_| (
                    Change::set(b"second".to_vec()),
                    CheckUnlocked(&store)
                ))
                .is_err()
        );
        assert!(db.get(b"k").is_err());
        assert!(db.incr(b"n", 1).is_err());
        assert!(store.compact().is_err());
    }
    let db = Native::new(DiskStore::open(&dir)?);
    assert_eq!(db.get(b"k")?, Some(b"first".to_vec()));
    drop(db);
    fs::remove_dir_all(dir)
}

#[test]
fn an_extended_deadline_survives_replay_past_the_initial_deadline() -> io::Result<()> {
    use crate::durable::{Bytes, Operation, absolute_deadline};
    use std::time::{Duration, Instant, SystemTime};

    let dir = std::env::temp_dir().join(format!("nazo-disk-renew-{}", std::process::id()));
    // Write the two historical records without sleeping or changing the process clock.
    {
        let store = DiskStore::open(&dir)?;
        let mono = Instant::now();
        let wall = SystemTime::now() - Duration::from_secs(60);
        let deadline = |secs| absolute_deadline(Some(mono + Duration::from_secs(secs)), wall, mono);
        store.put_frame(
            super::encode(&[Operation::Put {
                key: Bytes(b"k"),
                value: Bytes(b"live"),
                expires_at: deadline(10)?,
                no_evict: false,
            }])?,
            super::Clock::now(),
            &[],
            None,
        )?;
        store.put_frame(
            super::encode(&[Operation::Renew {
                key: Bytes(b"k"),
                value_len: 4,
                expires_at: deadline(600)?,
                no_evict: false,
            }])?,
            super::Clock::now(),
            &[],
            None,
        )?;
    }
    let db = Native::new(DiskStore::open(&dir)?);
    assert_eq!(db.get(b"k")?, Some(b"live".to_vec()));
    assert!(db.pttl(b"k")? > 0);
    drop(db);
    fs::remove_dir_all(dir)
}

#[test]
fn failed_string_decode_drops_the_unused_callback_outside_the_lock() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-disk-read-{}", std::process::id()));
    {
        let store = DiskStore::open(&dir)?;
        let db = Native::new(&store);
        db.hset(b"h", b"field", b"value")?;
        let check = CheckUnlocked(&store);
        assert!(db.read(b"h", move |_| drop(check)).is_err());
    }
    fs::remove_dir_all(dir)
}

#[test]
fn cold_load_is_shared_but_errors_are_not_cached() {
    use super::cache::{Cache, SHARED_READ};
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    };

    let cache = Cache::new(SHARED_READ);
    let error = cache.read(1, SHARED_READ, |_| Err(io::ErrorKind::InvalidData.into()));
    assert_eq!(error.unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(cache.bytes(), 0);
    let start = Barrier::new(8);
    let loads = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let readers: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    cache
                        .read(1, SHARED_READ, |bytes| {
                            loads.fetch_add(1, Ordering::Relaxed);
                            bytes.fill(42);
                            Ok(())
                        })
                        .unwrap()
                })
            })
            .collect();
        let values: Vec<_> = readers.into_iter().map(|t| t.join().unwrap()).collect();
        assert!(
            values
                .iter()
                .all(|v| Arc::ptr_eq(v, &values[0]) && v[0] == 42)
        );
    });
    assert_eq!(loads.into_inner(), 1);
    assert_eq!(cache.bytes(), SHARED_READ);
}

#[test]
fn shared_reads_do_not_retain_values_outside_the_budget() {
    use super::cache::{Cache, SHARED_READ};

    for limit in [0, SHARED_READ - 1] {
        let cache = Cache::new(limit);
        for byte in [1, 2] {
            let value = cache
                .read(1, SHARED_READ, |bytes| {
                    bytes.fill(byte);
                    Ok(())
                })
                .unwrap();
            assert_eq!(value[0], byte);
            assert_eq!(cache.bytes(), 0);
        }
    }
}

#[test]
fn indexed_bytes_follow_edits_and_replay() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-usage-{}", std::process::id()));
    fn check(db: &DiskStore) -> io::Result<()> {
        let state = db.state.read();
        let rows = &state.healthy()?.rows;
        assert_eq!(
            rows.key_bytes,
            rows.table.iter().map(|(k, _)| k.len()).sum::<usize>()
        );
        assert_eq!(
            rows.value_bytes,
            rows.table.iter().map(|(_, p)| p.len as u64).sum::<u64>()
        );
        Ok(())
    }
    let db = DiskStore::open(&dir)?;
    db.native_put_many(&[(b"a", b"123"), (b"bb", b"45"), (b"a", b"new value")])?;
    check(&db)?;
    db.remove_many_borrowed(vec![b"bb"])?;
    check(&db)?;
    db.compact()?;
    check(&db)?;
    drop(db);
    check(&DiskStore::open(&dir)?)?;
    fs::remove_dir_all(dir)
}
