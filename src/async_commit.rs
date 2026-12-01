//! Bounded FIFO admission and one background WAL owner.
//!
//! A producer enqueues while its store shards are still locked. Publication and
//! unlock follow successful admission. Consequently, any operation observing a
//! predecessor enqueues later. One writer preserves that dependency order and
//! reports separate written and durable contiguous prefixes.

use crate::journal::Journal;
use parking_lot::{Condvar, Mutex};
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

const FRAME_HEADER_BYTES: usize = 20;

/// Limits for admitted asynchronous WAL work, including the batch in I/O.
///
/// Byte accounting charges each encoded buffer's allocation capacity plus its
/// 20-byte frame header. The record limit also bounds queue metadata. Encoding
/// buffers not yet admitted, native store values and allocator overhead are not
/// part of this budget. Full admission returns `WouldBlock` without publication;
/// an individually oversized frame returns `InvalidInput`.
#[derive(Clone, Copy, Debug)]
pub struct AsyncOptions {
    pub max_pending_bytes: usize,
    pub max_pending_records: usize,
}

impl Default for AsyncOptions {
    fn default() -> Self {
        Self {
            max_pending_bytes: 16 * 1024 * 1024,
            max_pending_records: 4096,
        }
    }
}

/// A coherent snapshot of this open handle's WAL progress.
///
/// Prefixes count admitted transactions, not bytes. `written` means complete
/// frames reached the operating system; only `durable` has passed `sync_data`.
/// Neither prefix is an independently transferable or restart-stable ticket.
/// On terminal failure pending buffers are discarded and their byte/record
/// charges return to zero, but the unconfirmed `accepted - durable` gap remains.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AsyncStatus {
    pub accepted: u64,
    pub written: u64,
    pub durable: u64,
    pub pending_bytes: usize,
    pub pending_records: usize,
    pub failed: bool,
    pub closing: bool,
}

struct Failure {
    kind: io::ErrorKind,
    message: String,
}

impl Failure {
    fn error(&self) -> io::Error {
        io::Error::new(self.kind, self.message.clone())
    }
}

struct State {
    pending: Vec<Vec<u8>>,
    accepted: u64,
    written: u64,
    durable: u64,
    pending_bytes: usize,
    pending_records: usize,
    closing: bool,
    failure: Option<Failure>,
}

struct Shared {
    state: Mutex<State>,
    work: Condvar,
    progress: Condvar,
    failed: AtomicBool,
}

impl Shared {
    fn fail(&self, error: io::Error) {
        let mut state = self.state.lock();
        state.failure = Some(Failure {
            kind: error.kind(),
            message: error.to_string(),
        });
        state.pending.clear();
        state.pending_bytes = 0;
        state.pending_records = 0;
        self.failed.store(true, Ordering::Release);
        drop(state);
        self.progress.notify_all();
    }
}

pub(crate) struct AsyncCommitter {
    shared: Arc<Shared>,
    options: AsyncOptions,
    worker: Option<JoinHandle<()>>,
}

impl AsyncCommitter {
    pub(crate) fn new(journal: Journal, options: AsyncOptions) -> io::Result<Self> {
        Self::start(
            journal,
            options,
            #[cfg(test)]
            WorkerHooks::default(),
        )
    }

    #[cfg(test)]
    pub(crate) fn test_paused(journal: Journal, options: AsyncOptions) -> (Self, Arc<TestGate>) {
        let gate = Arc::new(TestGate::default());
        let committer = Self::start(
            journal,
            options,
            WorkerHooks {
                before_batch: Some(Arc::clone(&gate)),
                ..WorkerHooks::default()
            },
        )
        .unwrap();
        (committer, gate)
    }

