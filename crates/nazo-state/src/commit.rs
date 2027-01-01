//! Caller-driven group commit. One caller writes the current queue; other callers
//! can enqueue during I/O. Each caller waits for its own selected write contract.

use crate::journal::{Journal, SyncSample};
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
    barrier: bool,
    pub checkpoint: bool,
    wait_for_write: bool,
    pub interleaved: bool,
    pub backlogged: bool,
}
impl Cut {
    pub(crate) const EMPTY: Self = Self {
        ticket: 0,
        barrier: false,
        checkpoint: false,
        wait_for_write: false,
        interleaved: false,
        backlogged: false,
    };
    #[inline]
    pub(crate) const fn for_ticket(ticket: u64) -> Self {
        Self {
            ticket,
            ..Self::EMPTY
        }
    }

    #[inline]
    pub(crate) fn is_control(self) -> bool {
        debug_assert!(!self.checkpoint || self.barrier);
        self.barrier
    }

    #[inline]
    pub(crate) fn pending(self) -> bool {
        self.ticket != 0 || self.is_control()
    }
}
pub(crate) fn outstanding() -> bool {
    CUT.get().pending()
}
impl<const SYNC: bool> Committer<SYNC> {
    pub(crate) fn identity(&self) -> usize {
        std::ptr::from_ref(self).addr()
    }
    pub(crate) fn capturing(&self) -> bool {
        ACTIVE.get() == self.identity()
    }
    fn defer(&self, payload: Payload) -> io::Result<()> {
        let n = payload.frames().len() as u64;
        let charge = payload
            .frames()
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
        if cut.is_control() || cut.ticket == 0 || !self.capturing() {
            return Ok(());
        }
        let Some(mut state) = self.state.try_lock() else {
            return Ok(());
        };
        self.healthy()?;
        // Another worker may already have included our cut in its prefix.
        if state.confirmed::<SYNC>() >= cut.ticket {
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
            self.write(journal, through, |journal| {
                write_batch::<SYNC>(journal, std::slice::from_ref(&frame), None)
            })?;
        } else {
            // Keep the admission buffer for the next pipeline. Never
            // allocate a replacement or destroy frames under the mutex.
            let batch: smallvec::SmallVec<[Payload; 64]> = state.pending.drain(..).collect();
            drop(state);
            self.write(journal, through, |journal| {
                write_batch::<SYNC>(journal, &batch, None)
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
            backlogged: false,
        });
    }
}
pub(crate) fn capture<R>(
    id: usize,
    run: impl FnOnce() -> R,
    on_unwind: impl FnOnce(u64),
) -> (R, Cut) {
    assert_eq!(ACTIVE.get(), 0);
    let _reset = std::mem::DropGuard::new((), |()| {
        ACTIVE.set(0);
        let cut = CUT.replace(Cut::EMPTY);
        // A completed turn took its cut. An unwinding turn has no caller
        // left to submit any frames that were already admitted.
        if cut.ticket != 0 {
            on_unwind(cut.ticket);
        }
    });
    lanes::collect();
    ACTIVE.set(id);
    let result = run();
    (result, CUT.replace(Cut::EMPTY))
}

// A queued reply transfers responsibility for the admitted prefix to the
// WAL owner. Explicit barriers always retain their completion callback.
pub(crate) fn can_reply_early() -> bool {
    let cut = CUT.get();
    cut.ticket != 0 && !cut.is_control() && !cut.wait_for_write
}

pub(crate) fn take_queued() -> Option<Cut> {
    can_reply_early().then(|| CUT.replace(Cut::EMPTY))
}

pub(crate) fn control_pending() -> bool {
    CUT.get().is_control()
}

enum Payload {
    Single(Vec<u8>),
    Return(usize, Vec<u8>),
    Ordered(Vec<Vec<u8>>),
    #[cfg(target_os = "linux")]
    Shared(std::sync::Arc<[Vec<u8>]>),
}
impl Payload {
    fn frames(&self) -> &[Vec<u8>] {
        match self {
            Self::Single(frame) | Self::Return(_, frame) => std::slice::from_ref(frame),
            Self::Ordered(frames) => frames,
            #[cfg(target_os = "linux")]
            Self::Shared(frames) => frames,
        }
    }
}

struct State {
    journal: Option<Journal>,
    pending: Vec<Payload>,
    lanes: Box<[lanes::Mailbox]>,
    last_lane: usize,
    next_ticket: u64,
    // completed tracks OS writes, durable tracks synchronized cuts.
    completed: u64,
    durable: u64,
    queued_bytes: usize,
}

impl State {
    #[inline]
    fn confirmed<const SYNC: bool>(&self) -> u64 {
        if SYNC { self.durable } else { self.completed }
    }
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
        self.fence_locked(self.state.lock());
    }

