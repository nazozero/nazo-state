//! Caller-driven group commit. One caller writes the current queue; other callers
//! can enqueue while it synchronizes. Each caller waits for its own durable ticket.

use crate::journal::Journal;
use parking_lot::{Condvar, Mutex};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

struct State {
    journal: Option<Journal>,
    pending: Vec<Vec<u8>>,
    next_ticket: u64,
    completed: u64,
}

pub(crate) struct Committer {
    state: Mutex<State>,
    ready: Condvar,
    failed: AtomicBool,
}

impl Committer {
    pub(crate) fn new(journal: Journal) -> Self {
        Self {
            state: Mutex::new(State {
                journal: Some(journal),
                pending: Vec::new(),
                next_ticket: 0,
                completed: 0,
            }),
            ready: Condvar::new(),
            failed: AtomicBool::new(false),
        }
    }

    pub(crate) fn is_failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    pub(crate) fn append(&self, payload: Vec<u8>) -> io::Result<()> {
        let mut state = self.state.lock();
        self.healthy()?;
        let ticket = state.next_ticket.checked_add(1).ok_or_else(|| {
            io::Error::other("commit ticket space exhausted; close and reopen the store")
        })?;
        state.pending.push(payload);
        state.next_ticket = ticket;

        loop {
            self.healthy()?;
            if state.completed >= ticket {
                return Ok(());
            }
            if let Some(journal) = state.journal.take() {
                // Tickets are assigned in queue order without gaps. Taking the
                // entire queue commits exactly through its last issued ticket.
                let completed = state.next_ticket;
                let batch = std::mem::take(&mut state.pending);
                drop(state);
                let mut leader = Leadership {
                    owner: self,
                    journal: Some(journal),
                };
                let result = leader
                    .journal
                    .as_mut()
                    .unwrap()
                    .append_batch(batch.iter().map(Vec::as_slice));
                // Release leadership after this batch, even if others queued
                // during sync. The caller can now publish and release its shards.
                return leader.finish(result, Some(completed));
            }
            self.ready.wait(&mut state);
        }
    }

    /// The caller holds every shard and owns its encoded snapshot. No append
    /// can be active or queued, but a prior checkpoint may still own the journal.
    pub(crate) fn checkpoint(
        &self,
        payload: &[u8],
        release_shards: impl FnOnce(),
    ) -> io::Result<()> {
        let mut state = self.state.lock();
        let journal = loop {
            self.healthy()?;
            if !state.pending.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "checkpoint requires all store shards to be exclusively held",
                ));
            }
            if let Some(journal) = state.journal.take() {
                break journal;
            }
            self.ready.wait(&mut state);
        };
        drop(state);
        let mut leader = Leadership {
            owner: self,
            journal: Some(journal),
        };
        // Journal ownership orders later appends after this snapshot. Install
        // the unwind guard before releasing shards; no resident borrow survives.
        release_shards();
        let result = leader.journal.as_mut().unwrap().checkpoint(payload);
        leader.finish(result, None)
    }

    fn healthy(&self) -> io::Result<()> {
        if self.is_failed() {
            Err(io::Error::other(
                "journal commit failed; close and reopen the store",
            ))
        } else {
            Ok(())
        }
    }
}

/// Unwinding, including the checkpoint's shard release, fails closed and wakes
/// followers instead of losing the leadership slot. Synchronous callers cannot
/// cancel while waiting in append.
struct Leadership<'a> {
    owner: &'a Committer,
    journal: Option<Journal>,
}

impl Leadership<'_> {
    fn finish(mut self, result: io::Result<()>, completed: Option<u64>) -> io::Result<()> {
        let mut state = self.owner.state.lock();
        if result.is_err() {
            self.owner.failed.store(true, Ordering::Release);
            state.pending.clear();
        } else if let Some(completed) = completed {
            state.completed = completed;
        }
        state.journal = self.journal.take();
        drop(state);
        self.owner.ready.notify_all();
        result
    }
}