    fn start(
        journal: Journal,
        options: AsyncOptions,
        #[cfg(test)] hooks: WorkerHooks,
    ) -> io::Result<Self> {
        if options.max_pending_bytes < FRAME_HEADER_BYTES || options.max_pending_records == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "asynchronous WAL limits must admit at least one frame",
            ));
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                pending: Vec::new(),
                accepted: 0,
                written: 0,
                durable: 0,
                pending_bytes: 0,
                pending_records: 0,
                closing: false,
                failure: None,
            }),
            work: Condvar::new(),
            progress: Condvar::new(),
            failed: AtomicBool::new(false),
        });
        let owner = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("nazo-state-wal".into())
            .spawn(move || {
                let mut journal = journal;
                let result = catch_unwind(AssertUnwindSafe(|| {
                    run_worker(
                        &owner,
                        &mut journal,
                        #[cfg(test)]
                        hooks,
                    )
                }));
                let failure = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(error),
                    Err(_) => Some(io::Error::other("asynchronous WAL worker panicked")),
                };
                if let Some(error) = failure {
                    owner.fail(error);
                    // Preserve the directory's exclusive owner until this
                    // handle is dropped, including after a worker failure.
                    let mut state = owner.state.lock();
                    while !state.closing {
                        owner.work.wait(&mut state);
                    }
                }
            })?;
        Ok(Self {
            shared,
            options,
            worker: Some(worker),
        })
    }

    pub(crate) fn is_failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }

    /// Admission never waits for I/O or capacity. A successful ticket is owned by
    /// this queue even if the worker fails immediately after admission.
    pub(crate) fn try_append(&self, payload: Vec<u8>) -> io::Result<u64> {
        let charge = payload
            .capacity()
            .checked_add(FRAME_HEADER_BYTES)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "WAL frame size overflow")
            })?;
        if charge > self.options.max_pending_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "WAL frame exceeds the asynchronous byte budget",
            ));
        }
        let mut state = self.shared.state.lock();
        check_admission(&state)?;
        if state.pending_records == self.options.max_pending_records
            || charge > self.options.max_pending_bytes - state.pending_bytes
        {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "asynchronous WAL admission budget is full",
            ));
        }
        let ticket = state.accepted.checked_add(1).ok_or_else(|| {
            io::Error::other("commit ticket space exhausted; close and reopen the store")
        })?;
        state.pending.try_reserve(1).map_err(|_| {
            io::Error::new(
                io::ErrorKind::OutOfMemory,
                "cannot allocate WAL queue entry",
            )
        })?;
        state.pending.push(payload);
        state.pending_bytes += charge;
        state.pending_records += 1;
        state.accepted = ticket;
        drop(state);
        self.shared.work.notify_one();
        Ok(ticket)
    }

    /// Capture the current accepted prefix; future requests do not extend it.
    pub(crate) fn fence(&self) -> io::Result<u64> {
        let state = self.shared.state.lock();
        check_admission(&state)?;
        Ok(state.accepted)
    }

    pub(crate) fn wait_written(&self, ticket: u64) -> io::Result<()> {
        self.wait(ticket, false)
    }

    pub(crate) fn wait_durable(&self, ticket: u64) -> io::Result<()> {
        self.wait(ticket, true)
    }

    fn wait(&self, ticket: u64, durable: bool) -> io::Result<()> {
        let mut state = self.shared.state.lock();
        if ticket > state.accepted {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ticket was not admitted by this WAL handle",
            ));
        }
        loop {
            let completed = if durable {
                state.durable
            } else {
                state.written
            };
            // A later error cannot revoke an already established guarantee.
            if completed >= ticket {
                return Ok(());
            }
            if let Some(failure) = &state.failure {
                return Err(failure.error());
            }
            self.shared.progress.wait(&mut state);
        }
    }

    pub(crate) fn status(&self) -> AsyncStatus {
        let state = self.shared.state.lock();
        AsyncStatus {
            accepted: state.accepted,
            written: state.written,
            durable: state.durable,
            pending_bytes: state.pending_bytes,
            pending_records: state.pending_records,
            failed: state.failure.is_some(),
            closing: state.closing,
        }
    }

    /// Explicitly report durability of the accepted prefix at this call's start.
    /// This does not close admission and does not wait for later requests.
    pub(crate) fn finish(&self) -> io::Result<()> {
        self.wait_durable(self.fence()?)
    }
}

impl Drop for AsyncCommitter {
    fn drop(&mut self) {
        self.shared.state.lock().closing = true;
        self.shared.work.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn check_admission(state: &State) -> io::Result<()> {
    if let Some(failure) = &state.failure {
        Err(failure.error())
    } else if state.closing {
        Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "asynchronous WAL admission is closed",
        ))
    } else {
        Ok(())
    }
}

