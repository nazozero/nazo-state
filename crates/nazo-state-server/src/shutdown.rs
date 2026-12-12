//! Server lifecycle: quiesce writes, wait for replicas, flush, then stop owners.
use crate::{
    engine::EngineSource,
    resp::{self, Args},
    session::Waiters,
};
#[cfg(feature = "replication")]
use std::time::Duration;
use std::{
    io,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    thread::{JoinHandle, Thread},
    time::Instant,
};

const PREPARING: u8 = 0;
const WAITING: u8 = 1;
const FINISHING: u8 = 2;
const CANCELLED: u8 = 3;
const STOPPED: u8 = 4;
const OWNER_IDLE: u8 = 0;
const OWNER_PUBLISHED: u8 = 1;
const OWNER_CLOSED: u8 = 2;
const FAILURE: &str = "-ERR Errors trying to SHUTDOWN. Check logs.";

#[derive(Clone, Copy, Default)]
struct Flags {
    save: bool,
    nosave: bool,
    now: bool,
    force: bool,
}
struct Attempt {
    generation: u64,
    phase: AtomicU8,
    deadline: Mutex<Option<Instant>>,
}
type Execute = dyn Fn(Flags, Arc<Attempt>) + Send + Sync;

struct Worker {
    thread: Thread,
    handle: Option<JoinHandle<()>>,
}
#[derive(Default)]
struct State {
    active: Option<Arc<Attempt>>,
    pending: Option<(Flags, Arc<Attempt>)>,
    worker: Option<Worker>,
    closed: bool,
    joining: bool,
    join_failed: bool,
}
#[derive(Default)]
struct Owner {
    state: Mutex<State>,
    changed: Condvar,
}
impl Owner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    fn recover(&self) -> MutexGuard<'_, State> {
        // Teardown must retain its handle even after a cold controller panics.
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

#[derive(Default)]
pub(crate) struct Shutdown {
    owner: OnceLock<Arc<Owner>>,
    publication: AtomicU8,
    execute: OnceLock<Arc<Execute>>,
    stopped: AtomicBool,
    generation: AtomicU64,
    #[cfg(test)]
    before_publish: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    #[cfg(test)]
    after_close: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}
impl Drop for Shutdown {
    fn drop(&mut self) {
        // An unused idle owner must not leave a parked thread behind. Explicit
        // join, outside all service locks, remains the completion guarantee.
        if self.owner.get().is_some() {
            self.request_stop();
        }
    }
}
pub(crate) struct Wait(Arc<Attempt>);
impl Wait {
    pub(crate) fn poll(&self, out: &mut Vec<u8>) -> io::Result<bool> {
        match self.0.phase.load(Ordering::Acquire) {
            CANCELLED => {
                resp::error(out, FAILURE);
                Ok(true)
            }
            STOPPED => Err(io::ErrorKind::NotConnected.into()),
            _ => Ok(false),
        }
    }
}