impl Drop for Leadership<'_> {
    fn drop(&mut self) {
        if let Some(journal) = self.journal.take() {
            self.owner.failed.store(true, Ordering::Release);
            let mut state = self.owner.state.lock();
            state.pending.clear();
            state.journal = Some(journal);
            drop(state);
            self.owner.ready.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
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
        assert!(committer.checkpoint(&[9], || {}).is_err());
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
    fn checkpoint_and_subsequent_commit_preserve_progress() {
        let directory = Directory::new();
        let committer = directory.committer();
        committer.append(b"old".to_vec()).unwrap();
        committer.checkpoint(b"snapshot", || {}).unwrap();
        committer.append(b"new".to_vec()).unwrap();
        assert_eq!(committer.state.lock().completed, 2);
        drop(committer);
        assert_eq!(directory.replay(), [b"snapshot".to_vec(), b"new".to_vec()]);
    }

    #[test]
    fn checkpoint_orders_queued_append_and_wakes_it_on_io_failure() {
        for fail in [false, true] {
            let directory = Directory::new();
            let committer = Arc::new(directory.committer());
            committer.append(b"old".to_vec()).unwrap();
            let (released_tx, released_rx) = mpsc::channel();
            let (continue_tx, continue_rx) = mpsc::channel();
            let checkpoint_owner = Arc::clone(&committer);
            let checkpoint = thread::spawn(move || {
                checkpoint_owner.checkpoint(b"snapshot", || {
                    released_tx.send(()).unwrap();
                    continue_rx.recv().unwrap();
                })
            });
            released_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            let (ack_tx, ack_rx) = mpsc::channel();
            let append_owner = Arc::clone(&committer);
            let writer = thread::spawn(move || {
                ack_tx.send(append_owner.append(b"new".to_vec())).unwrap();
            });
            wait_until_queued(&committer, 1);
            assert!(
                ack_rx.try_recv().is_err(),
                "append acknowledged before snapshot I/O"
            );
            assert_eq!(committer.state.lock().completed, 1);
            if fail {
                // A real replacement-file open error, with the original WAL intact.
                fs::create_dir(directory.0.join("checkpoint.tmp")).unwrap();
            }
            continue_tx.send(()).unwrap();
            assert_eq!(checkpoint.join().unwrap().is_err(), fail);
            assert_eq!(
                ack_rx
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap()
                    .is_err(),
                fail
            );
            writer.join().unwrap();
            assert_eq!(committer.is_failed(), fail);
            assert_eq!(committer.state.lock().completed, if fail { 1 } else { 2 });
            assert!(committer.state.lock().pending.is_empty());
            drop(committer);
            let expected = if fail {
                vec![b"old".to_vec()]
            } else {
                vec![b"snapshot".to_vec(), b"new".to_vec()]
            };
            assert_eq!(directory.replay(), expected);
        }
    }

    #[test]
    fn overlapping_checkpoints_wait_and_recheck_failure() {
        for fail in [false, true] {
            let directory = Directory::new();
            let committer = Arc::new(directory.committer());
            committer.append(b"old".to_vec()).unwrap();
            let (released_tx, released_rx) = mpsc::channel();
            let (continue_tx, continue_rx) = mpsc::channel();
            let first_owner = Arc::clone(&committer);
            let first = thread::spawn(move || {
                first_owner.checkpoint(b"snapshot-one", || {
                    released_tx.send(()).unwrap();
                    continue_rx.recv().unwrap();
                })
            });
            released_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            let (second_release_tx, second_release_rx) = mpsc::channel();
            let second_owner = Arc::clone(&committer);
            let second = thread::spawn(move || {
                second_owner.checkpoint(b"snapshot-two", || {
                    second_release_tx.send(()).unwrap();
                })
            });
            // Observe an actual condition-variable waiter, not a guessed sleep.
            // The wake is deliberately spurious: the first still owns the journal.
            let until = Instant::now() + Duration::from_secs(10);
            while !committer.ready.notify_one() {
                assert!(Instant::now() < until, "second checkpoint did not wait");
                thread::yield_now();
            }
            assert!(second_release_rx.try_recv().is_err());
            if fail {
                fs::create_dir(directory.0.join("checkpoint.tmp")).unwrap();
            }
            continue_tx.send(()).unwrap();
            assert_eq!(first.join().unwrap().is_err(), fail);
            assert_eq!(second.join().unwrap().is_err(), fail);
            assert_eq!(second_release_rx.try_recv().is_err(), fail);
            assert_eq!(committer.is_failed(), fail);
            assert!(committer.state.lock().journal.is_some());
            drop(committer);
            assert_eq!(
                directory.replay(),
                [if fail {
                    b"old".to_vec()
                } else {
                    b"snapshot-two".to_vec()
                }]
            );
        }
    }

    #[test]
    fn checkpoint_release_unwind_fails_closed_and_wakes_append() {
        let directory = Directory::new();
        let committer = Arc::new(directory.committer());
        committer.append(b"old".to_vec()).unwrap();
        let (released_tx, released_rx) = mpsc::channel();
        let (continue_tx, continue_rx) = mpsc::channel();
        let checkpoint_owner = Arc::clone(&committer);
        let checkpoint = thread::spawn(move || {
            catch_unwind(AssertUnwindSafe(|| {
                checkpoint_owner.checkpoint(b"snapshot", || {
                    released_tx.send(()).unwrap();
                    continue_rx.recv().unwrap();
                    panic!("injected checkpoint shard-release unwind");
                })
            }))
            .is_err()
        });
        released_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let (ack_tx, ack_rx) = mpsc::channel();
        let append_owner = Arc::clone(&committer);
        let writer = thread::spawn(move || {
            ack_tx.send(append_owner.append(b"new".to_vec())).unwrap();
        });
        wait_until_queued(&committer, 1);
        assert!(ack_rx.try_recv().is_err());
        continue_tx.send(()).unwrap();
        assert!(checkpoint.join().unwrap());
        assert!(
            ack_rx
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .is_err()
        );
        writer.join().unwrap();
        assert!(committer.is_failed());
        assert!(committer.state.lock().journal.is_some());
        assert!(committer.state.lock().pending.is_empty());
        assert_eq!(committer.state.lock().completed, 1);
        assert!(committer.append(b"later".to_vec()).is_err());
        assert!(
            committer
                .checkpoint(b"later", || panic!("failed checkpoint released shards"))
                .is_err()
        );
        drop(committer);
        assert_eq!(directory.replay(), [b"old".to_vec()]);
    }

    #[test]
    fn checkpoint_rejects_a_pending_append_without_releasing_caller() {
        let directory = Directory::new();
        let committer = directory.committer();
        // An invalid internal caller lacks all shards if an append is pending.
        committer.state.lock().pending.push(b"pending".to_vec());
        let error = committer
            .checkpoint(b"snapshot", || panic!("invalid admission released shards"))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(!committer.is_failed());
        assert!(committer.state.lock().journal.is_some());
        drop(committer);
        assert!(directory.replay().is_empty());
    }

    #[test]
    fn exhausted_tickets_never_wrap_or_touch_the_wal() {
        let directory = Directory::new();
        let committer = directory.committer();
        committer.state.lock().next_ticket = u64::MAX;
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
        let committer = Arc::new(Committer::new(Journal::open(&path, |_| Ok(())).unwrap()));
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
}
