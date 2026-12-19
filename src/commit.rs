//! Caller-driven group commit. One caller writes the current queue; other callers
//! can enqueue during I/O. Each caller waits for its own selected write contract.

use crate::journal::Journal;
use parking_lot::{Condvar, Mutex};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
pub(crate) mod lanes;
use lanes::Ingress;

// A TCP turn borrows one specific ordinary journal. Only its final ticket
// gates this connection. Re-entrant access to a different store stays strict.
thread_local! {
    static ACTIVE: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};
    static CUT: std::cell::Cell<Cut> = const {std::cell::Cell::new(Cut::EMPTY)};
}
#[derive(Clone, Copy)]
pub(crate) struct Cut {
    pub ticket: u64,
    pub barrier: bool,
    pub checkpoint: bool,
    wait_for_write: bool,
    pub interleaved: bool,
}
impl Cut {
    const EMPTY: Self = Self {
        ticket: 0,
        barrier: false,
        checkpoint: false,
        wait_for_write: false,
        interleaved: false,
    };
}
pub(crate) fn outstanding() -> bool {
    let c = CUT.get();
    c.ticket != 0 || c.barrier || c.checkpoint
}
impl<const SYNC: bool> Committer<SYNC> {
    pub(crate) fn identity(&self) -> usize {
        std::ptr::from_ref(self).addr()
    }
    pub(crate) fn capturing(&self) -> bool {
        ACTIVE.get() == self.identity()
    }
    fn defer(&self, n: u64, payload: Payload) -> io::Result<()> {
        let charge = payload
            .segment()
            .0
            .iter()
            .map(|f| f.capacity() + 64)
            .sum::<usize>();
        let (ticket, bytes) = self.publish(n, payload, charge)?;
        // Soft pressure is sticky for this turn, even if the writer takes
        // the batch before the next frame. The reactor parks this connection
        // on its written ticket after releasing the shard guards. Large
        // frames therefore cannot run ahead of their own WAL write.
        // For tiny frames the per-record merge and CRC work dominates
        // disk bytes. Limit the number of frames ahead of the next reply
        // without fragmenting bulk writes.
        const EARLY_BYTES: usize = 1024 * 1024;
        let budget = if charge < 512 {
            160 * 1024
        } else {
            EARLY_BYTES
        };
        let cut = CUT.get();
        CUT.set(Cut {
            ticket,
            wait_for_write: !SYNC && (cut.wait_for_write || bytes >= budget),
            // A peer can have reserved frames without finishing its turn yet.
            // Use this only as a hint for gathering, never to certify a prefix.
            interleaved: SYNC
                && (cut.interleaved
                    || ticket - n
                        != cut
                            .ticket
                            .max(self.ingress.completed.load(Ordering::Relaxed))),
            ..cut
        });
        Ok(())
    }
    // After all shard guards drop. A dedicated reactor may sync just its
    // own sole frame. Buffered Write can gather a bounded, ready prefix.
    pub(crate) fn finish_local(&self) -> io::Result<()> {
        let cut = CUT.get();
        if cut.barrier || cut.ticket == 0 || !self.capturing() {
            return Ok(());
        }
        let Some(mut state) = self.state.try_lock() else {
            return Ok(());
        };
        self.healthy()?;
        // Another worker may already have included our cut in its prefix.
        if state.completed >= cut.ticket {
            CUT.set(Cut::EMPTY);
            return Ok(());
        }
        state.gather(self.issued());
        if state.next_ticket < cut.ticket {
            return Ok(());
        }
        let through = state.next_ticket;
        if state.queued_bytes > 16384
            || state.pending.is_empty()
            || state.pending.len() > 64
            || (SYNC
                && (through != cut.ticket
                    || state.completed != cut.ticket - 1
                    || state.pending.len() != 1))
        {
            return Ok(());
        }
        let Some(journal) = state.journal.take() else {
            return Ok(());
        };
        self.release_bytes(&mut state);
        if state.pending.len() == 1 {
            let frame = state.pending.pop().unwrap();
            drop(state);
            self.write(journal, through, |journal| match &frame {
                Payload::Single(bytes) if bytes.len() <= crate::journal::SMALL_PAYLOAD => {
                    journal.append_buffered_frame::<SYNC>(bytes)
                }
                _ => journal.append_segments::<SYNC>(std::iter::once(frame.segment())),
            })?;
        } else {
            // Keep the admission buffer for the next pipeline. Never
            // allocate a replacement or destroy frames under the mutex.
            let batch: smallvec::SmallVec<[Payload; 64]> = state.pending.drain(..).collect();
            drop(state);
            self.write(journal, through, |journal| {
                journal.append_gathered::<SYNC>(batch.iter().flat_map(|p| p.segment().0))
            })?;
        }
        CUT.set(Cut::EMPTY);
        Ok(())
    }

