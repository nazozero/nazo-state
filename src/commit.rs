//! Caller-driven group commit with overlapping syncs on the same WAL.
//! Frames retain one append order. Once a sync returns, admission closes until
//! every already-admitted batch has reported its sync result. Only then can the
//! epoch acknowledge: concurrent syncs share a writeback-error cursor.

use crate::journal::Journal;
use parking_lot::{Condvar, Mutex};
use std::fs::File;
use std::io;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

struct State {
    journal: Option<Journal>,
    sync: Arc<File>,
    pending: Vec<Vec<u8>>,
    next_ticket: u64,
    completed: u64,
    active: usize,
    written_through: u64,
    sealed: bool,
    #[cfg(test)]
    syncs: usize,
}

pub(crate) struct Committer {
    state: Mutex<State>,
    ready: Condvar,
    failed: AtomicBool,
}

impl Committer {
    pub(crate) fn new(journal: Journal) -> io::Result<Self> {
        let sync = Arc::new(journal.sync_handle()?);
        Ok(Self {
            state: Mutex::new(State {
                journal: Some(journal),
                sync,
                pending: Vec::new(),
                next_ticket: 0,
                completed: 0,
                active: 0,
                written_through: 0,
                sealed: false,
                #[cfg(test)]
                syncs: 0,
            }),
            ready: Condvar::new(),
            failed: AtomicBool::new(false),
        })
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
            if !state.sealed
                && !state.pending.is_empty()
                && let Some(journal) = state.journal.take()
            {
                let through = state.next_ticket;
                let batch = std::mem::take(&mut state.pending);
                let sync = Arc::clone(&state.sync);
                // Count the writer before releasing state: another sync may
                // seal this epoch while this admitted batch is still appending.
                state.active += 1;
                drop(state);
                let mut leader = Leadership {
                    owner: self,
                    journal: Some(journal),
                    active: true,
                };
                let result = leader
                    .journal
                    .as_mut()
                    .unwrap()
                    .write_batch(batch.iter().map(Vec::as_slice));
                let result = result.and_then(|()| {
                    leader.release_writer(through);
                    sync.sync_data()
                });
                return leader.finish(result.map(|()| None), Some(ticket));
            }
            self.ready.wait(&mut state);
        }
    }

    /// The caller holds every store shard, so no append may be active or queued.
    pub(crate) fn checkpoint(&self, payload: &[u8]) -> io::Result<()> {
        let mut state = self.state.lock();
        self.healthy()?;
        if state.journal.is_none() || !state.pending.is_empty() || state.active != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "checkpoint requires all store shards to be exclusively held",
            ));
        }
        let journal = state.journal.take().unwrap();
        drop(state);
        let mut leader = Leadership {
            owner: self,
            journal: Some(journal),
            active: false,
        };
        // Replacement changes the inode. Renew the shared sync handle only after
        // file sync, rename and directory sync; a dup error also fails closed.
        let result = leader
            .journal
            .as_mut()
            .unwrap()
            .checkpoint(payload)
            .and_then(|()| leader.journal.as_ref().unwrap().sync_handle())
            .map(Some);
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

/// Owns an admitted batch from its first write through classification of its sync
/// result. A panic in either phase poisons the store and wakes every waiter.
struct Leadership<'a> {
    owner: &'a Committer,
    journal: Option<Journal>,
    active: bool,
}

impl Leadership<'_> {
    fn release_writer(&mut self, through: u64) {
        let mut state = self.owner.state.lock();
        // Journal ownership serializes full frame writes, so this advances in
        // append order, even when their sync calls finish in a different order.
        state.written_through = through;
        state.journal = self.journal.take();
        drop(state);
        self.owner.ready.notify_all();
    }

    fn finish(mut self, result: io::Result<Option<File>>, ticket: Option<u64>) -> io::Result<()> {
        let mut state = self.owner.state.lock();
        if result.is_err() {
            self.owner.failed.store(true, Ordering::Release);
            state.pending.clear();
        }
        if let Some(journal) = self.journal.take() {
            state.journal = Some(journal);
        }
        if self.active {
            state.active -= 1;
            self.active = false;
            // The first classified sync result seals admission. Existing writers
            // remain active and must still finish appending and synchronizing.
            state.sealed = state.active != 0;
            #[cfg(test)]
            if result.is_ok() {
                state.syncs += 1;
            }
            if state.active == 0 && !self.owner.is_failed() {
                // next_ticket can include queued, not-yet-written requests.
                state.completed = state.written_through;
            }
        }
        let result = result.map(|replacement| {
            if let Some(sync) = replacement {
                state.sync = Arc::new(sync);
            }
        });
        self.owner.ready.notify_all();
        result?;
        loop {
            self.owner.healthy()?;
            if ticket.is_none_or(|ticket| state.completed >= ticket) {
                return Ok(());
            }
            self.owner.ready.wait(&mut state);
        }
    }
}

