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

#[cfg(test)]
#[path = "../../tests/unit/durable/pipeline.rs"]
mod tests;

// Only the WAL owner samples completed syncs. Queue draining and the
// durable prefix are independent of this optional wait for more turns.
struct SyncWindow {
    short_left: u8,
    immediate: bool,
    max_immediate_peers: u16,
}

impl SyncWindow {
    const SHORT: Duration = Duration::from_micros(20);
    const LONG: Duration = Duration::from_micros(200);

    fn new(parallelism: usize) -> Self {
        Self {
            short_left: 1,
            immediate: false,
            // Leave room for the WAL owner and admission. A saturated peer
            // count cannot prove there is any scheduling headroom.
            max_immediate_peers: parallelism.min(MAX_GROUP).saturating_sub(2) as u16,
        }
    }

    fn observe(&mut self, elapsed: Duration) {
        self.immediate = elapsed < Self::SHORT;
        self.short_left = if elapsed < Duration::from_micros(100) {
            3
        } else {
            self.short_left.saturating_sub(1)
        };
    }

    fn duration(&self, peers: u16) -> Duration {
        // Small groups can still benefit from coalescing wakeups even
        // when the sync itself takes less than the short wait.
        if self.immediate && (6..=self.max_immediate_peers).contains(&peers) {
            Duration::ZERO
        } else if self.short_left != 0 {
            Self::SHORT
        } else {
            Self::LONG
        }
    }

    // Open connections can outlive a burst. Once the owner has been idle
    // for a full collection window, only current contention justifies a wait.
    fn contended(now: Instant, last_group: Option<Instant>, turns: u16, interleaved: bool) -> bool {
        turns > 1
            || interleaved
            || last_group.is_some_and(|end| now.duration_since(end) < Self::LONG)
    }