    pub(crate) fn control(&self, checkpoint: bool) {
        let c = CUT.get();
        CUT.set(Cut {
            ticket: self.issued(),
            barrier: true,
            checkpoint: c.checkpoint || checkpoint,
            wait_for_write: true,
            interleaved: false,
        });
    }
}
pub(crate) fn capture<R>(id: usize, run: impl FnOnce() -> R) -> (R, Cut) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.set(0);
            CUT.set(Cut::EMPTY);
        }
    }
    assert_eq!(ACTIVE.get(), 0);
    let _reset = Reset;
    lanes::collect();
    ACTIVE.set(id);
    let result = run();
    (result, CUT.get())
}

// A queued reply transfers responsibility for the admitted prefix to the
// WAL owner. Explicit barriers always retain their completion callback.
pub(crate) fn can_reply_early() -> bool {
    let cut = CUT.get();
    cut.ticket != 0 && !cut.barrier && !cut.wait_for_write
}

pub(crate) fn take_queued() -> Option<Cut> {
    can_reply_early().then(|| CUT.replace(Cut::EMPTY))
}

pub(crate) fn control_pending() -> bool {
    CUT.get().barrier
}

enum Payload {
    Single(Vec<u8>),
    Return(usize, Vec<u8>),
    Ordered(Vec<Vec<u8>>),
    #[cfg(target_os = "linux")]
    Shared(std::sync::Arc<[Vec<u8>]>),
}
impl Payload {
    fn segment(&self) -> (&[Vec<u8>], bool) {
        match self {
            Self::Single(frame) | Self::Return(_, frame) => (std::slice::from_ref(frame), false),
            Self::Ordered(frames) => (frames, true),
            #[cfg(target_os = "linux")]
            Self::Shared(frames) => (frames, false),
        }
    }
}

struct State {
    journal: Option<Journal>,
    pending: Vec<Payload>,
    lanes: Vec<lanes::Mailbox>,
    next_ticket: u64,
    // For Sync the writer only advances completed after sync_data.
    // For Write completed tracks OS writes and durable tracks explicit cuts.
    completed: u64,
    durable: u64,
    queued_bytes: usize,
}

pub(crate) struct Committer<const SYNC: bool = true> {
    state: Mutex<State>,
    ingress: Ingress,
    ready: Condvar,
    // Serializes explicit fences, periodic sync and descriptor replacement.
    // Never acquired for admission or ordinary appends.
    sync_gate: Mutex<()>,
    failed: AtomicBool,
    #[cfg(target_os = "linux")]
    group_slots: std::sync::atomic::AtomicUsize,
}

#[cfg(target_os = "linux")]
pub(crate) struct GroupSlot<'a>(&'a std::sync::atomic::AtomicUsize);

#[cfg(target_os = "linux")]
impl Drop for GroupSlot<'_> {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

impl<const SYNC: bool> Committer<SYNC> {
    pub(crate) fn new(journal: Journal) -> Self {
        Self {
            ingress: Ingress::default(),
            state: Mutex::new(State {
                lanes: Vec::new(),
                journal: Some(journal),
                pending: Vec::new(),
                next_ticket: 0,
                completed: 0,
                durable: 0,
                queued_bytes: 0,
            }),
            ready: Condvar::new(),
            sync_gate: Mutex::new(()),
            failed: AtomicBool::new(false),
            #[cfg(target_os = "linux")]
            group_slots: std::sync::atomic::AtomicUsize::new(crate::MAX_WRITE_KEYS),
        }
    }