impl Shutdown {
    fn owner(&self) -> &Arc<Owner> {
        self.owner.get().expect("shutdown owner precedes execution")
    }
    fn publish_owner(&self) -> io::Result<&Arc<Owner>> {
        if self.publication.load(Ordering::Acquire) == OWNER_CLOSED {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let owner = self.owner.get_or_init(Default::default);
        #[cfg(test)]
        {
            let checkpoint = self.before_publish.lock().unwrap().take();
            if let Some(checkpoint) = checkpoint {
                checkpoint();
            }
        }
        // Construct before publishing: a stop which observes PUBLISHED can
        // always find this owner. A stop which wins IDLE prevents this command
        // from entering the mailbox, even if construction is still in flight.
        match self.publication.compare_exchange(
            OWNER_IDLE,
            OWNER_PUBLISHED,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) | Err(OWNER_PUBLISHED) => Ok(owner),
            Err(_) => Err(io::ErrorKind::NotConnected.into()),
        }
    }
    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    pub(crate) fn finishing(&self) -> bool {
        self.owner.get().is_some_and(|owner| {
            owner.lock().active.as_ref().is_some_and(|attempt| {
                matches!(attempt.phase.load(Ordering::Acquire), FINISHING | STOPPED)
            })
        })
    }
    pub(crate) fn info(&self) -> String {
        let Some(owner) = self.owner.get() else {
            return String::new();
        };
        owner
            .lock()
            .active
            .as_ref()
            .and_then(|attempt| {
                attempt
                    .deadline
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .map(|deadline| {
                        format!(
                            "shutdown_in_milliseconds:{}\r\n",
                            deadline
                                .saturating_duration_since(Instant::now())
                                .as_millis()
                        )
                    })
            })
            .unwrap_or_default()
    }
    /// Permanently close the cold mailbox. A durability operation which already
    /// entered FINISHING completes normally; earlier stages cannot advance.
    pub(crate) fn request_stop(&self) {
        let _ = self.stop_owner();
    }
    fn stop_owner(&self) -> Option<&Arc<Owner>> {
        let previous = self.publication.swap(OWNER_CLOSED, Ordering::AcqRel);
        #[cfg(test)]
        {
            let checkpoint = self.after_close.lock().unwrap().take();
            if let Some(checkpoint) = checkpoint {
                checkpoint();
            }
        }
        if previous == OWNER_IDLE {
            return None;
        }
        // CLOSED alone does not mean the mailbox was closed under its lock:
        // another stopper may have only performed the swap. Finish that work
        // here too, so a concurrent join never depends on that caller resuming.
        let owner = self.owner.get()?;
        let worker = {
            let mut state = owner.recover();
            state.closed = true;
            if state.active.as_ref().is_some_and(|attempt| {
                matches!(
                    attempt.phase.load(Ordering::Acquire),
                    PREPARING | WAITING | CANCELLED
                )
            }) {
                state
                    .active
                    .take()
                    .unwrap()
                    .phase
                    .store(CANCELLED, Ordering::Release);
            }
            if let Some((_, attempt)) = state.pending.take() {
                attempt.phase.store(CANCELLED, Ordering::Release);
            }
            state.worker.as_ref().map(|worker| worker.thread.clone())
        };
        owner.changed.notify_all();
        if let Some(worker) = worker {
            worker.unpark();
        }
        Some(owner)
    }
    /// Join the one owner of every attempt, including cancelled generations.
    /// No active/admission/storage lock may be held by the caller.
    pub(crate) fn join(&self) -> io::Result<()> {
        let Some(owner) = self.stop_owner() else {
            return Ok(());
        };
        let handle = {
            let mut state = owner.recover();
            loop {
                // Keep the worker identity while another caller owns its handle:
                // a self-join must fail before waiting for that caller to finish.
                if state
                    .worker
                    .as_ref()
                    .is_some_and(|worker| worker.thread.id() == std::thread::current().id())
                {
                    return Err(io::Error::other("shutdown worker cannot join itself"));
                }
                if !state.joining {
                    break;
                }
                state = owner
                    .changed
                    .wait(state)
                    .unwrap_or_else(|error| error.into_inner());
            }
            let Some(handle) = state
                .worker
                .as_mut()
                .and_then(|worker| worker.handle.take())
            else {
                return Self::join_result(state.join_failed);
            };
            state.joining = true;
            handle
        };
        let joined = handle.join();
        let failed = joined.is_err();
        let mut state = owner.recover();
        state.worker = None;
        state.joining = false;
        state.join_failed |= failed;
        let result = Self::join_result(state.join_failed);
        drop(state);
        owner.changed.notify_all();
        // A payload destructor may unwind this caller only after every waiter
        // can observe the actual join and its sticky failure, outside all locks.
        drop(joined);
        result
    }
    fn join_result(failed: bool) -> io::Result<()> {
        if failed {
            Err(io::Error::other("shutdown worker panicked"))
        } else {
            Ok(())
        }
    }
    fn current(state: &State, attempt: &Arc<Attempt>) -> bool {
        !state.closed
            && state
                .active
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, attempt))
    }
    fn prepare(&self, shared: &Waiters, attempt: &Arc<Attempt>) -> bool {
        let state = self.owner().lock();
        if !Self::current(&state, attempt) || attempt.phase.load(Ordering::Acquire) != PREPARING {
            return false;
        }
        // Publish admission's generation under the same lock as cancellation,
        // before entering its separate control lock or waiting for activities.
        shared.clients.shutdown_request(attempt.generation);
        true
    }
    #[cfg(feature = "replication")]
    fn waiting(&self, attempt: &Arc<Attempt>, deadline: Instant) -> bool {
        let state = self.owner().lock();
        if !Self::current(&state, attempt) || attempt.phase.load(Ordering::Acquire) != PREPARING {
            return false;
        }
        *attempt
            .deadline
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(deadline);
        attempt.phase.store(WAITING, Ordering::Release);
        true
    }
    #[cfg(feature = "replication")]
    fn cancelled(&self, attempt: &Arc<Attempt>) -> bool {
        !Self::current(&self.owner().lock(), attempt)
    }
    fn start_finishing(&self, attempt: &Arc<Attempt>) -> bool {
        let state = self.owner().lock();
        if !Self::current(&state, attempt)
            || !matches!(attempt.phase.load(Ordering::Acquire), PREPARING | WAITING)
        {
            return false;
        }
        attempt.phase.store(FINISHING, Ordering::Release);
        true
    }
    pub(crate) fn command(
        self: &Arc<Self>,
        shared: &Waiters,
        a: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<Option<Wait>> {
        let mut flags = Flags::default();
        let mut abort = false;
        for arg in a.tail(1) {
            if arg.eq_ignore_ascii_case(b"SAVE") {
                flags.save = true;
            } else if arg.eq_ignore_ascii_case(b"NOSAVE") {
                flags.nosave = true;
            } else if arg.eq_ignore_ascii_case(b"NOW") {
                flags.now = true;
            } else if arg.eq_ignore_ascii_case(b"FORCE") {
                flags.force = true;
            } else if arg.eq_ignore_ascii_case(b"ABORT") {
                abort = true;
            } else {
                resp::error(out, "-ERR syntax error");
                return Ok(None);
            }
        }
        if flags.save && flags.nosave
            || abort && (flags.save || flags.nosave || flags.now || flags.force)
        {
            resp::error(out, "-ERR syntax error");
            return Ok(None);
        }
        if abort {
            let Some(owner) = self.owner.get() else {
                resp::error(out, "-ERR No shutdown in progress.");
                return Ok(None);
            };
            let mut state = owner.lock();
            if state
                .active
                .as_ref()
                .is_some_and(|attempt| attempt.phase.load(Ordering::Acquire) == WAITING)
            {
                state
                    .active
                    .take()
                    .unwrap()
                    .phase
                    .store(CANCELLED, Ordering::Release);
                let worker = state.worker.as_ref().map(|worker| worker.thread.clone());
                drop(state);
                if let Some(worker) = worker {
                    worker.unpark();
                }
                shared.clients.wake_waiting();
                out.extend_from_slice(resp::OK);
            } else {
                resp::error(out, "-ERR No shutdown in progress.");
            }
            return Ok(None);
        }
        if !flags.nosave
            && let Some(message) = shared.clients.script_busy_message()
        {
            resp::error(out, message);
            return Ok(None);
        }
        let Some(execute) = self.execute.get().cloned() else {
            resp::error(out, "-ERR SHUTDOWN requires a running server lifecycle");
            return Ok(None);
        };
        let owner = self.publish_owner()?;
        let mut state = owner.lock();
        if state.closed {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if let Some(attempt) = state.active.as_ref() {
            return Ok(Some(Wait(attempt.clone())));
        }
        let attempt = Arc::new(Attempt {
            generation: self.generation.fetch_add(1, Ordering::Relaxed) + 1,
            phase: AtomicU8::new(PREPARING),
            deadline: Mutex::new(None),
        });
        state.active = Some(attempt.clone());
        state.pending = Some((flags, attempt.clone()));
        if state.worker.is_none() {
            let worker_owner = owner.clone();
            match std::thread::Builder::new()
                .name("nazo-shutdown".into())
                .spawn(move || run(worker_owner, execute))
            {
                Ok(handle) => {
                    state.worker = Some(Worker {
                        thread: handle.thread().clone(),
                        handle: Some(handle),
                    });
                }
                Err(error) => {
                    state.active.take();
                    state.pending.take();
                    attempt.phase.store(CANCELLED, Ordering::Release);
                    return Err(error);
                }
            }
        }
        drop(state);
        owner.changed.notify_one();
        Ok(Some(Wait(attempt)))
    }
    fn finish(&self, shared: &Waiters, attempt: &Arc<Attempt>, result: io::Result<()>) {
        let mut state = self.owner().lock();
        if !state
            .active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, attempt))
        {
            return;
        }
        let failed = result.is_err();
        if failed {
            state.active.take();
            attempt.phase.store(CANCELLED, Ordering::Release);
        } else {
            attempt.phase.store(STOPPED, Ordering::Release);
            self.stopped.store(true, Ordering::Release);
            state.closed = true;
        }
        drop(state);
        if let Err(error) = result {
            eprintln!("shutdown: {error}");
        }
        if !failed {
            shared.clients.shutdown_close();
        }
        shared.clients.wake_waiting();
    }
}

