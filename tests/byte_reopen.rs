#![cfg(feature = "fixed-clock")]

use nazo_state::{DurableStore, FixedClock, WriteStore};
use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

type W = WriteStore<Vec<u8>, Vec<u8>>;
type S = DurableStore<Vec<u8>, Vec<u8>>;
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
        assert_eq!(new.read(&key, |v| v.cloned())?, Some(large.clone()));
        assert_eq!(new.read(&vec![1], |v| v.cloned())?, None);
        assert_eq!(new.read(&Vec::new(), |v| v.cloned())?, Some(Vec::new()));
        new.update(key.clone(), |entry| {
            assert_eq!(entry.unwrap().expires_at, Some(deadline));
            (nazo_state::Change::Keep, ())
        })?;
        new.remove_many_owned(vec![Vec::new(), key.clone()])?;
        new.insert(vec![5], large.clone())?;
    }
    let old = W::open_with_shards_and_clock(&path.0, 4, clock)?;
    assert_eq!(old.resident_len()?, 1);
    assert_eq!(old.read(&vec![5], |v| v.cloned())?, Some(large));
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
        assert_eq!(db.read(&vec![1], |v| v.cloned())?, Some(vec![7]));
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
            db.update(b"k".to_vec(), |entry| {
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
fn generic_replay_checks_crc_before_deserialize_and_drops_on_later_failure() -> io::Result<()> {
    use serde::{Deserialize, Deserializer, Serialize};
    static BUILT: AtomicUsize = AtomicUsize::new(0);
    static DROPPED: AtomicUsize = AtomicUsize::new(0);
    #[derive(Serialize)]
    struct Counted(u8);
    impl<'de> Deserialize<'de> for Counted {
        fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
            let value = u8::deserialize(de)?;
            BUILT.fetch_add(1, Ordering::SeqCst);
            Ok(Self(value))
        }
    }
    impl Drop for Counted {
        fn drop(&mut self) {
            DROPPED.fetch_add(1, Ordering::SeqCst);
        }
    }
    let path = Temp::new();
    let wal = path.0.join("state.wal");
    let payload = [1, 0, 1, 7, 0]; // Put(u8, Counted(u8), None)
    let crc = crc32fast::hash(&payload);
    let bad = frame(&payload, !crc);
    for (good, expected) in [(false, 0), (true, 1)] {
        let mut bytes = b"NZSTATE1".to_vec();
        if good {
            bytes.extend(frame(&payload, crc));
        }
        bytes.extend(&bad);
        fs::write(&wal, &bytes)?;
        let recovered = WriteStore::<u8, Counted>::open(&path.0);
        assert!(matches!(recovered,Err(e) if e.kind()==io::ErrorKind::InvalidData));
        assert_eq!(BUILT.load(Ordering::SeqCst), expected);
        assert_eq!(DROPPED.load(Ordering::SeqCst), expected);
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
    reopened.read(&key, |v| assert_eq!(v, Some(&expected)))?;
    Ok(())
}