    // Count participating ordinary-WAL callers across all shards, including
    // callers doing I/O. Others use their existing native lock and commit.
    #[cfg(target_os = "linux")]
    pub(crate) fn try_group_slot(&self) -> Option<GroupSlot<'_>> {
        self.group_slots
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
            .ok()?;
        Some(GroupSlot(&self.group_slots))
    }

    pub(crate) fn fence(&self) {
        let _state = self.state.lock();
        self.failed.store(true, Ordering::Release);
        self.ready.notify_all();
    }
    pub(crate) fn is_failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    #[cfg(all(test, target_os = "linux", not(feature = "search")))]
    pub(crate) fn test_sync_count(&self) -> usize {
        self.state
            .lock()
            .journal
            .as_ref()
            .expect("no writer is active at this observation")
            .sync_count()
    }

    #[cfg(all(test, target_os = "linux", not(feature = "search")))]
    pub(crate) fn test_fail_writes(&self) {
        self.state
            .lock()
            .journal
            .as_mut()
            .expect("no writer is active while installing the I/O fault")
            .fail_writes();
    }

    pub(crate) fn append(&self, payload: Vec<u8>) -> io::Result<()> {
        if self.capturing() {
            return self.defer(1, Payload::Single(payload));
        }
        let mut state = self.state.lock();
        self.healthy()?;
        let ticket = self.claim_locked(&mut state, 1)?;
        // A fresh caller may acquire the mutex before a waiting follower.
        // Taking the journal directly is correct only when no older ticket
        // is queued. Large payloads take the ordinary group path.
        if !SYNC
            && payload.len() <= crate::journal::SMALL_PAYLOAD
            && state.pending.is_empty()
            && let Some(journal) = state.journal.take()
        {
            state.next_ticket = ticket;
            drop(state);
            return self.write(journal, ticket, |journal| {
                journal.append_batch_with_sync::<SYNC>(std::iter::once(payload))
            });
        }
        state.pending.push(Payload::Single(payload));
        state.next_ticket = ticket;

        self.await_write(state, ticket)
    }

    pub(crate) fn append_ordered(&self, frames: Vec<Vec<u8>>) -> io::Result<()> {
        if self.capturing() && !frames.is_empty() {
            return self.defer(frames.len() as u64, Payload::Ordered(frames));
        }
        self.enqueue(
            frames.len() as u64,
            std::iter::once(Payload::Ordered(frames)),
        )
    }

    #[cfg(any(target_os = "linux", feature = "fixed-clock"))]
    pub(crate) fn append_frames(&self, frames: Vec<Vec<u8>>) -> io::Result<()> {
        self.enqueue(1, frames.into_iter().map(Payload::Single))
    }

    // Publish borrowed puts from the exact frames the I/O leader commits.
    // The group shares ownership even when a different shard leads the I/O.
    #[cfg(target_os = "linux")]
    pub(crate) fn append_shared(&self, frames: std::sync::Arc<[Vec<u8>]>) -> io::Result<()> {
        self.enqueue(1, std::iter::once(Payload::Shared(frames)))
    }

    fn enqueue(&self, frames: u64, payloads: impl IntoIterator<Item = Payload>) -> io::Result<()> {
        let mut state = self.state.lock();
        let ticket = self.reserve(&mut state, frames, payloads)?;
        self.await_write(state, ticket)
    }

    fn reserve(
        &self,
        state: &mut parking_lot::MutexGuard<'_, State>,
        frames: u64,
        payloads: impl IntoIterator<Item = Payload>,
    ) -> io::Result<u64> {
        self.healthy()?;
        let ticket = self.claim_locked(state, frames)?;
        state.pending.extend(payloads);
        state.next_ticket = ticket;
        Ok(ticket)
    }

    /// Limit outstanding early frames, including frames already in I/O.
    /// Under pressure a caller can drain previously published work while it
    /// still owns its shards. No I/O leader ever needs those guards.
    pub(crate) fn queue_visible(&self, frames: Vec<Vec<u8>>) -> io::Result<u64> {
        // Tickets on a publish-first handle also bound the in-flight allocations.
        // Give small buffers room to overlap while retaining the limit of one
        // MAX_WRITE_KEYS group of arbitrarily large frames.
        const FULL: u64 = 4;
        const BUDGET: u64 = FULL * crate::MAX_WRITE_KEYS as u64;
        let charge = frames
            .iter()
            .map(|frame| {
                frame
                    .capacity()
                    .div_ceil(crate::journal::SMALL_PAYLOAD)
                    .clamp(1, FULL as usize) as u64
            })
            .sum::<u64>();
        debug_assert!(frames.len() <= crate::MAX_WRITE_KEYS);
        let mut state = self.state.lock();
        while charge > 0 && self.issued() - state.completed > BUDGET - charge {
            let through = self.issued();
            self.await_write(state, through)?;
            state = self.state.lock();
        }
        if charge == 0 {
            self.healthy()?;
            return Ok(self.issued());
        }
        self.reserve(
            &mut state,
            charge,
            std::iter::once(Payload::Ordered(frames)),
        )
    }

    pub(crate) fn complete_visible(&self, ticket: u64) -> io::Result<()> {
        self.await_write(self.state.lock(), ticket)
    }

    pub(crate) fn drain_visible(&self) -> io::Result<()> {
        let state = self.state.lock();
        let ticket = self.issued();
        self.await_write(state, ticket)
    }

    fn await_write<'a>(
        &'a self,
        mut state: parking_lot::MutexGuard<'a, State>,
        ticket: u64,
    ) -> io::Result<()> {
        loop {
            self.healthy()?;
            if state.completed >= ticket {
                return Ok(());
            }
            if state.journal.is_some() {
                state.gather(self.issued());
                if state.pending.is_empty() {
                    self.wait_gap(&mut state)?;
                    continue;
                }
                let journal = state.journal.take().unwrap();
                // Tickets are assigned in queue order without gaps. Taking the
                // entire queue commits exactly through its last issued ticket.
                let completed = state.next_ticket;
                let batch = std::mem::take(&mut state.pending);
                let gather = self.release_bytes(&mut state);
                drop(state);
                let mut leader = Leadership {
                    owner: self,
                    journal: Some(journal),
                };
                let result = (|| {
                    let journal = leader.journal.as_mut().unwrap();
                    if gather
                        && let [Payload::Single(bytes)] = &batch[..]
                        && bytes.len() <= crate::journal::SMALL_PAYLOAD
                    {
                        return journal.append_buffered_frame::<SYNC>(bytes);
                    }
                    if gather && batch.len() > 1 {
                        return journal
                            .append_gathered::<SYNC>(batch.iter().flat_map(|p| p.segment().0));
                    }
                    journal.append_segments::<SYNC>(batch.iter().map(Payload::segment))
                })();
                leader.finish_batch(result, Some(completed), batch)?;
                if completed >= ticket {
                    return Ok(());
                }
                state = self.state.lock();
                continue;
            }
            self.ready.wait(&mut state);
        }
    }

    fn write(
        &self,
        journal: Journal,
        completed: u64,
        append: impl FnOnce(&mut Journal) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut leader = Leadership {
            owner: self,
            journal: Some(journal),
        };
        let result = append(leader.journal.as_mut().unwrap());
        leader.finish(result, Some(completed))
    }

    /// The caller excludes all writes and other checkpoints for this store.
    pub(crate) fn checkpoint(
        &self,
        payload: &mut crate::journal::SnapshotPayload<'_>,
    ) -> io::Result<std::fs::File> {
        let _gate = self.sync_gate.lock();
        let path = self
            .checkpoint_state()?
            .journal
            .as_ref()
            .unwrap()
            .checkpoint_path();
        // Preparation can fail or unwind while a barrier still owns the old
        // journal. Fence future admission without taking that descriptor away.
        let mut fence = PreparationFence(Some(self));
        let replacement = Journal::prepare_checkpoint(&path, payload)?;
        let mut state = self.checkpoint_state()?;
        let journal = state.journal.take();
        drop(state);
        let mut leader = Leadership {
            owner: self,
            journal,
        };
        fence.0 = None;
        let result = leader
            .journal
            .as_mut()
            .unwrap()
            .publish_checkpoint(&path, replacement);
        leader.finish(result, None)
    }

    fn checkpoint_state(&self) -> io::Result<parking_lot::MutexGuard<'_, State>> {
        let mut state = self.state.lock();
        self.healthy()?;
        if !SYNC {
            while state.journal.is_none() && state.pending.is_empty() {
                self.ready.wait(&mut state);
                self.healthy()?;
            }
        }
        if state.journal.is_none()
            || !state.pending.is_empty()
            || state.next_ticket != self.issued()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "checkpoint requires all store writers to be excluded",
            ));
        }
        Ok(state)
    }

    pub(crate) fn written_prefix(&self) -> io::Result<u64> {
        let state = self.state.lock();
        self.healthy()?;
        Ok(state.completed)
    }

    // Tested while the checkpoint owns the publication guards. A racing
    // reservation must be drained outside those guards before cutting again.
    pub(crate) fn caught_up(&self) -> bool {
        let state = self.state.lock();
        state.completed == self.issued()
    }

    pub(crate) fn sync_through(&self, ticket: u64) -> io::Result<()> {
        let state = self.state.lock();
        self.healthy()?;
        if ticket != 0 && state.durable >= ticket {
            return Ok(());
        }
        debug_assert!(state.completed >= ticket);
        drop(state);
        self.sync_prefix()
    }
    // Retain a descriptor to the same inode, but leave the append cursor
    // with the WAL owner. A concurrent append may reach disk too, but only
    // the completed prefix sampled *before* sync_data is proven durable.
    pub(crate) fn sync_dirty(&self) -> io::Result<()> {
        let _gate = self.sync_gate.lock();
        let (file, through) = {
            let mut state = self.state.lock();
            loop {
                self.healthy()?;
                if state.completed == state.durable {
                    return Ok(());
                }
                if let Some(journal) = &state.journal {
                    break (journal.sync_handle()?, state.completed);
                }
                self.ready.wait(&mut state);
            }
        };
        if let Err(error) = file.sync_data() {
            self.fence();
            return Err(error);
        }
        self.state.lock().durable = through;
        self.healthy()
    }

    pub(crate) fn sync_prefix(&self) -> io::Result<()> {
        let _gate = self.sync_gate.lock();
        let mut state = self.state.lock();
        loop {
            self.healthy()?;
            if let Some(journal) = state.journal.take() {
                drop(state);
                let mut leader = Leadership {
                    owner: self,
                    journal: Some(journal),
                };
                let result = leader.journal.as_mut().unwrap().sync();
                leader.finish(result, None)?;
                // An overlapping checkpoint may have fenced this handle while
                // the old descriptor was being synchronized.
                return self.healthy();
            }
            self.ready.wait(&mut state);
        }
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

struct PreparationFence<'a, const SYNC: bool>(Option<&'a Committer<SYNC>>);