fn run_worker(
    shared: &Shared,
    journal: &mut Journal,
    #[cfg(test)] hooks: WorkerHooks,
) -> io::Result<()> {
    #[cfg(test)]
    let mut completed_batches = 0;
    loop {
        #[cfg(test)]
        {
            if let Some(gate) = &hooks.before_batch {
                gate.arrive();
            }
            assert!(!hooks.panic_before_batch, "injected WAL worker panic");
            if hooks.fail_after_batches == Some(completed_batches) {
                journal.fail_writes();
            }
        }
        let mut state = shared.state.lock();
        while state.pending.is_empty() {
            if state.closing {
                return Ok(());
            }
            shared.work.wait(&mut state);
        }
        let end = state.accepted;
        let batch = std::mem::take(&mut state.pending);
        drop(state);
        let charge: usize = batch
            .iter()
            .map(|payload| payload.capacity() + FRAME_HEADER_BYTES)
            .sum();
        journal.write_batch(batch.iter().map(Vec::as_slice))?;
        shared.state.lock().written = end;
        shared.progress.notify_all();
        #[cfg(test)]
        if let Some(gate) = &hooks.before_sync {
            gate.arrive();
        }
        #[cfg(test)]
        assert!(!hooks.panic_before_sync, "injected panic after WAL write");
        journal.sync()?;
        let records = batch.len();
        // Release allocations before returning their admission capacity.
        drop(batch);
        let mut state = shared.state.lock();
        state.durable = end;
        state.pending_bytes -= charge;
        state.pending_records -= records;
        drop(state);
        shared.progress.notify_all();
        #[cfg(test)]
        {
            completed_batches += 1;
            if let Some(gate) = &hooks.after_sync {
                gate.arrive();
            }
        }
    }
}

#[cfg(test)]
#[derive(Default)]
struct WorkerHooks {
    before_batch: Option<Arc<TestGate>>,
    before_sync: Option<Arc<TestGate>>,
    after_sync: Option<Arc<TestGate>>,
    panic_before_batch: bool,
    panic_before_sync: bool,
    fail_after_batches: Option<usize>,
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct TestGate {
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}

#[cfg(test)]
impl TestGate {
    fn arrive(&self) {
        let mut state = self.state.lock();
        state.0 = true;
        self.changed.notify_all();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !state.1 {
            assert!(
                !self.changed.wait_until(&mut state, until).timed_out(),
                "test did not release the WAL worker gate"
            );
        }
    }

    pub(crate) fn reached(&self) {
        let mut state = self.state.lock();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !state.0 {
            assert!(!self.changed.wait_until(&mut state, until).timed_out());
        }
    }