impl Drop for Leadership<'_> {
    fn drop(&mut self) {
        if self.active || self.journal.is_some() {
            self.owner.failed.store(true, Ordering::Release);
            let mut state = self.owner.state.lock();
            state.pending.clear();
            if let Some(journal) = self.journal.take() {
                state.journal = Some(journal);
            }
            if self.active {
                state.active -= 1;
                self.active = false;
                state.sealed = state.active != 0;
            }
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
            Committer::new(Journal::open(&self.0, |_| Ok(())).unwrap()).unwrap()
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
        assert_eq!(committer.state.lock().syncs, 1);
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
        assert!(committer.checkpoint(&[9]).is_err());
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
                    active: false,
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
        committer.checkpoint(b"snapshot").unwrap();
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
        let committer =
            Arc::new(Committer::new(Journal::open(&path, |_| Ok(())).unwrap()).unwrap());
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
    // Append inside commit.rs's existing `mod tests`.
    // These tests separate real frame writes from classification of sync results so
    // that error delivery and sealing boundaries are deterministic. They do not
    // simulate a device or claim physical power-loss coverage.

    fn epoch_test_wait(committer: &Committer, condition: impl Fn(&State) -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if condition(&committer.state.lock()) {
                return;
            }
            assert!(
                Instant::now() < until,
                "epoch did not reach the required state"
            );
            thread::yield_now();
        }
    }

    // Admit a controlled batch; optionally pause it before the first frame write.
    fn epoch_test_admit<'a>(
        committer: &'a Committer,
        payload: Option<&[u8]>,
    ) -> (Leadership<'a>, u64) {
        let mut state = committer.state.lock();
        assert!(!state.sealed);
        assert!(state.pending.is_empty());
        state.next_ticket += 1;
        let ticket = state.next_ticket;
        state.active += 1;
        let journal = state.journal.take().unwrap();
        drop(state);
        let mut leader = Leadership {
            owner: committer,
            journal: Some(journal),
            active: true,
        };
        if let Some(payload) = payload {
            leader
                .journal
                .as_mut()
                .unwrap()
                .write_batch(std::iter::once(payload))
                .unwrap();
            leader.release_writer(ticket);
        }
        (leader, ticket)
    }

    // A failed assertion must not leave scoped test threads asleep forever.
    struct EpochTestCleanup<'a>(&'a Committer);

    impl Drop for EpochTestCleanup<'_> {
        fn drop(&mut self) {
            let state = self.0.state.lock();
            self.0.failed.store(true, Ordering::Release);
            drop(state);
            self.0.ready.notify_all();
        }
    }

    #[test]
    fn successful_sync_waits_for_overlapping_error_or_sync_phase_unwind() {
        for unwind in [false, true] {
            let directory = Directory::new();
            let committer = Arc::new(directory.committer());
            thread::scope(|scope| {
                let _cleanup = EpochTestCleanup(&committer);
                let (first, first_ticket) = epoch_test_admit(&committer, Some(b"first"));
                let (second, second_ticket) = epoch_test_admit(&committer, Some(b"second"));
                committer.state.lock().sync.sync_data().unwrap();
                let (first_send, first_recv) = mpsc::channel();
                scope.spawn(move || {
                    first_send
                        .send(first.finish(Ok(None), Some(first_ticket)))
                        .unwrap();
                });
                epoch_test_wait(&committer, |state| state.sealed && state.active == 1);
                assert!(
                    first_recv.try_recv().is_err(),
                    "success escaped its incomplete epoch"
                );

                let (queued_send, queued_recv) = mpsc::channel();
                let queued_committer = Arc::clone(&committer);
                scope.spawn(move || {
                    queued_send
                        .send(queued_committer.append(b"queued".to_vec()))
                        .unwrap();
                });
                wait_until_queued(&committer, 1);
                if unwind {
                    // Journal was already released. Only active ownership can make
                    // this sync-phase unwind fail closed and wake the first caller.
                    assert!(second.journal.is_none());
                    let panic = catch_unwind(AssertUnwindSafe(move || {
                        let _second = second;
                        panic!("controlled panic after writer release");
                    }));
                    assert!(panic.is_err());
                } else {
                    assert!(
                        second
                            .finish(
                                Err(io::Error::other("delayed sync EIO")),
                                Some(second_ticket)
                            )
                            .is_err()
                    );
                }
                assert!(
                    first_recv
                        .recv_timeout(Duration::from_secs(10))
                        .unwrap()
                        .is_err()
                );
                assert!(
                    queued_recv
                        .recv_timeout(Duration::from_secs(10))
                        .unwrap()
                        .is_err()
                );
                let state = committer.state.lock();
                assert_eq!(state.active, 0);
                assert_eq!(state.completed, 0, "a failed epoch advanced durability");
                assert!(state.pending.is_empty());
                assert!(state.journal.is_some());
                assert!(committer.is_failed());
                drop(state);
                assert!(committer.append(b"after-error".to_vec()).is_err());
            });
            drop(committer);
            assert_eq!(directory.replay(), [b"first".to_vec(), b"second".to_vec()]);
        }
    }

    #[test]
    fn sealed_epoch_does_not_complete_a_queued_unwritten_ticket() {
        let directory = Directory::new();
        let committer = Arc::new(directory.committer());
        thread::scope(|scope| {
            let _cleanup = EpochTestCleanup(&committer);
            let (first, first_ticket) = epoch_test_admit(&committer, Some(b"first"));
            let (second, second_ticket) = epoch_test_admit(&committer, Some(b"second"));
            committer.state.lock().sync.sync_data().unwrap();
            let (first_send, first_recv) = mpsc::channel();
            scope.spawn(move || {
                first_send
                    .send(first.finish(Ok(None), Some(first_ticket)))
                    .unwrap();
            });
            epoch_test_wait(&committer, |state| state.sealed && state.active == 1);
            let (queued_send, queued_recv) = mpsc::channel();
            let queued_committer = Arc::clone(&committer);
            scope.spawn(move || {
                queued_send
                    .send(queued_committer.append(b"third".to_vec()))
                    .unwrap();
            });
            wait_until_queued(&committer, 1);
            // Keep the next epoch from doing I/O until its predecessor's boundary
            // has been observed. This is the same availability gate used above by
            // queued_callers_share_one_real_sync.
            let journal = committer.state.lock().journal.take().unwrap();
            committer.state.lock().sync.sync_data().unwrap();
            second.finish(Ok(None), Some(second_ticket)).unwrap();
            let (completed, written_through, next_ticket, pending) = {
                let state = committer.state.lock();
                (
                    state.completed,
                    state.written_through,
                    state.next_ticket,
                    state.pending.len(),
                )
            };
            let acknowledged_without_write = queued_recv.try_recv().ok();
            committer.state.lock().journal = Some(journal);
            committer.ready.notify_all();
            assert_eq!(
                (completed, written_through, next_ticket, pending),
                (2, 2, 3, 1)
            );
            assert!(
                acknowledged_without_write.is_none(),
                "queued ticket acknowledged without a frame"
            );
            first_recv
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .unwrap();
            queued_recv
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .unwrap();
            assert_eq!(committer.state.lock().completed, 3);
        });
        drop(committer);
        assert_eq!(
            directory.replay(),
            [b"first".to_vec(), b"second".to_vec(), b"third".to_vec()]
        );
    }

    #[test]
    fn sealing_includes_an_admitted_batch_still_in_its_write_phase() {
        let directory = Directory::new();
        let committer = Arc::new(directory.committer());
        thread::scope(|scope| {
            let _cleanup = EpochTestCleanup(&committer);
            let (first, first_ticket) = epoch_test_admit(&committer, Some(b"first"));
            // The second batch is active and owns Journal but has not yet written.
            let (mut second, second_ticket) = epoch_test_admit(&committer, None);
            committer.state.lock().sync.sync_data().unwrap();
            let (first_send, first_recv) = mpsc::channel();
            scope.spawn(move || {
                first_send
                    .send(first.finish(Ok(None), Some(first_ticket)))
                    .unwrap();
            });
            epoch_test_wait(&committer, |state| state.sealed && state.active == 1);
            {
                let state = committer.state.lock();
                assert!(state.journal.is_none());
                assert_eq!(state.written_through, 1);
                assert_eq!(state.completed, 0);
            }
            assert!(first_recv.try_recv().is_err());
            second
                .journal
                .as_mut()
                .unwrap()
                .write_batch(std::iter::once(&b"second"[..]))
                .unwrap();
            // Already admitted work must progress despite sealed admission.
            second.release_writer(second_ticket);
            committer.state.lock().sync.sync_data().unwrap();
            second.finish(Ok(None), Some(second_ticket)).unwrap();
            first_recv
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .unwrap();
            let state = committer.state.lock();
            assert_eq!(state.active, 0);
            assert!(!state.sealed);
            assert_eq!((state.written_through, state.completed), (2, 2));
            assert!(state.journal.is_some());
        });
        drop(committer);
        assert_eq!(directory.replay(), [b"first".to_vec(), b"second".to_vec()]);
    }
}
