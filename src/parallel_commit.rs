//! Two independent journals, one FIFO of already-ready complete transactions.
//!
//! A caller takes the entire queue when a journal becomes available. Each lane
//! writes and syncs using the same exclusive file description. A successful lane
//! releases only its own completed interval; there is no cross-lane ACK barrier.

use crate::journal::Journal;
use crate::parallel_journal::ParallelJournal;
use parking_lot::{Condvar, Mutex};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

struct State {
    control: Option<ParallelJournal>,
    lanes: [Option<Journal>; 2],
    pending: Vec<Vec<u8>>,
    next_ticket: u64,
    assigned: u64,
    completed: u64,
    // With two active lanes there can be only one hole before a completed
    // suffix: the earlier unfinished batch occupies the other lane.
    ahead: Option<(u64, u64)>,
}

impl State {
    fn contains(&self, ticket: u64) -> bool {
        ticket <= self.completed
            || self
                .ahead
                .is_some_and(|(lo, hi)| lo <= ticket && ticket <= hi)
    }

    fn complete(&mut self, lo: u64, hi: u64) {
        assert!(self.completed < lo && lo <= hi);
        if self.completed.checked_add(1) == Some(lo) {
            self.completed = hi;
            if let Some((next_lo, next_hi)) = self.ahead
                && hi.checked_add(1) == Some(next_lo)
            {
                self.completed = next_hi;
                self.ahead = None;
            }
        } else if let Some((ahead_lo, ahead_hi)) = self.ahead {
            assert_eq!(ahead_hi.checked_add(1), Some(lo));
            self.ahead = Some((ahead_lo, hi));
        } else {
            self.ahead = Some((lo, hi));
        }
    }
}

pub(crate) struct ParallelCommitter {
    state: Mutex<State>,
    ready: Condvar,
    failed: AtomicBool,
}

impl ParallelCommitter {
    pub(crate) fn open(
        path: &Path,
        replay: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<Self> {
        let (control, lanes, recovered) = ParallelJournal::open(path, replay)?;
        Ok(Self {
            state: Mutex::new(State {
                control: Some(control),
                lanes: lanes.map(Some),
                pending: Vec::new(),
                next_ticket: recovered,
                assigned: recovered,
                completed: recovered,
                ahead: None,
            }),
            ready: Condvar::new(),
            failed: AtomicBool::new(false),
        })
    }

    #[inline]
    pub(crate) fn is_failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    pub(crate) fn append(&self, mut payload: Vec<u8>) -> io::Result<()> {
        // Any buffer growth/copy belongs outside the shared admission mutex.
        payload.reserve(8);
        let mut state = self.state.lock();
        self.healthy()?;
        let ticket = state.next_ticket.checked_add(1).ok_or_else(|| {
            io::Error::other("commit ticket space exhausted; close and reopen the store")
        })?;
        // The ordering tag is inside the original CRC frame. Appending a tag
        // avoids moving the serialized transaction or adding another write.
        payload.extend_from_slice(&ticket.to_le_bytes());
        state.pending.push(payload);
        state.next_ticket = ticket;

        loop {
            self.healthy()?;
            if state.contains(ticket) {
                return Ok(());
            }
            // A waiting caller may already belong to another active batch. It
            // must not claim a later batch and acknowledge its own unfinished
            // transaction merely because that later batch completed.
            if ticket > state.assigned
                // A second sync consumes another device operation. While a
                // lane is busy, admit it only for two already-ready records;
                // when both lanes are idle, singleton work starts immediately.
                && (state.lanes.iter().all(Option::is_some) || state.pending.len() >= 2)
                && let Some(lane) = state.lanes.iter().position(Option::is_some)
            {
                let journal = state.lanes[lane].take().unwrap();
                let lo = state.assigned + 1;
                let hi = state.next_ticket;
                state.assigned = hi;
                let batch = std::mem::take(&mut state.pending);
                drop(state);
                let mut leader = Leadership {
                    owner: self,
                    lane,
                    journal: Some(journal),
                };
                let result = leader
                    .journal
                    .as_mut()
                    .unwrap()
                    .append_batch(batch.iter().map(Vec::as_slice));
                return leader.finish(result, lo, hi);
            }
            self.ready.wait(&mut state);
        }
    }

    /// The caller holds all store shards; no operation can be queued or in I/O.
    pub(crate) fn checkpoint(&self, payload: &[u8]) -> io::Result<()> {
        let mut state = self.state.lock();
        self.healthy()?;
        if state.lanes.iter().any(Option::is_none)
            || !state.pending.is_empty()
            || state.completed != state.next_ticket
            || state.ahead.is_some()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "checkpoint requires all store shards to be exclusively held",
            ));
        }
        let cutoff = state.completed;
        let mut guard = Checkpoint {
            owner: self,
            control: state.control.take(),
            lanes: Some(state.lanes.each_mut().map(|lane| lane.take().unwrap())),
        };
        drop(state);
        let result = guard.control.as_mut().unwrap().checkpoint(
            cutoff,
            payload,
            guard.lanes.as_mut().unwrap(),
        );
        guard.finish(result)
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

struct Leadership<'a> {
    owner: &'a ParallelCommitter,
    lane: usize,
    journal: Option<Journal>,
}

