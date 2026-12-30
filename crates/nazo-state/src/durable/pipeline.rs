//! A single I/O owner per persistent TCP service. Completion cannot
//! overtake any previously admitted frame, even from another connection.
use super::PersistentStore;
use crate::commit::{self, Cut};
use crate::time::{Duration, Instant};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    thread,
};

// Only IDLE -> NOTIFIED posts a token. While the owner is appending,
// producers dirty its snapshot instead of scheduling another wakeup.
const IDLE: u8 = 0;
const ACTIVE: u8 = 1;
const NOTIFIED: u8 = 2;

type Completion = Box<dyn FnOnce(Result<(), io::ErrorKind>) + Send>;
const MAX_GROUP: usize = 256;

struct Request {
    cut: Cut,
    notify: Option<Completion>,
    peers: u16,
    turns: u16,
}
impl Drop for Request {
    fn drop(&mut self) {
        if let Some(notify) = self.notify.take() {
            notify(Err(io::ErrorKind::BrokenPipe))
        }
    }
}
// Created on first use. The WAL owner must remain available to drain
// producers while the checkpoint captures and syncs its replacement.
struct CheckpointWorker {
    sender: mpsc::Sender<Request>,
    thread: thread::JoinHandle<()>,
}

impl CheckpointWorker {
    #[cold]
    #[inline(never)]
    fn submit<const SYNC: bool>(
        slot: &mut Option<Self>,
        store: &Arc<PersistentStore<SYNC>>,
        request: &mut Request,
    ) -> io::Result<()> {
        let worker = match slot {
            Some(worker) => worker,
            None => slot.insert(Self::start(store.clone())?),
        };
        worker
            .sender
            .send(Request {
                cut: request.cut,
                peers: 0,
                turns: 1,
                notify: request.notify.take(),
            })
            .map_err(|_| io::Error::other("checkpoint worker stopped"))
    }

    #[cold]
    #[inline(never)]
    fn start<const SYNC: bool>(store: Arc<PersistentStore<SYNC>>) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel::<Request>();
        let thread = thread::Builder::new()
            .name("nazo-checkpoint".into())
            .spawn(move || {
                let mut retry_at = None;
                while let Ok(first) = receiver.recv() {
                    // Only requests already admitted before the first shard may share this cut.
                    let requests = std::iter::once(first)
                        .chain(receiver.try_iter())
                        .collect::<Vec<_>>();
                    let result = if retry_at.is_some_and(|t| Instant::now() < t) {
                        Err(io::ErrorKind::WouldBlock.into())
                    } else {
                        let result = store.online_checkpoint(false);
                        retry_at = result
                            .as_ref()
                            .err()
                            .filter(|e| e.kind() == io::ErrorKind::WouldBlock)
                            .map(|_| Instant::now() + Duration::from_secs(1));
                        result
                    };
                    if let Err(e) = &result
                        && e.kind() != io::ErrorKind::WouldBlock
                    {
                        store.journal.fence();
                    }
                    for mut request in requests {
                        if let Some(notify) = request.notify.take() {
                            notify(result.as_ref().map(|_| ()).map_err(io::Error::kind));
                        }
                    }
                }
            })?;
        Ok(Self { sender, thread })
    }
}

