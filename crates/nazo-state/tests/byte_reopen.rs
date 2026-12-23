#![cfg(feature = "fixed-clock")]

use nazo_state::{DurableStore, FixedClock, WriteStore};
use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

type W = WriteStore;
type S = DurableStore;
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "nz-byte-recovery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn write_checkpoint_sync_append_write_reopen() -> io::Result<()> {
    let path = Temp::new();
    let clock = FixedClock::new();
    let large = vec![219; 173_203];
    let key = vec![131; 85_273];
    let deadline = Instant::now() + Duration::from_secs(3600);
    {
        let write = W::open_with_shards_and_clock(&path.0, 4, clock)?;
        write.insert_until(key.clone(), large.clone(), deadline)?;
        write.insert(Vec::new(), Vec::new())?;
        write.insert(vec![1], vec![3])?;
        write.checkpoint()?;
        write.remove(vec![1])?;
        write.written_prefix()?.sync()?;
    }
    {
        let sync = S::open_with_shards_and_clock(&path.0, 4, clock)?;
        assert!(
            matches!(W::open_with_shards_and_clock(&path.0,4,clock),Err(e) if e.kind()==io::ErrorKind::WouldBlock)
        );
        assert_eq!(
            sync.read(&key, |v| v.map(<[u8]>::to_vec))?,
            Some(large.clone())
        );
        assert_eq!(sync.read(&[1], |v| v.map(<[u8]>::to_vec))?, None);
        assert_eq!(
            sync.read(&Vec::new(), |v| v.map(<[u8]>::to_vec))?,
            Some(Vec::new())
        );
        sync.update(&key, |entry| {
            assert_eq!(entry.unwrap().expires_at, Some(deadline));
            (nazo_state::Change::Keep, ())
        })?;
        sync.remove_many_owned(vec![Vec::new(), key.clone()])?;
        sync.insert(vec![5], large.clone())?;
    }
    let write = W::open_with_shards_and_clock(&path.0, 4, clock)?;
    assert_eq!(write.resident_len()?, 1);
    assert_eq!(write.read(&[5], |v| v.map(<[u8]>::to_vec))?, Some(large));
    Ok(())
}

fn frame(payload: &[u8], crc: u32) -> Vec<u8> {
    let len = payload.len() as u64;
    [
        len.to_le_bytes().as_slice(),
        &(!len).to_le_bytes(),
        &crc.to_le_bytes(),
        payload,
    ]
    .concat()
}

#[test]
fn malformed_complete_frames_fail_closed_and_torn_tail_is_atomic() -> io::Result<()> {
    let path = Temp::new();
    let clock = FixedClock::new();
    let wal = path.0.join("state.wal");
    let prefix = {
        let old = W::open_with_shards_and_clock(&path.0, 4, clock)?;
        old.insert(vec![1], vec![7])?;
        old.sync()?;
        fs::read(&wal)?
    };
    for payload in [
        vec![],
        vec![0, 99],
        vec![2, 1, 1, 1],
        vec![1, 0, 4, 1],
        vec![1, 9],
        vec![255; 70000],
    ] {
        for crc in [crc32fast::hash(&payload), !crc32fast::hash(&payload)] {
            let bytes = [prefix.clone(), frame(&payload, crc)].concat();
            fs::write(&wal, &bytes)?;
            let error = W::open_with_shards_and_clock(&path.0, 4, clock)
                .err()
                .expect("invalid payload accepted");
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            if crc != crc32fast::hash(&payload) {
                assert!(error.to_string().contains("checksum"));
            }
            assert_eq!(fs::read(&wal)?, bytes);
        }
    }
    // Two deletes in one frame. No prefix of an incomplete frame may apply.
    let payload = [2, 1, 1, 1, 1, 1, 2];
    let tail = frame(&payload, crc32fast::hash(&payload));
    for end in 0..tail.len() {
        fs::write(&wal, [prefix.as_slice(), &tail[..end]].concat())?;
        let db = W::open_with_shards_and_clock(&path.0, 4, clock)?;
        assert_eq!(db.read(&[1], |v| v.map(<[u8]>::to_vec))?, Some(vec![7]));
        assert_eq!(fs::read(&wal)?, prefix);
    }
    fs::write(&wal, [prefix.as_slice(), &tail].concat())?;
    let db = W::open_with_shards_and_clock(&path.0, 4, clock)?;
    assert_eq!(db.resident_len()?, 0);
    Ok(())
}

