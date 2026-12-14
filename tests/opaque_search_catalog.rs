//! A reduced build preserves persisted index ownership without interpreting it.
#![cfg(not(feature = "search"))]

use nazo_state::{
    ByteEdit, BytePatch, ByteStore, Change,
    native::{Native, NativeBackend, WriteIntent, catalog::SEARCH},
};
use std::io;

// A deliberately opaque catalog also covers future versions and corrupt images:
// absence of the semantic owner must never turn either into a writable document.
const CATALOG: &[u8] = b"opaque persisted index ownership";

fn protected_documents(backend: &impl NativeBackend) -> io::Result<()> {
    let native = Native::new(backend);
    let before = backend.native_read(b"doc", |raw| raw.unwrap().to_vec())?;
    let catalog = backend.native_read(SEARCH, |raw| raw.unwrap().to_vec())?;
    assert_eq!(native.hget(b"doc", b"field")?, Some(b"before".to_vec()));
    let rejected = |result: io::Result<()>| {
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Unsupported);
    };
    rejected(native.hset(b"doc", b"field", b"after").map(drop));
    rejected(native.hset(b"new-doc", b"field", b"new").map(drop));
    rejected(native.set(b"doc", b"overwritten"));
    rejected(native.del(b"doc").map(drop));
    rejected(native.mset(&[(b"ordinary", b"changed"), (b"doc", b"overwritten")]));
    assert_eq!(native.get(b"ordinary")?, Some(b"original".to_vec()));
    rejected(
        backend.native_indexed_rename(&[b"doc", b"renamed"], |rows| {
            Ok((
                vec![
                    Change::Delete.into(),
                    Change::set(rows[0].unwrap().value.to_vec()).into(),
                ],
                (),
            ))
        }),
    );
    rejected(backend.native_indexed_byte_edit(
        b"doc",
        WriteIntent::HashFields(&[b"field"]),
        |row| {
            let raw = row.unwrap().value;
            let mut patch = BytePatch::new(raw.len());
            patch.replace(raw.len() - 1, b"!")?;
            Ok((ByteEdit::Patch(patch), ()))
        },
    ));
    // A failed condition remains a no-op, and ordinary native types remain live.
    assert!(!native.hset_nx(b"doc", b"field", b"unused")?);
    native.set(b"ordinary", b"allowed")?;
    assert_eq!(native.get(b"ordinary")?, Some(b"allowed".to_vec()));
    assert!(native.getdel(b"doc").is_err());
    assert_eq!(native.getdel(b"ordinary")?, Some(b"allowed".to_vec()));
    native.set(b"ordinary", b"allowed")?;
    native.set_no_evict(b"doc", true)?;
    native.expire(b"doc", 3600)?;
    assert_eq!(native.no_evict(b"doc")?, Some(true));
    assert!(backend.native_ttl(b"doc")?.flatten().is_some());
    assert_eq!(
        backend.native_read(b"doc", |raw| raw.unwrap().to_vec())?,
        before
    );
    assert_eq!(
        backend.native_read(SEARCH, |raw| raw.unwrap().to_vec())?,
        catalog
    );
    assert!(!native.exists(b"new-doc")?);
    assert!(!native.exists(b"renamed")?);
    Ok(())
}

fn seed(backend: &impl NativeBackend) -> io::Result<()> {
    Native::new(backend).hset(b"doc", b"field", b"before")?;
    Native::new(backend).set(b"ordinary", b"original")?;
    // Raw storage remains able to restore opaque native rows atomically.
    backend.native_transaction(&[SEARCH], |_| {
        Ok((vec![Change::set(CATALOG.to_vec()).into()], ()))
    })
}

#[test]
fn opaque_catalog_protects_semantic_edits_and_keeps_raw_storage_available() -> io::Result<()> {
    for shards in [1, 8] {
        let store = ByteStore::new(shards);
        seed(&store)?;
        protected_documents(&store)?;
        store.set(b"doc", b"raw replacement");
        assert_eq!(store.get_owned(b"doc"), Some(b"raw replacement".to_vec()));
        store.delete(SEARCH)?;
        Native::new(&store).hset(b"fresh", b"field", b"now writable")?;
    }
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn opaque_catalog_recovery_checkpoint_and_both_wal_barriers_preserve_admission() -> io::Result<()> {
    fn run<const SYNC: bool>() -> io::Result<()> {
        let path = std::env::temp_dir().join(format!(
            "nazo-opaque-search-{}-{SYNC}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        {
            let store = nazo_state::PersistentStore::<SYNC>::open_with_shards(&path, 4)?;
            seed(&store)?;
            store.checkpoint()?;
        }
        {
            let store = nazo_state::PersistentStore::<SYNC>::open_with_shards(&path, 4)?;
            protected_documents(&store)?;
            store.checkpoint()?;
        }
        {
            let store = nazo_state::PersistentStore::<SYNC>::open_with_shards(&path, 4)?;
            assert_eq!(
                Native::new(&store).hget(b"doc", b"field")?,
                Some(b"before".to_vec())
            );
            assert_eq!(
                Native::new(&store)
                    .hset(b"doc", b"field", b"blocked")
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::Unsupported
            );
            assert_eq!(
                store.native_read(SEARCH, |raw| raw.unwrap().to_vec())?,
                CATALOG
            );
        }
        std::fs::remove_dir_all(path)
    }
    run::<false>()?;
    run::<true>()
}
