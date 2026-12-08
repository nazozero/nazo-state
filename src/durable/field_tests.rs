use super::*;

#[test]
fn compact_field_replays_permanent_images_and_checkpoint_suffixes() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let dir =
            std::env::temp_dir().join(format!("nazo-field-redo-{SYNC}-{}", std::process::id()));
        // Initialize an ordinary WAL, also for Sync on Linux.
        drop(WriteStore::open_with_shards(&dir, 2)?);
        let db = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?.with_compact_wal();
        let key = b"field";
        let mut expected = vec![0x35; 96 * 1024];
        let offset = 70_000;
        db.put(key, &expected, None)?;
        let length = || std::fs::metadata(dir.join("state.wal")).map(|m| m.len());
        let before = length()?;
        assert!(db.edit_field(key, offset, |f: &mut [u8; 4]| {
            *f = *b"redo";
            Ok(())
        })?);
        assert!(length()? - before < 100);
        expected[offset..offset + 4].copy_from_slice(b"redo");
        let before = length()?;
        assert!(
            db.edit_field(key, usize::MAX, |_: &mut [u8; 1]| Ok(()))
                .is_err()
        );
        assert!(!db.edit_field(b"gone", 0, |_: &mut [u8; 1]| Ok(()))?);
        let rejected = db.edit_field(key, offset, |f: &mut [u8; 1]| {
            f[0] = 0;
            Err(io::Error::other("cancel"))
        });
        assert!(rejected.is_err());
        assert_eq!(length()?, before);
        drop(db);
        let db = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?.with_compact_wal();
        db.read(key, |v| assert_eq!(v, Some(expected.as_slice())))?;
        db.checkpoint()?;
        assert!(db.edit_field(key, offset, |f: &mut [u8; 4]| {
            *f = *b"next";
            Ok(())
        })?);
        expected[offset..offset + 4].copy_from_slice(b"next");
        drop(db);
        let db = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
        db.read(key, |v| assert_eq!(v, Some(expected.as_slice())))?;
        drop(db);
        std::fs::remove_dir_all(dir)
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn compact_field_rejects_missing_timed_and_out_of_range_bases() {
    let mut inner = ByteStore::new(1);
    let mono = Instant::now();
    let apply = |inner: &mut ByteStore, offset| {
        Operation::Field {
            key: &b"k"[..],
            offset,
            bytes: &b"xy"[..],
        }
        .replay(inner, SystemTime::UNIX_EPOCH, mono)
    };
    assert_eq!(
        apply(&mut inner, 0).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    inner.restore(b"k", Some(b"1234"), Some(mono + Duration::from_secs(60)));
    assert!(apply(&mut inner, 1).is_err());
    inner.restore(b"k", Some(b"1234"), None);
    assert!(apply(&mut inner, usize::MAX).is_err());
    assert!(apply(&mut inner, 3).is_err());
    apply(&mut inner, 2).unwrap();
    assert_eq!(inner.get_owned(b"k").as_deref(), Some(&b"12xy"[..]));
}
