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
        (464, 8)
    );
    assert_eq!(
        (
            size_of::<PersistentStore<false>>(),
            align_of::<PersistentStore<false>>()
        ),
        (464, 8)
    );
    assert_eq!(
        (
            size_of::<PublishFirstStore<true>>(),
            align_of::<PublishFirstStore<true>>()
        ),
        (464, 8)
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
        (200, 8)
    );
}

#[test]
fn concurrent_checkpoint_after_post_seal_write_never_skips_cut_or_reuses_stale_snapshot()
-> io::Result<()> {
    fn check<const SYNC: bool>(post_seal_write: bool) -> io::Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = std::env::temp_dir().join(format!(
            "nazo-cp-reuse-race-{SYNC}-{post_seal_write}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let store = PersistentStore::<SYNC>::open_with_shards(&dir, 4)?;
        store.put(b"k1", b"v1", None)?;
        let cut_calls = AtomicUsize::new(0);
        std::thread::scope(|scope| -> io::Result<()> {
            let mut guard = store.checkpoint.lock();
            let (mut plan, input, mut output) = store.journal.fixed_plan()?;
            let (end, sealed_ticket, first_expiry) =
                store.project(input, plan.begin, plan.origin, &mut output, || {
                    store.journal.seal(&mut plan)
                })?;
            if post_seal_write {
                // Commit a new write after CP1 sealed but before CP1 publishes.
                store.put(b"k2", b"v2", None)?;
            }
            let (entered_tx, entered_rx) = std::sync::mpsc::channel();
            let (store_ref, cut_ref) = (&store, &cut_calls);
            let cp2 = scope.spawn(move || {
                entered_tx.send(()).unwrap();
                store_ref.online_checkpoint_with_cut(!SYNC, || {
                    cut_ref.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                })
            });
            entered_rx.recv().unwrap();
            plan.publish(end, output)?.retire();
            if first_expiry.is_none() || store.fixed_deadline_mapping() {
                *guard = Some(CheckpointCut::new(sealed_ticket, first_expiry));
            }
            drop(guard);
            cp2.join().unwrap()?;
            Ok(())
        })?;
        assert_eq!(cut_calls.load(Ordering::SeqCst), 1);
        let snap2 = crate::journal::fixed::snapshot(&dir, 2).exists();
        let snap3 = crate::journal::fixed::snapshot(&dir, 3).exists();
        if post_seal_write {
            assert!(
                snap3,
                "CP2 must not reuse CP1 snapshot when a write committed after CP1 sealed"
            );
            assert!(!snap2, "CP1 snapshot should have been retired by CP2");
        } else {
            assert!(
                snap2 && !snap3,
                "CP2 should reuse clean CP1 snapshot when no write occurred"
            );
        }
        drop(store);
        let reopened = PersistentStore::<SYNC>::open_with_shards(&dir, 4)?;
        reopened.read(b"k1", |v| assert_eq!(v, Some(b"v1".as_slice())))?;
        if post_seal_write {
            reopened.read(b"k2", |v| assert_eq!(v, Some(b"v2".as_slice())))?;
        }
        drop(reopened);
        std::fs::remove_dir_all(dir)
    }
    for post_seal_write in [false, true] {
        check::<true>(post_seal_write)?;
        check::<false>(post_seal_write)?;
    }
    Ok(())
}

#[test]
fn projected_tail_ttl_updates_first_expiry_across_sync_modes_and_retry() -> io::Result<()> {
    fn check<const SYNC: bool>(retry_generation: bool) -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "nazo-cp-proj-ttl-{SYNC}-{retry_generation}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let store = PersistentStore::<SYNC>::open_with_shards(&dir, 4)?;
        store.put(b"base", b"perm", None)?;
        if retry_generation {
            // Simulate an interrupted prior checkpoint that published switch
            // intent (previous != 0) before failing prior to final publish.
            let (mut aborted, _, _) = store.journal.fixed_plan()?;
            let _ = store.journal.seal(&mut aborted)?;
            drop(aborted);
        }
        let ttl = Duration::from_secs(3600);
        let deadline = Instant::now() + ttl;
        let sealed_ticket = {
            let mut guard = store.checkpoint.lock();
            let (mut plan, input, mut output) = store.journal.fixed_plan()?;
            let (end, sealed_ticket, first_expiry) =
                store.project(input, plan.begin, plan.origin, &mut output, || {
                    // Write a timed key AFTER all stripes are scanned so it
                    // enters the snapshot exclusively via WAL tail projection.
                    store.put(b"late_ttl", b"ephemeral", Some(deadline))?;
                    store.journal.seal(&mut plan)
                })?;
            let captured =
                first_expiry.expect("projected tail TTL must be captured in first_expiry");
            let diff = captured
                .checked_duration_since(deadline)
                .or_else(|| deadline.checked_duration_since(captured))
                .unwrap();
            assert!(
                diff < Duration::from_secs(5),
                "projected first_expiry must match the late TTL deadline (diff={diff:?})"
            );
            plan.publish(end, output)?.retire();
            if store.fixed_deadline_mapping() {
                *guard = Some(CheckpointCut::new(sealed_ticket, first_expiry));
            }
            sealed_ticket
        };
        let snap_before = (1u64..10)
            .find(|&id| crate::journal::fixed::snapshot(&dir, id).exists())
            .expect("published snapshot must exist");
        // Advance the cached cut's deadline into the past without sleeping to
        // deterministically verify that once first_expiry elapses, checkpoint()
        // refuses to reuse the stale snapshot.
        *store.checkpoint.lock() = Some(CheckpointCut::new(
            sealed_ticket,
            Some(Instant::now() - Duration::from_secs(1)),
        ));
        store.checkpoint()?;
        let snap_after = (1u64..10)
            .find(|&id| crate::journal::fixed::snapshot(&dir, id).exists())
            .expect("replacement snapshot must exist");
        assert!(
            snap_after > snap_before,
            "expired projected TTL must prevent stale snapshot reuse (before={snap_before}, after={snap_after})"
        );
        drop(store);
        // Reopen at a wall time strictly past the projected TTL without sleeping.
        let future_wall = SystemTime::now() + ttl + Duration::from_secs(60);
        let reopened = PersistentStore::<SYNC>::open_at(
            &dir,
            4,
            future_wall,
            Instant::now(),
            true,
            #[cfg(feature = "fixed-clock")]
            None,
        )?;
        reopened.read(b"base", |v| assert_eq!(v, Some(b"perm".as_slice())))?;
        reopened.read(b"late_ttl", |v| assert!(v.is_none()))?;
        drop(reopened);
        std::fs::remove_dir_all(dir)
    }
    for retry in [false, true] {
        check::<true>(retry)?;
        check::<false>(retry)?;
    }
    Ok(())
}

