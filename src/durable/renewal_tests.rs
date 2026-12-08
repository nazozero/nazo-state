use super::*;
use std::fs::{self, OpenOptions};
use std::io::Write;

fn path(name: &str) -> std::path::PathBuf {
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("nazo-renew-{name}-{}-{time}", std::process::id()))
}

#[cfg(feature = "fixed-clock")]
#[test]
fn renew_after_expiry_replays_real_fields_across_a_checkpoint_and_torn_tail() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let dir = path("cut");
        drop(WriteStore::open_with_shards(&dir, 2)?);
        let clock = crate::FixedClock::new();
        let deadline = Instant::now() + Duration::from_secs(3600);
        let stamp = clock.to_wall(deadline).unwrap();
        let db =
            PersistentStore::<SYNC>::open_with_shards_and_clock(&dir, 2, clock)?.with_compact_wal();
        let mut expected = vec![123; 96 * 1024];
        db.put(b"keep", &expected, Some(deadline))?;
        db.put(b"gone", &expected, Some(deadline))?;
        db.put(b"replace", &expected, Some(deadline))?;
        db.checkpoint()?;
        for k in [b"keep".as_slice(), b"gone", b"replace"] {
            assert!(db.edit_field(k, 70000, |f: &mut [u8; 4]| {
                *f = *b"past";
                Ok(())
            })?);
            assert!(db.set_expiration(k, None)?);
            assert!(db.edit_field(k, 3, |f: &mut [u8; 3]| {
                *f = *b"now";
                Ok(())
            })?);
        }
        db.remove(b"gone")?;
        db.put(b"replace", b"new", None)?;
        db.durability_barrier()?;
        expected[70000..70004].copy_from_slice(b"past");
        expected[3..6].copy_from_slice(b"now");
        drop(db);
        let wal = dir.join("state.wal");
        let intact = fs::read(&wal)?;
        OpenOptions::new()
            .append(true)
            .open(&wal)?
            .write_all(b"short")?;
        let db =
            PersistentStore::<SYNC>::open_at::<false>(&dir, 2, stamp, Instant::now(), false, None)?;
        db.read(b"keep", |v| assert_eq!(v, Some(expected.as_slice())))?;
        db.read(b"replace", |v| assert_eq!(v, Some(&b"new"[..])))?;
        db.read(b"gone", |v| assert!(v.is_none()))?;
        assert_eq!(db.ttl(b"keep")?, Some(None));
        assert_eq!(fs::read(&wal)?, intact);
        drop(db);
        fs::remove_dir_all(dir)
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn invalid_final_renewal_leaves_a_torn_tail_and_releases_the_directory_lock() -> io::Result<()> {
    for with_partial_base in [false, true] {
        let dir = path("invalid");
        let wal = dir.join("state.wal");
        let mut journal = Journal::open(&dir, |_| Ok(()))?;
        let key = Bytes(b"orphan");
        if with_partial_base {
            let op = Operation::Put {
                key,
                value: Bytes(b"x"),
                expires_at: Some(SystemTime::UNIX_EPOCH),
            };
            journal.append(&postcard::to_stdvec(&[op][..]).unwrap())?;
        }
        let op: WalOp = Operation::Renew {
            key,
            value_len: 1,
            expires_at: None,
        };
        journal.append(&postcard::to_stdvec(&[op][..]).unwrap())?;
        if with_partial_base {
            let field = Operation::Field {
                key,
                offset: 1,
                bytes: Bytes(b"ab"),
            };
            journal.append(&postcard::to_stdvec(&[field][..]).unwrap())?;
        }
        drop(journal);
        OpenOptions::new()
            .append(true)
            .open(&wal)?
            .write_all(b"short")?;
        let before = fs::read(&wal)?;
        for _ in 0..2 {
            assert_eq!(
                WriteStore::open(&dir).err().unwrap().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(fs::read(&wal)?, before);
        }
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn extent_root_rejects_fully_checksummed_ordinary_only_renewal() -> io::Result<()> {
    let dir = path("extent");
    let db = DurableStore::open_parallel_with_shards(&dir, 2)?;
    db.put(b"k", b"value", None)?;
    let op: WalOp = Operation::Renew {
        key: Bytes(b"k"),
        value_len: 5,
        expires_at: None,
    };
    db.append(&[op])?;
    drop(db);
    assert_eq!(
        DurableStore::open(&dir).err().unwrap().kind(),
        io::ErrorKind::InvalidData
    );
    fs::remove_dir_all(dir)
}