#[test]
fn byte_window_edges_and_repeated_keys_preserve_order_and_deadlines() -> io::Result<()> {
    use serde::Serialize;
    use std::time::{SystemTime, UNIX_EPOCH};
    #[derive(Serialize)]
    enum Op<'a> {
        Put {
            key: &'a [u8],
            value: &'a [u8],
            expires_at: Option<SystemTime>,
            no_evict: bool,
        },
        Delete {
            key: &'a [u8],
        },
    }
    let clock = FixedClock::new();
    let future = SystemTime::now() + Duration::from_secs(3600);
    for size in [32640, 32768, 65535, 65536, 65537] {
        let path = Temp::new();
        let wal = path.0.join("state.wal");
        let value = vec![0xe7; size];
        let payload = postcard::to_stdvec(&vec![
            Op::Put {
                key: b"k",
                value: b"first",
                expires_at: None,
                no_evict: false,
            },
            Op::Delete { key: b"k" },
            Op::Put {
                key: b"k",
                value: &value,
                expires_at: Some(future),
                no_evict: false,
            },
            Op::Put {
                key: b"gone",
                value: b"live",
                expires_at: None,
                no_evict: false,
            },
            Op::Put {
                key: b"gone",
                value: b"old",
                expires_at: Some(UNIX_EPOCH),
                no_evict: false,
            },
        ])
        .unwrap();
        let bytes = [
            b"NZSTLOG1".as_slice(),
            &frame(&payload, crc32fast::hash(&payload)),
        ]
        .concat();
        fs::write(&wal, &bytes)?;
        {
            let db = W::open_with_shards_and_clock(&path.0, 4, clock)?;
            assert_eq!(db.resident_len()?, 1);
            db.update(b"k", |entry| {
                let entry = entry.unwrap();
                assert_eq!(entry.value, &value);
                assert_eq!(
                    entry.expires_at.and_then(|d| clock.to_wall(d)),
                    Some(future)
                );
                (nazo_state::Change::Keep, ())
            })?;
        }
        assert_eq!(fs::read(&wal)?, bytes);
    }
    Ok(())
}

