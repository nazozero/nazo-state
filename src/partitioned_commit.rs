//! First-use worker affinity and single-owner WALs.
use crate::journal::Journal;
use crate::parallel_journal::{LANES, ParallelJournal, append_trailer};
use parking_lot::{Condvar, Mutex, MutexGuard};
use std::cell::Cell;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

// Each live caller pays this RMW once. Neither key ownership nor persisted
// sequencing depends on the worker mapping after a process restart.
static NEXT_WORKER: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static WORKER_LANE: Cell<usize> = Cell::new(NEXT_WORKER.fetch_add(1, Ordering::Relaxed) % LANES);
}

struct LaneState {
    journal: Option<Journal>,
    pending: Vec<Vec<u8>>,
    issued: u64,
    last_sequence: u64,
    completed: u64,
}

struct Lane {
    state: Mutex<LaneState>,
    ready: Condvar,
    durable_sequence: AtomicU64,
}

pub(crate) struct PartitionedCommitter {
    control: Mutex<ParallelJournal>,
    lanes: [Lane; LANES],
    sequence: AtomicU64,
    failed: AtomicBool,
    spill_busy: bool,
    follow_idle: bool,
}

impl PartitionedCommitter {
    pub(crate) fn open(
        path: &Path,
        replay: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<Self> {
        let (control, journals, recovered) = ParallelJournal::open(path, replay)?;
        let routing = std::env::var_os("NAZO_STUDY_IDLE_LANE");
        let mut histories = control.recovered_tails.into_iter();
        let lanes = journals.map(|journal| {
            let tail = histories.next().unwrap();
            Lane {
                state: Mutex::new(LaneState {
                    journal: Some(journal),
                    pending: Vec::new(),
                    issued: 0,
                    last_sequence: tail,
                    completed: 0,
                }),
                ready: Condvar::new(),
                durable_sequence: AtomicU64::new(tail.max(control.recovered_cutoff)),
            }
        });
        Ok(Self {
            control: Mutex::new(control),
            lanes,
            sequence: AtomicU64::new(recovered),
            failed: AtomicBool::new(false),
            spill_busy: matches!(
                routing.as_deref().and_then(|s| s.to_str()),
                Some("1" | "sticky")
            ),
            follow_idle: routing.as_deref() == Some(std::ffi::OsStr::new("sticky")),
        })
    }

    #[inline]
    pub(crate) fn is_failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    fn admit(&self, preferred: usize) -> (usize, MutexGuard<'_, LaneState>) {
        let home = self.lanes[preferred].state.lock();
        if self.spill_busy && home.journal.is_none() {
            for delta in 1..LANES {
                let other = (preferred + delta) % LANES;
                // Never block on a second lock. If all lanes are active,
                // keep the normal local FIFO and its natural batching.
                if let Some(state) = self.lanes[other].state.try_lock()
                    && state.journal.is_some()
                    && state.pending.is_empty()
                {
                    return (other, state);
                }
            }
        }
        (preferred, home)
    }

    pub(crate) fn append(&self, mut bytes: Vec<u8>) -> io::Result<()> {
        let preferred = WORKER_LANE.with(Cell::get);
        let (index, mut state) = self.admit(preferred);
        if self.follow_idle && index != preferred {
            WORKER_LANE.with(|lane| lane.set(index));
        }
        let lane = &self.lanes[index];
        self.healthy()?;
        // Under the local admission lock, every WAL receives strictly
        // increasing sequences. Data locks already order dependencies.
        // Sample before assigning the sequence. An independently completed
        // newer operation cannot become a backward dependency of this record.
        let prior = std::array::from_fn(|i| {
            if i == index {
                state.last_sequence
            } else {
                self.lanes[i].durable_sequence.load(Ordering::Acquire)
            }
        });
        let sequence = self
            .sequence
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
                old.checked_add(1)
            })
            .map_err(|_| {
                io::Error::other("commit sequence exhausted; close and reopen the store")
            })?
            + 1;
        append_trailer(&mut bytes, prior, sequence);
        state.last_sequence = sequence;
        state.pending.push(bytes);
        state.issued += 1; // A local issued count is bounded by the global sequence.
        let ticket = state.issued;

        loop {
            self.healthy()?;
            if state.completed >= ticket {
                return Ok(());
            }
            if let Some(journal) = state.journal.take() {
                let completed = state.issued;
                let batch_end = state.last_sequence;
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
                return leader.finish(result, completed, batch_end);
            }
            lane.ready.wait(&mut state);
        }
    }

    /// The caller holds all data shards, so no admitted operation is in flight.
    pub(crate) fn checkpoint(&self, payload: &[u8]) -> io::Result<()> {
        self.healthy()?;
        // Drop the mutex guards before the failure guard during unwinding.
        let mut failure = CheckpointFailure {
            owner: self,
            armed: false,
        };
        let mut control = self.control.lock();
        let mut states = self.lanes.each_ref().map(|lane| lane.state.lock());
        if states
            .iter()
            .any(|state| state.journal.is_none() || state.completed != state.issued)
        {
            return Err(io::Error::other("checkpoint requires idle commit lanes"));
        }
        failure.armed = true;
        let cutoff = self.sequence.load(Ordering::Relaxed);
        let journals = states
            .iter_mut()
            .map(|state| state.journal.as_mut().unwrap());
        let result = control.checkpoint(cutoff, payload, journals);
        if result.is_ok() {
            for (state, lane) in states.iter_mut().zip(&self.lanes) {
                state.last_sequence = cutoff;
                lane.durable_sequence.store(cutoff, Ordering::Release);
            }
            failure.armed = false;
        }
        result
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

    fn mark_failed(&self) -> bool {
        !self.failed.swap(true, Ordering::AcqRel)
    }

    fn wake_failed(&self) {
        for lane in &self.lanes {
            // Pair with each waiter under its lock to avoid a missed wake.
            let mut state = lane.state.lock();
            state.pending.clear();
            drop(state);
            lane.ready.notify_all();
        }
    }
}

