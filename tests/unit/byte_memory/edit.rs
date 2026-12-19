use super::*;

#[test]
fn equal_heap_edit_retains_deadline_and_accounting_only_after_commit() {
    use std::time::{Duration, Instant};
    let store = ByteStore::new(4);
    let key = b"equal";
    let expires_at = Some(Instant::now() + Duration::from_secs(60));
    let put = |b| {
        ByteEdit::Value(Change::Put {
            value: vec![b; 512],
            expires_at,
        })
    };
    store.edit_bytes(key, |_| Ok((put(1), ()))).unwrap();
    let before = store.memory_usage();
    let rejected = store.edit_bytes_after(
        key,
        |_, _| Ok((put(2), ())),
        |_, _| Err(io::ErrorKind::Other.into()),
    );
    assert!(rejected.is_err());
    assert_eq!(store.get_owned(key), Some(vec![1; 512]));
    let next = vec![3; 512];
    let owner = next.as_ptr();
    store
        .edit_bytes(key, |_| {
            Ok((
                ByteEdit::Value(Change::Put {
                    value: next,
                    expires_at,
                }),
                (),
            ))
        })
        .unwrap();
    store.read_entry(key, |row| {
        let row = row.unwrap();
        assert_eq!(row.value.as_ptr(), owner);
        assert_eq!(row.expires_at, expires_at);
        assert_eq!(row.value, &[3; 512]);
    });
    assert_eq!(before, store.memory_usage());
    store
        .edit_bytes(key, |_| Ok((Change::set(vec![4; 512]).into(), ())))
        .unwrap();
    store.read_entry(key, |row| assert!(row.unwrap().expires_at.is_none()));
}

#[test]
fn direct_patch_publishes_catalog_and_field_deadline_changes() {
    let store = ByteStore::new(4);
    let patch = |key: &[u8], offset, bytes: &[u8]| {
        store
            .edit_bytes(key, |entry| {
                let mut patch = BytePatch::new(entry.unwrap().value.len());
                patch.replace(offset, bytes)?;
                Ok((ByteEdit::Patch(patch), ()))
            })
            .unwrap();
    };
    #[cfg(feature = "search")]
    {
        use crate::native::{Native, search::order::CATALOG};
        store.set(CATALOG, b"[[],[],[],1]");
        patch(CATALOG, 0, b"{");
        // A malformed catalog must reject document mutation even when it
        // was changed through the generic byte API.
        assert!(Native::new(&store).hset(b"d:doc", b"f", b"v").is_err());
        assert!(store.get_owned(b"d:doc").is_none());
        patch(CATALOG, 0, b"[");
        assert_eq!(Native::new(&store).hset(b"d:doc", b"f", b"v").unwrap(), 1);
    }
    let Change::Put { value, .. } =
        crate::native::encode_hash_expirations([(&b"field"[..], &b"value"[..], Some(1))]).unwrap()
    else {
        panic!("a nonempty hash has a stored image");
    };
    store.set(b"expiring", &vec![b'x'; value.len()]);
    assert_eq!(store.sweep_native_expiry(&store, 1).unwrap(), 0);
    patch(b"expiring", 0, &value);
    assert_eq!(store.sweep_native_expiry(&store, 1).unwrap(), 1);
    assert!(store.get_owned(b"expiring").is_none());
}