impl Leadership<'_> {
    fn finish(mut self, result: io::Result<()>, lo: u64, hi: u64) -> io::Result<()> {
        let mut state = self.owner.state.lock();
        let result = result.and_then(|()| self.owner.healthy());
        if result.is_err() {
            self.owner.failed.store(true, Ordering::Release);
            state.pending.clear();
        } else {
            state.complete(lo, hi);
        }
        state.lanes[self.lane] = self.journal.take();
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
            state.lanes[self.lane] = Some(journal);
            drop(state);
            self.owner.ready.notify_all();
        }
    }
}

struct Checkpoint<'a> {
    owner: &'a ParallelCommitter,
    control: Option<ParallelJournal>,
    lanes: Option<[Journal; 2]>,
}

impl Checkpoint<'_> {
    fn finish(mut self, result: io::Result<()>) -> io::Result<()> {
        let mut state = self.owner.state.lock();
        if result.is_err() {
            self.owner.failed.store(true, Ordering::Release);
        }
        state.control = self.control.take();
        state.lanes = self.lanes.take().unwrap().map(Some);
        drop(state);
        self.owner.ready.notify_all();
        result
    }
}

impl Drop for Checkpoint<'_> {
    fn drop(&mut self) {
        if let Some(lanes) = self.lanes.take() {
            self.owner.failed.store(true, Ordering::Release);
            let mut state = self.owner.state.lock();
            state.control = self.control.take();
            state.lanes = lanes.map(Some);
            drop(state);
            self.owner.ready.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::fs;
    use std::sync::{Arc, atomic::AtomicU64, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};

    fn state() -> State {
        State {
            control: None,
            lanes: [None, None],
            pending: Vec::new(),
            next_ticket: 0,
            assigned: 0,
            completed: 0,
            ahead: None,
        }
    }

    // Explore all admission/completion interleavings of six variable-size FIFO
    // batches with at most two outstanding I/Os. The independent set oracle
    // catches both premature completion and losing a completed suffix.
    #[test]
    fn two_lane_completion_matches_exact_set_for_all_schedules() {
        fn visit(
            assigned: usize,
            active: Vec<usize>,
            complete: BTreeSet<usize>,
            completed: u64,
            ahead: Option<(u64, u64)>,
        ) {
            const BATCHES: [(u64, u64); 6] = [(1, 1), (2, 4), (5, 6), (7, 7), (8, 11), (12, 13)];
            let mut s = state();
            s.completed = completed;
            s.ahead = ahead;
            for (index, &(lo, hi)) in BATCHES.iter().enumerate() {
                for ticket in lo..=hi {
                    assert_eq!(s.contains(ticket), complete.contains(&index));
                }
            }
            if assigned < BATCHES.len() && active.len() < 2 {
                let mut next = active.clone();
                next.push(assigned);
                visit(assigned + 1, next, complete.clone(), completed, ahead);
            }
            for &index in &active {
                let mut s = state();
                s.completed = completed;
                s.ahead = ahead;
                let (lo, hi) = BATCHES[index];
                s.complete(lo, hi);
                let mut next = complete.clone();
                next.insert(index);
                visit(
                    assigned,
                    active.iter().copied().filter(|i| *i != index).collect(),
                    next,
                    s.completed,
                    s.ahead,
                );
            }
        }
        visit(0, vec![], BTreeSet::new(), 0, None);
    }

    static NEXT: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn already_ready_transactions_share_one_lane_sync() {
        let directory = std::env::temp_dir().join(format!(
            "nazo-parallel-group-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let committer = Arc::new(ParallelCommitter::open(&directory, |_| Ok(())).unwrap());
        let lanes = committer.state.lock().lanes.each_mut().map(Option::take);
        let (sender, receiver) = mpsc::channel();
        let workers: Vec<_> = (0..8u64)
            .map(|id| {
                let c = Arc::clone(&committer);
                let sender = sender.clone();
                thread::spawn(move || sender.send(c.append(id.to_le_bytes().to_vec())).unwrap())
            })
            .collect();
        let until = Instant::now() + Duration::from_secs(10);
        while committer.state.lock().pending.len() != 8 {
            assert!(Instant::now() < until);
            thread::yield_now();
        }
        assert!(receiver.try_recv().is_err());
        let [first, second] = lanes;
        let before = first.as_ref().unwrap().sync_count();
        committer.state.lock().lanes[0] = first;
        committer.ready.notify_all();
        for _ in 0..8 {
            receiver
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .unwrap();
        }
        for worker in workers {
            worker.join().unwrap();
        }
        let mut s = committer.state.lock();
        assert_eq!(s.lanes[0].as_ref().unwrap().sync_count() - before, 1);
        assert_eq!(s.completed, 8);
        assert!(s.ahead.is_none());
        s.lanes[1] = second;
        drop(s);
        drop(committer);
        let mut replayed = BTreeSet::new();
        let recovered = ParallelCommitter::open(&directory, |bytes| {
            replayed.insert(u64::from_le_bytes(bytes.try_into().unwrap()));
            Ok(())
        })
        .unwrap();
        assert_eq!(replayed, (0..8u64).collect());
        drop(recovered);
        fs::remove_dir_all(directory).unwrap();
    }
}