pub struct CommitPort {
    id: usize,
    queued: Option<Arc<AtomicU8>>,
    sender: Option<mpsc::Sender<Request>>,
    worker: Option<thread::JoinHandle<()>>,
    periodic: Option<(mpsc::Sender<()>, thread::JoinHandle<()>)>,
}
impl Drop for CommitPort {
    fn drop(&mut self) {
        if let Some((stop, handle)) = self.periodic.take() {
            drop(stop);
            let _ = handle.join();
        }
        drop(self.sender.take());
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
impl CommitPort {
    /// Allocate the worker mailbox before parsing the first (possibly large)
    /// request. Its lifetime must not pin transient request allocations.
    pub fn prepare_worker(&self) {
        commit::lanes::prepare();
    }

    pub fn new<const SYNC: bool>(store: Arc<PersistentStore<SYNC>>) -> io::Result<Option<Self>> {
        Self::start(store, false, true)
    }

    /// TCP buffered WAL. Periodic durability and reply timing are independent.
    pub fn buffered<const SYNC: bool>(
        store: Arc<PersistentStore<SYNC>>,
        everysec: bool,
        ack_after_write: bool,
    ) -> io::Result<Option<Self>> {
        if SYNC {
            return Self::new(store);
        }
        Self::start(store, everysec, ack_after_write)
    }

    fn start<const SYNC: bool>(
        store: Arc<PersistentStore<SYNC>>,
        everysec: bool,
        ack_after_write: bool,
    ) -> io::Result<Option<Self>> {
        let id = store.journal.identity();
        let (tx, rx) = mpsc::channel::<Request>();
        let queued = (!ack_after_write).then(|| Arc::new(AtomicU8::new(IDLE)));
        let wake = queued.clone();
        // Only everysec needs a timer. It never owns the append queue.
        let periodic = if everysec {
            let (stop, stopped) = mpsc::channel();
            let persistent = store.clone();
            let handle = thread::Builder::new()
                .name("nazo-sync".into())
                .spawn(move || {
                    let journal = &persistent.journal;
                    let period = Duration::from_secs(1);
                    let mut next = Instant::now() + period;
                    while let Err(mpsc::RecvTimeoutError::Timeout) =
                        stopped.recv_timeout(next.saturating_duration_since(Instant::now()))
                    {
                        next = Instant::now() + period;
                        if journal.sync_dirty().is_err() {
                            journal.fence();
                            break;
                        }
                    }
                })?;
            Some((stop, handle))
        } else {
            None
        };
        let worker = thread::Builder::new()
            .name("nazo-wal".into())
            .spawn(move || {
                let journal = &store.journal;
                let mut batch = Vec::new();
                // Gate the Plain-200 coalescing window on measured sync_data()
                // latency (min of last 3 real syncs to reject single preemption
                // spikes). High-sync storage keeps Plain-200 unchanged; low-sync
                // storage (< 100 us) switches to a 20 us micro-window that
                // eliminates the 200 us stall while preventing P99.9 tail spikes
                // from excessive single-turn splitting.
                const WINDOW: Duration = Duration::from_micros(200);
                const LOW_WINDOW: Duration = Duration::from_micros(20);
                const MIN_SYNC_FOR_WINDOW_NS: u64 = 100_000;
                let mut sync_samples = [0u64; 3];
                let mut sync_count: usize = 0;
                let mut contended = true;
                let mut retry = None;
                let mut checkpoint = None;
                while let Some(first) = if retry.is_some() {
                    // Explicit fences and completion requests must not starve.
                    rx.try_recv().ok().or_else(|| retry.take())
                } else {
                    rx.recv().ok()
                } {
                    if let Some(flag) = &wake
                        && first.peers == 0
                        && !first.cut.barrier
                        && first.notify.is_none()
                    {
                        flag.swap(ACTIVE, Ordering::AcqRel);
                        if journal.drain_visible().is_err() {
                            journal.fence();
                            break;
                        }
                        if flag
                            .compare_exchange(ACTIVE, IDLE, Ordering::AcqRel, Ordering::Acquire)
                            .is_err()
                        {
                            retry = Some(first);
                        }
                        continue;
                    }
                    let target = first.peers;
                    let gather = SYNC && target > 1 && !first.cut.barrier;
                    let interleaved = first.cut.interleaved;
                    let first_barrier = first.cut.barrier;
                    let mut turns = first.turns;
                    batch.push(first);
                    if !first_barrier {
                        let min_sync_ns = match sync_count {
                            0 => 0,
                            1 => sync_samples[0],
                            2 => sync_samples[0].min(sync_samples[1]),
                            _ => sync_samples[0].min(sync_samples[1]).min(sync_samples[2]),
                        };
                        let window = if min_sync_ns >= MIN_SYNC_FOR_WINDOW_NS {
                            WINDOW
                        } else {
                            LOW_WINDOW
                        };
                        let start = (gather && (contended || interleaved)).then(Instant::now);
                        while batch.len() < MAX_GROUP {
                            let next = if let Some(start) = start
                                && turns < target
                                && let Some(left) = window.checked_sub(start.elapsed())
                            {
                                rx.recv_timeout(left).ok()
                            } else {
                                rx.try_recv().ok()
                            };
                            let Some(next) = next else { break };
                            let control = next.cut.barrier;
                            turns = turns.saturating_add(next.turns);
                            batch.push(next);
                            if control {
                                break;
                            }
                        }
                    }

                    contended = !gather || turns > 1;
                    let mut max_plain = 0u64;
                    for req in &batch {
                        if !req.cut.barrier && !req.cut.checkpoint {
                            max_plain = max_plain.max(req.cut.ticket);
                        }
                    }
                    let batch_res = if max_plain != 0 {
                        if SYNC {
                            let _ = crate::journal::take_last_sync_ns();
                        }
                        let r = journal
                            .complete_visible(max_plain)
                            .and_then(|()| store.healthy());
                        if SYNC
                            && r.is_ok()
                            && let Some(ns) = crate::journal::take_last_sync_ns()
                        {
                            sync_samples[sync_count % 3] = ns;
                            sync_count = sync_count.saturating_add(1);
                        }
                        if r.is_err() {
                            journal.fence();
                        }
                        r
                    } else {
                        Ok(())
                    };
                    for mut request in batch.drain(..) {
                        let cut = request.cut;
                        let result = if !cut.barrier && !cut.checkpoint {
                            batch_res
                                .as_ref()
                                .map(|_| ())
                                .map_err(|e| io::Error::new(e.kind(), e.to_string()))
                        } else {
                            let r = (|| -> io::Result<()> {
                                journal.complete_visible(cut.ticket)?;
                                if cut.checkpoint {
                                    CheckpointWorker::submit(
                                        &mut checkpoint,
                                        &store,
                                        &mut request,
                                    )?;
                                } else if cut.barrier && !SYNC {
                                    journal.sync_through(cut.ticket)?;
                                }
                                store.healthy()
                            })();
                            if r.is_err() {
                                journal.fence();
                            }
                            r
                        };
                        if let Some(observer) = request.notify.take() {
                            observer(result.map_err(|_| io::ErrorKind::Other))
                        }
                    }
                }
                if let Some(worker) = checkpoint {
                    drop(worker.sender);
                    let _ = worker.thread.join();
                }
            })?;
        Ok(Some(Self {
            id,
            queued,
            sender: Some(tx),
            worker: Some(worker),
            periodic,
        }))
    }
    pub fn finish_local<const SYNC: bool>(&self, store: &PersistentStore<SYNC>) -> io::Result<()> {
        if self.queued.is_some() {
            let _ = commit::take_queued();
            store.healthy()?;
        } else {
            store.journal.finish_local()?;
        }
        Ok(())
    }

    pub fn drain_no_ack<const SYNC: bool>(&self, store: &PersistentStore<SYNC>) -> io::Result<()> {
        let Some(flag) = &self.queued else {
            return Ok(());
        };
        if store.journal.try_drain_local()? {
            return Ok(());
        }
        if flag.swap(NOTIFIED, Ordering::AcqRel) == IDLE
            && self
                .sender
                .as_ref()
                .unwrap()
                .send(Request {
                    cut: Cut::EMPTY,
                    notify: None,
                    peers: 0,
                    turns: 1,
                })
                .is_err()
        {
            store.journal.fence();
        }
        store.healthy()
    }
    /// For an admitted early turn, attempt the reply before waking the
    /// writer. The callback tells us whether this producer is alone and
    /// can append a small ready prefix itself. Even a failed send must
    /// hand its admitted frames to the writer.
    pub fn finish_buffered<const SYNC: bool>(
        &self,
        store: &PersistentStore<SYNC>,
        send_reply: impl FnOnce() -> io::Result<bool>,
    ) -> io::Result<bool> {
        if !SYNC && self.queued.is_some() && commit::can_reply_early() {
            let alone = send_reply();
            if matches!(alone, Ok(true)) {
                store.journal.finish_local()?;
            }
            self.finish_local(store)?;
            return alone.map(|_| true);
        }
        if self.queued.is_some() {
            self.finish_local(store)?;
        }
        Ok(false)
    }
    pub fn control_pending() -> bool {
        commit::control_pending()
    }
    pub fn pending() -> bool {
        commit::outstanding()
    }
    #[inline]
    pub fn is_ack_after_write(&self) -> bool {
        self.queued.is_none()
    }
    pub fn try_commit_group<const SYNC: bool>(
        &self,
        store: &PersistentStore<SYNC>,
        ticket: u64,
    ) -> io::Result<bool> {
        if ticket == 0 {
            store.healthy()?;
            return Ok(true);
        }
        store.journal.try_complete_visible(ticket)
    }
    pub fn submit_group_async<const SYNC: bool>(
        &self,
        store: &PersistentStore<SYNC>,
        ticket: u64,
        notify: Completion,
    ) -> bool {
        self.submit_turns(store, ticket, 1, 0, notify)
    }
    /// A single completion covers a reactor turn through its last ticket.
    /// The connection counts guide batching only.
    pub fn submit_turns<const SYNC: bool>(
        &self,
        store: &PersistentStore<SYNC>,
        ticket: u64,
        turns: usize,
        peers: usize,
        notify: Completion,
    ) -> bool {
        let req = Request {
            cut: Cut::for_ticket(ticket),
            notify: Some(notify),
            peers: peers.min(MAX_GROUP) as u16,
            turns: turns.clamp(1, MAX_GROUP) as u16,
        };
        if self.sender.as_ref().unwrap().send(req).is_err() {
            store.journal.fence();
            return false;
        }
        true
    }
    pub fn turn_group<const SYNC: bool, T, R>(
        &self,
        store: &PersistentStore<SYNC>,
        context: &mut T,
        run: impl FnOnce(&mut T) -> R,
        notify: impl FnOnce(&mut T, &R) -> Option<Completion>,
    ) -> (R, u64, bool) {
        let (r, cut) = commit::capture(self.id, || run(context));
        if cut.barrier || cut.checkpoint {
            let req = Request {
                cut,
                notify: notify(context, &r),
                peers: 0,
                turns: 1,
            };
            if self.sender.as_ref().unwrap().send(req).is_err() {
                store.journal.fence();
            }
            return (r, 0, true);
        }
        (r, cut.ticket, false)
    }
    pub fn turn<T, R>(
        &self,
        context: &mut T,
        peers: impl FnOnce() -> usize,
        run: impl FnOnce(&mut T) -> R,
        notify: impl FnOnce(&mut T, &R) -> Option<Completion>,
    ) -> (R, bool) {
        let (r, cut) = commit::capture(self.id, || run(context));
        let wait = cut.ticket != 0 || cut.barrier;
        if wait {
            let req = Request {
                cut,
                notify: notify(context, &r),
                peers: peers().min(MAX_GROUP) as u16,
                turns: 1,
            };
            let _ = self.sender.as_ref().unwrap().send(req);
        }
        (r, wait)
    }
}
