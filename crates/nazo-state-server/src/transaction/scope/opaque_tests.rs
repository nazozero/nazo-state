use super::*;
use nazo_state::{
    ByteStore,
    native::{NativeBackend, catalog},
};
use std::time::Duration;

const FT: &[u8] = b"\xffFT";
const DOC: &[u8] = b"document";
const BEFORE: &[u8] = b"\xffj{\"n\":1}";

fn raw(staged: &impl Engine, edit: TransactionEdit) {
    staged
        .command_scope(|_| Ok((vec![(FT.to_vec(), edit)], ())))
        .unwrap();
}

fn owned(staged: &impl Engine, present: bool, expired: bool) {
    assert_eq!(staged.opaque_search_catalog(), present);
    staged
        .command_scope(|read| {
            let (row, due) = read.observed_entry(FT);
            assert_eq!(row.is_some() || due, present);
            assert_eq!(due, expired);
            let edits = vec![(
                DOC.to_vec(),
                Change::Put {
                    value: b"\xffj{\"n\":2}".to_vec(),
                    expires_at: None,
                }
                .into(),
            )];
            let admission = catalog::scope(read, &edits);
            if present {
                assert!(catalog::missing_search(&admission.unwrap_err()));
            } else {
                admission.unwrap();
            }
            Ok((vec![], ()))
        })
        .unwrap();
}

#[test]
fn retained_catalog_overlay_delete_and_replacement_override_expired_predecessors() {
    let store = ByteStore::new(4);
    // Retain the physical predecessor without requiring replication support.
    store.native_set_expiry_pause(u64::MAX);
    let past = Instant::now() - Duration::from_secs(1);
    store.put(FT, b"opaque original", Some(past)).unwrap();
    store.set(DOC, BEFORE);
    store
        .transaction_scope(|read| {
            let mut rows = ScopeRows::new(read);
            {
                let staged = Staged::new(&[], &mut rows)
                    .with_backend_index_state(&store)
                    .with_lazy_expiry(false);
                owned(&staged, true, true);
                raw(&staged, Change::Delete.into());
                owned(&staged, false, false);
                raw(
                    &staged,
                    Change::Put {
                        value: b"opaque replacement".to_vec(),
                        expires_at: Some(past),
                    }
                    .into(),
                );
                owned(&staged, true, true);
                raw(&staged, Change::Delete.into());
                owned(&staged, false, false);
            }
            Ok((rows.finish().0, ()))
        })
        .unwrap();
    assert!(!store.native_opaque_search_catalog());
    assert_eq!(store.get_owned(DOC).as_deref(), Some(BEFORE));
    store
        .transaction_replay_scope_with_publish(
            |read| {
                assert!(read.entry(FT).is_none());
                Ok((vec![], ()))
            },
            || {},
        )
        .unwrap();
}

#[test]
fn new_catalog_and_deadline_only_overlay_hold_ownership_without_an_initial_hint() {
    let store = ByteStore::new(4);
    store.set(DOC, BEFORE);
    let past = Instant::now() - Duration::from_secs(1);
    store
        .transaction_scope(|read| {
            let mut rows = ScopeRows::new(read);
            {
                let staged = Staged::new(&[], &mut rows)
                    .with_backend_index_state(&store)
                    .with_lazy_expiry(false);
                owned(&staged, false, false);
                raw(&staged, Change::set(b"opaque new".to_vec()).into());
                owned(&staged, true, false);
                // Raw Metadata only changes the deadline. Ordinary PEXPIRE to
                // a past instant has a separate command-level Delete contract.
                raw(
                    &staged,
                    TransactionEdit::Metadata {
                        expires_at: Some(past),
                        no_evict: true,
                    },
                );
                owned(&staged, true, true);
                raw(&staged, Change::Delete.into());
                owned(&staged, false, false);
                raw(
                    &staged,
                    TransactionEdit::Put {
                        value: b"opaque born expired".to_vec(),
                        expires_at: Some(past),
                        no_evict: true,
                        access: Default::default(),
                    },
                );
                owned(&staged, true, true);
            }
            Ok((rows.finish().0, ()))
        })
        .unwrap();
    assert!(store.native_opaque_search_catalog());
    store
        .transaction_replay_scope_with_publish(
            |read| {
                let row = read.entry(FT).unwrap();
                assert_eq!(row.value, b"opaque born expired");
                assert_eq!(row.expires_at, Some(past));
                assert!(row.no_evict);
                Ok((vec![], ()))
            },
            || {},
        )
        .unwrap();
}

