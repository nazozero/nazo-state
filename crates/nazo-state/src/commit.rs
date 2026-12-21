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
                lanes: Box::default(),
                journal: Some(journal),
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

    /// The caller excludes competing checkpoints and holds writers through snapshot capture.
    pub(crate) fn checkpoint(
        &self,
        payload: &mut crate::journal::SnapshotPayload<'_>,
    ) -> io::Result<std::fs::File> {
        let _gate = self.sync_gate.lock();
        // Own the append cursor before snapshot serialization. Once the
        // encoder releases the shard guards, later tickets may queue, but
        // cannot reach the old inode or advance the checkpoint's prefix.
        let mut leader = Leadership {
            owner: self,
            journal: self.checkpoint_state()?.journal.take(),
        };
        let journal = leader.journal.as_mut().unwrap();
        let path = journal.checkpoint_path();
        let replacement = Journal::prepare_checkpoint(&path, payload)?;
        let result = journal.publish_checkpoint(&path, replacement);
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

    #[cold]
    #[inline(never)]
    pub(crate) fn snapshot_position(&self) -> u64 {
        let state = self.state.lock();
        self.issued().wrapping_add(state.frame_bias)
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn snapshot_end(&self) -> io::Result<(u64, u64)> {
        self.complete_visible(self.issued())?;
        let mut state = self.idle_journal()?;
        let end = state.journal.as_mut().unwrap().end()?;
        Ok((end, state.written_frames()))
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
    // The caller serializes checkpoints. Only the writer owns the append
    // cursor. Copy from a separate descriptor at complete batch boundaries.
    #[cold]
    #[inline(never)]
    pub(crate) fn compact(
        &self,
        build: impl FnOnce(
            crate::journal::CheckpointInput,
            u64,
            u64,
            &mut std::fs::File,
        ) -> io::Result<u64>,
    ) -> io::Result<std::fs::File> {
        use std::io::{Read, Seek, SeekFrom};
        let (path, input, begin, frames) = {
            let mut state = self.idle_journal()?;
            let journal = state.journal.as_mut().unwrap();
            let (input, end) = journal.checkpoint_source()?;
            (
                journal.checkpoint_path(),
                input,
                end,
                state.written_frames(),
            )
        };
        let mut tail = input.try_clone()?;
        let mut next = Journal::new_generation(&path)?;
        let mut copied = build(input, begin, frames, &mut next)?;
        tail.seek(SeekFrom::Start(copied))?;
        let mut copy = |file: &mut std::fs::File, n: u64| -> io::Result<()> {
            if io::copy(&mut tail.by_ref().take(n), file)? != n {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            Ok(())
        };
        // Bound catch-up under sustained overload. The original generation
        // stays authoritative until the replacement is complete and synced.
        // Keep the same temporary inode and cursor across three former
        // 32-pass windows. Never interrupt an in-flight sync or publication.
        const MAX_PASSES: usize = 96;
        const MAX_CATCHUP: std::time::Duration = std::time::Duration::from_secs(2);
        let started = std::time::Instant::now();
        let mut pass = 0;
        loop {
            pass += 1;
            let end = self.idle_journal()?.journal.as_mut().unwrap().end()?;
            copy(&mut next, end - copied)?;
            copied = end;
            next.sync_all()?;
            #[cfg(test)]
            tests::after_catchup_sync(self, pass)?;
            let _gate = self.sync_gate.lock();
            let mut state = self.idle_journal()?;
            let remaining = state.journal.as_mut().unwrap().end()? - copied;
            if remaining > 256 * 1024 {
                let elapsed = started.elapsed();
                #[cfg(test)]
                let elapsed = tests::catchup_elapsed(elapsed);
                if elapsed >= MAX_CATCHUP || pass == MAX_PASSES {
                    drop(state);
                    drop(_gate);
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        format!(
                            "checkpoint catch-up exhausted after {pass} passes in {elapsed:?} ({remaining} WAL bytes pending)"
                        ),
                    ));
                }
                continue;
            }
            let mut leader = Leadership {
                owner: self,
                journal: state.journal.take(),
            };
            drop(state);
            if remaining != 0 {
                copy(&mut next, remaining)?;
                next.sync_all()?;
            }
            let result = leader
                .journal
                .as_mut()
                .unwrap()
                .publish_checkpoint(&path, next);
            return leader.finish(result, None);
        }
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
    #[cfg(target_os = "linux")]
    pub(crate) fn start_segments(&self) -> io::Result<()> {
        self.idle_journal()?.journal.as_mut().unwrap().segment =
            Some(crate::journal::segments::Segment::base());
        Ok(())
    }
    #[cfg(target_os = "linux")]
    pub(crate) fn prepare_spare(
        &self,
        retire: &mut crate::journal::segments::Retire,
        spare: &mut Option<(u64, std::fs::File)>,
    ) -> io::Result<()> {
        use crate::journal::segments;
        let _gate = self.sync_gate.lock();
        let (root, next) = {
            let state = self.idle_journal()?;
            let (root, index, _) = state.journal.as_ref().unwrap().location();
            (root.to_owned(), index + 1)
        };
        if spare.as_ref().is_some_and(|(id, _)| *id == next)
            && (next != 1 || segments::anchored(&root)?)
        {
            return Ok(());
        }
        drop(spare.take());
        if next == 1 {
            retire.detach(&root)?;
        }
        let file = segments::prepare(&root, next)?;
        *spare = Some((next, file));
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn rotate(
        &self,
        tx: &std::sync::mpsc::SyncSender<(std::fs::File, u64)>,
        spare: &mut Option<(u64, std::fs::File)>,
    ) -> io::Result<()> {
        use crate::journal::segments::{self, Segment};
        let _gate = self.sync_gate.lock();
        let (root, next) = {
            let s = self.idle_journal()?;
            let (root, index, last) = s.journal.as_ref().unwrap().location();
            if s.completed <= last.max(s.durable) {
                return Ok(());
            }
            (root.to_owned(), index + 1)
        };
        // A concurrent checkpoint has already synced the previous generation.
        if spare.as_ref().map(|v| v.0) != Some(next) || (next == 1 && !segments::anchored(&root)?) {
            return Ok(());
        }
        let (_, file) = spare.take().unwrap();
        let mut seg = Box::new(Segment {
            through: 0,
            offset: 0,
            left: segments::LIMIT,
            index: next,
        });
        let mut s = self.idle_journal()?;
        let through = s.completed;
        seg.through = through;
        // No writer can append into a headerless segment. Drop the queue
        // mutex before writing the boundary. Never fsync with this lease.
        let mut leader = Leadership {
            owner: self,
            journal: s.journal.take(),
        };
        drop(s);
        let result = leader
            .journal
            .as_mut()
            .unwrap()
            .switch(file, seg)
            .and_then(|old| {
                tx.try_send((old, through))
                    .map_err(|_| io::Error::other("everysec backlog exceeded"))
            });
        leader.finish(result, Some(through))
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn sealed_sync(&self, file: std::fs::File, through: u64) -> io::Result<()> {
        self.healthy()?;
        file.sync_data()?;
        let mut s = self.state.lock();
        s.durable = s.durable.max(through);
        self.ready.notify_all();
        Ok(())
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
            #[cfg(target_os = "linux")]
            if state
                .journal
                .as_ref()
                .is_some_and(|j| j.location().2 > state.durable)
            {
                self.ready.wait(&mut state);
                continue;
            }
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