#[test]
fn owned_replacement_transfers_the_previous_value_and_survives_checkpoint() -> io::Result<()> {
    let bytes = Temp::new();
    drop(W::open_with_shards(&bytes.0, 4)?);
    let store = S::open_with_shards(&bytes.0, 4)?;
    let k = vec![0, 255, 9];
    let v = vec![0xfe; 16384];
    assert!(store.insert(k.clone(), v.clone())?.is_none());
    let old_addr = store.read(&k, |v| v.unwrap().as_ptr() as usize)?;
    let old = store.insert(k.clone(), vec![3; 129])?.unwrap();
    assert_eq!(old.as_ptr() as usize, old_addr);
    assert_eq!(old, v);
    store.checkpoint()?;
    drop(store);
    W::open_with_shards(&bytes.0, 4)?.read(&k, |v| assert_eq!(v.unwrap(), &vec![3; 129]))?;
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn owned_bytes_follow_the_recorded_extent_format_after_reopen() -> io::Result<()> {
    let dir = Temp::new();
    let key = vec![0; 129];
    let large = vec![9; 65537];
    let expected = vec![71; 16384];
    let sync = S::open_parallel_with_shards(&dir.0, 8)?;
    assert!(sync.insert(key.clone(), large.clone())?.is_none());
    drop(sync);
    let write = W::open_with_shards(&dir.0, 8)?;
    assert_eq!(write.insert(key.clone(), expected.clone())?, Some(large));
    write.durability_barrier()?;
    drop(write);
    let reopened = S::open_with_shards(&dir.0, 8)?;
    reopened.read(&key, |v| assert_eq!(v, Some(expected.as_slice())))?;
    Ok(())
}

#[test]
fn checkpoint_counts_live_rows_across_a_varint_boundary_and_reopens_after_an_append()
-> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        use nazo_state::PersistentStore;
        let temp = Temp::new();
        let key = |id: u8| if id == 0 { vec![id; 65536] } else { vec![id] };
        let value = |id: u8| match id {
            0 => vec![id; 65535],
            1 => vec![id; 65536],
            2 => vec![id; 65537],
            _ => vec![id; 2048],
        };
        {
            let db = PersistentStore::<SYNC>::open_with_shards(&temp.0, 8)?;
            for keys in [0u8..64, 64..127] {
                let values = keys.map(|id| (key(id), value(id))).collect();
                db.replace_many_owned(values)?;
            }
            let expiry = Instant::now() + Duration::from_millis(35);
            db.insert_until(vec![127], vec![127; 71_045], expiry)?;
            std::thread::sleep(expiry.saturating_duration_since(Instant::now()));
            db.checkpoint()?;
            db.put(&[128], &[128], None)?;
            db.durability_barrier()?;
        }
        let db = PersistentStore::<SYNC>::open_with_shards(&temp.0, 8)?;
        assert_eq!(db.resident_len()?, 128);
        for id in 0u8..127 {
            db.read(&key(id), |v| assert_eq!(v.unwrap(), value(id)))?;
        }
        db.read(&[127], |v| assert!(v.is_none()))?;
        db.read(&[128], |v| assert_eq!(v, Some(&[128][..])))?;
        Ok(())
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn small_returned_predecessors_release_large_keys_across_reopen() -> io::Result<()> {
    let check = |path: Temp| -> io::Result<()> {
        let key = vec![137; 131_071];
        {
            let db = W::open_with_shards_and_clock(&path.0, 4, FixedClock::new())?;
            assert!(db.insert(key.clone(), vec![17])?.is_none());
            let old = db.insert(key.clone(), vec![18])?.unwrap();
            assert_eq!(old, [17]);
            assert!(old.capacity() < key.len());
            db.durability_barrier()?;
        }
        {
            let db = S::open_with_shards_and_clock(&path.0, 4, FixedClock::new())?;
            let old = db.insert(key.clone(), vec![19])?.unwrap();
            assert_eq!(old, [18]);
            assert!(old.capacity() < key.len());
            let old = db.remove(&key)?.unwrap();
            assert_eq!(old, [19]);
            assert!(old.capacity() < key.len());
        }
        let db = W::open_with_shards_and_clock(&path.0, 4, FixedClock::new())?;
        assert!(db.read(&key, |v| v.is_none())?);
        Ok(())
    };
    check(Temp::new())?;
    #[cfg(target_os = "linux")]
    {
        let parallel = Temp::new();
        drop(S::open_parallel_with_shards(&parallel.0, 4)?);
        check(parallel)?;
    }
    Ok(())
}

// Construct the first-release wire format without using the host's SystemTime
// for the deadline or the engine's internal operation or snapshot encoders.
fn timed_put_frame(value: &[u8; 3], stamp: Duration) -> Vec<u8> {
    let mut payload = vec![1, 0, 1, b'k', 3]; // one Put with a one-byte key
    payload.extend_from_slice(value);
    payload.push(1); // Some(deadline)
    payload.extend(postcard::to_stdvec(&(stamp.as_secs(), stamp.subsec_nanos())).unwrap());
    payload.push(0); // no_evict = false
    frame(&payload, crc32fast::hash(&payload))
}

#[test]
fn foreign_nanosecond_wal_requires_exact_field_witness_and_survives_checkpoint() -> io::Result<()> {
    fn field(stamp: Duration) -> Vec<u8> {
        let mut payload = vec![1, 4, 1, b'k', 1]; // one TimedField, offset 1
        payload.extend(postcard::to_stdvec(&(stamp.as_secs(), stamp.subsec_nanos())).unwrap());
        payload.extend([1, b'z']);
        frame(&payload, crc32fast::hash(&payload))
    }
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600;
    let stamp = Duration::new(seconds, 101);
    // A past predecessor followed by a live renewal forces the ordinary WAL's
    // second pass to recover its body and verify the historical field witness.
    for old in [stamp, Duration::new(1, 101)] {
        let directory = Temp::new();
        let wal = directory.0.join("state.wal");
        let clock = FixedClock::new();
        let open = || W::open_with_shards_and_clock(&directory.0, 4, clock);
        let mut renewal = Vec::new();
        if old != stamp {
            let mut payload = vec![1, 5, 1, b'k', 3, 1]; // Renew, body length 3, Some(deadline)
            payload.extend(postcard::to_stdvec(&(stamp.as_secs(), stamp.subsec_nanos())).unwrap());
            payload.push(0); // no_evict = false
            renewal = frame(&payload, crc32fast::hash(&payload));
        }
        let prefix = [b"NZSTLOG1".as_slice(), &timed_put_frame(b"abc", old)].concat();
        let mismatched = [
            prefix.as_slice(),
            &field(old + Duration::from_nanos(1)),
            &renewal,
        ]
        .concat();
        fs::write(&wal, &mismatched)?;
        let err = open()
            .err()
            .expect("a field with a different predecessor deadline was accepted");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&wal)?, mismatched);
        fs::write(&wal, [prefix.as_slice(), &field(old), &renewal].concat())?;
        {
            let db = open()?;
            db.read(b"k", |v| assert_eq!(v, Some(b"azc".as_slice())))?;
            db.checkpoint()?;
        }
        // A single live row produces exactly one Put in the replacement file.
        let expected = [b"NZSTLOG1".as_slice(), &timed_put_frame(b"azc", stamp)].concat();
        assert_eq!(
            fs::read(directory.0.join(".nazo-fixed/snapshot-2"))?,
            expected
        );
        open()?.read(b"k", |v| assert_eq!(v, Some(b"azc".as_slice())))?;
    }
    Ok(())
}