struct Leadership<'a> {
    owner: &'a PartitionedCommitter,
    lane: &'a Lane,
    journal: Option<Journal>,
}

impl Leadership<'_> {
    fn finish(mut self, result: io::Result<()>, completed: u64, batch_end: u64) -> io::Result<()> {
        let mut state = self.lane.state.lock();
        let newly_failed = result.is_err() && self.owner.mark_failed();
        let result = result.and_then(|()| self.owner.healthy());
        if result.is_ok() {
            self.lane
                .durable_sequence
                .store(batch_end, Ordering::Release);
            state.completed = completed;
        }
        state.journal = self.journal.take();
        drop(state);
        if newly_failed {
            self.owner.wake_failed();
        } else {
            self.lane.ready.notify_all();
        }
        result
    }
}

impl Drop for Leadership<'_> {
    fn drop(&mut self) {
        if let Some(journal) = self.journal.take() {
            let newly_failed = self.owner.mark_failed();
            self.lane.state.lock().journal = Some(journal);
            if newly_failed {
                self.owner.wake_failed();
            } else {
                self.lane.ready.notify_all();
            }
        }
    }
}

struct CheckpointFailure<'a> {
    owner: &'a PartitionedCommitter,
    armed: bool,
}

impl Drop for CheckpointFailure<'_> {
    fn drop(&mut self) {
        if self.armed && self.owner.mark_failed() {
            self.owner.wake_failed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn idle_lane_can_take_an_independent_record_without_waiting_for_busy_home() {
        let directory =
            std::env::temp_dir().join(format!("nazo-spill-test-{}", std::process::id()));
        let mut owner = PartitionedCommitter::open(&directory, |_| Ok(())).unwrap();
        let home = WORKER_LANE.with(Cell::get);
        let parked = owner.lanes[home].state.lock().journal.take();
        owner.spill_busy = false;
        assert_eq!(owner.admit(home).0, home);
        owner.spill_busy = true;
        owner.follow_idle = true;
        let idle = (home + 1) % LANES;
        assert_eq!(owner.admit(home).0, idle);
        owner.append(vec![42]).unwrap();
        assert_eq!(WORKER_LANE.with(Cell::get), idle);
        owner.lanes[home].state.lock().journal = parked;
        assert_eq!(owner.admit(home).0, home);
        drop(owner);
        let mut records = Vec::new();
        let reopened = PartitionedCommitter::open(&directory, |data| {
            records.push(data.to_vec());
            Ok(())
        })
        .unwrap();
        assert_eq!(records, [vec![42]]);
        drop(reopened);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn other_lane_progresses_and_failure_wakes_waiters() {
        let directory =
            std::env::temp_dir().join(format!("nazo-worker-wal-failure-{}", std::process::id()));
        let owner = PartitionedCommitter::open(&directory, |_| Ok(())).unwrap();
        thread::scope(|scope| {
            let (route_tx, route_rx) = mpsc::channel();
            let (go_tx, go_rx) = mpsc::channel();
            let (sender, receiver) = mpsc::channel();
            let owner = &owner;
            scope.spawn(move || {
                route_tx.send(WORKER_LANE.with(Cell::get)).unwrap();
                go_rx.recv().unwrap();
                sender.send(owner.append(b"discarded".to_vec())).unwrap();
            });
            let waiting = route_rx.recv().unwrap();
            let working = WORKER_LANE.with(Cell::get);
            assert_ne!(waiting, working);
            let parked = owner.lanes[waiting].state.lock().journal.take().unwrap();
            go_tx.send(()).unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            while owner.lanes[waiting].state.lock().pending.is_empty() {
                assert!(Instant::now() < until, "worker request never queued");
                thread::yield_now();
            }
            owner.append(b"acknowledged".to_vec()).unwrap();
            assert!(receiver.try_recv().is_err());
            owner.lanes[working]
                .state
                .lock()
                .journal
                .as_mut()
                .unwrap()
                .fail_writes();
            assert!(owner.append(b"failed".to_vec()).is_err());
            assert!(
                receiver
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .is_err()
            );
            assert!(owner.append(b"not admitted".to_vec()).is_err());
            owner.lanes[waiting].state.lock().journal = Some(parked);
        });
        drop(owner);
        let mut replayed = Vec::new();
        let recovered = PartitionedCommitter::open(&directory, |bytes| {
            replayed.push(bytes.to_vec());
            Ok(())
        })
        .unwrap();
        drop(recovered);
        std::fs::remove_dir_all(directory).unwrap();
        assert_eq!(replayed, [b"acknowledged".to_vec()]);
    }
}
