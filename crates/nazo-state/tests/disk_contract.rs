//! Exercise both public views over one file-backed fixture.
#![cfg(all(feature = "persistence", not(target_family = "wasm")))]

#[path = "support/disk.rs"]
mod disk;
use disk::Disk;
use nazo_state::{Change, DecimalI64, TypedStore, native::Native};
use std::{fs, io, sync::Arc, time::SystemTime};

fn test_dir(name: &str) -> io::Result<std::path::PathBuf> {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("nazo-disk-{name}-{}-{nonce}", std::process::id()));
    fs::create_dir(&dir)?;
    Ok(dir)
}

#[test]
fn native_and_typed_views_reopen_one_file_index() -> io::Result<()> {
    let dir = test_dir("reopen")?;
    {
        let store = Arc::new(Disk::open(&dir)?);
        let db = Native::new(store.as_ref());
        let typed = TypedStore::<str, DecimalI64, _>::from_bytes(store.clone());
        typed.set("a", &DecimalI64(40))?;
        assert_eq!(db.incr(b"a", 2)?, 42);
        assert!(db.expire(b"a", 3600)?);
        typed.transaction(["a", "b"], |[a, b]| {
            let a = a.unwrap();
            assert_eq!(a.value, 42);
            assert!(b.is_none());
            Ok((
                [
                    Change::until(DecimalI64(41), a.expires_at.unwrap()),
                    Change::set(DecimalI64(1)),
                ],
                (),
            ))
        })?;
        assert_eq!(db.hset(b"h", b"field", b"before")?, 1);
        assert_eq!(db.hset(b"h", b"field", b"after")?, 0);
        db.set(b"h2", b"string")?;
        assert!(db.hset(b"h2", b"field", b"x").is_err());
        assert_eq!(db.get(b"h2")?, Some(b"string".to_vec()));
        db.mset(&[(b"", b""), (b"\xff", b"\xff\0"), (b"old", b"value")])?;
        assert!(db.expire(b"old", 0)?);
        assert!(db.del(b"h2")?);
        typed.read_many(&["b", "old", "b"], |rows| {
            assert_eq!(rows.get(0)?, Some(1));
            assert_eq!(rows.get(1)?, None);
            assert_eq!(rows.get(2)?, Some(1));
            Ok(())
        })?;
        assert!(
            typed
                .transaction::<2, ()>(["a", "a"], |_| panic!("duplicate"))
                .is_err()
        );
        let error = typed
            .update_field::<1>("a", 0, |field| {
                field[0] = b'9';
                Err(io::ErrorKind::InvalidData.into())
            })
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        // Fail publication after both new payloads have been appended.
        let before = fs::metadata(dir.join("data"))?.len();
        fs::create_dir(dir.join("index.tmp"))?;
        assert!(
            typed
                .transaction(["a", "b"], |_| Ok((
                    [Change::set(DecimalI64(0)), Change::set(DecimalI64(42))],
                    ()
                )))
                .is_err()
        );
        assert_eq!(fs::metadata(dir.join("data"))?.len(), before + 3);
        assert_eq!(
            db.mget(&[b"a", b"b"])?,
            [Some(b"41".to_vec()), Some(b"1".to_vec())]
        );
    }
    {
        let db = Native::new(Disk::open(&dir)?);
        assert_eq!(db.get(b"a")?.as_deref(), Some(&b"41"[..]));
        assert_eq!(db.get(b"b")?.as_deref(), Some(&b"1"[..]));
        assert!(db.pttl(b"a")? > 0);
        assert_eq!(db.get(b"old")?, None);
        assert_eq!(db.get(b"h2")?, None);
        assert_eq!(db.get(b"")?, Some(vec![]));
        assert_eq!(db.get(b"\xff")?, Some(vec![255, 0]));
        assert_eq!(db.hget(b"h", b"field")?, Some(b"after".to_vec()));
    }
    fs::remove_dir_all(dir)
}

#[test]
fn reads_only_fetch_the_selected_payload() -> io::Result<()> {
    let dir = test_dir("truncate")?;
    {
        let db = Native::new(Disk::open(&dir)?);
        db.set(b"a", b"41")?;
        db.set(b"last", b"payload")?;
        let data = fs::File::options().write(true).open(dir.join("data"))?;
        data.set_len(data.metadata()?.len() - 1)?;
        assert_eq!(db.get(b"a")?, Some(b"41".to_vec()));
        // A truncated payload is an I/O error, never a cache hit or a missing key.
        assert_eq!(
            db.get(b"last").unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
    fs::remove_dir_all(dir)
}
