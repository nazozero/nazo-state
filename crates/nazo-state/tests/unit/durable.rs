use super::*;

#[test]
fn publication_hook_follows_wal_success_and_is_not_called_after_write_failure() {
    fn check<const SYNC: bool>(strategy: u8, fail: bool) {
        let dir = std::env::temp_dir().join(format!(
            "nazo-publication-hook-{SYNC}-{strategy}-{fail}-{}",
            std::process::id()
        ));
        let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
        if fail {
            journal.fail_writes();
        }
        let store = PersistentStore::<SYNC> {
            inner: ByteStore::new(4),
            #[cfg(target_os = "linux")]
            put_lanes: Box::default(),
            journal: Committer::new(journal),
            checkpoint: parking_lot::Mutex::new(None),
            checkpoint_capture: std::sync::atomic::AtomicU64::new(0),
            #[cfg(feature = "fixed-clock")]
            clock: None,
        };
        let expired = strategy >= 4;
        let expected = if strategy == 5 {
            Some(b"old".as_slice())
        } else {
            (!expired).then_some(b"new".as_slice())
        };
        store
            .inner
            .put(
                b"key",
                b"old",
                expired.then(|| Instant::now() - Duration::from_secs(1)),
            )
            .unwrap();
        let wal = dir.join("state.wal");
        let before = std::fs::read(&wal).unwrap();
        let published = std::cell::Cell::new(0);
        let notify = || {
            assert!(!fail, "failed WAL must not publish");
            assert!(std::fs::metadata(&wal).unwrap().len() > before.len() as u64);
            published.set(published.get() + 1);
        };
        let result = if strategy == 5 {
            store.transaction_replay_scope_with_publish(
                |read| {
                    let row = read.entry(b"key").unwrap();
                    assert_eq!(row.value, b"old");
                    assert!(row.expires_at.is_some_and(|at| at <= read.command_time()));
                    Ok((
                        vec![(b"key".to_vec(), crate::TransactionEdit::Expiration(None))],
                        17,
                    ))
                },
                notify,
            )
        } else if strategy >= 3 {
            store.transaction_observed_with_publish(
                &[b"key"],
                |entries, expired| {
                    assert_eq!(expired, u64::from(strategy == 4));
                    assert_eq!(entries[0].is_some(), strategy != 4);
                    let change = if strategy == 4 {
                        Change::Delete
                    } else {
                        Change::set(b"new".to_vec())
                    };
                    Ok((vec![change.into()], 17))
                },
                notify,
            )
        } else if strategy == 2 {
            store
                .replace_snapshot_with_publish(
                    vec![crate::SnapshotEntry {
                        no_evict: false,
                        key: b"key".to_vec(),
                        value: b"new".to_vec(),
                        expires_at: None,
                    }],
                    notify,
                )
                .map(|()| 17)
        } else if strategy == 1 {
            store.transaction_scope_with_publish(
                |_| {
                    Ok((
                        vec![(b"key".to_vec(), Change::set(b"new".to_vec()).into())],
                        17,
                    ))
                },
                notify,
            )
        } else {
            store.transaction_edits_with_publish(
                &[b"key"],
                |_| Ok((vec![Change::set(b"new".to_vec()).into()], 17)),
                notify,
            )
        };
        if fail {
            assert!(result.is_err());
            assert_eq!(published.get(), 0);
            assert_eq!(store.inner.resident_len(), 1);
            store
                .inner
                .read_entry_no_expire_at(b"key", Instant::now(), |row| {
                    assert_eq!(row.map(|row| row.value), (!expired).then_some(&b"old"[..]));
                });
            assert_eq!(std::fs::read(&wal).unwrap(), before);
        } else {
            assert_eq!(result.unwrap(), 17);
            assert_eq!(published.get(), 1);
            assert_eq!(store.inner.get_owned(b"key").as_deref(), expected);
            let committed = std::fs::read(&wal).unwrap();
            store
                .transaction_scope_with_publish(
                    |_| Ok((vec![], ())),
                    || published.set(published.get() + 1),
                )
                .unwrap();
            store
                .transaction_edits_with_publish(
                    &[],
                    |_| Ok((vec![], ())),
                    || published.set(published.get() + 1),
                )
                .unwrap();
            assert_eq!(published.get(), 3);
            assert_eq!(std::fs::read(&wal).unwrap(), committed);
        }
        drop(store);
        if !fail {
            let reopened = PersistentStore::<SYNC>::open_with_shards(&dir, 2).unwrap();
            reopened
                .read(b"key", |value| assert_eq!(value, expected))
                .unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    for strategy in 0..6 {
        for fail in [false, true] {
            check::<false>(strategy, fail);
            check::<true>(strategy, fail);
        }
    }
}

#[test]
fn rejected_wal_keeps_the_original_field_and_conditional_take_value() {
    fn check<const SYNC: bool>(take: bool) {
        let name = format!("nazo-fail-mutation-{SYNC}-{take}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
        journal.fail_writes();
        let store = PersistentStore::<SYNC> {
            #[cfg(target_os = "linux")]
            put_lanes: Box::default(),
            inner: ByteStore::new(1),
            journal: Committer::new(journal),
            checkpoint: parking_lot::Mutex::new(None),
            checkpoint_capture: std::sync::atomic::AtomicU64::new(0),
            #[cfg(feature = "fixed-clock")]
            clock: None,
        };
        let wal = dir.join("state.wal");
        let before = std::fs::read(&wal).unwrap();
        store.inner.set(b"key", b"before");
        if take {
            assert!(store.try_take(b"key", |_| Ok(())).is_err());
        } else {
            let result = store.edit_field(b"key", 2, |n: &mut [u8; 2]| {
                *n = [0, 0];
                Ok(())
            });
            assert!(result.is_err());
        }
        let value = store.inner.get_owned(b"key").unwrap();
        assert_eq!(value, b"before");
        assert_eq!(std::fs::read(wal).unwrap(), before);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    for take in [false, true] {
        check::<false>(take);
        check::<true>(take);
    }
}

#[test]
fn ordered_write_failure_rejects_publication_and_fences_followers() {
    fn check<const SYNC: bool>() {
        let dir =
            std::env::temp_dir().join(format!("nazo-fail-ordered-{SYNC}-{}", std::process::id()));
        let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
        journal.fail_writes();
        let store = PersistentStore::<SYNC> {
            inner: ByteStore::new(2),
            #[cfg(target_os = "linux")]
            put_lanes: Box::default(),
            journal: Committer::new(journal),
            checkpoint: parking_lot::Mutex::new(None),
            checkpoint_capture: std::sync::atomic::AtomicU64::new(0),
            #[cfg(feature = "fixed-clock")]
            clock: None,
        };
        store.inner.set(b"a", b"old");
        assert!(
            store
                .ordered_batch(&[b"a", b"b"], |batch| {
                    batch.set(0, Change::Delete)?;
                    batch.finish_command()?;
                    batch.set(1, Change::set(b"new".to_vec()))?;
                    batch.finish_command()
                })
                .is_err()
        );
        assert_eq!(store.inner.get_owned(b"a").as_deref(), Some(&b"old"[..]));
        assert!(store.inner.get_owned(b"b").is_none());
        assert!(
            store
                .ordered_batch::<()>(&[b"a"], |_| unreachable!())
                .is_err()
        );
        assert!(store.checkpoint().is_err());
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    check::<false>();
    check::<true>();
}

#[test]
fn concurrent_failure_after_admission_prevents_publication() {
    #[cfg(target_os = "linux")]
    struct GuardProbe<'a>(&'a ByteStore);
    #[cfg(target_os = "linux")]
    impl Drop for GuardProbe<'_> {
        fn drop(&mut self) {
            let (_, id) = self.0.write_route(b"existing");
            assert!(
                self.0.write_table(id).try_write().is_some(),
                "rejected user output was destroyed under the shard guard"
            );
        }
    }
    fn check<const SYNC: bool>() {
        let dir =
            std::env::temp_dir().join(format!("nazo-fail-encode-{SYNC}-{}", std::process::id()));
        let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
        journal.fail_writes();
        let store = PersistentStore::<SYNC> {
            #[cfg(target_os = "linux")]
            put_lanes: Box::default(),
            inner: ByteStore::new(2),
            journal: Committer::new(journal),
            checkpoint: parking_lot::Mutex::new(None),
            checkpoint_capture: std::sync::atomic::AtomicU64::new(0),
            #[cfg(feature = "fixed-clock")]
            clock: None,
        };
        let before = std::fs::read(dir.join("state.wal")).unwrap();
        store.inner.set(b"existing", b"original");
        let result = store.update(b"existing", |_| {
            std::thread::scope(|s| s.spawn(|| store.journal.append(vec![0])).join().unwrap())
                .unwrap_err();
            #[cfg(target_os = "linux")]
            let witness = GuardProbe(&store.inner);
            #[cfg(not(target_os = "linux"))]
            let witness = ();
            (Change::set(b"replacement".to_vec()), witness)
        });
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::Other);
        assert_eq!(
            store.inner.get_owned(b"existing").as_deref(),
            Some(&b"original"[..])
        );
        assert!(
            store
                .read(b"existing", |_| unreachable!(
                    "failed journal admitted a read"
                ))
                .is_err()
        );
        assert_eq!(std::fs::read(dir.join("state.wal")).unwrap(), before);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    check::<true>();
    check::<false>();
}

#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    feature = "fixed-clock",
    feature = "search"
))]
#[test]
fn layout_matches_linux_baseline() {
    use std::mem::{align_of, size_of};
    assert_eq!(
        (
            size_of::<PersistentStore<true>>(),
            align_of::<PersistentStore<true>>()
        ),
        (480, 8)
    );
    assert_eq!(
        (
            size_of::<PersistentStore<false>>(),
            align_of::<PersistentStore<false>>()
        ),
        (480, 8)
    );
    assert_eq!(
        (
            size_of::<PublishFirstStore<true>>(),
            align_of::<PublishFirstStore<true>>()
        ),
        (480, 8)
    );
    assert_eq!(
        (
            size_of::<store::PersistentPreparedRead<true>>(),
            align_of::<store::PersistentPreparedRead<true>>()
        ),
        (40, 8)
    );
    assert_eq!(
        (size_of::<WrittenPrefix>(), align_of::<WrittenPrefix>()),
        (16, 8)
    );
    assert_eq!(
        (size_of::<CheckpointCut>(), align_of::<CheckpointCut>()),
        (24, 8)
    );
    assert_eq!(
        (
            size_of::<Operation<&[u8], &[u8]>>(),
            align_of::<Operation<&[u8], &[u8]>>()
        ),
        (88, 8)
    );
    assert_eq!((size_of::<CommitPort>(), align_of::<CommitPort>()), (96, 8));
    assert_eq!(
        (size_of::<OrderedBatch>(), align_of::<OrderedBatch>()),
        (208, 8)
    );
}
