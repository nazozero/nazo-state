//! Caller-driven group commit. One caller writes the current queue; other callers
//! can enqueue during I/O. Each caller waits for its own selected write contract.

use crate::journal::Journal;
use parking_lot::{Condvar, Mutex};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
pub(crate) mod lanes;
pub(crate) mod seal;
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
    pub(crate) const EMPTY: Self = Self {
        ticket: 0,
        barrier: false,
        checkpoint: false,
        wait_for_write: false,
        interleaved: false,
    };
    #[inline]
    pub(crate) const fn for_ticket(ticket: u64) -> Self {
        Self {
            ticket,
            ..Self::EMPTY
        }
    }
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
        let budget = EARLY_BYTES;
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
        let reached = if SYNC { state.durable } else { state.completed };
        if reached >= cut.ticket {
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
                    || state.durable != cut.ticket - 1
                    || state.pending.len() != 1))
        {
            return Ok(());
        }
        if state.journal.is_none() {
            return Ok(());
        }
        let _gate = if SYNC {
            let Some(gate) = self.try_lock_sync_gate() else {
                return Ok(());
            };
            Some(gate)
        } else {
            None
        };
        let journal = state.journal.take().unwrap();
        self.release_bytes(&mut state);
        if state.pending.len() == 1 {
            let frame = state.pending.pop().unwrap();
            drop(state);
            self.write(journal, through, |journal| match &frame {
                Payload::Single(bytes) | Payload::Return(_, bytes) => {
                    journal.append_framed_single::<SYNC>(bytes)
                }
                _ => journal.append_framed_gathered::<SYNC>(frame.segment().0.iter()),
            })?;
        } else {
            // Keep the admission buffer for the next pipeline. Never
            // allocate a replacement or destroy frames under the mutex.
            let batch: smallvec::SmallVec<[Payload; 64]> = state.pending.drain(..).collect();
            drop(state);
            self.write(journal, through, |journal| {
                journal.append_framed_gathered::<SYNC>(batch.iter().flat_map(|p| p.segment().0))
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
    assert_eq!(ACTIVE.get(), 0);
    let _reset = std::mem::DropGuard::new((), |()| {
        ACTIVE.set(0);
        CUT.set(Cut::EMPTY);
    });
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

impl State {
    // With the journal idle, every gathered but unwritten frame is pending.
    fn written_frames(&self) -> u64 {
        let pending = self
            .pending
            .iter()
            .map(|p| p.segment().0.len() as u64)
            .sum::<u64>();
        self.next_ticket
            .wrapping_add(self.frame_bias)
            .wrapping_sub(pending)
    }
}
struct State {
    journal: Option<Journal>,
    pending: Vec<Payload>,
    lanes: Box<[lanes::Mailbox]>,
    last_lane: usize,
    next_ticket: u64,
    // A modular counter. Only differences within one WAL generation
    // are used; even an empty frame requires a 20-byte header.
    frame_bias: u64,
    // For Sync the writer only advances completed after sync_data.
    // For Write completed tracks OS writes and durable tracks explicit cuts.
    completed: u64,
    durable: u64,
    queued_bytes: usize,
}

#[cfg(all(target_family = "wasm", target_os = "unknown"))]
type FrameWriter = dyn Fn(&[u8]) -> io::Result<()> + Send + Sync;

pub(crate) struct Committer<const SYNC: bool = true> {
    state: Mutex<State>,
    #[cfg(all(target_family = "wasm", target_os = "unknown"))]
    append: Option<Box<FrameWriter>>,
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
        Self::with_journal(Some(journal))
    }

    #[cfg(all(target_family = "wasm", target_os = "unknown"))]
    pub(crate) fn single_writer(
        append: impl Fn(&[u8]) -> io::Result<()> + Send + Sync + 'static,
    ) -> Self {
        let mut writer = Self::with_journal(None);
        writer.append = Some(Box::new(append));
        writer
    }

    fn with_journal(journal: Option<Journal>) -> Self {
        Self {
            #[cfg(all(target_family = "wasm", target_os = "unknown"))]
            append: None,
            ingress: Ingress::default(),
            state: Mutex::new(State {
                lanes: Box::default(),
                last_lane: 0,
                journal,
                pending: Vec::new(),
                next_ticket: 0,
                frame_bias: 0,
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

    #[cfg(test)]
    pub(crate) fn append(&self, payload: Vec<u8>) -> io::Result<()> {
        self.append_framed(crate::journal::wrap_frame(&payload))
    }

    pub(crate) fn append_framed(&self, frame: Vec<u8>) -> io::Result<()> {
        #[cfg(all(target_family = "wasm", target_os = "unknown"))]
        if let Some(append) = &self.append {
            self.healthy()?;
            return append(&frame).inspect_err(|_| self.fence());
        }
        if self.capturing() {
            return self.defer(1, Payload::Single(frame));
        }
        let mut state = self.state.lock();
        self.healthy()?;
        let ticket = self.claim_locked(&mut state, 1)?;
        // A fresh caller may acquire the mutex before a waiting follower.
        // Taking the journal directly is correct only when no older ticket
        // is queued. Large payloads take the ordinary group path.
        if !SYNC
            && frame.len() <= crate::journal::SMALL_PAYLOAD + crate::journal::FRAME_HEADER_LEN
            && state.pending.is_empty()
            && let Some(journal) = state.journal.take()
        {
            state.next_ticket = ticket;
            drop(state);
            return self.write(journal, ticket, |journal| {
                journal.append_framed_single::<SYNC>(&frame)
            });
        }
        state.pending.push(Payload::Single(frame));
        state.next_ticket = ticket;

        self.await_write::<SYNC>(state, ticket)
    }

    #[cfg(test)]
    pub(crate) fn append_ordered(&self, frames: Vec<Vec<u8>>) -> io::Result<()> {
        self.append_ordered_framed(
            frames
                .into_iter()
                .map(|p| crate::journal::wrap_frame(&p))
                .collect(),
        )
    }

    pub(crate) fn append_ordered_framed(&self, frames: Vec<Vec<u8>>) -> io::Result<()> {
        if self.capturing() && !frames.is_empty() {
            return self.defer(frames.len() as u64, Payload::Ordered(frames));
        }
        self.enqueue(
            frames.len() as u64,
            std::iter::once(Payload::Ordered(frames)),
        )
    }

    #[cfg(test)]
    pub(crate) fn append_frames(&self, frames: Vec<Vec<u8>>) -> io::Result<()> {
        self.append_frames_framed(
            frames
                .into_iter()
                .map(|p| crate::journal::wrap_frame(&p))
                .collect(),
        )
    }

    #[cfg(any(test, target_os = "linux", feature = "fixed-clock"))]
    pub(crate) fn append_frames_framed(&self, frames: Vec<Vec<u8>>) -> io::Result<()> {
        self.enqueue(1, frames.into_iter().map(Payload::Single))
    }

    // Publish borrowed puts from the exact frames the I/O leader commits.
    // The group shares ownership even when a different shard leads the I/O.
    #[cfg(target_os = "linux")]
    pub(crate) fn append_shared_framed(&self, frames: std::sync::Arc<[Vec<u8>]>) -> io::Result<()> {
        self.enqueue(1, std::iter::once(Payload::Shared(frames)))
    }

    fn enqueue(&self, frames: u64, payloads: impl IntoIterator<Item = Payload>) -> io::Result<()> {
        let mut state = self.state.lock();
        let ticket = self.reserve(&mut state, frames, payloads)?;
        self.await_write::<SYNC>(state, ticket)
    }

    fn reserve(
        &self,
        state: &mut parking_lot::MutexGuard<'_, State>,
        frames: u64,
        payloads: impl IntoIterator<Item = Payload>,
    ) -> io::Result<u64> {
        self.healthy()?;
        let ticket = self.claim_locked(state, frames)?;
        // Embedded groups may reserve a weighted budget or one ticket for
        // several frames. TCP lanes always issue exactly one per frame.
        let base = state.pending.len();
        state.pending.extend(payloads);
        let actual = state.pending[base..]
            .iter()
            .map(|p| p.segment().0.len() as u64)
            .sum::<u64>();
        state.frame_bias = state.frame_bias.wrapping_add(actual).wrapping_sub(frames);
        state.next_ticket = ticket;
        Ok(ticket)
    }

    #[cfg(test)]
    pub(crate) fn queue_visible(&self, frames: Vec<Vec<u8>>) -> io::Result<u64> {
        self.queue_visible_framed(
            frames
                .into_iter()
                .map(|p| crate::journal::wrap_frame(&p))
                .collect(),
        )
    }

    /// Limit outstanding early frames, including frames already in I/O.
    /// Under pressure a caller can drain previously published work while it
    /// still owns its shards. No I/O leader ever needs those guards.
    pub(crate) fn queue_visible_framed(&self, frames: Vec<Vec<u8>>) -> io::Result<u64> {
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
            self.await_write::<false>(state, through)?;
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

    #[inline]
    pub(crate) fn completed_ticket(&self) -> u64 {
        self.ingress.completed.load(Ordering::Acquire)
    }

    pub(crate) fn complete_visible(&self, ticket: u64) -> io::Result<()> {
        if self.completed_ticket() >= ticket {
            return self.healthy();
        }
        self.await_write::<false>(self.state.lock(), ticket)
    }

    /// Non-blocking try-lead commit for everysec+ack=yes:
    /// Returns Ok(true) if `ticket` is already written (or led directly right now).
    /// Returns Ok(false) if another writer currently holds the journal or a producer gap exists.
    pub(crate) fn try_complete_visible(&self, ticket: u64) -> io::Result<bool> {
        if !SYNC && self.completed_ticket() >= ticket {
            self.healthy()?;
            return Ok(true);
        }
        let Some(mut state) = self.state.try_lock() else {
            return Ok(false);
        };
        self.healthy()?;
        if state.completed >= ticket {
            return Ok(true);
        }
        if state.journal.is_none() {
            return Ok(false);
        }
        state.gather(self.issued());
        if state.next_ticket < ticket || state.pending.is_empty() {
            return Ok(state.completed >= ticket);
        }
        let journal = state.journal.take().unwrap();
        let completed = state.next_ticket;
        let batch = std::mem::take(&mut state.pending);
        self.release_bytes(&mut state);
        drop(state);
        let mut leader = Leadership {
            owner: self,
            journal: Some(journal),
        };
        let result = write_batch::<false>(leader.journal.as_mut().unwrap(), &batch);
        leader.finish_batch(result, Some(completed), batch)?;
        Ok(completed >= ticket)
    }

    pub(crate) fn drain_visible(&self) -> io::Result<()> {
        let state = self.state.lock();
        let ticket = self.issued();
        self.await_write::<false>(state, ticket)
    }

    /// Non-blocking opportunistic drain for everysec+ack=no at the end of a reactor turn.
    pub(crate) fn try_drain_local(&self) -> io::Result<bool> {
        let target = self.issued();
        if self.completed_ticket() >= target {
            self.healthy()?;
            return Ok(true);
        }
        let Some(mut state) = self.state.try_lock() else {
            return Ok(false);
        };
        self.healthy()?;
        if state.completed >= target {
            return Ok(true);
        }
        if state.journal.is_none() {
            return Ok(false);
        }
        state.gather(target);
        if state.pending.is_empty() {
            return Ok(state.completed >= target);
        }
        let journal = state.journal.take().unwrap();
        let completed = state.next_ticket;
        let batch = std::mem::take(&mut state.pending);
        self.release_bytes(&mut state);
        drop(state);
        let mut leader = Leadership {
            owner: self,
            journal: Some(journal),
        };
        let result = write_batch::<false>(leader.journal.as_mut().unwrap(), &batch);
        leader.finish_batch(result, Some(completed), batch)?;
        Ok(completed >= target)
    }

    fn await_write<'a, const PIPELINE: bool>(
        &'a self,
        mut state: parking_lot::MutexGuard<'a, State>,
        ticket: u64,
    ) -> io::Result<()> {
        loop {
            self.healthy()?;
            let reached = if SYNC { state.durable } else { state.completed };
            if reached >= ticket {
                return Ok(());
            }
            if state.journal.is_some() {
                state.gather(self.issued());
                if !state.pending.is_empty() {
                    // Overlap Stage 1 (writev) with Stage 2 (fdatasync) only
                    // for concurrent multi-writer large frames (>= 256 KiB)
                    // where kernel copy time overlaps with another writer's
                    // fdatasync. Single-thread and single-owner TCP workers
                    // skip the extra fd dup/close and lock round-trips.
                    const PIPELINE_MIN_FRAME: usize = 256 * 1024;
                    let is_large = |p: &Payload| {
                        p.segment()
                            .0
                            .first()
                            .is_some_and(|f| f.len() >= PIPELINE_MIN_FRAME)
                    };
                    let batch_large = PIPELINE
                        && SYNC
                        && (state.pending.len() > 1 || self.sync_gate.is_locked())
                        && (state.pending.first().is_some_and(is_large)
                            || state.pending.last().is_some_and(is_large));
                    let defer_small = SYNC && !batch_large && self.sync_gate.is_locked();
                    if !defer_small {
                        let journal = state.journal.take().unwrap();
                        // Tickets are assigned in queue order without gaps. Taking the
                        // entire queue commits exactly through its last issued ticket.
                        let completed = state.next_ticket;
                        let batch = std::mem::take(&mut state.pending);
                        self.release_bytes(&mut state);
                        drop(state);
                        let mut leader = Leadership {
                            owner: self,
                            journal: Some(journal),
                        };
                        if !SYNC || !batch_large {
                            let result =
                                write_batch::<SYNC>(leader.journal.as_mut().unwrap(), &batch);
                            leader.finish_batch(result, Some(completed), batch)?;
                            if completed >= ticket {
                                return Ok(());
                            }
                            state = self.state.lock();
                            continue;
                        }
                        let result = write_batch::<false>(leader.journal.as_mut().unwrap(), &batch);
                        if result.is_err() {
                            leader.finish_batch(result, Some(completed), batch)?;
                            unreachable!();
                        }
                        // Pipeline Stage 2 (fdatasync) with the next Stage 1 (writev):
                        // clone the active fd before returning the journal so another
                        // writer can immediately append the next batch while we sync.
                        let sync = self.try_lock_sync_gate().map(|gate| {
                            let file = leader.journal.as_ref().unwrap().sync_handle();
                            (gate, file)
                        });
                        leader.finish_write(completed, batch, sync.is_none());
                        if let Some((gate, file)) = sync {
                            let guard = SyncGuard {
                                owner: self,
                                gate: Some(gate),
                            };
                            guard.finish(
                                file.and_then(|f| crate::journal::sync_data_measured(&f)),
                                completed,
                            )?;
                            if completed >= ticket {
                                return Ok(());
                            }
                        }
                        state = self.state.lock();
                        continue;
                    }
                } else if !SYNC || state.completed < ticket {
                    self.wait_gap(&mut state)?;
                    continue;
                }
            }
            if SYNC
                && state.completed >= ticket
                && state.journal.is_some()
                && let Some(gate) = self.try_lock_sync_gate()
            {
                let through = state.completed;
                let file = state.journal.as_ref().unwrap().sync_handle();
                drop(state);
                let guard = SyncGuard {
                    owner: self,
                    gate: Some(gate),
                };
                guard.finish(
                    file.and_then(|f| crate::journal::sync_data_measured(&f)),
                    through,
                )?;
                if through >= ticket {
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

    /// The caller excludes competing checkpoints and holds writers through snapshot capture.
    #[cfg(test)]
    pub(crate) fn checkpoint(
        &self,
        payload: &mut crate::journal::SnapshotPayload<'_>,
    ) -> io::Result<()> {
        let _gate = self.lock_sync_gate();
        // Own the append cursor before snapshot serialization. Once the
        // encoder releases the shard guards, later tickets may queue, but
        // cannot reach the old inode or advance the checkpoint's prefix.
        let mut leader = Leadership {
            owner: self,
            journal: self.checkpoint_state()?.journal.take(),
        };
        let journal = leader.journal.as_mut().unwrap();
        let result = journal.checkpoint(payload);
        leader.finish(result, None)
    }

    #[cfg(test)]
    fn checkpoint_state(&self) -> io::Result<parking_lot::MutexGuard<'_, State>> {
        let mut state = self.state.lock();
        self.healthy()?;
        while state.journal.is_none() && state.pending.is_empty() {
            self.ready.wait(&mut state);
            self.healthy()?;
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
        Ok(if SYNC { state.durable } else { state.completed })
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn snapshot_position(&self) -> u64 {
        let state = self.state.lock();
        self.issued().wrapping_add(state.frame_bias)
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn snapshot_end(&self) -> io::Result<(u64, u64, u64)> {
        self.complete_visible(self.issued())?;
        let mut state = self.idle_journal()?;
        let end = state.journal.as_mut().unwrap().end()?;
        let ticket = if SYNC { state.durable } else { state.completed };
        Ok((end, state.written_frames(), ticket))
    }

    fn idle_journal(&self) -> io::Result<parking_lot::MutexGuard<'_, State>> {
        let mut state = self.state.lock();
        while state.journal.is_none() {
            self.healthy()?;
            self.ready.wait(&mut state);
        }
        self.healthy()?;
        Ok(state)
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
        let _gate = self.lock_sync_gate();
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
        let _gate = self.lock_sync_gate();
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

    pub(crate) fn lock_sync_gate(&self) -> GateGuard<'_, SYNC> {
        GateGuard {
            owner: self,
            gate: Some(self.sync_gate.lock()),
        }
    }

    fn try_lock_sync_gate(&self) -> Option<GateGuard<'_, SYNC>> {
        self.sync_gate.try_lock().map(|gate| GateGuard {
            owner: self,
            gate: Some(gate),
        })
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

fn write_batch<const SYNC: bool>(journal: &mut Journal, batch: &[Payload]) -> io::Result<()> {
    if let [Payload::Single(bytes) | Payload::Return(_, bytes)] = batch {
        return journal.append_framed_single::<SYNC>(bytes);
    }
    journal.append_framed_gathered::<SYNC>(batch.iter().flat_map(|p| p.segment().0))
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

    fn finish_write(mut self, completed: u64, mut batch: Vec<Payload>, notify_all: bool) {
        let mut state = self.owner.state.lock();
        state.completed = completed;
        for payload in &mut batch {
            if let Payload::Return(origin, bytes) = payload {
                state.lanes[*origin].give_back(bytes);
            }
        }
        state.journal = self.journal.take();
        drop(state);
        if notify_all {
            self.owner.ready.notify_all();
        }
    }

    fn finish_batch<T>(
        mut self,
        result: io::Result<T>,
        completed: Option<u64>,
        mut batch: Vec<Payload>,
    ) -> io::Result<T> {
        let mut state = self.owner.state.lock();
        let failed = result.is_err() || self.owner.is_failed();
        if failed {
            self.owner.failed.store(true, Ordering::Release);
            state.pending.clear();
        } else if let Some(completed) = completed {
            state.completed = completed;
            self.owner
                .ingress
                .completed
                .store(completed, Ordering::Release);
            if SYNC {
                state.durable = completed;
            }
        } else {
            // Successful explicit sync or publication of a synced snapshot.
            state.durable = state.completed;
            if SYNC {
                self.owner
                    .ingress
                    .completed
                    .store(state.durable, Ordering::Release);
            }
        }
        for payload in &mut batch {
            if let Payload::Return(origin, bytes) = payload {
                state.lanes[*origin].give_back(bytes);
            }
        }
        state.journal = self.journal.take();
        drop(state);
        self.owner.ready.notify_all();
        if failed {
            result.and_then(|_| self.owner.healthy().map(|()| unreachable!()))
        } else {
            result
        }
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

/// Releases `sync_gate` BEFORE synchronizing with `state` and waking `ready`,
/// so no waiter that observed `sync_gate` locked under `state` can ever miss a
/// wakeup—including on early returns, `?` errors, or panic unwinds.
pub(crate) struct GateGuard<'a, const SYNC: bool> {
    owner: &'a Committer<SYNC>,
    gate: Option<parking_lot::MutexGuard<'a, ()>>,
}

impl<const SYNC: bool> Drop for GateGuard<'_, SYNC> {
    fn drop(&mut self) {
        if let Some(gate) = self.gate.take() {
            drop(gate);
            drop(self.owner.state.lock());
            self.owner.ready.notify_all();
        }
    }
}

/// Fail-closed guard for Stage 2 (`fdatasync`) in the SYNC write/fsync pipeline.
struct SyncGuard<'a, const SYNC: bool> {
    owner: &'a Committer<SYNC>,
    gate: Option<GateGuard<'a, SYNC>>,
}

impl<const SYNC: bool> SyncGuard<'_, SYNC> {
    fn finish(mut self, result: io::Result<()>, through: u64) -> io::Result<()> {
        let outcome = {
            let mut state = self.owner.state.lock();
            if result.is_err() || self.owner.is_failed() {
                self.owner.failed.store(true, Ordering::Release);
                state.pending.clear();
                result.and_then(|()| self.owner.healthy())
            } else {
                state.durable = state.durable.max(through);
                if SYNC {
                    self.owner
                        .ingress
                        .completed
                        .store(state.durable, Ordering::Release);
                }
                #[cfg(test)]
                if let Some(journal) = state.journal.as_mut() {
                    journal.record_sync();
                }
                Ok(())
            }
        };
        drop(self.gate.take());
        outcome
    }
}

impl<const SYNC: bool> Drop for SyncGuard<'_, SYNC> {
    fn drop(&mut self) {
        if let Some(gate) = self.gate.take() {
            {
                let mut state = self.owner.state.lock();
                self.owner.failed.store(true, Ordering::Release);
                state.pending.clear();
            }
            drop(gate);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/commit.rs"]
mod tests;

#[cfg(all(
    test,
    target_os = "linux",
    target_arch = "x86_64",
    feature = "fixed-clock",
    feature = "search"
))]
#[path = "../tests/unit/commit_layout.rs"]
mod layout_tests;