impl<const SYNC: bool> Drop for PreparationFence<'_, SYNC> {
    fn drop(&mut self) {
        if let Some(owner) = self.0 {
            owner.fence();
        }
    }
}

/// No user code runs while this guard owns the journal. The guard still makes
/// unwinding fail closed and wakes followers instead of losing the leadership
/// slot forever. Synchronous callers cannot cancel while waiting in append.
struct Leadership<'a, const SYNC: bool> {
    owner: &'a Committer<SYNC>,
    journal: Option<Journal>,
}

impl<const SYNC: bool> Leadership<'_, SYNC> {
    fn finish<T>(self, result: io::Result<T>, completed: Option<u64>) -> io::Result<T> {
        self.finish_batch(result, completed, Vec::new())
    }

    fn finish_batch<T>(
        mut self,
        result: io::Result<T>,
        completed: Option<u64>,
        mut batch: Vec<Payload>,
    ) -> io::Result<T> {
        let mut state = self.owner.state.lock();
        if result.is_err() {
            self.owner.failed.store(true, Ordering::Release);
            state.pending.clear();
        } else if let Some(completed) = completed {
            state.completed = completed;
            self.owner
                .ingress
                .completed
                .store(completed, Ordering::Relaxed);
            if SYNC {
                state.durable = completed;
            }
        } else {
            // Successful explicit sync or publication of a synced snapshot.
            state.durable = state.completed;
        }
        for payload in &mut batch {
            if let Payload::Return(origin, bytes) = payload {
                state.lanes[*origin].give_back(bytes);
            }
        }
        state.journal = self.journal.take();
        drop(state);
        self.owner.ready.notify_all();
        result
    }
}

impl<const SYNC: bool> Drop for Leadership<'_, SYNC> {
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
    fn large_frame_returns_survive_interleaved_registration() {
        let dir = Directory::new();
        let j = Committer::<false>::new(Journal::open(&dir.0, |_| Ok(())).unwrap());
        capture(j.identity(), || {
            for i in 0..4 {
                j.append(vec![i; 1024 * 1024]).unwrap();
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
            state.pending.push(Payload::Single(vec![1]));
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
            let committer =
                Committer::<SYNC>::new(Journal::open(&directory.0, |_| Ok(())).unwrap());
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
}

#[cfg(all(
    test,
    target_os = "linux",
    target_arch = "x86_64",
    feature = "fixed-clock",
    feature = "search"
))]
#[path = "../tests/unit/commit_layout.rs"]
mod layout_tests;