#[test]
fn existing_catalog_deadline_metadata_preserves_its_physical_row() {
    let store = ByteStore::new(4);
    store.native_set_expiry_pause(u64::MAX);
    let past = Instant::now() - Duration::from_secs(1);
    store.set(FT, b"opaque original");
    store.set(DOC, BEFORE);
    store
        .transaction_scope(|read| {
            let mut rows = ScopeRows::new(read);
            {
                let staged = Staged::new(&[], &mut rows)
                    .with_backend_index_state(&store)
                    .with_lazy_expiry(false);
                owned(&staged, true, false);
                raw(
                    &staged,
                    TransactionEdit::Metadata {
                        expires_at: Some(past),
                        no_evict: true,
                    },
                );
                owned(&staged, true, true);
            }
            Ok((rows.finish().0, ()))
        })
        .unwrap();
    assert!(store.native_opaque_search_catalog());
    store
        .transaction_replay_scope_with_publish(
            |read| {
                let row = read.entry(FT).unwrap();
                assert_eq!(row.value, b"opaque original");
                assert_eq!(row.expires_at, Some(past));
                assert!(row.no_evict);
                Ok((vec![], ()))
            },
            || {},
        )
        .unwrap();
}

#[test]
fn retained_catalog_flush_then_recreation_uses_the_latest_overlay() {
    let store = ByteStore::new(4);
    store.native_set_expiry_pause(u64::MAX);
    let past = Instant::now() - Duration::from_secs(1);
    store.put(FT, b"opaque original", Some(past)).unwrap();
    store.set(DOC, BEFORE);
    store
        .transaction_scope(|read| {
            let mut rows = ScopeRows::new(read);
            {
                let staged = Staged::new(&[], &mut rows)
                    .with_backend_index_state(&store)
                    .with_lazy_expiry(false);
                owned(&staged, true, true);
                crate::keyspace::flush(&staged, None).unwrap();
                owned(&staged, false, false);
                raw(
                    &staged,
                    Change::Put {
                        value: b"recreated after flush".to_vec(),
                        expires_at: Some(past),
                    }
                    .into(),
                );
                owned(&staged, true, true);
            }
            Ok((rows.finish().0, ()))
        })
        .unwrap();
    assert!(store.native_opaque_search_catalog());
    store
        .transaction_replay_scope_with_publish(
            |read| {
                assert_eq!(read.entry(FT).unwrap().value, b"recreated after flush");
                assert!(read.entry(DOC).is_none());
                Ok((vec![], ()))
            },
            || {},
        )
        .unwrap();
}

#[test]
fn retained_catalog_overlay_rollback_never_publishes_ownership_or_source_changes() {
    let store = ByteStore::new(4);
    let future = Instant::now() + Duration::from_secs(3600);
    store.put(FT, b"opaque original", Some(future)).unwrap();
    store.put(DOC, BEFORE, Some(future)).unwrap();
    store
        .transaction_scope(|_| {
            Ok((
                [FT, DOC]
                    .into_iter()
                    .map(|key| {
                        (
                            key.to_vec(),
                            TransactionEdit::Metadata {
                                expires_at: Some(future),
                                no_evict: true,
                            },
                        )
                    })
                    .collect(),
                (),
            ))
        })
        .unwrap();
    let result = store.transaction_scope(|read| -> io::Result<(ScopeEdits, ())> {
        let mut rows = ScopeRows::new(read);
        {
            let staged = Staged::new(&[], &mut rows)
                .with_backend_index_state(&store)
                .with_lazy_expiry(false);
            owned(&staged, true, false);
            raw(&staged, Change::Delete.into());
            owned(&staged, false, false);
            staged.put(DOC, b"\xffj{\"n\":2}", None).unwrap();
        }
        let _prepared = rows.finish();
        Err(io::Error::other("reject prepared scope"))
    });
    assert_eq!(result.unwrap_err().to_string(), "reject prepared scope");
    assert!(store.native_opaque_search_catalog());
    store
        .transaction_replay_scope_with_publish(
            |read| {
                for (key, value) in [(FT, b"opaque original".as_slice()), (DOC, BEFORE)] {
                    let row = read.entry(key).unwrap();
                    assert_eq!(row.value, value);
                    assert_eq!(row.expires_at, Some(future));
                    assert!(row.no_evict);
                }
                Ok((vec![], ()))
            },
            || {},
        )
        .unwrap();
}
