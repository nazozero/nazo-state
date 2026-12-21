//! A single I/O owner per persistent TCP service. Completion cannot
//! overtake any previously admitted frame, even from another connection.
use super::PersistentStore;
use crate::commit::{self, Cut};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

// Only IDLE -> NOTIFIED posts a token. While the owner is appending,
// producers dirty its snapshot instead of scheduling another wakeup.
const IDLE: u8 = 0;
const ACTIVE: u8 = 1;
const NOTIFIED: u8 = 2;

type Completion = Box<dyn FnOnce(Result<(), io::ErrorKind>) + Send>;
struct Request {
    cut: Cut,
    notify: Option<Completion>,
    peers: usize,
}
impl Request {
    fn wake_only(&self) -> bool {
        self.peers == 0 && !self.cut.barrier && !self.cut.checkpoint && self.notify.is_none()
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        if let Some(notify) = self.notify.take() {
            notify(Err(io::ErrorKind::BrokenPipe))
        }
    }
}
enum TimerEvent {
    Published,
    Stop,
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
        refresh: Option<&mpsc::Sender<TimerEvent>>,
        request: &mut Request,
    ) -> io::Result<()> {
        let worker = match slot {
            Some(worker) => worker,
            None => slot.insert(Self::start(store.clone(), refresh.cloned())?),
        };
        worker
            .sender
            .send(Request {
                cut: request.cut,
                peers: 0,
                notify: request.notify.take(),
            })
            .map_err(|_| io::Error::other("checkpoint worker stopped"))
    }

    #[cold]
    #[inline(never)]
    fn start<const SYNC: bool>(
        store: Arc<PersistentStore<SYNC>>,
        refresh: Option<mpsc::Sender<TimerEvent>>,
    ) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel::<Request>();
        let thread = thread::Builder::new()
            .name("nazo-checkpoint".into())
            .spawn(move || {
                while let Ok(first) = receiver.recv() {
                    // Only requests already admitted before the first shard may share this cut.
                    let requests = std::iter::once(first)
                        .chain(receiver.try_iter())
                        .collect::<Vec<_>>();
                    let result = store.online_checkpoint();
                    if result.is_ok()
                        && let Some(timer) = refresh.as_ref()
                    {
                        let _ = timer.send(TimerEvent::Published);
                    }
                    if let Err(e) = &result
                        && e.kind() != io::ErrorKind::WouldBlock
                    {
                        store.ordinary().fence();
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
    periodic: Option<(mpsc::Sender<TimerEvent>, thread::JoinHandle<()>)>,
}
impl Drop for CommitPort {
    fn drop(&mut self) {
        if let Some((stop, handle)) = self.periodic.take() {
            let _ = stop.send(TimerEvent::Stop);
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

    fn timer<const SYNC: bool>(
        persistent: Arc<PersistentStore<SYNC>>,
        stopped: mpsc::Receiver<TimerEvent>,
    ) -> io::Result<thread::JoinHandle<()>> {
        let handle = thread::Builder::new()
            .name("nazo-sync".into())
            .spawn(move || {
                let journal = persistent.ordinary();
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
        Ok(handle)
    }

    #[cfg(target_os = "linux")]
    fn rotation_timer<const SYNC: bool>(
        persistent: Arc<PersistentStore<SYNC>>,
        stopped: mpsc::Receiver<TimerEvent>,
    ) -> io::Result<thread::JoinHandle<()>> {
        persistent.ordinary().start_segments()?;
        let (tx, rx) = mpsc::sync_channel(3);
        let flusher = persistent.clone();
        let sync = thread::Builder::new()
            .name("nazo-sync".into())
            .spawn(move || {
                let wal = flusher.ordinary();
                for (file, through) in rx {
                    if wal.sealed_sync(file, through).is_err() {
                        wal.fence();
                        break;
                    }
                }
            })?;
        let handle = thread::Builder::new()
            .name("nazo-rotate".into())
            .spawn(move || {
                let wal = persistent.ordinary();
                let mut retire = crate::journal::segments::Retire::default();
                let mut deadline = Instant::now() + Duration::from_secs(1);
                let mut spare = None;
                let prepare_at = Instant::now() + Duration::from_millis(500);
                loop {
                    let next = if spare.is_none() {
                        prepare_at.min(deadline)
                    } else {
                        deadline
                    };
                    match stopped.recv_timeout(next.saturating_duration_since(Instant::now())) {
                        Ok(TimerEvent::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                            deadline = Instant::now() + Duration::from_secs(1);
                            if wal.rotate(&tx, &mut spare).is_err() {
                                wal.fence();
                                break;
                            }
                        }
                        _ => {}
                    }
                    if wal.prepare_spare(&mut retire, &mut spare).is_err() {
                        wal.fence();
                        break;
                    }
                }
                drop(tx);
                if sync.join().is_err() {
                    wal.fence();
                }
            })?;
        Ok(handle)
    }

    fn start<const SYNC: bool>(
        store: Arc<PersistentStore<SYNC>>,
        everysec: bool,
        ack_after_write: bool,
    ) -> io::Result<Option<Self>> {
        if !store.ordinary_wal() {
            if everysec || !ack_after_write {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "asynchronous policies require an ordinary WAL",
                ));
            }
            return Ok(None);
        }
        let id = store.ordinary().identity();
        let (tx, rx) = mpsc::channel::<Request>();
        let queued = (!ack_after_write).then(|| Arc::new(AtomicU8::new(IDLE)));
        let wake = queued.clone();
        // Only everysec needs a timer. It never owns the append queue.
        let segmented = cfg!(target_os = "linux")
            && everysec
            && std::env::var_os("NAZO_SEGMENT_EXPERIMENT").is_some_and(|v| v == "1");
        let periodic = if everysec {
            let (stop, stopped) = mpsc::channel();
            let persistent = store.clone();
            #[cfg(target_os = "linux")]
            if segmented {
                Some((stop, Self::rotation_timer(persistent, stopped)?))
            } else {
                Some((stop, Self::timer(persistent, stopped)?))
            }
            #[cfg(not(target_os = "linux"))]
            {
                Some((stop, Self::timer(persistent, stopped)?))
            }
        } else {
            None
        };
        let refresh = periodic
            .as_ref()
            .filter(|_| segmented)
            .map(|(s, _)| s.clone());
        let worker = thread::Builder::new()
            .name("nazo-wal".into())
            .spawn(move || {
                let journal = store.ordinary();
                let mut batch = Vec::new();
                // A newly concurrent burst gets one bounded chance to join.
                // Unrelated single-connection work cannot disable its first window.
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
                        && first.wake_only()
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
                    // One outstanding turn per connection. The connection count
                    // is only a hint, never a quorum or a durability boundary.
                    let target = first.peers.min(64);
                    let gather = SYNC && target > 1 && !first.cut.barrier;
                    contended |= first.cut.interleaved;
                    batch.push(first);
                    if gather {
                        // After a solitary turn, require actual fan-in before
                        // waiting again. Bound the whole window, not each arrival.
                        let start = Instant::now();
                        while batch.len() < target {
                            let next = if !contended && batch.len() == 1 {
                                rx.try_recv().ok()
                            } else {
                                Duration::from_micros(200)
                                    .checked_sub(start.elapsed())
                                    .and_then(|left| rx.recv_timeout(left).ok())
                            };
                            let Some(next) = next else { break };
                            let control = next.cut.barrier;
                            batch.push(next);
                            if control {
                                break;
                            }
                        }
                        contended = batch.len() > 1;
                    } else {
                        contended = true;
                    }
                    for mut request in batch.drain(..) {
                        let cut = request.cut;
                        let result = (|| -> io::Result<()> {
                            journal.complete_visible(cut.ticket)?;
                            if cut.checkpoint {
                                CheckpointWorker::submit(
                                    &mut checkpoint,
                                    &store,
                                    refresh.as_ref(),
                                    &mut request,
                                )?;
                            } else if cut.barrier && !SYNC {
                                journal.sync_through(cut.ticket)?;
                            }
                            store.healthy()
                        })();
                        if result.is_err() {
                            journal.fence();
                        }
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
        if store.ordinary_wal() {
            if let Some(flag) = &self.queued {
                if let Some(cut) = commit::take_queued() {
                    if flag.swap(NOTIFIED, Ordering::AcqRel) == IDLE
                        && self
                            .sender
                            .as_ref()
                            .unwrap()
                            .send(Request {
                                cut,
                                notify: None,
                                peers: 0,
                            })
                            .is_err()
                    {
                        store.ordinary().fence();
                    }
                    store.healthy()?;
                }
            } else {
                store.ordinary().finish_local()?;
            }
        }
        Ok(())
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
                store.ordinary().finish_local()?;
            }
            self.finish_local(store)?;
            return alone.map(|_| true);
        }
        self.finish_local(store)?;
        Ok(false)
    }
    pub fn control_pending() -> bool {
        commit::control_pending()
    }
    pub fn pending() -> bool {
        commit::outstanding()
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
            let _ = self.sender.as_ref().unwrap().send(Request {
                cut,
                notify: notify(context, &r),
                peers: peers(),
            });
        }
        (r, wait)
    }
}