#[test]
fn wal_timestamp_range_rejects_unreadable_deadlines_before_publication() -> io::Result<()> {
    let directory = Temp::new();
    let wal = directory.0.join("state.wal");
    let clock = FixedClock::new();
    let open = || W::open_with_shards_and_clock(&directory.0, 4, clock);
    let max = Duration::new(i64::MAX as u64, 999_999_999);
    let beyond = max + Duration::from_nanos(1);
    let good = timed_put_frame(b"abc", max);
    let bad = timed_put_frame(b"new", beyond);
    // Even an operation overwritten by a valid row must be decoded and checked.
    let unreadable = [b"NZSTLOG1".as_slice(), &bad, &good].concat();
    fs::write(&wal, &unreadable)?;
    assert_eq!(open().err().unwrap().kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(&wal)?, unreadable);

    let original = [b"NZSTLOG1".as_slice(), &good].concat();
    fs::write(&wal, &original)?;
    let db = open()?;
    let (wall, mono) = clock.sample().unwrap();
    let epoch_offset = wall.duration_since(std::time::UNIX_EPOCH).unwrap();
    let at = mono.checked_add(beyond - epoch_offset).unwrap();
    assert_eq!(
        db.put(b"k", b"new", Some(at)).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(fs::read(&wal)?, original);
    db.read(b"k", |v| assert_eq!(v, Some(b"abc".as_slice())))?;
    db.checkpoint()?;
    drop(db);
    assert_eq!(
        fs::read(directory.0.join(".nazo-fixed/snapshot-2"))?,
        original
    );
    open()?.read(b"k", |v| assert_eq!(v, Some(b"abc".as_slice())))?;
    Ok(())
}
