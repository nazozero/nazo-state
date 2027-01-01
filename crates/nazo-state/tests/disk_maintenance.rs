//! Online maintenance must preserve committed data, TTLs and scan progress.
#![cfg(all(feature = "disk", any(unix, windows)))]

use nazo_state::{DiskStore, native::NativeBackend};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Barrier;
use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

fn with_store(name: &str, test: impl FnOnce(DiskStore, &Path) -> io::Result<()>) -> io::Result<()> {
    let dir = env::temp_dir().join(format!("nazo-maintenance-{}-{name}", process::id()));
    fs::create_dir(&dir)?;
    test(DiskStore::open_tiered(&dir, 4096)?, &dir)?;
    fs::remove_dir_all(dir)
}

#[test]
fn concurrent_appends_and_renewal_survive_compaction_and_reopen() -> io::Result<()> {
    with_store("append", |store, dir| {
        let keys: Vec<_> = (0..512_u32).map(u32::to_le_bytes).collect();
        let page = [7; 4096];
        for chunk in keys.chunks(64) {
            let pairs: Vec<_> = chunk
                .iter()
                .map(|k| (k.as_slice(), page.as_slice()))
                .collect();
            store.native_put_many(&pairs)?;
        }
        store.native_put_many(&[(b"replace", b"old"), (b"delete", b"gone")])?;
        let initial = Instant::now() + Duration::from_secs(600);
        store.put(b"renew", b"kept", Some(initial))?;
        assert_eq!(store.expiration(b"renew")?, Some(Some(initial)));
        let renewed = Instant::now() + Duration::from_secs(3600);
        let start = Barrier::new(2);
        thread::scope(|scope| {
            let compact = scope.spawn(|| {
                start.wait();
                for _ in 0..3 {
                    store.compact()?;
                }
                Ok::<_, io::Error>(())
            });
            start.wait();
            assert!(store.expire_if(b"renew", Some(renewed), |at| at.is_some())?);
            for i in 1..=16 {
                store.native_put_many(&[(b"replace", &[i]), (b"added", &[i])])?;
            }
            assert_eq!(store.remove_many_borrowed(vec![b"delete"])?, 1);
            compact.join().unwrap()
        })?;
        let check = |db: &DiskStore| {
            let at = db.expiration(b"renew")?.flatten().unwrap();
            assert!(at > Instant::now() + Duration::from_secs(1800));
            db.native_read_many(
                &[b"renew", b"replace", b"added", b"delete", &keys[0]],
                |rows| {
                    assert_eq!(rows[0].unwrap(), b"kept");
                    assert_eq!(rows[1].unwrap(), &[16]);
                    assert_eq!(rows[2], rows[1]);
                    assert!(rows[3].is_none());
                    assert_eq!(rows[4].unwrap(), &page);
                },
            )
        };
        assert_eq!(store.expiration(b"renew")?, Some(Some(renewed)));
        check(&store)?;
        drop(store);
        check(&DiskStore::open(dir)?)
    })
}

#[test]
fn metadata_operations_skip_a_damaged_value() -> io::Result<()> {
    with_store("metadata", |store, dir| {
        let payload = b"damaged-payload";
        store.native_put_many(&[(b"k", payload), (b"other", b"safe")])?;
        let path = dir.join("state.wal");
        let bytes = fs::read(&path)?;
        let at = bytes
            .windows(payload.len())
            .position(|v| v == payload)
            .unwrap() as u64;
        let mut file = fs::OpenOptions::new().write(true).open(path)?;
        file.seek(SeekFrom::Start(at))?;
        file.write_all(b"!")?;
        let error = store
            .native_read(b"k", |_| panic!("bad checksum"))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            store.compact().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(!dir.join("disk.tmp").exists());
        assert_eq!(store.count_existing(&[b"k", b"missing", b"k"])?, 2);
        assert_eq!(store.expiration(b"k")?, Some(None));
        let until = Instant::now() + Duration::from_secs(600);
        assert!(store.expire_if(b"k", Some(until), |at| at.is_none())?);
        assert!(store.expiration(b"k")?.flatten().is_some());
        assert_eq!(store.remove_many_borrowed(vec![b"k", b"missing", b"k"])?, 1);
        // Reopen validates every historical frame, including the deleted row.
        file.seek(SeekFrom::Start(at))?;
        file.write_all(&payload[..1])?;
        file.sync_data()?;
        drop(file);
        drop(store);
        fs::write(dir.join("disk.tmp"), b"NZSTDSK1partial")?;
        let store = DiskStore::open(dir)?;
        assert!(!dir.join("disk.tmp").exists());
        assert_eq!(store.expiration(b"k")?, None);
        store.native_read(b"other", |v| assert_eq!(v.unwrap(), b"safe"))
    })
}