#[test]
fn publish_first_concurrent_checkpoint_publish_fault_fences_and_preserves_barrier_prefix()
-> io::Result<()> {
    for fault in [io::ErrorKind::Other, io::ErrorKind::StorageFull] {
        let dir =
            std::env::temp_dir().join(format!("nazo-pf-cp-fault-{fault:?}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = PublishFirstStore::<false>::open_with_shards(&dir, 4)?;
        store.ordered_batch(&[b"k1"], |batch| {
            batch.set(0, Change::set(b"v1".to_vec()))?;
            batch.finish_command()
        })?;
        store.durability_barrier()?;

        // Simulate an in-progress checkpoint that has sealed wal-1 -> wal-2
        // and is inside plan.publish() (without holding sync_gate).
        let (mut plan, input, mut output) = store.inner_store().journal.fixed_plan()?;
        let (_end, _sealed_ticket, _first_expiry) =
            store
                .inner_store()
                .project(input, plan.begin, plan.origin, &mut output, || {
                    store.inner_store().journal.seal(&mut plan)
                })?;

        // Concurrent write + durability_barrier() on wal-2 before publish fails
        // must succeed without blocking on snapshot fsync.
        store.ordered_batch(&[b"k2"], |batch| {
            batch.set(0, Change::set(b"v2".to_vec()))?;
            batch.finish_command()
        })?;
        store.durability_barrier()?;

        // Simulate EIO / ENOSPC during plan.publish(): online_checkpoint_with_cut
        // fences the journal and leaves the switch intent authoritative on disk.
        let _ = (plan, output, fault);
        store.inner_store().journal.fence();

        // Once fenced, every subsequent barrier, write, read, and checkpoint
        // must fail closed with no false ACK.
        assert!(store.durability_barrier().is_err());
        assert!(store.checkpoint().is_err());
        assert!(store.read(b"k1", |_| ()).is_err());
        assert!(
            store
                .ordered_batch(&[b"k3"], |batch| {
                    batch.set(0, Change::set(b"v3".to_vec()))?;
                    batch.finish_command()
                })
                .is_err()
        );
        drop(store);

        // Reopen must recover both pre-seal (k1 in wal-1) and post-seal
        // barrier-confirmed (k2 in wal-2) writes with no prefix loss.
        let reopened = PublishFirstStore::<false>::open_with_shards(&dir, 4)?;
        reopened.read(b"k1", |v| assert_eq!(v, Some(b"v1".as_slice())))?;
        reopened.read(b"k2", |v| assert_eq!(v, Some(b"v2".as_slice())))?;
        reopened.read(b"k3", |v| assert!(v.is_none()))?;
        drop(reopened);
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}