    #[cold]
    fn fence_locked(&self, mut state: parking_lot::MutexGuard<'_, State>) {
        self.failed.store(true, Ordering::Release);
        self.release_bytes(&mut state);
        let pending = std::mem::take(&mut state.pending);
        drop(state);
        self.ready.notify_all();
        drop(pending);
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
            return self.defer(Payload::Single(frame));
        }
        let mut state = self.state.lock();
        let ticket = self.claim_locked(&mut state, 1)?;
        // A fresh caller may acquire the mutex before a waiting follower.
        // Taking the journal directly is correct only when no older ticket
        // is queued. Large payloads take the ordinary group path.
        if !SYNC
            && frame.len() <= crate::journal::SMALL_FRAME
            && state.pending.is_empty()
            && let Some(journal) = state.journal.take()
        {
            state.next_ticket = ticket;
            drop(state);
            return self.write(journal, ticket, |journal| {
                journal.append_framed_single::<SYNC>(&frame, None)
            });
        }
        state.pending.push(Payload::Single(frame));
        state.next_ticket = ticket;

        self.await_write::<SYNC>(state, ticket, None)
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
        if frames.is_empty() {
            return self.healthy();
        }
        if self.capturing() {
            return self.defer(Payload::Ordered(frames));
        }
        self.enqueue(Payload::Ordered(frames))
    }

    // These groups must finish I/O before the caller publishes under its shard guard.
    #[cfg(any(test, target_os = "linux", feature = "fixed-clock"))]
    pub(crate) fn append_frames_framed(&self, frames: Vec<Vec<u8>>) -> io::Result<()> {
        self.enqueue(Payload::Ordered(frames))
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn append_shared_framed(&self, frames: std::sync::Arc<[Vec<u8>]>) -> io::Result<()> {
        self.enqueue(Payload::Shared(frames))
    }

    // Every WAL frame advances the same sequence, even when a single
    // caller reserves and waits for a contiguous group in one operation.
    fn enqueue(&self, payload: Payload) -> io::Result<()> {
        let mut state = self.state.lock();
        debug_assert!(!payload.frames().is_empty());
        let ticket = self.claim_locked(&mut state, payload.frames().len() as u64)?;
        state.pending.push(payload);
        state.next_ticket = ticket;
        self.await_write::<SYNC>(state, ticket, None)
    }

    #[inline]
    pub(crate) fn completed_ticket(&self) -> u64 {
        self.ingress.completed.load(Ordering::Acquire)
    }

    // Only the prefix covered by this sync is proven durable. Writes on a
    // cloned descriptor or a successor WAL may already be further ahead.
    fn publish_durable(&self, state: &mut State, through: u64) {
        debug_assert!(through <= state.completed);
        state.durable = state.durable.max(through);
        if SYNC {
            self.ingress
                .completed
                .store(state.durable, Ordering::Release);
        }
    }

    pub(crate) fn complete_visible(&self, ticket: u64, sample: SyncSample<'_>) -> io::Result<()> {
        if self.completed_ticket() >= ticket {
            return self.healthy();
        }
        self.await_write::<false>(self.state.lock(), ticket, sample)
    }

    /// Lead a buffered write only when it covers the requested ticket.
    pub(crate) fn try_complete_visible(&self, ticket: u64) -> io::Result<bool> {
        self.try_write_prefix(ticket, false)
    }

    pub(crate) fn drain_visible(&self) -> io::Result<()> {
        let state = self.state.lock();
        let ticket = self.issued();
        self.await_write::<false>(state, ticket, None)
    }

    /// No-ack turns may publish part of the contiguous prefix before a gap.
    pub(crate) fn try_drain_local(&self) -> io::Result<bool> {
        self.try_write_prefix(self.issued(), true)
    }

    fn try_write_prefix(&self, ticket: u64, partial: bool) -> io::Result<bool> {
        let completed = self.completed_ticket();
        // Only the WAL worker may sync a grouped ticket. For SYNC this
        // atomic watermark counts durable tickets, unlike state.completed.
        if SYNC || completed >= ticket {
            self.healthy()?;
            return Ok(completed >= ticket);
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
        state.gather(if partial { ticket } else { self.issued() });
        if (!partial && state.next_ticket < ticket) || state.pending.is_empty() {
            return Ok(false);
        }
        let completed = self.commit_pending(state, None)?;
        Ok(completed >= ticket)
    }

    // Detach exactly the gathered prefix. The next writers can enqueue
    // during I/O, but cannot publish a later ticket ahead of this batch.
    fn take_batch(
        &self,
        mut state: parking_lot::MutexGuard<'_, State>,
    ) -> (Leadership<'_, SYNC>, u64, Vec<Payload>) {
        let journal = state.journal.take();
        let through = state.next_ticket;
        let batch = std::mem::take(&mut state.pending);
        self.release_bytes(&mut state);
        (
            Leadership {
                owner: self,
                journal,
            },
            through,
            batch,
        )
    }

    fn commit_pending(
        &self,
        state: parking_lot::MutexGuard<'_, State>,
        sample: SyncSample<'_>,
    ) -> io::Result<u64> {
        let (mut leader, through, batch) = self.take_batch(state);
        let result = write_batch::<SYNC>(leader.journal.as_mut().unwrap(), &batch, sample);
        leader.finish_batch(result, Some(through), batch)?;
        Ok(through)
    }

    fn await_write<'a, const PIPELINE: bool>(
        &'a self,
        mut state: parking_lot::MutexGuard<'a, State>,
        ticket: u64,
        mut sample: SyncSample<'_>,
    ) -> io::Result<()> {
        loop {
            self.healthy()?;
            if state.confirmed::<SYNC>() >= ticket {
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
                        let frames = p.frames();
                        frames
                            .first()
                            .is_some_and(|f| f.len() >= PIPELINE_MIN_FRAME)
                            || frames.last().is_some_and(|f| f.len() >= PIPELINE_MIN_FRAME)
                    };
                    let batch_large = PIPELINE
                        && SYNC
                        && (state.pending.len() > 1 || self.sync_gate.is_locked())
                        && (state.pending.first().is_some_and(is_large)
                            || state.pending.last().is_some_and(is_large));
                    let defer_small = SYNC && !batch_large && self.sync_gate.is_locked();
                    if !defer_small {
                        if !batch_large {
                            let completed = self.commit_pending(state, sample.as_deref_mut())?;
                            if completed >= ticket {
                                return Ok(());
                            }
                            state = self.state.lock();
                            continue;
                        }
                        let (mut leader, completed, batch) = self.take_batch(state);
                        let result =
                            write_batch::<false>(leader.journal.as_mut().unwrap(), &batch, None);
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
                            SyncGuard::sync(gate, file, completed, None)?;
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
                return SyncGuard::sync(gate, file, through, sample);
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
        Ok(state.confirmed::<SYNC>())
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn snapshot_end(&self) -> io::Result<(u64, u64, u64)> {
        self.complete_visible(self.issued(), None)?;
        let mut state = self.idle_journal()?;
        let end = state.journal.as_mut().unwrap().end()?;
        Ok((end, state.completed, state.confirmed::<SYNC>()))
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

    /// A TCP barrier can precede the reactor's submission of this ticket.
    pub(crate) fn sync_through(&self, ticket: u64) -> io::Result<()> {
        self.complete_visible(ticket, None)?;
        if SYNC {
            return Ok(());
        }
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
        self.publish_durable(&mut self.state.lock(), through);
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

    pub(crate) fn healthy(&self) -> io::Result<()> {
        if self.is_failed() {
            Err(io::Error::other(
                "journal commit failed; close and reopen the store",
            ))
        } else {
            Ok(())
        }
    }
}

fn write_batch<const SYNC: bool>(
    journal: &mut Journal,
    batch: &[Payload],
    sample: SyncSample<'_>,
) -> io::Result<()> {
    if let [payload] = batch
        && let [bytes] = payload.frames()
    {
        return journal.append_framed_single::<SYNC>(bytes, sample);
    }
    journal.append_framed_gathered::<SYNC>(batch.iter().flat_map(Payload::frames), sample)
}

/// No user code runs while this guard owns the journal. The guard still makes
/// unwinding fail closed and wakes followers instead of losing the leadership
/// slot forever. Synchronous callers cannot cancel while waiting in append.
struct Leadership<'a, const SYNC: bool> {
    owner: &'a Committer<SYNC>,
    journal: Option<Journal>,
}

impl<const SYNC: bool> Leadership<'_, SYNC> {
    fn finish(self, result: io::Result<()>, completed: Option<u64>) -> io::Result<()> {
        self.finish_batch(result, completed, Vec::new())
    }

    fn release(&mut self, state: &mut State, batch: &mut [Payload]) {
        for payload in batch {
            if let Payload::Return(origin, bytes) = payload {
                state.lanes[*origin].give_back(bytes);
            }
        }
        state.journal = self.journal.take();
    }

    fn finish_write(mut self, completed: u64, mut batch: Vec<Payload>, notify_all: bool) {
        let mut state = self.owner.state.lock();
        state.completed = completed;
        self.release(&mut state, &mut batch);
        drop(state);
        if notify_all {
            self.owner.ready.notify_all();
        }
    }

    fn finish_batch(
        mut self,
        result: io::Result<()>,
        completed: Option<u64>,
        mut batch: Vec<Payload>,
    ) -> io::Result<()> {
        let mut state = self.owner.state.lock();
        self.release(&mut state, &mut batch);
        // Keep the I/O error, or report a concurrent fence before publishing success.
        if let Err(error) = result.and_then(|()| self.owner.healthy()) {
            self.owner.fence_locked(state);
            return Err(error);
        }
        if let Some(completed) = completed {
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
            let through = state.completed;
            self.owner.publish_durable(&mut state, through);
        }
        drop(state);
        self.owner.ready.notify_all();
        Ok(())
    }
}

impl<const SYNC: bool> Drop for Leadership<'_, SYNC> {
    fn drop(&mut self) {
        if let Some(journal) = self.journal.take() {
            let mut state = self.owner.state.lock();
            state.journal = Some(journal);
            self.owner.fence_locked(state);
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

impl<'a, const SYNC: bool> SyncGuard<'a, SYNC> {
    fn sync(
        gate: GateGuard<'a, SYNC>,
        file: io::Result<std::fs::File>,
        through: u64,
        sample: SyncSample<'_>,
    ) -> io::Result<()> {
        let guard = Self {
            owner: gate.owner,
            gate: Some(gate),
        };
        guard.finish(
            file.and_then(|f| crate::journal::sync_data(&f, sample)),
            through,
        )
    }

    fn finish(mut self, result: io::Result<()>, through: u64) -> io::Result<()> {
        let outcome = {
            let mut state = self.owner.state.lock();
            if let Err(error) = result.and_then(|()| self.owner.healthy()) {
                self.owner.fence_locked(state);
                Err(error)
            } else {
                self.owner.publish_durable(&mut state, through);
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
            self.owner.fence();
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