#[test]
fn scan_covers_retained_keys_across_growth_and_compaction() -> io::Result<()> {
    with_store("scan", |store, _| {
        let keys: Vec<_> = (0..1152_u16).map(u16::to_be_bytes).collect();
        let (retained, extra) = keys.split_at(128);
        let insert = |keys: &[[u8; 2]]| {
            for chunk in keys.chunks(64) {
                let pairs: Vec<_> = chunk.iter().map(|k| (k.as_slice(), k.as_slice())).collect();
                store.native_put_many(&pairs)?;
            }
            Ok::<_, io::Error>(())
        };
        let mut seen = [false; 128];
        let mut collect = |key: &[u8], value: &[u8]| {
            assert_eq!(key, value);
            let i = u16::from_be_bytes(key.try_into().unwrap()) as usize;
            if let Some(found) = seen.get_mut(i) {
                *found = true;
            }
            Ok(true)
        };
        insert(retained)?;
        let cursor = store.scan_keys(0, 32, &mut collect)?;
        assert_ne!(cursor, 0);
        insert(extra)?;
        let mut cursor = store.scan_keys(cursor, 64, &mut collect)?;
        assert_ne!(cursor, 0);
        for chunk in extra.chunks(64) {
            let keys = chunk.iter().map(|k| k.as_slice()).collect();
            assert_eq!(store.remove_many_borrowed(keys)?, chunk.len());
        }
        store.compact()?;
        for _ in 0..1024 {
            cursor = store.scan_keys(cursor, 8, &mut collect)?;
            if cursor == 0 {
                break;
            }
        }
        assert_eq!(cursor, 0);
        assert!(seen.into_iter().all(|found| found));
        assert_eq!(store.cached_bytes(), 0);
        Ok(())
    })
}

#[test]
fn sweep_reclaims_obsolete_frames_and_preserves_the_last_value() -> io::Result<()> {
    with_store("sweep", |store, dir| {
        let path = dir.join("state.wal");
        let mut value = vec![0; 1 << 20];
        // Crossing the maintenance threshold must not rewrite on the caller.
        for i in 0..65 {
            value[0] = i;
            store.native_put(b"key", &value)?;
        }
        assert!(fs::metadata(&path)?.len() > (64 << 20));
        // A temporary I/O failure must not require another 64 MiB of writes.
        let temp = dir.join("disk.tmp");
        fs::create_dir(&temp)?;
        assert!(store.sweep().is_err());
        fs::remove_dir(temp)?;
        store.sweep()?;
        assert!(fs::metadata(path)?.len() < (2 << 20));
        drop(store);
        DiskStore::open(dir)?.native_read(b"key", |v| assert_eq!(v.unwrap(), value.as_slice()))
    })
}

#[test]
fn sweep_reclaims_expired_rows_and_cache_without_a_lookup() -> io::Result<()> {
    with_store("expiry", |store, dir| {
        store.native_put_many(&[(b"ttl", b"expired"), (b"live", b"permanent")])?;
        store.native_read(b"ttl", |_| ())?;
        assert_eq!(store.cached_bytes(), 7);
        let deadline = Instant::now() + Duration::from_millis(25);
        assert!(store.native_expire(b"ttl", Some(deadline))?);
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        for _ in 0..64 {
            store.sweep()?;
            if store.memory_usage()?.keys == 1 {
                break;
            }
        }
        assert_eq!(store.memory_usage()?.keys, 1);
        assert_eq!(store.cached_bytes(), 0);
        drop(store);
        let store = DiskStore::open(dir)?;
        assert_eq!(store.expiration(b"ttl")?, None);
        assert_eq!(store.expiration(b"live")?, Some(None));
        Ok(())
    })
}

