use super::*;
use crate::TransactionEdit;
use std::{cell::Cell, collections::BTreeSet};

#[cfg(any(feature = "persistence", feature = "search"))]
#[test]
fn snapshot_publication_is_atomic_even_for_empty_replacements() {
    let store = ByteStore::new(4);
    store.set(b"obsolete", b"old");
    let make = || SnapshotEntry {
        no_evict: false,
        key: b"new".to_vec(),
        value: b"next".to_vec(),
        expires_at: None,
    };
    assert!(
        store
            .replace_snapshot_after(
                vec![make()],
                |_, _| Err(io::Error::other("rejected snapshot journal")),
                || panic!("rejected replacement notified"),
            )
            .is_err()
    );
    assert_eq!(store.get_owned(b"obsolete").as_deref(), Some(&b"old"[..]));
    assert!(store.get_owned(b"new").is_none());
    assert!(
        store
            .replace_snapshot_with_publish(vec![make(), make()], || panic!(
                "duplicate snapshot notified"
            ))
            .is_err()
    );
    for entries in [vec![make()], vec![], vec![]] {
        let called = Cell::new(false);
        store
            .replace_snapshot_with_publish(entries, || {
                assert!(
                    store
                        .shards
                        .iter()
                        .all(|shard| shard.table.try_read().is_none())
                );
                called.set(true);
            })
            .unwrap();
        assert!(called.get());
        assert!(store.get_owned(b"obsolete").is_none());
    }
    assert_eq!(store.resident_len(), 0);
}

#[test]
fn publication_hook_keeps_each_affected_guard_for_zero_one_two_and_many_keys() {
    let store = ByteStore::new(4);
    let mut keys = vec![None; store.shards.len()];
    for n in 0u32.. {
        let key = n.to_le_bytes().to_vec();
        let shard = store.write_route(&key).1;
        keys[shard].get_or_insert(key);
        if keys.iter().all(Option::is_some) {
            break;
        }
    }
    let keys: Vec<_> = keys.into_iter().map(Option::unwrap).collect();
    for count in 0..=keys.len() {
        let keys: Vec<_> = keys[..count].iter().map(Vec::as_slice).collect();
        let affected: BTreeSet<_> = keys.iter().map(|key| store.write_route(key).1).collect();
        for keep in [false, true] {
            let called = Cell::new(0);
            let result = store
                .transaction_edits_with_publish(
                    &keys,
                    |_| {
                        Ok((
                            keys.iter()
                                .map(|_| {
                                    if keep {
                                        Change::Keep.into()
                                    } else {
                                        Change::set(b"committed".to_vec()).into()
                                    }
                                })
                                .collect(),
                            42,
                        ))
                    },
                    || {
                        called.set(called.get() + 1);
                        for (index, shard) in store.shards.iter().enumerate() {
                            assert_eq!(shard.table.try_read().is_none(), affected.contains(&index));
                        }
                    },
                )
                .unwrap();
            assert_eq!(result, 42);
            assert_eq!(called.get(), 1);
            for key in &keys {
                assert_eq!(store.get_owned(key).as_deref(), Some(&b"committed"[..]));
            }
        }
    }
}

#[test]
fn scope_publication_hook_follows_edits_and_keeps_all_guards_even_without_edits() {
    let store = ByteStore::new(4);
    for empty in [false, true] {
        let called = Cell::new(false);
        store
            .transaction_scope_with_publish(
                |_| {
                    Ok((
                        if empty {
                            vec![]
                        } else {
                            vec![
                                (b"a".to_vec(), Change::set(b"new".to_vec()).into()),
                                (b"b".to_vec(), Change::set(b"other".to_vec()).into()),
                            ]
                        },
                        (),
                    ))
                },
                || {
                    assert!(
                        store
                            .shards
                            .iter()
                            .all(|shard| shard.table.try_read().is_none())
                    );
                    called.set(true);
                },
            )
            .unwrap();
        assert!(called.get());
        assert_eq!(store.get_owned(b"a").as_deref(), Some(&b"new"[..]));
        assert_eq!(store.get_owned(b"b").as_deref(), Some(&b"other"[..]));
    }
}

#[test]
fn rejection_never_runs_publication_and_result_destructors_run_after_guards() {
    struct ResultDrop<'a>(&'a ByteStore, &'a Cell<bool>);
    impl Drop for ResultDrop<'_> {
        fn drop(&mut self) {
            assert!(
                self.0
                    .shards
                    .iter()
                    .all(|shard| shard.table.try_read().is_some())
            );
            self.1.set(true);
        }
    }
    let store = ByteStore::new(4);
    for scoped in [false, true] {
        let dropped = Cell::new(false);
        let result = if scoped {
            store.transaction_scope_with_publish(
                |_| {
                    Ok((
                        vec![(b"missing".to_vec(), TransactionEdit::Expiration(None))],
                        ResultDrop(&store, &dropped),
                    ))
                },
                || panic!("invalid scope must not publish"),
            )
        } else {
            store.transaction_edits_with_publish(
                &[b"missing"],
                |_| {
                    Ok((
                        vec![TransactionEdit::Expiration(None)],
                        ResultDrop(&store, &dropped),
                    ))
                },
                || panic!("invalid edits must not publish"),
            )
        };
        assert!(result.is_err());
        assert!(dropped.get());
    }
    assert!(
        store
            .transaction_scope_with_publish::<()>(
                |_| Err(io::Error::other("abort")),
                || panic!("rejected scope must not publish")
            )
            .is_err()
    );
    assert!(
        store
            .transaction_edits_with_publish::<()>(
                &[b"a"],
                |_| Err(io::Error::other("abort")),
                || panic!("rejected callback must not publish")
            )
            .is_err()
    );
    assert!(
        store
            .transaction_edits_with_publish::<()>(
                &[b"a", b"a"],
                |_| panic!("duplicate keys"),
                || panic!("duplicate transaction must not publish")
            )
            .is_err()
    );
    assert!(
        store
            .transaction_scope_with_publish(
                |_| Ok((
                    vec![
                        (b"a".to_vec(), TransactionEdit::Touch),
                        (b"a".to_vec(), TransactionEdit::Touch)
                    ],
                    ()
                )),
                || panic!("duplicate scope must not publish")
            )
            .is_err()
    );
}

#[cfg(feature = "key-watch")]
#[test]
fn all_row_publications_precede_the_scope_notification() {
    use std::sync::{Arc, Mutex};
    let store = ByteStore::new(4);
    let events = Arc::new(Mutex::new(Vec::new()));
    let observed = events.clone();
    let observer: Arc<crate::KeyObserver> = Arc::new(move |key, _| {
        observed.lock().unwrap().push(key.to_vec());
    });
    store.observe_keys(&observer);
    store
        .transaction_scope_with_publish(
            |_| {
                Ok((
                    vec![
                        (b"a".to_vec(), Change::set(vec![1]).into()),
                        (b"b".to_vec(), Change::set(vec![2]).into()),
                    ],
                    (),
                ))
            },
            || {
                assert_eq!(*events.lock().unwrap(), [b"a".to_vec(), b"b".to_vec()]);
                events.lock().unwrap().push(b"published".to_vec());
            },
        )
        .unwrap();
    assert_eq!(events.lock().unwrap().last().unwrap(), b"published");
}