    // A parked connection can have input waiting on each group completion.
    // Coalesce a burst of these submissions, but do not delay a batch for
    // one pipelined client. Both budgets start at the original batch time.
    fn batch_window(&self, window: Duration, backlogged: usize) -> Duration {
        const BACKLOG_THRESHOLD: usize = 8;
        if self.immediate && window == Self::SHORT && backlogged >= BACKLOG_THRESHOLD {
            Duration::from_micros(70)
        } else {
            window
        }
    }
}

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
        commit::lanes::prepare(self.id);
    }

    pub fn new<const SYNC: bool>(store: Arc<PersistentStore<SYNC>>) -> io::Result<Self> {
        Self::start(store, false, true)
    }

    /// TCP buffered WAL. Periodic durability and reply timing are independent.
    pub fn buffered<const SYNC: bool>(
        store: Arc<PersistentStore<SYNC>>,
        everysec: bool,
        ack_after_write: bool,
    ) -> io::Result<Self> {
        if SYNC {
            return Self::new(store);
        }
        Self::start(store, everysec, ack_after_write)
    }

    fn start<const SYNC: bool>(
        store: Arc<PersistentStore<SYNC>>,
        everysec: bool,
        ack_after_write: bool,
    ) -> io::Result<Self> {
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
                // Completion callbacks run after I/O leadership has ended.
                // An unwinding owner must still close admission for all producers.
                let _owner = std::mem::DropGuard::new(journal, |journal| {
                    if thread::panicking() {
                        journal.fence();
                    }
                });
                let mut batch = Vec::new();
                let mut sync_window = SyncWindow::new(if SYNC {
                    thread::available_parallelism().map_or(0, usize::from)
                } else {
                    0
                });
                let mut last_group = None;
                let mut retry = None;
                let mut checkpoint = None;
                while let Some(first) = if retry.is_some() {
                    // Explicit fences and completion requests must not starve.
                    rx.try_recv().ok().or_else(|| retry.take())
                } else {
                    rx.recv().ok()
                } {
                    if first.turns == 0 {
                        let flag = wake.as_ref().expect("only buffered drains have no turns");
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
                    let control = first.cut.is_control();
                    let gather = SYNC && target > 1 && !control;
                    let interleaved = first.cut.interleaved;
                    let mut backlogged = usize::from(first.cut.backlogged);
                    let mut turns = first.turns;
                    batch.push(first);
                    if !control {
                        let window = sync_window.duration(target);
                        let start =
                            (gather && !window.is_zero())
                                .then(Instant::now)
                                .filter(|&now| {
                                    SyncWindow::contended(now, last_group, turns, interleaved)
                                });
                        while batch.len() < MAX_GROUP {
                            let next = if let Some(start) = start
                                && turns < target
                                && let Some(left) = sync_window
                                    .batch_window(window, backlogged)
                                    .checked_sub(start.elapsed())
                            {
                                rx.recv_timeout(left).ok()
                            } else {
                                rx.try_recv().ok()
                            };
                            let Some(next) = next else { break };
                            // A drain owns the NOTIFIED -> ACTIVE transition. Never
                            // consume it as a regular completion in this batch.
                            if next.turns == 0 {
                                retry = Some(next);
                                break;
                            }
                            let control = next.cut.is_control();
                            backlogged += usize::from(next.cut.backlogged);
                            turns = turns.saturating_add(next.turns);
                            batch.push(next);
                            if control {
                                break;
                            }
                        }
                    }

                    let mut max_plain = 0u64;
                    for req in &batch {
                        if !req.cut.is_control() {
                            max_plain = max_plain.max(req.cut.ticket);
                        }
                    }
                    let batch_res = if max_plain != 0 {
                        let mut sample = None;
                        let r = journal
                            .complete_visible(max_plain, SYNC.then_some(&mut sample))
                            .and_then(|()| store.healthy());
                        if let (Ok(()), Some(elapsed)) = (&r, sample) {
                            sync_window.observe(elapsed);
                        }
                        if r.is_err() {
                            journal.fence();
                        }
                        r.map_err(|_| io::ErrorKind::Other)
                    } else {
                        Ok(())
                    };
                    for mut request in batch.drain(..) {
                        let cut = request.cut;
                        let result = if !cut.is_control() {
                            batch_res
                        } else {
                            let r = (|| -> io::Result<()> {
                                if cut.checkpoint {
                                    journal.complete_visible(cut.ticket, None)?;
                                    CheckpointWorker::submit(
                                        &mut checkpoint,
                                        &store,
                                        &mut request,
                                    )?;
                                } else {
                                    journal.sync_through(cut.ticket)?;
                                }
                                store.healthy()
                            })();
                            if r.is_err() {
                                journal.fence();
                            }
                            r.map_err(|_| io::ErrorKind::Other)
                        };
                        if let Some(observer) = request.notify.take() {
                            observer(result)
                        }
                    }
                    last_group = (gather && turns > 1).then(Instant::now);
                }
                if let Some(worker) = checkpoint {
                    drop(worker.sender);
                    let _ = worker.thread.join();
                }
                // A reactor can exit before posting its final group or drain.
                // After disconnect there are no more port producers or waiters.
                // Append errors already fence the journal.
                let _ = journal.drain_visible();
            })?;
        Ok(Self {
            id,
            queued,
            sender: Some(tx),
            worker: Some(worker),
            periodic,
        })
    }
    /// Command turns hand the barrier to the WAL owner. A lifecycle thread
    /// (e.g. shutdown) has no turn and must drive the admitted prefix itself.
    pub fn barrier<const SYNC: bool>(&self, store: &PersistentStore<SYNC>) -> io::Result<()> {
        if store.journal.capturing() {
            return store.durability_barrier();
        }
        store.journal.sync_through(store.journal.issued())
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
                    turns: 0,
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
        store.journal.try_complete_visible(ticket)
    }
    /// A single completion covers a reactor turn through its last ticket.
    /// Connection counts and the pipelined hint guide batching only.
    pub fn submit_turns<const SYNC: bool>(
        &self,
        store: &PersistentStore<SYNC>,
        ticket: u64,
        turns: usize,
        peers: usize,
        pipelined: bool,
        notify: Completion,
    ) -> bool {
        let mut cut = Cut::for_ticket(ticket);
        cut.backlogged = pipelined;
        if !self.submit(cut, turns, peers, Some(notify)) {
            store.journal.fence();
            return false;
        }
        true
    }

    fn submit(&self, cut: Cut, turns: usize, peers: usize, notify: Option<Completion>) -> bool {
        let req = Request {
            cut,
            notify,
            peers: peers.min(MAX_GROUP) as u16,
            turns: turns.clamp(1, MAX_GROUP) as u16,
        };
        // A stopped owner has fenced the store. Dropping an undelivered
        // request notifies its waiter with BrokenPipe.
        self.sender.as_ref().unwrap().send(req).is_ok()
    }

    fn capture<R>(&self, run: impl FnOnce() -> R) -> (R, Cut) {
        commit::capture(self.id, run, |ticket| {
            // Only transfer the write obligation. Do not replay an aborted
            // control command or send a success reply.
            self.submit(Cut::for_ticket(ticket), 1, 0, None);
        })
    }

    pub fn turn_group<const SYNC: bool, T, R>(
        &self,
        store: &PersistentStore<SYNC>,
        context: &mut T,
        run: impl FnOnce(&mut T) -> R,
        notify: impl FnOnce(&mut T, &R) -> Option<Completion>,
    ) -> (R, u64, bool) {
        let (r, cut) = self.capture(|| run(context));
        if cut.is_control() {
            if !self.submit(cut, 1, 0, notify(context, &r)) {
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
        let (r, cut) = self.capture(|| run(context));
        let wait = cut.pending();
        if wait {
            let completion = notify(context, &r);
            self.submit(cut, 1, peers(), completion);
        }
        (r, wait)
    }
}