#[test]
fn idle_expiry_reclaims_small_logs_and_retries_without_growth() -> io::Result<()> {
    with_store("idle-ttl", |store, dir| {
        let path = dir.join("state.wal");
        store.native_put(b"keep", b"live")?;
        store.native_put(b"gone", &vec![7; 256 << 10])?;
        let deadline = Instant::now() + Duration::from_millis(50);
        store.native_expire(b"gone", Some(deadline))?;
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
        let temp = dir.join("disk.tmp");
        fs::create_dir(&temp)?;
        assert!(store.sweep().is_err());
        fs::remove_dir(temp)?;
        store.sweep()?;
        assert!(fs::metadata(&path)?.len() < 1024);
        assert_eq!(store.memory_usage()?.payload_bytes, 4);
        drop(store);
        let db = DiskStore::open(dir)?;
        db.native_read(b"keep", |v| assert_eq!(v.unwrap(), b"live"))?;
        assert_eq!(db.expiration(b"gone")?, None);
        Ok(())
    })
}

#[test]
fn sweep_reclaims_data_expired_while_closed() -> io::Result<()> {
    with_store("closed-ttl", |store, dir| {
        store.native_put(b"ttl", &vec![1; 128 << 10])?;
        let deadline = Instant::now() + Duration::from_millis(50);
        store.native_expire(b"ttl", Some(deadline))?;
        drop(store);
        thread::sleep(
            deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(10),
        );
        let store = DiskStore::open(dir)?;
        store.sweep()?;
        assert_eq!(store.memory_usage()?.keys, 0);
        assert_eq!(fs::metadata(dir.join("state.wal"))?.len(), 8);
        Ok(())
    })
}

#[test]
fn timed_members_survive_rewrite_and_are_swept_after_reopen() -> io::Result<()> {
    use nazo_state::native::Native;
    with_store("members", |store, dir| {
        let db = Native::new(&store);
        db.sadd(b"s", &[b"durable", b"temporary"])?;
        db.smember_expire(
            b"s",
            &[b"temporary"],
            Some(store.native_time_millis() + 100),
            Default::default(),
        )?;
        store.compact()?;
        drop(store);
        let store = DiskStore::open(dir)?;
        store.native_set_active_expiry(false);
        thread::sleep(Duration::from_millis(120));
        let end = fs::metadata(dir.join("state.wal"))?.len();
        store.sweep()?;
        assert_eq!(fs::metadata(dir.join("state.wal"))?.len(), end);
        store.native_set_active_expiry(true);
        store.sweep()?;
        assert_eq!(Native::new(&store).scard(b"s")?, 1);
        drop(store);
        let store = DiskStore::open(dir)?;
        assert_eq!(Native::new(&store).smembers(b"s")?, [b"durable".to_vec()]);
        Ok(())
    })
}

#[test]
fn opaque_prefixes_do_not_block_expiry_or_hide_read_failures() -> io::Result<()> {
    use nazo_state::native::Native;
    with_store("opaque", |store, dir| {
        for tag in b"eEuU" {
            store.put(&[*tag], &[0xff, *tag, 1], None)?;
        }
        let db = Native::new(&store);
        db.hset(b"z", b"f", b"v")?;
        db.hfield_expire(
            b"z",
            &[b"f"],
            Some(store.native_time_millis() + 100),
            Default::default(),
        )?;
        drop(store);
        let store = DiskStore::open(dir)?;
        thread::sleep(Duration::from_millis(120));
        store.sweep()?;
        assert!(store.expiration(b"z")?.is_none());
        for tag in b"eEuU" {
            store.native_read(&[*tag], |value| {
                assert_eq!(value, Some([0xff, *tag, 1].as_slice()))
            })?;
        }

        // A real read error happens before the timer can inspect the payload.
        let marker = b"\xffeopaque-value";
        store.put(b"a", marker, None)?;
        let wal = dir.join("state.wal");
        let offset = fs::read(&wal)?
            .windows(marker.len())
            .position(|w| w == marker)
            .unwrap();
        let mut file = fs::OpenOptions::new().write(true).open(wal)?;
        file.seek(SeekFrom::Start(offset as u64))?;
        file.write_all(b"!")?;
        assert_eq!(
            store.sweep().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        Ok(())
    })
}
