use super::*;
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Barrier, atomic::AtomicU64, mpsc};
use std::thread;
use std::time::{Duration, Instant};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self(root.join(format!(
            "nazo-commit-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        )))
    }

    fn committer(&self) -> Committer {
        Committer::new(Journal::open(&self.0, |_| Ok(())).unwrap())
    }

    fn replay(&self) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        let _journal = Journal::open(&self.0, |payload| {
            frames.push(payload.to_vec());
            Ok(())
        })
        .unwrap();
        frames
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait_until_queued(committer: &Committer, count: usize) {
    let until = Instant::now() + Duration::from_secs(10);
    while committer.state.lock().pending.len() != count {
        assert!(Instant::now() < until, "followers did not reach the queue");
        thread::yield_now();
    }
}

fn stalled_producer(fail: bool) {
    let dir = Directory::new();
    let journal = dir.committer();
    let (_, first) = capture(journal.identity(), || journal.append(vec![1]).unwrap());
    let (reserved, seen) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let (finished, done) = mpsc::channel();
    let limit = Duration::from_secs(5);
    thread::scope(|scope| {
        let j = &journal;
        let slow = scope.spawn(move || {
            lanes::PAUSE.set(Some((reserved, resume)));
            capture(j.identity(), || j.append(vec![2])).0
        });
        seen.recv_timeout(limit).unwrap();
        let (_, last) = capture(j.identity(), || {
            j.append_ordered(vec![vec![3], vec![4]]).unwrap()
        });
        assert_eq!(last.ticket, 4);
        scope.spawn(move || finished.send(j.complete_visible(last.ticket)).unwrap());
        let start = Instant::now();
        while j.written_prefix().unwrap() < first.ticket {
            assert!(start.elapsed() < limit);
            thread::sleep(Duration::from_millis(1));
        }
        let prefix = j.state.lock().durable;
        if fail {
            j.fence();
        }
        release.send(()).unwrap();
        assert_eq!(prefix, 1);
        assert_eq!(slow.join().unwrap().is_err(), fail);
        assert_eq!(done.recv_timeout(limit).unwrap().is_err(), fail);
    });
    if fail {
        assert!(
            capture(journal.identity(), || journal.append(vec![5]))
                .0
                .is_err()
        );
    } else {
        assert_eq!(journal.state.lock().durable, 4);
    }
    drop(journal);
    let expected = if fail { 1 } else { 4 };
    assert_eq!(
        dir.replay(),
        (1..=expected).map(|i| vec![i]).collect::<Vec<_>>()
    );
}

#[test]
fn out_of_order_lanes_only_write_the_ready_prefix() {
    stalled_producer(false)
}

#[test]
fn fence_wakes_gap_waiters_and_blocks_late_publication() {
    stalled_producer(true)
}

#[test]
fn targeted_try_waits_for_its_ticket_but_local_drain_writes_the_ready_prefix() {
    let dir = Directory::new();
    let journal = Committer::<false>::new(Journal::open(&dir.0, |_| Ok(())).unwrap());
    let (_, first) = capture(journal.identity(), || journal.append(vec![1]).unwrap());
    thread::scope(|scope| {
        let (reserved, seen) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let j = &journal;
        let slow = scope.spawn(move || {
            lanes::PAUSE.set(Some((reserved, resume)));
            capture(j.identity(), || j.append(vec![2])).0
        });
        seen.recv_timeout(Duration::from_secs(5)).unwrap();
        let target = j.issued();
        assert!(!j.try_complete_visible(target).unwrap());
        assert_eq!(j.completed_ticket(), 0);
        assert!(!j.try_drain_local().unwrap());
        assert_eq!(j.completed_ticket(), first.ticket);
        release.send(()).unwrap();
        slow.join().unwrap().unwrap();
        assert!(j.try_complete_visible(target).unwrap());
        assert_eq!(j.completed_ticket(), 2);
    });
    drop(journal);
    assert_eq!(dir.replay(), vec![vec![1], vec![2]]);
}

#[test]
fn large_frame_returns_survive_interleaved_registration() {
    let dir = Directory::new();
    let j = Committer::<false>::new(Journal::open(&dir.0, |_| Ok(())).unwrap());
    capture(j.identity(), || {
        for i in 0..4 {
            j.append(vec![i; 1024 * 1024 - crate::journal::FRAME_HEADER_LEN])
                .unwrap();
        }
    });
    j.drain_visible().unwrap();
    assert_eq!(lanes::retained(), 2 * 1024 * 1024);
    thread::scope(|s| {
        s.spawn(|| {
            capture(j.identity(), || j.append(vec![4; 4096])).0.unwrap();
            j.drain_visible().unwrap();
        })
        .join()
        .unwrap()
    });
    capture(j.identity(), || assert_eq!(lanes::retained(), 0));
    drop(j);
    let values = dir.replay();
    assert_eq!(values.len(), 5);
    for (i, bytes) in values.iter().enumerate() {
        assert!(bytes.iter().all(|b| usize::from(*b) == i));
    }
}

#[test]
fn byte_pressure_survives_rollover_and_resets_after_drain() {
    let dir = Directory::new();
    let j = Committer::<false>::new(Journal::open(&dir.0, |_| Ok(())).unwrap());
    let (_, cut) = capture(j.identity(), || {
        for _ in 0..1024 {
            j.append(vec![1; 1024]).unwrap();
        }
        assert!(!can_reply_early());
        assert_eq!(
            j.publish(1, Payload::Single(vec![2]), 64 * 1024 * 1024)
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
    });
    assert_eq!(cut.ticket, 1024);
    j.drain_visible().unwrap();
    capture(j.identity(), || {
        j.append(vec![3]).unwrap();
        assert!(can_reply_early());
    });
    j.append(vec![4]).unwrap();
    drop(j);
    let values = dir.replay();
    assert_eq!(values.len(), 1026);
    assert_eq!(&values[1024..], &[vec![3], vec![4]]);
}

#[test]
fn local_write_publishes_the_whole_reserved_prefix_without_syncing() {
    let dir = Directory::new();
    let journal = Committer::<false>::new(Journal::open(&dir.0, |_| Ok(())).unwrap());
    let (_, first) = capture(journal.identity(), || {
        journal.append(vec![1]).unwrap();
        thread::scope(|scope| {
            scope.spawn(|| {
                let (_, second) = capture(journal.identity(), || {
                    journal.append(vec![2]).unwrap();
                });
                assert_eq!(second.ticket, 2);
            });
        });
        journal.finish_local().unwrap();
    });
    assert_eq!(first.ticket, 0);
    {
        let state = journal.state.lock();
        assert_eq!((state.completed, state.durable), (2, 0));
        assert!(state.pending.is_empty());
    }
    journal.sync_through(2).unwrap();
    assert_eq!(journal.state.lock().durable, 2);
    drop(journal);
    assert_eq!(dir.replay(), vec![vec![1], vec![2]]);
}

#[test]
fn early_admission_bounds_pending_and_inflight_frames() {
    for (length, groups) in [(1, 4), (4 * crate::journal::SMALL_PAYLOAD, 1)] {
        let directory = Directory::new();
        let journal = directory.committer();
        let limit = crate::MAX_WRITE_KEYS;
        thread::scope(|scope| {
            let gate = Leadership {
                owner: &journal,
                journal: journal.state.lock().journal.take(),
            };
            let mut first = 0;
            for _ in 0..groups {
                first = journal.queue_visible(vec![vec![1; length]; limit]).unwrap();
            }
            assert_eq!(first, (4 * limit) as u64);
            let (started, wait) = mpsc::channel();
            let (released, reply) = mpsc::channel();
            let journal = &journal;
            scope.spawn(move || {
                started.send(()).unwrap();
                let ticket = journal.queue_visible(vec![vec![2]]).unwrap();
                released.send(ticket).unwrap();
                journal.complete_visible(ticket).unwrap();
            });
            wait.recv().unwrap();
            assert!(matches!(
                reply.recv_timeout(Duration::from_millis(30)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            assert_eq!(journal.state.lock().next_ticket, first);
            gate.finish(Ok(()), None).unwrap();
            assert_eq!(
                reply.recv_timeout(Duration::from_secs(3)).unwrap(),
                first + 1
            );
        });
        drop(journal);
        let mut expected = vec![vec![1; length]; groups * limit];
        expected.push(vec![2]);
        assert_eq!(directory.replay(), expected);
    }
}

#[test]
fn early_visibility_keeps_writes_conditions_barriers_and_checkpoints_waiting() {
    fn check<const SYNC: bool>(fail: bool) {
        use crate::{Change, PersistentStore, PublishFirstStore};
        let directory = Directory::new();
        let db = PublishFirstStore::<SYNC>::open_with_shards(&directory.0, 2).unwrap();
        db.checkpoint().unwrap(); // The cached image precedes the tentative write.
        let journal = db.test_committer();
        thread::scope(|scope| {
            // Hold the actual WAL descriptor before any writer takes it. An
            // assertion unwind fences and wakes everyone through Leadership.
            let mut gate = Leadership {
                owner: journal,
                journal: journal.state.lock().journal.take(),
            };
            let (completed, results) = mpsc::channel();
            let db = &db;
            let writer = completed.clone();
            scope.spawn(move || {
                writer
                    .send(
                        db.ordered_batch(&[b"a", b"b"], |batch| {
                            batch.set(0, Change::set(vec![1]))?;
                            batch.set(1, Change::set(vec![2]))?;
                            batch.finish_command()
                        })
                        .is_ok(),
                    )
                    .unwrap();
            });
            let (observed, view) = mpsc::channel();
            scope.spawn(move || {
                let until = Instant::now() + Duration::from_secs(3);
                while Instant::now() < until {
                    let Ok(visible) = db.read_many_dyn(&[b"a", b"b"], |entries| {
                        assert!(
                            entries.iter().all(Option::is_none)
                                || entries == [Some(&[1][..]), Some(&[2][..])]
                        );
                        entries[0].is_some()
                    }) else {
                        return;
                    };
                    if visible {
                        observed.send(()).unwrap();
                        return;
                    }
                    thread::yield_now();
                }
            });
            view.recv_timeout(Duration::from_secs(4)).unwrap();
            let (checked, checked_rx) = mpsc::channel();
            let no_op = completed.clone();
            scope.spawn(move || {
                no_op
                    .send(
                        db.ordered_batch(&[b"b", b"absent"], |batch| {
                            assert_eq!(batch.entry(0).unwrap().value, &[2]);
                            assert!(batch.entry(1).is_none());
                            checked.send(()).unwrap();
                            batch.finish_command()
                        })
                        .is_ok(),
                    )
                    .unwrap();
            });
            checked_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            let barrier = completed.clone();
            scope.spawn(move || {
                barrier.send(db.durability_barrier().is_ok()).unwrap();
            });
            scope.spawn(move || {
                completed.send(db.checkpoint().is_ok()).unwrap();
            });
            assert!(matches!(
                results.recv_timeout(Duration::from_millis(30)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            if fail {
                gate.journal.as_mut().unwrap().fail_writes();
            }
            gate.finish(Ok(()), None).unwrap();
            for _ in 0..4 {
                assert_eq!(results.recv_timeout(Duration::from_secs(3)).unwrap(), !fail);
            }
        });
        assert_eq!(db.read(b"a", |_| ()).is_err(), fail);
        if fail {
            assert!(
                db.read_many_dyn(&[b"a", b"b"], |_| panic!("fenced callback"))
                    .is_err()
            );
            assert!(
                db.ordered_batch::<()>(&[b"untouched"], |_| panic!("fenced callback"))
                    .is_err()
            );
            assert!(db.ttl(b"a").is_err());
            assert!(db.sweep(2).is_err());
            assert!(db.durability_barrier().is_err());
            assert!(db.checkpoint().is_err());
        }
        drop(db);
        let db = PersistentStore::<false>::open(&directory.0).unwrap();
        db.read_many_dyn(&[b"a", b"b"], |entries| {
            if fail {
                assert_eq!(entries, &[None, None]);
            } else {
                assert_eq!(entries, &[Some(&[1][..]), Some(&[2][..])]);
            }
        })
        .unwrap();
    }
    for fail in [false, true] {
        check::<false>(fail);
        check::<true>(fail);
    }
}

#[test]
fn write_queue_completes_frames_without_sync_and_barrier_keeps_ticket_fixed() {
    let directory = Directory::new();
    let committer = Arc::new(Committer::<false>::new(
        Journal::open(&directory.0, |_| Ok(())).unwrap(),
    ));
    committer.append(vec![1]).unwrap();
    let prefix = committer.written_prefix().unwrap();
    assert_eq!(prefix, 1);
    let journal = committer.state.lock().journal.take().unwrap();
    let writer_store = committer.clone();
    let writer = thread::spawn(move || writer_store.append(vec![2]).unwrap());
    let until = Instant::now() + Duration::from_secs(5);
    while committer.state.lock().pending.is_empty() {
        assert!(Instant::now() < until);
        thread::yield_now();
    }
    assert_eq!(committer.written_prefix().unwrap(), prefix);
    assert_eq!(journal.sync_count(), 0);
    committer.state.lock().journal = Some(journal);
    committer.ready.notify_all();
    writer.join().unwrap();
    assert_eq!(committer.written_prefix().unwrap(), 2);
    assert_eq!(
        committer
            .state
            .lock()
            .journal
            .as_ref()
            .unwrap()
            .sync_count(),
        0
    );
    committer.sync_prefix().unwrap();
    assert_eq!(prefix, 1);
    assert_eq!(
        committer
            .state
            .lock()
            .journal
            .as_ref()
            .unwrap()
            .sync_count(),
        1
    );
    drop(committer);
    assert_eq!(directory.replay(), vec![vec![1], vec![2]]);
}

#[test]
fn write_leader_drains_older_tickets_before_its_own() {
    let directory = Directory::new();
    let committer = Committer::<false>::new(Journal::open(&directory.0, |_| Ok(())).unwrap());
    // A prior leader has returned the journal. A fresh writer acquires
    // the mutex before a sleeping follower can drain its pending frame.
    {
        let mut state = committer.state.lock();
        state
            .pending
            .push(Payload::Single(crate::journal::wrap_frame(&[1])));
        state.next_ticket = 1;
        committer.ingress.issued.store(1, Ordering::Release);
    }
    committer.append(vec![2]).unwrap();
    assert_eq!(committer.written_prefix().unwrap(), 2);
    drop(committer);
    assert_eq!(directory.replay(), [vec![1], vec![2]]);
}

#[test]
fn unwinding_during_unpublished_preparation_fences_the_store() {
    fn check<const SYNC: bool>() {
        let directory = Directory::new();
        let committer = Committer::<SYNC>::new(Journal::open(&directory.0, |_| Ok(())).unwrap());
        committer.append(vec![1]).unwrap();
        let interrupted = catch_unwind(AssertUnwindSafe(|| {
            let _ = committer.checkpoint(&mut |file| {
                file.write_all(&[2])?;
                panic!("interrupted replacement");
            });
        }));
        assert!(interrupted.is_err());
        assert!(committer.sync_prefix().is_err());
        assert!(committer.append(vec![3]).is_err());
        drop(committer);
        assert_eq!(directory.replay(), [vec![1]]);
    }
    check::<false>();
    check::<true>();
}

#[test]
fn write_checkpoint_waits_for_journal_only_barrier() {
    let directory = Directory::new();
    let committer = Arc::new(Committer::<false>::new(
        Journal::open(&directory.0, |_| Ok(())).unwrap(),
    ));
    committer.append(vec![1]).unwrap();
    let journal = committer.state.lock().journal.take().unwrap();
    let (send, recv) = mpsc::channel();
    let other = committer.clone();
    let worker = thread::spawn(move || {
        send.send(other.checkpoint(&mut crate::journal::snapshot_bytes(&[2])))
            .unwrap()
    });
    // Holding journal ownership models an overlapping barrier. It holds no
    // shard locks and returning it must allow the checkpoint to progress.
    committer.state.lock().journal = Some(journal);
    committer.ready.notify_all();
    recv.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    worker.join().unwrap();
    drop(committer);
    assert_eq!(directory.replay(), vec![vec![2]]);
}

#[test]
fn queued_callers_share_one_real_sync() {
    let directory = Directory::new();
    let committer = Arc::new(directory.committer());
    // Hold journal availability, as if an earlier caller were in I/O. No
    // production sleep, batching threshold, mock writer, or background thread.
    let journal = committer.state.lock().journal.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    let writers: Vec<_> = (0..8u64)
        .map(|i| {
            let committer = Arc::clone(&committer);
            let sender = sender.clone();
            thread::spawn(move || {
                sender
                    .send(committer.append(i.to_le_bytes().to_vec()))
                    .unwrap()
            })
        })
        .collect();
    wait_until_queued(&committer, 8);
    assert!(
        receiver.try_recv().is_err(),
        "a caller acknowledged before synchronization"
    );
    committer.state.lock().journal = Some(journal);
    committer.ready.notify_all();
    for _ in 0..8 {
        receiver
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap();
    }
    for writer in writers {
        writer.join().unwrap();
    }
    assert_eq!(
        committer
            .state
            .lock()
            .journal
            .as_ref()
            .unwrap()
            .sync_count(),
        1
    );
    assert_eq!(committer.state.lock().completed, 8);
    drop(committer);
    let frames = directory.replay();
    assert_eq!(frames.len(), 8);
    assert_eq!(frames.into_iter().collect::<HashSet<_>>().len(), 8);
}

#[test]
fn concurrent_successes_replay_once_each() {
    let directory = Directory::new();
    let committer = Arc::new(directory.committer());
    let start = Arc::new(Barrier::new(8));
    let writers: Vec<_> = (0..8u64)
        .map(|thread| {
            let committer = Arc::clone(&committer);
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                for index in 0..32u64 {
                    committer
                        .append((thread * 32 + index).to_le_bytes().to_vec())
                        .unwrap();
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    assert_eq!(committer.state.lock().completed, 256);
    drop(committer);
    let frames = directory.replay();
    assert_eq!(frames.len(), 256);
    let actual: HashSet<_> = frames
        .into_iter()
        .map(|bytes| u64::from_le_bytes(bytes.try_into().unwrap()))
        .collect();
    assert_eq!(actual, (0..256).collect());
}

#[test]
fn failed_batch_wakes_every_follower_and_stops_future_writes() {
    let directory = Directory::new();
    let committer = Arc::new(directory.committer());
    let mut journal = committer.state.lock().journal.take().unwrap();
    journal.fail_writes();
    let (sender, receiver) = mpsc::channel();
    let writers: Vec<_> = (0..8u64)
        .map(|i| {
            let committer = Arc::clone(&committer);
            let sender = sender.clone();
            thread::spawn(move || {
                sender
                    .send(committer.append(i.to_le_bytes().to_vec()))
                    .unwrap()
            })
        })
        .collect();
    wait_until_queued(&committer, 8);
    committer.state.lock().journal = Some(journal);
    committer.ready.notify_all();
    for _ in 0..8 {
        assert!(
            receiver
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .is_err()
        );
    }
    for writer in writers {
        writer.join().unwrap();
    }
    assert!(committer.is_failed());
    assert!(committer.append(vec![9]).is_err());
    assert!(
        committer
            .checkpoint(&mut crate::journal::snapshot_bytes(&[9]))
            .is_err()
    );
    assert_eq!(committer.state.lock().completed, 0);
    drop(committer);
    assert!(directory.replay().is_empty());
}

#[test]
fn leader_unwind_returns_ownership_and_wakes_followers() {
    let directory = Directory::new();
    let committer = Arc::new(directory.committer());
    let journal = committer.state.lock().journal.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    let follower = Arc::clone(&committer);
    let writer = thread::spawn(move || sender.send(follower.append(vec![1])).unwrap());
    wait_until_queued(&committer, 1);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _leader = Leadership {
                owner: &committer,
                journal: Some(journal),
            };
            panic!("injected leader unwind");
        }))
        .is_err()
    );
    assert!(
        receiver
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .is_err()
    );
    writer.join().unwrap();
    assert!(committer.is_failed());
    assert!(committer.state.lock().journal.is_some());
    drop(committer);
    assert!(directory.replay().is_empty());
}

#[test]
fn checkpoint_queues_later_tickets_on_the_replacement_only() {
    fn check<const SYNC: bool>(fail: bool) {
        let directory = Directory::new();
        let wal = Committer::<SYNC>::new(Journal::open(&directory.0, |_| Ok(())).unwrap());
        wal.append(b"old".to_vec()).unwrap();
        let mut ticket = 0;
        let result = wal.checkpoint(&mut |file| {
            let frame = crate::journal::snapshot_bytes(b"snapshot")(file)?;
            ticket = wal.queue_visible(vec![b"later".to_vec()])?;
            assert_eq!(wal.written_prefix()?, 1);
            if fail {
                return Err(io::Error::other("snapshot interrupted"));
            }
            Ok(frame)
        });
        assert_eq!(result.is_err(), fail);
        assert_eq!(wal.complete_visible(ticket).is_err(), fail);
        assert_eq!(wal.is_failed(), fail);
        drop(wal);
        if fail {
            assert_eq!(directory.replay(), [b"old".to_vec()]);
        } else {
            assert_eq!(
                directory.replay(),
                [b"snapshot".to_vec(), b"later".to_vec()]
            );
        }
    }
    for fail in [false, true] {
        check::<false>(fail);
        check::<true>(fail);
    }
}

#[test]
fn online_checkpoint_preserves_a_concurrent_synced_suffix() {
    fn check<const SYNC: bool>() {
        let directory = Directory::new();
        let wal = Committer::<SYNC>::new(Journal::open(&directory.0, |_| Ok(())).unwrap());
        wal.append(b"old".to_vec()).unwrap();
        thread::scope(|scope| {
            let (ready, start) = mpsc::channel();
            let (done, wait) = mpsc::channel();
            let owner = &wal;
            let checkpoint = scope.spawn(move || {
                let (mut plan, input, mut output) = owner.fixed_plan()?;
                let (end, _, _) = owner.seal(&mut plan)?;
                drop(input);
                let next = &mut output;
                {
                    ready.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(10)).unwrap();
                    crate::journal::write_snapshot_frame(
                        next,
                        &mut crate::journal::snapshot_bytes(b"snapshot"),
                        crate::journal::frame_header_from_parts,
                    )?;
                    plan.publish(end, output)
                }
            });
            start.recv_timeout(Duration::from_secs(10)).unwrap();
            wal.append(b"later".to_vec()).unwrap();
            wal.sync_prefix().unwrap();
            done.send(()).unwrap();
            checkpoint.join().unwrap().unwrap();
        });
        wal.append(b"after".to_vec()).unwrap();
        drop(wal);
        assert_eq!(
            directory.replay(),
            [b"snapshot".to_vec(), b"later".to_vec(), b"after".to_vec()]
        );
    }
    check::<false>();
    check::<true>();
}

#[test]
fn checkpoint_and_subsequent_commit_preserve_progress() {
    let directory = Directory::new();
    let committer = directory.committer();
    committer.append(b"old".to_vec()).unwrap();
    committer
        .checkpoint(&mut crate::journal::snapshot_bytes(b"snapshot"))
        .unwrap();
    committer.append(b"new".to_vec()).unwrap();
    assert_eq!(committer.state.lock().completed, 2);
    drop(committer);
    assert_eq!(directory.replay(), [b"snapshot".to_vec(), b"new".to_vec()]);
}

#[test]
fn exhausted_tickets_never_wrap_or_touch_the_wal() {
    let directory = Directory::new();
    let committer = directory.committer();
    committer.state.lock().next_ticket = u64::MAX;
    committer.ingress.issued.store(u64::MAX, Ordering::Release);
    assert!(committer.append(vec![1]).is_err());
    assert!(committer.state.lock().pending.is_empty());
    assert!(!committer.is_failed());
    drop(committer);
    assert!(directory.replay().is_empty());
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "subprocess entrypoint for concurrent_acknowledgements_survive_process_kill"]
fn crash_group_writer() {
    let path = PathBuf::from(std::env::var_os("NAZO_GROUP_CRASH_DIRECTORY").unwrap());
    let committer = Arc::new(Committer::<true>::new(
        Journal::open(&path, |_| Ok(())).unwrap(),
    ));
    thread::scope(|scope| {
        for thread in 0..8u64 {
            let committer = Arc::clone(&committer);
            scope.spawn(move || {
                for index in 0..128u64 {
                    let id = thread * 128 + index;
                    committer.append(id.to_le_bytes().to_vec()).unwrap();
                    let mut stdout = io::stdout().lock();
                    writeln!(stdout, "GROUP_ACK {id}").unwrap();
                    stdout.flush().unwrap();
                }
            });
        }
    });
    loop {
        thread::park();
    }
}

#[test]
fn concurrent_acknowledgements_survive_process_kill() {
    let directory = Directory::new();
    let mut child = ChildGuard(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "commit::tests::crash_group_writer",
                "--nocapture",
            ])
            .env("NAZO_GROUP_CRASH_DIRECTORY", &directory.0)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = child.0.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut output = BufReader::new(stdout);
        loop {
            let mut line = String::new();
            if output.read_line(&mut line).unwrap() == 0 {
                break;
            }
            if line.ends_with('\n')
                && let Some(id) = line.trim().strip_prefix("GROUP_ACK ")
            {
                sender.send(id.parse::<u64>().unwrap()).unwrap();
            }
        }
    });
    let mut acknowledged = HashSet::new();
    while acknowledged.len() < 16 {
        assert!(acknowledged.insert(receiver.recv_timeout(Duration::from_secs(20)).unwrap()));
    }
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
    reader.join().unwrap();
    for id in receiver.try_iter() {
        assert!(acknowledged.insert(id));
    }
    let frames = directory.replay();
    let recovered: HashSet<_> = frames
        .iter()
        .map(|bytes| u64::from_le_bytes(bytes.as_slice().try_into().unwrap()))
        .collect();
    assert_eq!(
        recovered.len(),
        frames.len(),
        "a committed transaction was replayed twice"
    );
    assert!(
        acknowledged.is_subset(&recovered),
        "a successfully synced ticket was lost"
    );
}

#[test]
fn fixed_cut_counts_frames_not_tickets_and_retries_without_a_third_log() -> std::io::Result<()> {
    let dir = std::mem::ManuallyDrop::new(Directory::new());
    let wal = Committer::<false>::new(Journal::open(&dir.0, |_| Ok(()))?);
    wal.append_frames(vec![vec![1], vec![2]])?;
    let (mut first, input, tmp) = wal.fixed_plan()?;
    assert_eq!(first.origin, 2);
    let pending = wal.queue_visible(vec![vec![3]])?;
    assert_eq!(wal.state.lock().written_frames(), 2);
    let (_, frames, _) = wal.seal(&mut first)?;
    assert_eq!(frames, 3);
    assert_eq!(wal.state.lock().durable, pending);
    drop((first, input, tmp)); // interrupted projection after the descriptor swap
    wal.append(vec![4])?;
    let (mut retry, input, mut tmp) = wal.fixed_plan()?;
    assert!(!crate::journal::fixed::wal(&dir.0, 3).exists());
    let (end, _, _) = wal.seal(&mut retry)?;
    let image = b"snapshot through 4";
    tmp.write_all(&crate::journal::frame_header_from_parts(
        image.len() as u64,
        crc32fast::hash(image),
    ))?;
    tmp.write_all(image)?;
    wal.append(vec![5])?;
    retry.publish(end, tmp)?;
    let state = wal.state.lock();
    assert_eq!(state.durable, pending);
    assert!(state.completed > state.durable);
    drop(state);
    wal.sync_dirty()?;
    drop((input, wal));
    assert_eq!(dir.replay(), vec![image.to_vec(), vec![5]]);
    assert!(crate::journal::fixed::wal(&dir.0, 2).exists());
    assert!(!crate::journal::fixed::wal(&dir.0, 1).exists());
    assert_eq!(dir.replay(), vec![image.to_vec(), vec![5]]);
    drop(std::mem::ManuallyDrop::into_inner(dir));
    Ok(())
}

#[test]
fn pipelined_sync_overlaps_large_writes_and_preserves_contiguous_durable_prefix() {
    let dir = Directory::new();
    let committer = Arc::new(dir.committer());
    committer.append(vec![1; 64]).unwrap();
    assert_eq!(committer.written_prefix().unwrap(), 1);

    // Hold sync_gate to model an in-flight Stage 2 fdatasync.
    let gate = committer.lock_sync_gate();
    let (done_tx, done_rx) = mpsc::channel();
    let writer = {
        let c = Arc::clone(&committer);
        thread::spawn(move || {
            let res = c.append(vec![0xAB; 260 * 1024]);
            done_tx.send(res).unwrap();
        })
    };

    // Wait until Stage 1 writev completes and advances state.completed while
    // sync_gate is STILL held (proving write/fsync overlap).
    let deadline = Instant::now() + Duration::from_secs(5);
    while committer.state.lock().completed < 2 {
        assert!(
            Instant::now() < deadline,
            "Stage 1 write did not overlap sync_gate"
        );
        thread::yield_now();
    }
    // Caller must NOT have returned, and durable watermark must NOT advance yet.
    assert_eq!(committer.written_prefix().unwrap(), 1);
    assert_eq!(committer.state.lock().durable, 1);
    assert!(done_rx.try_recv().is_err());

    // Complete Stage 2 via SyncGuard; Stage 2 fdatasync now wakes the pipelined writer.
    SyncGuard {
        owner: &committer,
        gate: Some(gate),
    }
    .finish(Ok(()), 1)
    .unwrap();
    done_rx
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    writer.join().unwrap();
    assert_eq!(committer.written_prefix().unwrap(), 2);
    assert_eq!(committer.state.lock().durable, 2);
    drop(committer);
    assert_eq!(dir.replay(), vec![vec![1; 64], vec![0xAB; 260 * 1024]]);
}

#[test]
fn pipelined_sync_fences_all_waiters_on_eio_and_enospc() {
    for err_fn in [
        || io::Error::from_raw_os_error(5), // EIO
        || io::Error::new(io::ErrorKind::StorageFull, "injected ENOSPC"),
    ] {
        let dir = Directory::new();
        let committer = Arc::new(dir.committer());
        committer.append(b"durable-prefix".to_vec()).unwrap();

        let gate = committer.lock_sync_gate();
        let (tx, rx) = mpsc::channel();
        let waiters: Vec<_> = (0..4)
            .map(|i| {
                let c = Arc::clone(&committer);
                let tx = tx.clone();
                thread::spawn(move || {
                    tx.send(c.append(vec![i; 260 * 1024])).unwrap();
                })
            })
            .collect();

        let deadline = Instant::now() + Duration::from_secs(5);
        while committer.state.lock().completed < 2 {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        // Fail Stage 2 through SyncGuard::finish and ensure every waiter fails closed.
        let guard = SyncGuard {
            owner: &committer,
            gate: Some(gate),
        };
        assert!(guard.finish(Err(err_fn()), 2).is_err());
        for _ in 0..4 {
            assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().is_err());
        }
        for w in waiters {
            w.join().unwrap();
        }
        assert!(committer.is_failed());
        assert!(committer.append(b"after-fence".to_vec()).is_err());
        drop(committer);
        // Previously durable prefix must still recover cleanly.
        let replayed = dir.replay();
        assert_eq!(replayed[0], b"durable-prefix");
    }
}

#[test]
fn pipelined_sync_seal_flushes_in_flight_writes_across_generation_cut() -> io::Result<()> {
    let dir = Directory::new();
    let wal = Arc::new(Committer::<true>::new(Journal::open(&dir.0, |_| Ok(()))?));
    wal.append(b"gen1-a".to_vec())?;
    let (mut plan, input, mut output) = wal.fixed_plan()?;

    // Hold sync_gate so a large write finishes Stage 1 on gen1 (completed > durable)
    // and then seal() takes over synchronization of old before swapping to gen2.
    let gate = wal.lock_sync_gate();
    let (done_tx, done_rx) = mpsc::channel();
    let writer = {
        let w = Arc::clone(&wal);
        thread::spawn(move || done_tx.send(w.append(vec![0x55; 260 * 1024])).unwrap())
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while wal.state.lock().completed < 2 {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert_eq!(wal.state.lock().durable, 1);

    let sealer = {
        let w = Arc::clone(&wal);
        thread::spawn(move || {
            let res = w.seal(&mut plan);
            (plan, res)
        })
    };
    // Release sync_gate; seal() or writer flushes old cleanly without losing gen1-b.
    drop(gate);
    done_rx.recv_timeout(Duration::from_secs(5)).unwrap()?;
    writer.join().unwrap();
    let (plan, seal_res) = sealer.join().unwrap();
    let (end, _, _) = seal_res?;
    drop(input);
    crate::journal::write_snapshot_frame(
        &mut output,
        &mut crate::journal::snapshot_bytes(b"snapshot-gen1"),
        crate::journal::frame_header_from_parts,
    )?;
    wal.append(b"gen2-after".to_vec())?;
    plan.publish(end, output)?;
    drop(wal);
    assert_eq!(
        dir.replay(),
        vec![b"snapshot-gen1".to_vec(), b"gen2-after".to_vec()]
    );
    Ok(())
}

#[test]
fn preframed_multikey_transaction_atomicity_and_short_write_recovery() -> io::Result<()> {
    use crate::{Change, DurableStore, WriteStore};
    let dir = Directory::new();
    // Initialize ordinary WAL (FIX1) then reopen as DurableStore.
    drop(WriteStore::open_with_shards(&dir.0, 8)?);
    {
        let db = DurableStore::open_with_shards(&dir.0, 8)?;
        db.transaction_dyn(&[b"k1", b"k2"], |_| {
            Ok((
                vec![
                    Change::set(vec![0x11; 64]),
                    Change::set(vec![0x22; 65 * 1024]),
                ],
                (),
            ))
        })?;
        // Rejected transaction must not leak any partial frame.
        let err = db.transaction_dyn(&[b"k1", b"k2"], |_| {
            Err::<(Vec<Change<Vec<u8>>>, ()), _>(io::Error::other("abort"))
        });
        assert!(err.is_err());
    }
    // Append a torn trailing frame (valid header declaring 4096B, only 10B body)
    // to verify short-write tail truncation preserves all prior atomic transactions.
    let wal_path = dir.0.join("state.wal");
    {
        let mut f = fs::OpenOptions::new().append(true).open(&wal_path)?;
        f.write_all(&crate::journal::frame_header_from_parts(4096, 0x12345678))?;
        f.write_all(&[0xFF; 10])?;
        f.sync_all()?;
    }
    let db = DurableStore::open_with_shards(&dir.0, 8)?;
    assert_eq!(
        db.read(b"k1", |v| v.map(<[u8]>::to_vec))?,
        Some(vec![0x11; 64])
    );
    assert_eq!(
        db.read(b"k2", |v| v.map(<[u8]>::to_vec))?,
        Some(vec![0x22; 65 * 1024])
    );
    Ok(())
}

#[test]
fn finish_local_never_clears_cut_before_durable_in_sync_mode() {
    let dir = Directory::new();
    let committer = Arc::new(dir.committer());
    // Hold sync_gate to simulate a slow/in-flight Stage 2 fdatasync.
    let gate = committer.lock_sync_gate();
    // Simulate a TCP reactor turn that reserves ticket 1 in its SPSC lane.
    let ((), cut) = capture(committer.identity(), || {
        committer.append(vec![1; 64]).unwrap();
        // A concurrent large writer gathers ticket 1 + its own 70 KiB frame
        // and completes Stage 1 (writev), advancing state.completed = 2 while
        // state.durable remains 0 (because sync_gate is held).
        let c = Arc::clone(&committer);
        let bg = thread::spawn(move || c.append(vec![2; 260 * 1024]));
        let deadline = Instant::now() + Duration::from_secs(5);
        while committer.state.lock().completed < 2 {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        assert_eq!(committer.state.lock().durable, 0);
        // Reactor calls finish_local() after releasing shard guards.
        // Because durable < cut.ticket, CUT MUST remain outstanding (no premature ACK!).
        committer.finish_local().unwrap();
        assert!(
            outstanding(),
            "finish_local cleared CUT while durable=0 < ticket=1 (premature ACK!)"
        );
        // Now release Stage 2 fdatasync so bg finishes cleanly.
        SyncGuard {
            owner: &committer,
            gate: Some(gate),
        }
        .finish(Ok(()), 0)
        .unwrap();
        bg.join().unwrap().unwrap();
    });
    assert_eq!(cut.ticket, 1);
    assert_eq!(committer.state.lock().durable, 2);
}

#[test]
fn seal_and_sync_prefix_never_hang_deferred_small_writers() -> io::Result<()> {
    let dir = Directory::new();
    let wal = Arc::new(Committer::<true>::new(Journal::open(&dir.0, |_| Ok(()))?));
    wal.append(b"init".to_vec())?;
    let (mut plan, input, mut output) = wal.fixed_plan()?;

    // Exercise seal() while a small 64B writer arrives during sync_gate hold:
    // even when needs_sync == false (durable == completed), seal() MUST wake
    // deferred small writers after releasing sync_gate.
    let (done_tx, done_rx) = mpsc::channel();
    let w = Arc::clone(&wal);
    let writer = thread::spawn(move || {
        for _ in 0..8 {
            w.append(vec![0x33; 64]).unwrap();
        }
        done_tx.send(()).unwrap();
    });
    let (end, _, _) = wal.seal(&mut plan)?;
    drop(input);
    done_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("deferred small writer hung after seal() released sync_gate");
    writer.join().unwrap();

    // Also exercise sync_prefix() under concurrent small writers.
    let (tx2, rx2) = mpsc::channel();
    let w2 = Arc::clone(&wal);
    let writer2 = thread::spawn(move || {
        for _ in 0..8 {
            w2.append(vec![0x44; 64]).unwrap();
        }
        tx2.send(()).unwrap();
    });
    wal.sync_prefix()?;
    rx2.recv_timeout(Duration::from_secs(3))
        .expect("deferred small writer hung after sync_prefix() released sync_gate");
    writer2.join().unwrap();

    crate::journal::write_snapshot_frame(
        &mut output,
        &mut crate::journal::snapshot_bytes(b"snap"),
        crate::journal::frame_header_from_parts,
    )?;
    plan.publish(end, output)?;
    Ok(())
}

#[test]
fn seal_returns_exact_pre_cut_ticket_even_when_post_cut_writes_commit() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let dir = Directory::new();
        let wal = Committer::<SYNC>::new(Journal::open(&dir.0, |_| Ok(()))?);
        wal.append(b"before-cut".to_vec())?;
        let (mut plan, input, mut output) = wal.fixed_plan()?;
        let (end, frames, sealed_ticket) = wal.seal(&mut plan)?;
        assert_eq!(frames, 1);
        assert_eq!(sealed_ticket, 1);
        // Simulate a concurrent write committing on the successor generation
        // between seal() and publish(). The returned sealed_ticket MUST stay 1
        // while written_prefix() advances to 2, preventing stale checkpoint reuse.
        wal.append(b"after-cut".to_vec())?;
        assert_eq!(wal.written_prefix()?, 2);
        assert_ne!(sealed_ticket, wal.written_prefix()?);
        drop(input);
        crate::journal::write_snapshot_frame(
            &mut output,
            &mut crate::journal::snapshot_bytes(b"snap-1"),
            crate::journal::frame_header_from_parts,
        )?;
        plan.publish(end, output)?;
        drop(wal);
        assert_eq!(
            dir.replay(),
            vec![b"snap-1".to_vec(), b"after-cut".to_vec()]
        );
        Ok(())
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn idle_producers_do_not_count_toward_backpressure() {
    let dir = Directory::new();
    let j = Committer::<false>::new(Journal::open(&dir.0, |_| Ok(())).unwrap());
    let ready = Barrier::new(17);
    let release = Barrier::new(17);
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(16);
        for i in 0..16u8 {
            let (j, ready, release) = (&j, &ready, &release);
            handles.push(scope.spawn(move || {
                capture(j.identity(), || j.append(vec![i; 64]).unwrap());
                ready.wait();
                release.wait();
            }));
        }
        ready.wait();
        j.drain_visible().unwrap();
        assert_eq!(j.ingress.bytes.load(Ordering::Relaxed), 0);
        capture(j.identity(), || {
            j.append(vec![99; 64]).unwrap();
            assert!(
                can_reply_early(),
                "idle producers must not trigger EARLY_BYTES soft backpressure"
            );
        });
        j.drain_visible().unwrap();

        // Real burst exceeding EARLY_BYTES actual in-flight bytes MUST trigger wait_for_write.
        capture(j.identity(), || {
            for _ in 0..1100 {
                j.append(vec![7; 1024]).unwrap();
            }
            assert!(
                !can_reply_early(),
                "real in-flight burst above EARLY_BYTES must trigger soft backpressure"
            );
        });
        j.drain_visible().unwrap();
        release.wait();
        for h in handles {
            h.join().unwrap();
        }
    });
    assert_eq!(j.ingress.bytes.load(Ordering::Relaxed), 0);
    drop(j);
    assert_eq!(dir.replay().len(), 16 + 1 + 1100);
}

#[test]
fn drained_lanes_admit_one_oversized_frame_exclusively() {
    let dir = Directory::new();
    let j = Committer::<false>::new(Journal::open(&dir.0, |_| Ok(())).unwrap());
    let small = || capture(j.identity(), || j.append(vec![1; 64])).0;
    let large = || capture(j.identity(), || j.append(vec![2; 64 * 1024 * 1024])).0;
    thread::scope(|scope| {
        let (ready, wait) = std::sync::mpsc::channel();
        let (release, idle) = std::sync::mpsc::channel::<()>();
        scope.spawn(move || {
            small().unwrap();
            ready.send(()).unwrap();
            let _ = idle.recv();
        });
        wait.recv().unwrap();
        small().unwrap();
        assert_eq!(large().unwrap_err().kind(), io::ErrorKind::WouldBlock);
        j.drain_visible().unwrap();
        large().unwrap();
        assert_eq!(small().unwrap_err().kind(), io::ErrorKind::WouldBlock);
        j.drain_visible().unwrap();
        small().unwrap();
        j.drain_visible().unwrap();
        assert_eq!(j.written_prefix().unwrap(), 4);
        drop(release);
    });
}

#[test]
fn sync_lock_free_completion_respects_durable_prefix_and_fence() {
    let dir = Directory::new();
    let j = Committer::<true>::new(Journal::open(&dir.0, |_| Ok(())).unwrap());
    let (_, cut1) = capture(j.identity(), || j.append(b"first".to_vec()).unwrap());
    let (_, cut2) = capture(j.identity(), || j.append(b"second".to_vec()).unwrap());
    assert_eq!(cut1.ticket, 1);
    assert_eq!(cut2.ticket, 2);
    // Neither ticket is durable before fdatasync completes (no early ACK).
    assert_eq!(j.completed_ticket(), 0);

    let _ = crate::journal::take_last_sync_ns();
    j.complete_visible(cut1.ticket).unwrap();
    assert!(
        crate::journal::take_last_sync_ns().is_some(),
        "initial sync must measure a real sync_data call"
    );
    assert_eq!(j.completed_ticket(), 2);
    assert_eq!(j.state.lock().journal.as_ref().unwrap().sync_count(), 1);

    // Ticket 2 was already covered by the same durable prefix; lock-free fast path skips sync.
    j.complete_visible(cut2.ticket).unwrap();
    assert_eq!(crate::journal::take_last_sync_ns(), None);
    assert_eq!(j.state.lock().journal.as_ref().unwrap().sync_count(), 1);

    // Fencing must block even previously completed tickets on the lock-free fast path.
    j.fence();
    assert!(j.complete_visible(cut1.ticket).is_err());
    assert!(j.complete_visible(cut2.ticket).is_err());

    // An I/O failure during sync must never advance completed_ticket or allow later ACKs.
    let fail_dir = Directory::new();
    let failing = Committer::<true>::new(Journal::open(&fail_dir.0, |_| Ok(())).unwrap());
    failing.state.lock().journal.as_mut().unwrap().fail_writes();
    let (_, cut) = capture(failing.identity(), || {
        failing.append(b"unwritten".to_vec()).unwrap()
    });
    assert!(failing.complete_visible(cut.ticket).is_err());
    assert_eq!(failing.completed_ticket(), 0);
    assert!(failing.complete_visible(cut.ticket).is_err());
}

#[test]
fn sync_write_done_before_fdatasync_never_advances_completed_or_acks_early() {
    // 1. Success path: OS writev completes (state.completed == 2) while fdatasync
    //    is still pending (sync_gate held, state.durable == 0). Verify completed_ticket
    //    stays 0 (no early ACK), and only advances after SyncGuard::finish(Ok(())).
    let dir = Directory::new();
    let j = Arc::new(Committer::<true>::new(
        Journal::open(&dir.0, |_| Ok(())).unwrap(),
    ));
    let (_, cut1) = capture(j.identity(), || j.append(b"stage1-a".to_vec()).unwrap());
    let (_, cut2) = capture(j.identity(), || j.append(b"stage1-b".to_vec()).unwrap());
    assert_eq!((cut1.ticket, cut2.ticket), (1, 2));

    let (journal, completed, batch) = {
        let mut state = j.state.lock();
        state.gather(j.issued());
        let journal = state.journal.take().unwrap();
        let completed = state.next_ticket;
        let batch = std::mem::take(&mut state.pending);
        j.release_bytes(&mut state);
        (journal, completed, batch)
    };
    assert_eq!(completed, 2);

    // Stage 1: real OS write succeeds without fdatasync; hold sync_gate to pin Stage 2.
    let mut leader = Leadership {
        owner: &j,
        journal: Some(journal),
    };
    write_batch::<false>(leader.journal.as_mut().unwrap(), &batch).unwrap();
    let gate = j.try_lock_sync_gate().expect("sync_gate must be free");
    let sync_file = leader.journal.as_ref().unwrap().sync_handle().unwrap();
    leader.finish_write(completed, batch, false);

    // Exact intermediate state: write is complete, durable is still 0, no early ACK allowed.
    {
        let state = j.state.lock();
        assert_eq!(state.completed, 2);
        assert_eq!(state.durable, 0);
    }
    assert_eq!(j.completed_ticket(), 0);

    // A concurrent waiter must park while Stage 2 (sync_gate) is held, never returning early.
    let (done_tx, done_rx) = mpsc::channel();
    let j_waiter = Arc::clone(&j);
    let waiter = thread::spawn(move || {
        let res = j_waiter.complete_visible(cut1.ticket);
        done_tx.send(res).unwrap();
    });
    // Deterministic synchronization without sleep: parking_lot::Condvar::notify_one
    // returns true only when waiter is actually parked inside await_write. Two
    // round-trips prove waiter entered await_write, observed write-done/fsync-pending,
    // survived a spurious wakeup without returning early, and re-parked.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    for _ in 0..2 {
        while !j.ready.notify_one() {
            assert!(
                std::time::Instant::now() < deadline,
                "sync waiter did not park"
            );
            thread::yield_now();
        }
    }
    assert_eq!(j.completed_ticket(), 0);
    assert!(matches!(done_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));

    // Complete Stage 2 fdatasync and publish durable prefix.
    let guard = SyncGuard {
        owner: &j,
        gate: Some(gate),
    };
    let _ = crate::journal::take_last_sync_ns();
    guard
        .finish(crate::journal::sync_data_measured(&sync_file), completed)
        .unwrap();
    assert!(crate::journal::take_last_sync_ns().is_some());

    // Waiter unblocks cleanly; cut2 hits the lock-free fast path without extra sync.
    done_rx
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    waiter.join().unwrap();
    assert_eq!(j.completed_ticket(), 2);
    j.complete_visible(cut2.ticket).unwrap();
    assert_eq!(crate::journal::take_last_sync_ns(), None);

    // 2. Failure path: OS write succeeds, but Stage 2 fdatasync fails with EIO.
    //    completed_ticket must stay 0, handle must be fenced, and waiters must get Err.
    let fail_dir = Directory::new();
    let jf = Arc::new(Committer::<true>::new(
        Journal::open(&fail_dir.0, |_| Ok(())).unwrap(),
    ));
    let (_, fcut) = capture(jf.identity(), || jf.append(b"stage2-eio".to_vec()).unwrap());
    let (fjournal, fcomp, fbatch) = {
        let mut state = jf.state.lock();
        state.gather(jf.issued());
        let journal = state.journal.take().unwrap();
        let completed = state.next_ticket;
        let batch = std::mem::take(&mut state.pending);
        jf.release_bytes(&mut state);
        (journal, completed, batch)
    };
    let mut fleader = Leadership {
        owner: &jf,
        journal: Some(fjournal),
    };
    write_batch::<false>(fleader.journal.as_mut().unwrap(), &fbatch).unwrap();
    let fgate = jf.try_lock_sync_gate().unwrap();
    fleader.finish_write(fcomp, fbatch, false);
    assert_eq!(jf.completed_ticket(), 0);

    let fguard = SyncGuard {
        owner: &jf,
        gate: Some(fgate),
    };
    let err = fguard
        .finish(Err(io::Error::from_raw_os_error(5)), fcomp)
        .unwrap_err();
    assert_eq!(err.raw_os_error(), Some(5));
    assert!(jf.is_failed());
    assert_eq!(jf.completed_ticket(), 0);
    assert!(jf.complete_visible(fcut.ticket).is_err());
}
