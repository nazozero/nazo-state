use super::*;

pub(super) fn store_with_journal<const SYNC: bool>(
    journal: Journal,
    shards: usize,
) -> PersistentStore<SYNC> {
    PersistentStore {
        inner: ByteStore::new(shards),
        #[cfg(target_os = "linux")]
        put_lanes: Box::default(),
        journal: Committer::new(journal),
        checkpoint: parking_lot::Mutex::new(None),
        #[cfg(feature = "fixed-clock")]
        clock: None,
    }
}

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
        let store = store_with_journal::<SYNC>(journal, 4);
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
        let store = store_with_journal::<SYNC>(journal, 1);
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
        let store = store_with_journal::<SYNC>(journal, 2);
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
        assert!(store.contains_key(b"a").is_err());
        assert!(store.contains_key(b"b").is_err());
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
        let store = store_with_journal::<SYNC>(journal, 2);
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
        (768, 64)
    );
    assert_eq!(
        (
            size_of::<PersistentStore<false>>(),
            align_of::<PersistentStore<false>>()
        ),
        (768, 64)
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
fn resident_checkpoint_blocks_and_portable_export_match_stored_images() -> io::Result<()> {
    use crate::{journal, native::Native};
    use std::io::Read;

    fn inspect(store: &WriteStore, bytes: &[u8], online: bool) -> io::Result<()> {
        let mut seen = std::collections::BTreeSet::new();
        let mut source = bytes;
        let torn = journal::scan(&mut source, bytes.len() as u64, &mut |r, n, crc, _| {
            let mut body = vec![0; n];
            r.read_exact(&mut body)?;
            assert_eq!(crc32fast::hash(&body), crc);
            let ops: Vec<Operation<&[u8], &[u8]>> = postcard::from_bytes(&body).unwrap();
            if online && n > 1 << 20 {
                assert_eq!(
                    ops.len(),
                    1,
                    "only a single oversized row may exceed a block"
                );
            }
            for op in ops {
                let Operation::Put {
                    key,
                    value,
                    expires_at: None,
                    no_evict: false,
                } = op
                else {
                    panic!("expected a permanent image");
                };
                assert!(seen.insert(key.to_vec()));
                store.read(key, |raw| assert!(raw == Some(value)))?;
            }
            Ok(())
        })?;
        assert!(torn.is_none());
        assert_eq!(seen.len(), 8);
        Ok(())
    }

    let dir = std::env::temp_dir().join(format!("nazo-resident-blocks-{}", std::process::id()));
    let mut store = WriteStore::open_with_shards(&dir, 1)?;
    let native = Native::new(&store);
    store.put(b"raw", b"value", None)?;
    let names: Vec<_> = (0..512u32).map(u32::to_be_bytes).collect();
    let members: Vec<_> = names.iter().map(|name| name.as_slice()).collect();
    native.sadd(b"set", &members)?;
    native.sadd(b"set", &[b"extra"])?;
    let fields: Vec<_> = members.iter().map(|&key| (key, b"v".as_slice())).collect();
    native.hset_multiple(b"hash", &fields)?;
    native.hset(b"hash", b"extra", b"more")?;
    let scores: Vec<_> = members.iter().map(|&key| (1., key)).collect();
    native.zadd_multiple(b"scores", &scores)?;
    native.zadd(b"scores", b"extra", 2.)?;
    for (key, size) in [(b"a", 640), (b"b", 640), (b"c", 640), (b"d", 1152)] {
        let item = vec![key[0]; size];
        native.rpush(key, &[item.as_slice(); 1024])?;
        native.rpush(key, &[b"tail"])?;
    }
    store.checkpoint()?;
    let snapshot = std::fs::read(journal::fixed::snapshot(&dir, 2))?;
    inspect(&store, &snapshot, true)?;
    let mut exported = Vec::new();
    store.export_wal(&mut exported)?;
    inspect(&store, &exported, false)?;
    drop(store);
    let reopened = WriteStore::open_with_shards(&dir, 2)?;
    inspect(&reopened, &snapshot, true)?;
    drop(reopened);
    std::fs::remove_dir_all(dir)
}

#[test]
fn concurrent_checkpoint_after_post_seal_write_never_reuses_stale_snapshot() -> io::Result<()> {
    fn check<const SYNC: bool>(post_seal_write: bool) -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "nazo-cp-reuse-race-{SYNC}-{post_seal_write}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let store = PersistentStore::<SYNC>::open_with_shards(&dir, 4)?;
        store.put(b"k1", b"v1", None)?;
        std::thread::scope(|scope| -> io::Result<()> {
            let mut guard = store.checkpoint.lock();
            let (mut plan, input, mut output) = store.journal.fixed_plan()?;
            let plan_dir = plan.dir().to_path_buf();
            let snapshot_id = plan.snapshot_id();
            let (end, sealed_ticket, first_expiry) = store.project(
                input,
                plan.begin,
                plan.origin,
                &plan_dir,
                snapshot_id,
                &mut output,
                || store.journal.seal(&mut plan),
            )?;
            if post_seal_write {
                // Commit a new write after CP1 sealed but before CP1 publishes.
                store.put(b"k2", b"v2", None)?;
            }
            let (entered_tx, entered_rx) = std::sync::mpsc::channel();
            let store_ref = &store;
            let cp2 = scope.spawn(move || {
                entered_tx.send(()).unwrap();
                store_ref.checkpoint()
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
            let plan_dir = plan.dir().to_path_buf();
            let snapshot_id = plan.snapshot_id();
            let (end, sealed_ticket, first_expiry) = store.project(
                input,
                plan.begin,
                plan.origin,
                &plan_dir,
                snapshot_id,
                &mut output,
                || {
                    // Write a timed key AFTER all stripes are scanned so it
                    // enters the snapshot exclusively via WAL tail projection.
                    store.put(b"late_ttl", b"ephemeral", Some(deadline))?;
                    store.journal.seal(&mut plan)
                },
            )?;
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
fn background_checkpoint_publish_fault_fences_and_preserves_barrier_prefix() -> io::Result<()> {
    let make_fault = |kind: io::ErrorKind| -> io::Error {
        #[cfg(unix)]
        if kind == io::ErrorKind::Other {
            return io::Error::from_raw_os_error(5); // EIO
        }
        io::Error::new(kind, "injected publish fault")
    };
    for (label, fault_kind) in [
        ("eio", io::ErrorKind::Other),
        ("enospc", io::ErrorKind::StorageFull),
    ] {
        for concurrent_race in [false, true] {
            let dir = std::env::temp_dir().join(format!(
                "nazo-background-cp-fault-{label}-{concurrent_race}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            let store = WriteStore::open_with_shards(&dir, 4)?;
            store.ordered_batch(&[b"k1"], |batch| {
                batch.set(0, Change::set(b"v1".to_vec()))?;
                batch.finish_command()
            })?;
            store.durability_barrier()?;

            let (in_publish_tx, in_publish_rx) = std::sync::mpsc::sync_channel::<()>(1);
            let (release_tx, release_rx) = std::sync::mpsc::sync_channel::<()>(1);
            let mut raced_ok = false;

            std::thread::scope(|scope| -> io::Result<()> {
                let cp_store = &store;
                let cp_handle = scope.spawn(move || {
                    crate::journal::fixed::tests::with_stage_hook(
                        move |stage| {
                            if stage == "synced" {
                                // Checkpoint has sealed wal-1 -> wal-2 and finished
                                // output.sync_all() inside Plan::publish(). Pause
                                // here so the concurrent thread exercises
                                // durability_barrier() while publish is in flight,
                                // then return a real EIO / ENOSPC from Plan::publish().
                                in_publish_tx.send(()).unwrap();
                                release_rx.recv().unwrap();
                                return Err(make_fault(fault_kind));
                            }
                            Ok(())
                        },
                        // The TCP checkpoint worker allows barriers to finish
                        // while publishing. Embedded WriteStore serializes them.
                        || cp_store.online_checkpoint(false),
                    )
                });

                in_publish_rx.recv().unwrap();

                // 1) Before publish fails: concurrent write + durability_barrier()
                //    on wal-2 must succeed without blocking on snapshot publish.
                store.ordered_batch(&[b"k2"], |batch| {
                    batch.set(0, Change::set(b"v2".to_vec()))?;
                    batch.finish_command()
                })?;
                store.durability_barrier()?;

                if concurrent_race {
                    // 2) Race an in-flight write + durability_barrier() directly
                    //    against the publish fault & fence transition.
                    let race_store = &store;
                    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
                    let race_barrier = std::sync::Arc::clone(&barrier);
                    let race_handle = scope.spawn(move || {
                        race_barrier.wait();
                        race_store
                            .ordered_batch(&[b"k_race"], |batch| {
                                batch.set(0, Change::set(b"v_race".to_vec()))?;
                                batch.finish_command()
                            })
                            .and_then(|()| race_store.durability_barrier())
                    });
                    barrier.wait();
                    release_tx.send(()).unwrap();
                    raced_ok = race_handle.join().unwrap().is_ok();
                } else {
                    release_tx.send(()).unwrap();
                }

                // Checkpoint must fail with the exact injected fault and have
                // fenced the store before returning.
                let cp_err = cp_handle
                    .join()
                    .unwrap()
                    .expect_err("injected publish fault must fail checkpoint");
                assert_eq!(cp_err.kind(), make_fault(fault_kind).kind());

                // 3) After publish failure & fence: every API must fail closed
                //    with zero false ACK.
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
                Ok(())
            })?;
            drop(store);

            // 4) Reopen must recover pre-seal (k1), post-seal barrier-confirmed
            //    (k2), and any racing barrier that returned Ok(()) (k_race),
            //    while never reviving fenced writes (k3).
            let reopened = WriteStore::open_with_shards(&dir, 4)?;
            reopened.read(b"k1", |v| assert_eq!(v, Some(b"v1".as_slice())))?;
            reopened.read(b"k2", |v| assert_eq!(v, Some(b"v2".as_slice())))?;
            if raced_ok {
                reopened.read(b"k_race", |v| assert_eq!(v, Some(b"v_race".as_slice())))?;
            }
            reopened.read(b"k3", |v| assert!(v.is_none()))?;
            drop(reopened);
            std::fs::remove_dir_all(dir)?;
        }
    }
    Ok(())
}

#[test]
fn put_many_wal_write_failure_fences_store_without_mutating_memory() {
    check_batch_failure("prefix", |store, pairs| {
        store.put_many_borrowed_prefix(pairs).map(drop)
    });
    check_batch_failure("mset", |store, pairs| {
        crate::native::Native::new(store).mset(pairs)
    });
}

fn check_batch_failure(
    name: &str,
    write: impl FnOnce(&PersistentStore<false>, &[(&[u8], &[u8])]) -> std::io::Result<()>,
) {
    let dir = std::env::temp_dir().join(format!("nazo-{name}-wal-fail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
    journal.fail_writes();
    let store = store_with_journal::<false>(journal, 4);
    store.inner.put(b"k1", b"init", None).unwrap();
    let pairs: [(&[u8], &[u8]); 2] = [(b"k1", b"bad1"), (b"k2", b"bad2")];
    assert!(write(&store, &pairs).is_err());
    assert!(store.journal.is_failed());
    assert_eq!(
        store.inner.get_owned(b"k1").as_deref(),
        Some(b"init".as_slice())
    );
    assert_eq!(store.inner.get_owned(b"k2"), None);
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn captured_barriers_and_checkpoints_cover_the_unsubmitted_turn() -> io::Result<()> {
    fn check<const SYNC: bool>(checkpoint: bool, fail: bool) -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "nazo-turn-control-{SYNC}-{checkpoint}-{fail}-{}",
            std::process::id()
        ));
        let mut journal = Journal::open(&dir, |_| Ok(()))?;
        if fail {
            journal.fail_writes();
        }
        let store = std::sync::Arc::new(store_with_journal::<SYNC>(journal, 2));
        if !fail {
            store.checkpoint()?; // Reusing this cut would miss the pending frame.
        }
        let port = CommitPort::new(store.clone())?;
        let (result, ticket, control) = port.turn_group(
            &store,
            &mut (),
            |_| {
                store.ordered_batch(&[b"a", b"b"], |batch| {
                    batch.set(0, Change::set(vec![1]))?;
                    batch.set(1, Change::set(vec![2]))?;
                    batch.finish_command()
                })
            },
            |_, _| None,
        );
        result?;
        assert!(!control && ticket != 0);
        assert_eq!(store.journal.completed_ticket(), 0);
        store.read_many_dyn(&[b"a", b"b"], |rows| {
            assert_eq!(rows, &[Some(&[1][..]), Some(&[2][..])]);
        })?;

        // No completion request for the first turn has been sent. The control
        // request must drive that prefix itself before reporting success.
        let (tx, rx) = std::sync::mpsc::channel();
        let (result, wait) = port.turn(
            &mut (),
            || 1,
            |_| {
                if checkpoint {
                    store.checkpoint()
                } else {
                    store.durability_barrier()
                }
            },
            |_, _| Some(Box::new(move |status| tx.send(status).unwrap())),
        );
        result?;
        assert!(wait);
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap().is_err(),
            fail
        );
        assert_eq!(store.journal.is_failed(), fail);
        if fail {
            assert_eq!(store.journal.completed_ticket(), 0);
            assert!(
                store
                    .read_many_dyn(&[b"a", b"b"], |_| unreachable!())
                    .is_err()
            );
            assert!(
                store
                    .ordered_batch::<()>(&[b"a"], |_| unreachable!())
                    .is_err()
            );
            assert!(store.ttl(b"a").is_err());
            assert!(store.sweep(2).is_err());
            assert!(store.durability_barrier().is_err());
            assert!(store.checkpoint().is_err());
        } else {
            assert_eq!(store.journal.completed_ticket(), ticket);
            if checkpoint {
                assert!(crate::journal::fixed::snapshot(&dir, 3).exists());
            }
        }
        drop(port);
        drop(store);
        let reopened = WriteStore::open_with_shards(&dir, 2)?;
        reopened.read_many_dyn(&[b"a", b"b"], |rows| {
            if fail {
                assert_eq!(rows, &[None, None]);
            } else {
                assert_eq!(rows, &[Some(&[1][..]), Some(&[2][..])]);
            }
        })?;
        drop(reopened);
        std::fs::remove_dir_all(dir)
    }
    for checkpoint in [false, true] {
        for fail in [false, true] {
            check::<false>(checkpoint, fail)?;
            check::<true>(checkpoint, fail)?;
        }
    }
    Ok(())
}

#[test]
fn buffered_drain_behind_a_pressure_turn_does_not_lose_the_next_wakeup() -> io::Result<()> {
    use std::sync::{Arc, mpsc};

    let dir = std::env::temp_dir().join(format!("nazo-wake-{}", std::process::id()));
    let store = Arc::new(WriteStore::open_with_shards(&dir, 2)?);
    let port = CommitPort::buffered(store.clone(), false, false)?;
    let timeout = Duration::from_secs(10);
    let (entered, paused) = mpsc::channel();
    let (resume, release) = mpsc::channel();
    // Hold the WAL worker in a completion so both requests are in its inbox
    // before it starts gathering the next batch.
    let (result, wait) = port.turn(
        &mut (),
        || 1,
        |_| store.put(b"init", b"1", None),
        |_, _| {
            Some(Box::new(move |result| {
                result.unwrap();
                entered.send(()).unwrap();
                release.recv_timeout(timeout).unwrap();
            }))
        },
    );
    result?;
    assert!(wait);
    paused.recv_timeout(timeout).unwrap();
    let (done, completed) = mpsc::channel();
    let (result, wait) = port.turn(
        &mut (),
        || 1,
        |_| {
            store.put(b"large", &vec![0; 1 << 20], None)?;
            assert!(!port.finish_buffered(&store, || unreachable!())?);
            Ok::<_, io::Error>(())
        },
        |_, _| Some(Box::new(move |result| done.send(result).unwrap())),
    );
    result?;
    assert!(wait);
    let drain = || store.journal.with_busy_writer(|| port.drain_no_ack(&store));
    drain()?;
    resume.send(()).unwrap();
    completed.recv_timeout(timeout).unwrap().unwrap();

    // This admitted write has no waiter or later barrier to rescue it.
    let (early, wait) = port.turn(
        &mut (),
        || 1,
        |_| {
            store.put(b"tail", b"last", None)?;
            port.finish_buffered(&store, || Ok(false))
        },
        |_, _| unreachable!(),
    );
    assert!(early? && !wait);
    drain()?;
    store.journal.wait_until_written(store.journal.issued());
    drop(port);
    assert_eq!(store.journal.written_prefix()?, store.journal.issued());
    drop(store);
    let reopened = WriteStore::open_with_shards(&dir, 2)?;
    reopened.read(b"tail", |v| assert_eq!(v, Some(&b"last"[..])))?;
    drop(reopened);
    std::fs::remove_dir_all(dir)
}

#[test]
fn unwinding_turn_hands_its_ticket_to_the_wal_owner() -> io::Result<()> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let dir = std::env::temp_dir().join(format!("nazo-turn-unwind-{}", std::process::id()));
    let store = std::sync::Arc::new(DurableStore::open_with_shards(&dir, 2)?);
    let port = CommitPort::new(store.clone())?;
    let interrupted = catch_unwind(AssertUnwindSafe(|| {
        port.turn(
            &mut (),
            || 1,
            |_| {
                store.put(b"k", b"before", None).unwrap();
                panic!("interrupted command");
            },
            |_, _| unreachable!(),
        )
    }));
    assert!(interrupted.is_err());
    assert!(!CommitPort::pending());
    store.journal.wait_until_written(1);
    drop(port);
    assert_eq!(store.journal.written_prefix()?, 1);
    drop(store);
    let reopened = DurableStore::open_with_shards(&dir, 2)?;
    reopened.read(b"k", |v| assert_eq!(v, Some(&b"before"[..])))?;
    drop(reopened);
    std::fs::remove_dir_all(dir)
}

#[test]
fn closing_the_wal_owner_drains_an_abandoned_reactor_group() -> io::Result<()> {
    fn check<const SYNC: bool>(early: bool) -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "nazo-last-group-{SYNC}-{early}-{}",
            std::process::id()
        ));
        let store = std::sync::Arc::new(PersistentStore::<SYNC>::open_with_shards(&dir, 2)?);
        let port = CommitPort::buffered(store.clone(), false, !early)?;
        if early {
            let (result, wait) = port.turn(
                &mut (),
                || 0,
                |_| {
                    store.put(b"k", b"last", None)?;
                    port.finish_buffered(&store, || Ok(false))
                },
                |_, _| unreachable!(),
            );
            assert!(result? && !wait);
        } else {
            let (result, ticket, control) = port.turn_group(
                &store,
                &mut (),
                |_| store.put(b"k", b"last", None),
                |_, _| unreachable!(),
            );
            result?;
            assert!(ticket != 0 && !control);
        }
        assert_eq!(store.journal.completed_ticket(), 0);
        // A failed poller can lose the rest of the reactor turn, including
        // the group's submission or the early-reply drain notification.
        drop(port);
        assert_eq!(store.journal.written_prefix()?, 1);
        drop(store);
        let reopened = WriteStore::open_with_shards(&dir, 2)?;
        reopened.read(b"k", |v| assert_eq!(v, Some(&b"last"[..])))?;
        drop(reopened);
        std::fs::remove_dir_all(dir)
    }
    check::<false>(false)?;
    check::<false>(true)?;
    check::<true>(false)
}

#[test]
fn wal_owner_unwind_fences_the_store() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-wal-owner-unwind-{}", std::process::id()));
    let store = std::sync::Arc::new(WriteStore::open_with_shards(&dir, 2)?);
    let port = CommitPort::new(store.clone())?;
    let (result, waiting) = port.turn(
        &mut (),
        || 1,
        |_| store.put(b"k", b"before", None),
        |_, _| Some(Box::new(|_| panic!("interrupted WAL observer"))),
    );
    result?;
    assert!(waiting);
    drop(port); // Join the failed owner before observing its state.
    assert!(store.journal.is_failed());
    assert!(store.put(b"k", b"after", None).is_err());
    drop(store);
    let reopened = WriteStore::open_with_shards(&dir, 2)?;
    reopened.read(b"k", |v| assert_eq!(v, Some(&b"before"[..])))?;
    drop(reopened);
    std::fs::remove_dir_all(dir)
}

#[test]
fn sync_port_only_confirms_synchronized_tickets() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-sync-port-{}", std::process::id()));
    let store = std::sync::Arc::new(DurableStore::open_with_shards(&dir, 2)?);
    let port = CommitPort::new(store.clone())?;
    #[cfg(all(target_os = "linux", not(feature = "search")))]
    let before = store.journal.test_sync_count();
    let (result, ticket, control) = port.turn_group(
        &store,
        &mut (),
        |_| store.put(b"k", b"v", None),
        |_, _| None,
    );
    result?;
    assert!(!control && ticket != 0);
    assert!(!port.try_commit_group(&store, ticket)?);
    assert!(!store.journal.try_drain_local()?);
    store.journal.complete_visible(ticket, None)?;
    assert!(port.try_commit_group(&store, ticket)?);
    #[cfg(all(target_os = "linux", not(feature = "search")))]
    assert_eq!(store.journal.test_sync_count(), before + 1);
    drop(port);
    drop(store);
    std::fs::remove_dir_all(dir)
}

#[test]
fn recycled_put_buffers_match_postcard_across_varint_boundaries() -> io::Result<()> {
    let prefix = crate::journal::FRAME_HEADER_LEN;
    for size in [0, 1, 64, 127, 128, 16383, 16384] {
        let key = vec![0xff; size];
        let value = vec![0; size + 1];
        for protect in [false, true] {
            let expected = postcard::to_extend(
                &[WalOp::Put {
                    key: Bytes(&key),
                    value: Bytes(&value),
                    expires_at: None,
                    no_evict: protect,
                }][..],
                vec![0; prefix],
            )
            .unwrap();
            for capacity in [0, 64, expected.len() - 1, expected.len() + 64] {
                let mut single = encode_put(&key, &value, vec![1; capacity], prefix)?;
                let mut sealed = single.clone();
                crate::journal::seal_frame(&mut sealed);
                if protect {
                    wire::protect_put_frame(&mut sealed);
                }
                assert_eq!(sealed, crate::journal::wrap_frame(&expected[prefix..]));
                #[cfg(target_os = "linux")]
                assert_eq!(wire::put_frame_protected(&sealed), protect);
                set_put_frame_metadata(&mut single, protect);
                assert_eq!(single, expected);
                #[cfg(target_os = "linux")]
                assert_eq!(
                    wire::put_fields(&single, key.len(), value.len()),
                    (key.as_slice(), value.as_slice())
                );
                let batch =
                    encode_put_many(&[(&key, &value)], &[protect], vec![1; capacity], prefix)?;
                assert_eq!(batch, expected);
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn rejected_and_unwinding_edits_release_results_after_guards() -> io::Result<()> {
    use std::{
        cell::Cell,
        panic::{AssertUnwindSafe, catch_unwind},
    };
    struct ResultDrop<'a>(&'a WriteStore, &'a Cell<usize>);
    impl Drop for ResultDrop<'_> {
        fn drop(&mut self) {
            assert!(self.0.inner.write_table(0).try_read().is_some());
            self.1.set(self.1.get() + 1);
        }
    }
    let dir = std::env::temp_dir().join(format!("nazo-edits-drop-{}", std::process::id()));
    let store = WriteStore::open_with_shards(&dir, 1)?;
    for keys in [&[b"a".as_slice()][..], &[b"a".as_slice(), b"b"][..]] {
        let drops = Cell::new(0);
        let calls = Cell::new(0);
        let refused = store.transaction_edits_with_publish(
            keys,
            |_| {
                calls.set(calls.get() + 1);
                Ok((vec![], ResultDrop(&store, &drops)))
            },
            || panic!("invalid publication"),
        );
        assert!(refused.is_err());
        assert_eq!((calls.get(), drops.get()), (1, 1));
        let notified = Cell::new(0);
        let panic = catch_unwind(AssertUnwindSafe(|| {
            store.transaction_edits_with_publish(
                keys,
                |_| {
                    calls.set(calls.get() + 1);
                    Ok((
                        keys.iter()
                            .map(|_| crate::TransactionEdit::Value(Change::Keep))
                            .collect(),
                        ResultDrop(&store, &drops),
                    ))
                },
                || {
                    notified.set(notified.get() + 1);
                    panic!("injected publication panic")
                },
            )
        }));
        assert!(panic.is_err());
        assert_eq!((calls.get(), drops.get(), notified.get()), (2, 2, 1));
    }
    drop(store);
    std::fs::remove_dir_all(dir)
}

#[cfg(target_os = "linux")]
#[test]
fn fenced_entry_reads_release_the_unused_callback_outside_the_guard() -> io::Result<()> {
    use std::sync::Arc;
    struct Captured<'a>(&'a WriteStore);
    impl Drop for Captured<'_> {
        fn drop(&mut self) {
            assert!(self.0.inner.write_table(0).try_write().is_some());
        }
    }
    for fixed in [false, true] {
        let fixture = crate::test_directory::Directory::new();
        let store = Arc::new(WriteStore::open_with_shards(&fixture.0, 1)?);
        let writer = store.clone();
        ByteStore::on_next_entry_lock(move || writer.journal.fence());
        let capture = Captured(&store);
        let result: io::Result<()> = if fixed {
            store.read_entry_at(b"k", Instant::now(), move |_| {
                drop(capture);
                unreachable!()
            })
        } else {
            store.read_entry(b"k", move |_| {
                drop(capture);
                unreachable!()
            })
        };
        assert!(result.is_err());
    }
    Ok(())
}

#[cfg(feature = "key-watch")]
#[test]
fn durable_expiration_and_delete_publish_only_physical_changes() -> io::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let fixture = crate::test_directory::Directory::new();
    let store = Arc::new(WriteStore::open_with_shards(&fixture.0, 1)?);
    let events = Arc::new(AtomicUsize::new(0));
    let count = events.clone();
    let listener: Arc<crate::KeyObserver> = Arc::new(move |_, _| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    store.observe_keys(&listener)?;
    let typed = store.typed::<[u8], [u8]>();
    for expiry in [None, Some(Instant::now() + Duration::from_secs(3600))] {
        store.put(b"k", b"v", expiry)?;
        let before = store.written_prefix()?.sequence();
        events.store(0, Ordering::Relaxed);
        assert!(typed.expire(b"k", expiry)?);
        store.transaction_edits(&[b"k"], |_| {
            Ok((vec![crate::TransactionEdit::Expiration(expiry)], ()))
        })?;
        assert_eq!(events.load(Ordering::Relaxed), 0);
        assert_eq!(store.written_prefix()?.sequence(), before);
        assert!(typed.expire(b"k", Some(Instant::now()))?);
        assert_eq!(store.inner.resident_len(), 0);
        assert!(!typed.delete(b"k")?);
        assert_eq!(events.load(Ordering::Relaxed), 1);
        store.put(b"due", b"v", Some(Instant::now()))?;
        events.store(0, Ordering::Relaxed);
        assert!(!typed.delete(b"due")?);
        assert_eq!(events.load(Ordering::Relaxed), 1);
    }
    Ok(())
}

#[test]
fn wal_scope_capture_does_not_add_a_user_access() -> io::Result<()> {
    use crate::{AccessConfig, AccessMode};
    let fixture = crate::test_directory::Directory::new();
    let store = WriteStore::open_with_shards(&fixture.0, 1)?;
    store.inner.configure_access(AccessConfig {
        mode: AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    })?;
    store.put(b"k", b"v", None)?;
    for explicit in [false, true] {
        let before = store.inner.key_memory(b"k").unwrap().frequency;
        store.transaction_scope(|read| {
            if explicit {
                assert!(read.entry(b"k").is_some());
            }
            Ok((vec![(b"k".to_vec(), Change::set(b"v".to_vec()).into())], ()))
        })?;
        assert_eq!(
            store.inner.key_memory(b"k").unwrap().frequency,
            before + 1 + u8::from(explicit)
        );
    }
    Ok(())
}