fn run(owner: Arc<Owner>, execute: Arc<Execute>) {
    loop {
        let (flags, attempt) = {
            let mut state = owner.lock();
            loop {
                if state.closed {
                    return;
                }
                if let Some(pending) = state.pending.take() {
                    break pending;
                }
                state = owner.changed.wait(state).unwrap();
            }
        };
        // Only execution upgrades the source and Waiters. An idle worker retains
        // neither; ABORT's retired generation drops them before its successor.
        execute(flags, attempt);
    }
}

pub(crate) fn bind<E: EngineSource + Send + Sync + 'static>(
    db: &Arc<E>,
    shared: &Arc<Waiters>,
) -> io::Result<()> {
    let backend = Arc::downgrade(db);
    let waiters = Arc::downgrade(shared);
    shared
        .shutdown
        .execute
        .set(Arc::new(move |flags, attempt| {
            let (Some(db), Some(shared)) = (backend.upgrade(), waiters.upgrade()) else {
                return;
            };
            db.with_engine(|db| {
                let shutdown = &shared.shutdown;
                // Admission has its own generation so an aborted attempt cannot reopen
                // writes after another connection has already requested a new shutdown.
                if !shutdown.prepare(&shared, &attempt) {
                    return;
                }
                let busy = shared.clients.script_busy_message().is_some();
                if !busy {
                    shared
                        .clients
                        .shutdown_quiesce(db, attempt.generation, false);
                }
                let mut quiesced = !busy;
                let result = (|| -> io::Result<()> {
                    #[cfg(feature = "replication")]
                    let timeout = shared.persistence.options().shutdown_timeout;
                    #[cfg(feature = "replication")]
                    if !flags.now && timeout != 0 && !shared.primary.shutdown_ready() {
                        let deadline = Instant::now() + Duration::from_secs(timeout);
                        if !shutdown.waiting(&attempt, deadline) {
                            return Err(io::Error::other("shutdown aborted"));
                        }
                        shared.primary.getack();
                        shared.primary.flush_getack(&shared.clients);
                        loop {
                            if shutdown.cancelled(&attempt) {
                                return Err(io::Error::other("shutdown aborted"));
                            }
                            if shared.primary.shutdown_ready() || Instant::now() >= deadline {
                                break;
                            }
                            std::thread::park_timeout(Duration::from_millis(10));
                        }
                    }
                    // Linearize ABORT against the irreversible durability/exit stage.
                    if !shutdown.start_finishing(&attempt) {
                        return Err(io::Error::other("shutdown aborted"));
                    }
                    // NOSAVE may stop a write-producing Lua loop, but only after the
                    // grace period can no longer be aborted. ABORT preserves that loop.
                    if busy {
                        #[cfg(feature = "lua")]
                        shared.scripts.shutdown();
                    }
                    #[cfg(feature = "replication")]
                    shared.failover.abort(&shared);
                    shared
                        .clients
                        .shutdown_quiesce(db, attempt.generation, true);
                    quiesced = true;
                    let save = flags.save && !shared.sentinel_mode();
                    shared.persistence.shutdown(db, &shared, save, flags.force)
                })();
                let failed = result.is_err();
                if !failed {
                    // Persistence has released its history/storage guards. Keep
                    // terminal draining outside finish's active lock: a Lua
                    // owner can still hold control while checking finishing().
                    #[cfg(feature = "lua")]
                    shared.scripts.shutdown_terminal();
                    shared.clients.shutdown_terminal(db);
                    #[cfg(feature = "replication")]
                    shared.follower.revoke_receiver();
                }
                shutdown.finish(&shared, &attempt, result);
                if failed {
                    shared
                        .clients
                        .shutdown_resume(db, attempt.generation, quiesced);
                }
            });
        }))
        .map_err(|_| io::Error::other("shutdown already bound"))?;
    Ok(())
}

#[cfg(test)]
mod owner_tests;