    pub(crate) fn release(&self) {
        self.state.lock().1 = true;
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;
    use std::sync::mpsc;
    use std::time::Duration;

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    struct Directory(PathBuf);

    impl Directory {
        fn new() -> Self {
            let root = std::env::var_os("NAZO_TEST_DIRECTORY")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            Self(root.join(format!(
                "nazo-async-{}-{}",
                std::process::id(),
                NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
            )))
        }

        fn journal(&self) -> Journal {
            Journal::open(&self.0, |_| Ok(())).unwrap()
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

    #[test]
    fn queued_and_inflight_buffers_share_one_hard_admission_budget() {
        let directory = Directory::new();
        let before_batch = Arc::new(TestGate::default());
        let before_sync = Arc::new(TestGate::default());
        let committer = Arc::new(
            AsyncCommitter::start(
                directory.journal(),
                AsyncOptions {
                    max_pending_bytes: 42,
                    max_pending_records: 2,
                },
                WorkerHooks {
                    before_batch: Some(Arc::clone(&before_batch)),
                    before_sync: Some(Arc::clone(&before_sync)),
                    ..WorkerHooks::default()
                },
            )
            .unwrap(),
        );
        assert_eq!(committer.try_append(vec![1]).unwrap(), 1);
        assert_eq!(committer.try_append(vec![2]).unwrap(), 2);
        assert_eq!(
            committer.try_append(vec![3]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(committer.status().pending_bytes, 42);
        before_batch.release();
        before_sync.reached();
        assert_eq!(committer.status().written, 2);
        assert_eq!(committer.status().durable, 0);
        assert_eq!(committer.status().pending_records, 2);
        assert_eq!(
            committer.try_append(vec![3]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        committer.wait_written(2).unwrap();
        let (sender, receiver) = mpsc::channel();
        let waiting = Arc::clone(&committer);
        let waiter = thread::spawn(move || sender.send(waiting.wait_durable(2)).unwrap());
        assert!(receiver.recv_timeout(Duration::from_millis(20)).is_err());
        before_sync.release();
        receiver
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap();
        waiter.join().unwrap();
        assert_eq!(committer.try_append(vec![3]).unwrap(), 3);
        committer.finish().unwrap();
        assert_eq!(committer.status().pending_bytes, 0);
        drop(committer);
        assert_eq!(directory.replay(), [vec![1], vec![2], vec![3]]);
    }

    #[test]
    fn fifo_prefixes_survive_drop_drain_without_explicit_waits() {
        let directory = Directory::new();
        let committer = AsyncCommitter::new(directory.journal(), AsyncOptions::default()).unwrap();
        for i in 0..128u64 {
            assert_eq!(
                committer.try_append(i.to_le_bytes().to_vec()).unwrap(),
                i + 1
            );
        }
        assert_eq!(committer.fence().unwrap(), 128);
        drop(committer);
        assert_eq!(
            directory.replay(),
            (0..128u64)
                .map(|i| i.to_le_bytes().to_vec())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn actual_write_failure_releases_every_waiter_and_closes_admission() {
        let directory = Directory::new();
        let mut journal = directory.journal();
        journal.fail_writes();
        let gate = Arc::new(TestGate::default());
        let committer = Arc::new(
            AsyncCommitter::start(
                journal,
                AsyncOptions::default(),
                WorkerHooks {
                    before_batch: Some(Arc::clone(&gate)),
                    ..WorkerHooks::default()
                },
            )
            .unwrap(),
        );
        let (sender, receiver) = mpsc::channel();
        let mut waiters = Vec::new();
        for i in 0..8 {
            let ticket = committer.try_append(vec![i]).unwrap();
            let waiting = Arc::clone(&committer);
            let sender = sender.clone();
            waiters.push(thread::spawn(move || {
                sender.send(waiting.wait_durable(ticket)).unwrap();
            }));
        }
        gate.release();
        for _ in 0..8 {
            assert!(
                receiver
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap()
                    .is_err()
            );
        }
        for waiter in waiters {
            waiter.join().unwrap();
        }
        assert!(committer.is_failed());
        assert!(committer.try_append(vec![9]).is_err());
        assert!(committer.finish().is_err());
        assert_eq!(committer.status().pending_records, 0);
        assert_eq!(committer.status().accepted, 8);
        assert_eq!(committer.status().durable, 0);
        assert_eq!(
            Journal::open(&directory.0, |_| Ok(()))
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::WouldBlock,
            "a failed live handle must retain exclusive directory ownership"
        );
        drop(committer);
        assert!(directory.replay().is_empty());
    }

    #[test]
    fn later_failure_never_revokes_an_already_durable_receipt() {
        let directory = Directory::new();
        let committer = AsyncCommitter::start(
            directory.journal(),
            AsyncOptions::default(),
            WorkerHooks {
                fail_after_batches: Some(1),
                ..WorkerHooks::default()
            },
        )
        .unwrap();
        let first = committer.try_append(vec![1]).unwrap();
        committer.wait_durable(first).unwrap();
        let second = committer.try_append(vec![2]).unwrap();
        assert!(committer.wait_written(second).is_err());
        assert!(committer.wait_durable(second).is_err());
        committer.wait_written(first).unwrap();
        committer.wait_durable(first).unwrap();
        drop(committer);
        assert_eq!(directory.replay(), [vec![1]]);
    }

    #[test]
    fn fixed_fence_does_not_wait_for_later_accepted_work() {
        let directory = Directory::new();
        let after_sync = Arc::new(TestGate::default());
        let committer = AsyncCommitter::start(
            directory.journal(),
            AsyncOptions::default(),
            WorkerHooks {
                after_sync: Some(Arc::clone(&after_sync)),
                ..WorkerHooks::default()
            },
        )
        .unwrap();
        let first = committer.try_append(vec![1]).unwrap();
        let fence = committer.fence().unwrap();
        assert_eq!(first, fence);
        after_sync.reached();
        let second = committer.try_append(vec![2]).unwrap();
        assert_eq!(second, 2);
        assert_eq!(committer.status().accepted, 2);
        assert_eq!(committer.status().durable, 1);
        committer.wait_written(fence).unwrap();
        committer.wait_durable(fence).unwrap();
        assert_eq!(committer.status().durable, 1);
        after_sync.release();
        committer.wait_durable(second).unwrap();
        drop(committer);
        assert_eq!(directory.replay(), [vec![1], vec![2]]);
    }

    #[test]
    fn worker_panic_fails_closed_and_wakes_waiters() {
        let directory = Directory::new();
        let gate = Arc::new(TestGate::default());
        let committer = AsyncCommitter::start(
            directory.journal(),
            AsyncOptions::default(),
            WorkerHooks {
                before_batch: Some(Arc::clone(&gate)),
                panic_before_batch: true,
                ..WorkerHooks::default()
            },
        )
        .unwrap();
        let ticket = committer.try_append(vec![1]).unwrap();
        gate.release();
        assert!(committer.wait_durable(ticket).is_err());
        assert!(committer.is_failed());
        assert!(committer.try_append(vec![2]).is_err());
        drop(committer);
        assert!(directory.replay().is_empty());
    }

    #[test]
    fn failure_after_write_preserves_written_but_never_claims_durable() {
        let directory = Directory::new();
        let before_sync = Arc::new(TestGate::default());
        let committer = Arc::new(
            AsyncCommitter::start(
                directory.journal(),
                AsyncOptions::default(),
                WorkerHooks {
                    before_sync: Some(Arc::clone(&before_sync)),
                    panic_before_sync: true,
                    ..WorkerHooks::default()
                },
            )
            .unwrap(),
        );
        let ticket = committer.try_append(vec![1]).unwrap();
        before_sync.reached();
        committer.wait_written(ticket).unwrap();
        assert_eq!(committer.status().written, 1);
        assert_eq!(committer.status().durable, 0);
        let (sender, receiver) = mpsc::channel();
        let waiting = Arc::clone(&committer);
        let waiter = thread::spawn(move || sender.send(waiting.wait_durable(ticket)).unwrap());
        before_sync.release();
        assert!(
            receiver
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .is_err()
        );
        waiter.join().unwrap();
        assert!(committer.is_failed());
        committer.wait_written(ticket).unwrap();
        assert!(committer.wait_durable(ticket).is_err());
        assert!(committer.try_append(vec![2]).is_err());
        assert_eq!(committer.status().written, 1);
        assert_eq!(committer.status().durable, 0);
        drop(committer);
        // These bytes really reached the file, although no sync was attempted.
        // Reopen itself syncs them; this is not a power-loss recovery claim.
        assert_eq!(directory.replay(), [vec![1]]);
    }

    #[test]
    fn oversized_allocations_invalid_limits_and_future_tickets_are_rejected() {
        let directory = Directory::new();
        assert!(
            AsyncCommitter::new(
                directory.journal(),
                AsyncOptions {
                    max_pending_bytes: 19,
                    max_pending_records: 1,
                }
            )
            .is_err()
        );
        let committer = AsyncCommitter::new(
            directory.journal(),
            AsyncOptions {
                max_pending_bytes: 64,
                max_pending_records: 1,
            },
        )
        .unwrap();
        let mut oversized = Vec::with_capacity(128);
        oversized.push(1);
        assert_eq!(
            committer.try_append(oversized).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(committer.fence().unwrap(), 0);
        committer.wait_durable(0).unwrap();
        assert_eq!(
            committer.wait_durable(1).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(!committer.is_failed());
    }

    #[test]
    fn exhausted_tickets_do_not_enqueue_or_wrap() {
        let directory = Directory::new();
        let committer = AsyncCommitter::new(directory.journal(), AsyncOptions::default()).unwrap();
        committer.shared.state.lock().accepted = u64::MAX;
        assert!(committer.try_append(vec![1]).is_err());
        assert_eq!(committer.status().pending_records, 0);
        assert!(!committer.is_failed());
        drop(committer);
        assert!(directory.replay().is_empty());
    }
}
