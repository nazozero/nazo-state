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
fn old_checkpoint_new_append_old_reopen() -> io::Result<()> {
    let path = Temp::new();
    let clock = FixedClock::new();
    let large = vec![219; 173_203];
    let key = vec![131; 85_273];
    let deadline = Instant::now() + Duration::from_secs(3600);
    {
        let old = W::open_with_shards_and_clock(&path.0, 4, clock)?;
        old.insert_until(key.clone(), large.clone(), deadline)?;
        old.insert(Vec::new(), Vec::new())?;
        old.insert(vec![1], vec![3])?;
        old.checkpoint()?;
        old.remove(vec![1])?;
        old.written_prefix()?.sync()?;
    }
    {
        let new = S::open_bytes_with_shards_and_clock(&path.0, 4, clock)?;
        assert!(
            matches!(W::open_bytes_with_shards_and_clock(&path.0,4,clock),Err(e) if e.kind()==io::ErrorKind::WouldBlock)
        );
        assert_eq!(
            new.read(&key, |v| v.map(<[u8]>::to_vec))?,
            Some(large.clone())
        );
        assert_eq!(new.read(&[1], |v| v.map(<[u8]>::to_vec))?, None);
        assert_eq!(
            new.read(&Vec::new(), |v| v.map(<[u8]>::to_vec))?,
            Some(Vec::new())
        );
        new.update(&key, |entry| {
            assert_eq!(entry.unwrap().expires_at, Some(deadline));
            (nazo_state::Change::Keep, ())
        })?;
        new.remove_many_owned(vec![Vec::new(), key.clone()])?;
        new.insert(vec![5], large.clone())?;
    }
    let old = W::open_with_shards_and_clock(&path.0, 4, clock)?;
    assert_eq!(old.resident_len()?, 1);
    assert_eq!(old.read(&[5], |v| v.map(<[u8]>::to_vec))?, Some(large));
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
            for optimized in [false, true] {
                let r = if optimized {
                    W::open_bytes_with_shards_and_clock(&path.0, 4, clock)
                } else {
                    W::open_with_shards_and_clock(&path.0, 4, clock)
                };
                let e = r.err().expect("invalid payload accepted");
                assert_eq!(e.kind(), io::ErrorKind::InvalidData);
                if crc != crc32fast::hash(&payload) {
                    assert!(e.to_string().contains("checksum"));
                }
                assert_eq!(fs::read(&wal)?, bytes);
            }
        }
    }
    // Two deletes in one frame. No prefix of an incomplete frame may apply.
    let payload = [2, 1, 1, 1, 1, 1, 2];
    let tail = frame(&payload, crc32fast::hash(&payload));
    for end in 0..tail.len() {
        fs::write(&wal, [prefix.as_slice(), &tail[..end]].concat())?;
        let db = W::open_bytes_with_shards_and_clock(&path.0, 4, clock)?;
        assert_eq!(db.read(&[1], |v| v.map(<[u8]>::to_vec))?, Some(vec![7]));
        assert_eq!(fs::read(&wal)?, prefix);
    }
    fs::write(&wal, [prefix.as_slice(), &tail].concat())?;
    let db = W::open_bytes_with_shards_and_clock(&path.0, 4, clock)?;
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
        },
        Delete {
            key: &'a [u8],
        },
    }
    let clock = FixedClock::new();
    let future = SystemTime::now() + Duration::from_secs(3600);
    for size in [65535, 65536, 65537] {
        let path = Temp::new();
        let wal = path.0.join("state.wal");
        let value = vec![0xe7; size];
        let payload = postcard::to_stdvec(&vec![
            Op::Put {
                key: b"k",
                value: b"first",
                expires_at: None,
            },
            Op::Delete { key: b"k" },
            Op::Put {
                key: b"k",
                value: &value,
                expires_at: Some(future),
            },
            Op::Put {
                key: b"gone",
                value: b"live",
                expires_at: None,
            },
            Op::Put {
                key: b"gone",
                value: b"old",
                expires_at: Some(UNIX_EPOCH),
            },
        ])
        .unwrap();
        let bytes = [
            b"NZSTATE1".as_slice(),
            &frame(&payload, crc32fast::hash(&payload)),
        ]
        .concat();
        fs::write(&wal, &bytes)?;
        for fast in [false, true] {
            let db = if fast {
                W::open_bytes_with_shards_and_clock(&path.0, 4, clock)?
            } else {
                W::open_with_shards_and_clock(&path.0, 4, clock)?
            };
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
fn owned_byte_writes_match_generic_frames_and_reopen_in_either_mode() -> io::Result<()> {
    let generic = Temp::new();
    let bytes = Temp::new();
    let old = W::open_with_shards(&generic.0, 4)?;
    let new = W::open_with_shards(&bytes.0, 4)?;
    for (i, len) in [0, 1, 64, 107, 108, 109, 127, 128, 255, 16383, 16384, 65537]
        .into_iter()
        .enumerate()
    {
        let key = vec![0, 255, (i % 3) as u8];
        let value: Vec<u8> = (0..len).map(|j| (i + j) as u8).collect();
        assert_eq!(
            old.insert(key.clone(), value.clone())?,
            new.insert_bytes(key, value)?
        );
    }
    old.durability_barrier()?;
    new.durability_barrier()?;
    drop((old, new));
    assert_eq!(
        fs::read(generic.0.join("state.wal"))?,
        fs::read(bytes.0.join("state.wal"))?
    );
    let store = S::open_with_shards(&bytes.0, 4)?;
    let k = vec![0, 255, 9];
    let v = vec![0xfe; 16384];
    assert!(store.insert_bytes(k.clone(), v.clone())?.is_none());
    let old_addr = store.read(&k, |v| v.unwrap().as_ptr() as usize)?;
    let old = store.insert_bytes(k.clone(), vec![3; 129])?.unwrap();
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
    assert_eq!(
        write.insert_bytes(key.clone(), expected.clone())?,
        Some(large)
    );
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
