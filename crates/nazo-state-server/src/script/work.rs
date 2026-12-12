//! One Lua execution owner per runtime. Network reactors hand over an entire
//! connection for one command; its socket and Session are never used by both
//! owners concurrently. The runtime's ordinary admission gate supplies the
//! data publication boundary and handles BUSY/KILL from every reactor.
use crate::{
    Connection,
    admission::Permit,
    engine::EngineSource,
    session::{Delivery, Waiters, Wake},
};
use std::{
    io,
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle, ThreadId},
};

#[path = "work_affinity.rs"]
mod affinity;
use affinity::Affinity;

#[derive(Default)]
pub(crate) struct Executor {
    pub(crate) busy: Arc<AtomicBool>,
    configuration: OnceLock<Option<Affinity>>,
    sender: OnceLock<mpsc::SyncSender<Message>>,
    lifecycle: Mutex<Lifecycle>,
    changed: Condvar,
}

#[derive(Default, PartialEq, Eq)]
enum Stop {
    #[default]
    Open,
    Sending,
    Sent,
}

#[derive(Default)]
enum Worker {
    #[default]
    Absent,
    Running(JoinHandle<()>),
    Joining(ThreadId),
    Joined {
        failed: bool,
    },
}

impl Worker {
    fn is_current(&self) -> bool {
        let current = thread::current().id();
        match self {
            Self::Running(worker) => worker.thread().id() == current,
            Self::Joining(worker) => *worker == current,
            _ => false,
        }
    }
}

#[derive(Default)]
struct Lifecycle {
    stop: Stop,
    worker: Worker,
    startup: Startup,
}

#[derive(Default)]
enum Startup {
    #[default]
    Unstarted,
    Pending(mpsc::SyncSender<Message>),
    Finished {
        failed: bool,
    },
}

impl Startup {
    fn failed(&self) -> bool {
        matches!(self, Self::Finished { failed: true })
    }
}

// A creator which unwinds must close its unpublished mailbox and wake any
// terminal joiner. The actual thread always remains in Lifecycle.worker.
struct Starting<'a>(&'a Executor);

impl Drop for Starting<'_> {
    fn drop(&mut self) {
        let mut state = self
            .0
            .lifecycle
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if !matches!(state.startup, Startup::Pending(_)) {
            return;
        }
        let pending = std::mem::replace(&mut state.startup, Startup::Finished { failed: true });
        self.0.changed.notify_all();
        drop(state);
        drop(pending);
    }
}

pub(crate) struct Finished {
    pub(crate) slot: usize,
    pub(crate) connection: Connection,
    pub(crate) permit: Option<Permit>,
    pub(crate) result: io::Result<bool>,
}

// A completion transfers the existing connection inline, without another allocation.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Completion {
    Finished(Finished),
    Cancelled { slot: usize },
}

#[cfg(test)]
impl Completion {
    fn into_finished(self) -> Finished {
        match self {
            Self::Finished(finished) => finished,
            Self::Cancelled { slot } => panic!("unexpected cancelled Lua slot {slot}"),
        }
    }
}

#[derive(Default)]
pub(crate) struct Completions(Mutex<Vec<Completion>>);

impl Completions {
    pub(crate) fn take(&self) -> Vec<Completion> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

struct Claim {
    busy: Arc<AtomicBool>,
    armed: bool,
}

impl Claim {
    fn release(&mut self) {
        // Disarm before publishing availability: another reactor may already
        // claim the next generation before this Task's fields are destroyed.
        if std::mem::replace(&mut self.armed, false) {
            self.busy.store(false, Ordering::Release);
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.release();
    }
}

struct CompletionGuard {
    slot: usize,
    completed: Arc<Completions>,
    wake: Arc<Wake>,
    armed: bool,
}

impl Drop for CompletionGuard {
    fn drop(&mut self) {
        if std::mem::replace(&mut self.armed, false) {
            // Cleanup must survive poison without relaxing normal take/push.
            // This guard runs after the socket, Permit and unique claim drop.
            self.completed
                .0
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(Completion::Cancelled { slot: self.slot });
            self.wake.ready_terminal(self.slot);
        }
    }
}

struct Task {
    // Field declaration order is the cancellation protocol. Do not replace it
    // with a Task::drop body or destructure an abandoned Task into locals.
    connection: Connection,
    permit: Option<Permit>,
    claim: Claim,
    completion: CompletionGuard,
}

// Preserve Task field ownership and destruction order without boxing every dispatch.
#[allow(clippy::large_enum_variant)]
enum Message {
    Run(Task),
    Stop,
}

impl Executor {
    /// The terminal owner must kill Lua and stop/drain every dispatcher first.
    /// Closing command admission alone does not fence an earlier Lua offload.
    /// Neither this call nor join may hold guards needed by the worker.
    /// A failed SAVE must not call this irreversible boundary. An accepted
    /// task retains its normal completion; Stop follows it in the same queue.
    /// Disconnection already stops reception, but only join proves worker exit.
    #[cold]
    pub(crate) fn request_stop(&self) -> io::Result<()> {
        let mut state = self.lifecycle.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            if state.worker.is_current() {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Lua worker cannot stop its own receive loop",
                ));
            }
            match state.stop {
                Stop::Sent => return Ok(()),
                Stop::Sending => {
                    state = self.changed.wait(state).unwrap_or_else(|p| p.into_inner());
                }
                Stop::Open => break,
            }
        }
        state.stop = Stop::Sending;
        let sender = self.sender.get().cloned().or_else(|| match &state.startup {
            Startup::Pending(sender) => Some(sender.clone()),
            _ => None,
        });
        self.changed.notify_all();
        drop(state);
        // A queued task can occupy the single slot. Never wait for channel
        // capacity while holding the cold owner lock, or discard that task.
        if let Some(sender) = sender {
            let _ = sender.send(Message::Stop);
        }
        let mut state = self.lifecycle.lock().unwrap_or_else(|p| p.into_inner());
        state.stop = Stop::Sent;
        self.changed.notify_all();
        Ok(())
    }

    /// Join only from the terminal service owner, after request_stop. Other
    /// joiners wait for the same result; taking a handle is not completion.
    #[cold]
    pub(crate) fn join(&self) -> io::Result<()> {
        let mut state = self.lifecycle.lock().unwrap_or_else(|p| p.into_inner());
        let worker = loop {
            if state.worker.is_current() {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Lua worker cannot join itself",
                ));
            }
            match state.stop {
                Stop::Open => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Lua worker stop was not requested",
                    ));
                }
                Stop::Sending => {
                    state = self.changed.wait(state).unwrap_or_else(|p| p.into_inner());
                    continue;
                }
                Stop::Sent => {}
            }
            if matches!(state.startup, Startup::Pending(_)) {
                // The creator owns ready reception, but has already registered
                // the native handle. It finishes or its guard records failure.
                #[cfg(test)]
                start_tests::before_pending_join_wait();
                state = self.changed.wait(state).unwrap_or_else(|p| p.into_inner());
                continue;
            }
            match &state.worker {
                Worker::Absent => {
                    state.worker = Worker::Joined { failed: false };
                    return Ok(());
                }
                Worker::Joined { failed } => return joined_result(*failed),
                Worker::Joining(_) => {
                    #[cfg(test)]
                    lifecycle_tests::before_join_wait();
                    state = self.changed.wait(state).unwrap_or_else(|p| p.into_inner());
                }
                Worker::Running(worker) => {
                    let id = worker.thread().id();
                    let Worker::Running(worker) =
                        std::mem::replace(&mut state.worker, Worker::Joining(id))
                    else {
                        unreachable!();
                    };
                    self.changed.notify_all();
                    break worker;
                }
            }
        };
        drop(state);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| worker.join()));
        let failed = !matches!(&result, Ok(Ok(())));
        let mut state = self.lifecycle.lock().unwrap_or_else(|p| p.into_inner());
        let failed = failed || state.startup.failed();
        state.worker = Worker::Joined { failed };
        self.changed.notify_all();
        drop(state);
        // Publish before dropping a possible panic payload: no concurrent
        // joiner may remain stuck in Joining during error reporting.
        drop(result);
        joined_result(failed)
    }

    pub(crate) fn configured(&self) -> bool {
        self.configuration.get().is_some()
    }

    pub(crate) fn claim(&self) -> bool {
        self.busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(crate) fn release(&self, clients: &crate::client::Registry) {
        self.busy.store(false, Ordering::Release);
        clients.wake_waiting();
    }

    // These values have distinct ownership roles in the accepted Task protocol.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dispatch(
        &self,
        clients: &crate::client::Registry,
        connection: Connection,
        permit: Option<Permit>,
        slot: usize,
        completed: Arc<Completions>,
        wake: Arc<Wake>,
        start: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        let mut task = Task {
            connection,
            permit,
            claim: Claim {
                busy: self.busy.clone(),
                armed: true,
            },
            completion: CompletionGuard {
                slot,
                completed,
                wake,
                armed: true,
            },
        };
        let sender = match self.sender.get() {
            Some(sender) => sender,
            None => {
                // Only an unstarted Lua handoff invokes the borrowed typed
                // source callback. Warm dispatch keeps its original lookup.
                let started = std::panic::catch_unwind(std::panic::AssertUnwindSafe(start));
                let error = match started {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(error),
                    Err(panic) => {
                        task.completion.armed = false;
                        drop(task);
                        clients.wake_waiting();
                        std::panic::resume_unwind(panic);
                    }
                };
                if let Some(error) = error {
                    task.completion.armed = false;
                    drop(task);
                    clients.wake_waiting();
                    return Err(error);
                }
                let Some(sender) = self.sender.get() else {
                    task.completion.armed = false;
                    drop(task);
                    clients.wake_waiting();
                    return Err(io::ErrorKind::NotConnected.into());
                };
                sender
            }
        };
        match sender.try_send(Message::Run(task)) {
            Ok(()) => {
                #[cfg(test)]
                ownership_tests::accepted(slot);
                Ok(())
            }
            Err(mut rejected) => {
                match &mut rejected {
                    mpsc::TrySendError::Full(Message::Run(task))
                    | mpsc::TrySendError::Disconnected(Message::Run(task)) => {
                        // The dispatch caller still owns slot reclamation.
                        task.completion.armed = false;
                    }
                    _ => unreachable!("only Lua tasks are dispatched"),
                }
                let error = io::Error::other(rejected.to_string());
                // The rejected task owns its socket and admission permit.
                // Return them before reopening admission and waking waiters.
                drop(rejected);
                clients.wake_waiting();
                Err(error)
            }
        }
    }
}

fn joined_result(failed: bool) -> io::Result<()> {
    if failed {
        Err(io::Error::other("Lua execution worker or startup failed"))
    } else {
        Ok(())
    }
}

/// Register capability and placement at the original binding point. No source
/// lease, mailbox or worker is retained when placement capture succeeds.
pub(crate) fn configure<E: EngineSource + Send + Sync + 'static>(
    db: &Arc<E>,
    waiters: &Arc<Waiters>,
) -> io::Result<()> {
    let executor = &waiters.scripts.executor;
    let active = waiters
        .scripts
        .active
        .lock()
        .map_err(|_| io::Error::other("Lua active state is poisoned"))?;
    let state = executor
        .lifecycle
        .lock()
        .map_err(|_| io::Error::other("Lua owner state is poisoned"))?;
    if active.closed || state.stop != Stop::Open {
        return Err(io::ErrorKind::NotConnected.into());
    }
    if executor.configured() || !matches!(state.worker, Worker::Absent) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "script execution worker already configured",
        ));
    }
    // An unknown original mask cannot be inherited later from a pinned I/O
    // thread. Only this exceptional case keeps eager kernel inheritance here.
    let affinity = Affinity::capture().ok();
    let inherit_now = affinity.is_none();
    executor
        .configuration
        .set(affinity)
        .map_err(|_| io::Error::other("Lua worker configuration already published"))?;
    drop(state);
    drop(active);
    if inherit_now {
        ensure(db, waiters)?;
    }
    Ok(())
}

/// The borrowed typed source is supplied by the runtime which owns it. This
/// cold callback may run inside that caller's Source view, so it never joins
/// and never waits for the new worker to enter its own Source view.
#[cold]
pub(crate) fn ensure<E: EngineSource + Send + Sync + 'static>(
    db: &Arc<E>,
    waiters: &Arc<Waiters>,
) -> io::Result<()> {
    let executor = &waiters.scripts.executor;
    let affinity = executor
        .configuration
        .get()
        .copied()
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
    loop {
        // The existing permanent Lua fence orders every first spawn with
        // shutdown_terminal. Ordinary SCRIPT KILL does not close this gate.
        let active = waiters
            .scripts
            .active
            .lock()
            .map_err(|_| io::Error::other("Lua active state is poisoned"))?;
        let mut state = executor
            .lifecycle
            .lock()
            .map_err(|_| io::Error::other("Lua owner state is poisoned"))?;
        if active.closed || state.stop != Stop::Open {
            return Err(io::ErrorKind::NotConnected.into());
        }
        match &state.startup {
            Startup::Pending(_) => {
                drop(active);
                state = executor
                    .changed
                    .wait(state)
                    .map_err(|_| io::Error::other("Lua owner state is poisoned"))?;
                drop(state);
                continue;
            }
            Startup::Finished { failed: true } => {
                return Err(io::Error::other("Lua worker startup previously failed"));
            }
            Startup::Finished { failed: false } => {
                return executor
                    .sender
                    .get()
                    .map(|_| ())
                    .ok_or_else(|| io::ErrorKind::NotConnected.into());
            }
            Startup::Unstarted => {}
        }
        if !matches!(state.worker, Worker::Absent) || executor.sender.get().is_some() {
            return Err(io::Error::other("Lua worker ownership already published"));
        }
        #[cfg(test)]
        start_tests::before_spawn()?;
        let (sender, receiver) = mpsc::sync_channel::<Message>(1);
        let (initialized, ready) = mpsc::sync_channel::<io::Result<()>>(0);
        let db = Arc::clone(db);
        let shared = Arc::downgrade(waiters);
        #[cfg(test)]
        let worker_panic = tests::take_worker_panic();
        #[cfg(test)]
        let worker_idle = tests::take_worker_idle();
        #[cfg(test)]
        let initialize = start_tests::take_initialization();
        let worker = thread::Builder::new()
            .name("nazo-lua".into())
            .spawn(move || {
                // On initializer unwind, close reception before waking its
                // creator; release source ownership only after readiness closes.
                let db = db;
                let initialized = initialized;
                let receiver = receiver;
                let initialization = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if let Some(affinity) = affinity {
                        affinity.apply()?;
                    }
                    #[cfg(test)]
                    if let Some(initialize) = initialize {
                        initialize()?;
                    }
                    Ok(())
                }));
                match initialization {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        drop(receiver);
                        let _ = initialized.send(Err(error));
                        return;
                    }
                    Err(panic) => {
                        drop(receiver);
                        let _ =
                            initialized.send(Err(io::Error::other("Lua worker startup panicked")));
                        std::panic::resume_unwind(panic);
                    }
                }
                // No active/lifecycle lock is needed on this path. In
                // particular, the creator need not release its Source view.
                if initialized.send(Ok(())).is_err() {
                    return;
                }
                drop(initialized);
                db.with_engine(|db| {
                    loop {
                        {
                            let Ok(Message::Run(mut task)) = receiver.recv() else {
                                break;
                            };
                            let Some(waiters) = shared.upgrade() else {
                                break;
                            };
                            let mut delivery =
                                Delivery::remote(&waiters, task.completion.wake.clone());
                            task.connection.script_worker = true;
                            task.connection.script_offload = false;
                            let result =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    #[cfg(test)]
                                    if worker_panic.is_some() {
                                        panic!("test-only Lua worker panic");
                                    }
                                    task.connection.step_with_session(
                                        db,
                                        0,
                                        false,
                                        &mut delivery,
                                        task.completion.slot,
                                    )
                                }));
                            task.connection.script_worker = false;
                            let (result, panic) = match result {
                                Ok(result) => (result, None),
                                Err(panic) => (
                                    Err(io::Error::other("script execution worker terminated")),
                                    Some(panic),
                                ),
                            };
                            {
                                let mut completed = task.completion.completed.0.lock().unwrap();
                                completed.push(Completion::Finished(Finished {
                                    slot: task.completion.slot,
                                    connection: task.connection,
                                    permit: task.permit,
                                    result,
                                }));
                                task.completion.armed = false;
                            }
                            if let Some(panic) = panic {
                                // Close admission while still owning the claim. Otherwise
                                // another reactor can enqueue a task after release, only
                                // for this receiver to discard it during unwinding.
                                drop(receiver);
                                task.claim.release();
                                waiters.clients.wake_waiting();
                                task.completion.wake.ready(task.completion.slot);
                                #[cfg(test)]
                                if let Some(worker_panic) = &worker_panic {
                                    worker_panic.before_unwind();
                                }
                                std::panic::resume_unwind(panic);
                            }
                            task.claim.release();
                            waiters.clients.wake_waiting();
                            task.completion.wake.ready(task.completion.slot);
                        }
                        // End every task's owner scope before blocking again.
                        // Keep this boundary with slot-only cancellation too.
                        #[cfg(test)]
                        if worker_idle
                            .as_ref()
                            .is_some_and(|idle| idle.before_receive(&shared))
                        {
                            break;
                        }
                    }
                });
            })?;
        // The one original handle becomes owned before any startup wait.
        state.worker = Worker::Running(worker);
        state.startup = Startup::Pending(sender);
        executor.changed.notify_all();
        drop(state);
        drop(active);
        let starting = Starting(executor);
        let initialized = ready
            .recv()
            .unwrap_or_else(|_| Err(io::Error::other("Lua worker startup was cancelled")));
        #[cfg(test)]
        start_tests::after_ready();

        let active = waiters
            .scripts
            .active
            .lock()
            .map_err(|_| io::Error::other("Lua active state is poisoned"))?;
        let mut state = executor
            .lifecycle
            .lock()
            .map_err(|_| io::Error::other("Lua owner state is poisoned"))?;
        let failed = initialized.is_err();
        let Startup::Pending(sender) =
            std::mem::replace(&mut state.startup, Startup::Finished { failed })
        else {
            return Err(io::Error::other("Lua startup ownership was lost"));
        };
        let mut unpublished = Some(sender);
        let result = match initialized {
            Err(error) => Err(error),
            Ok(()) if active.closed || state.stop != Stop::Open => {
                Err(io::ErrorKind::NotConnected.into())
            }
            Ok(()) => match executor.sender.set(unpublished.take().unwrap()) {
                Ok(()) => Ok(()),
                Err(sender) => {
                    unpublished = Some(sender);
                    state.startup = Startup::Finished { failed: true };
                    Err(io::Error::other("Lua worker sender already published"))
                }
            },
        };
        executor.changed.notify_all();
        drop(state);
        drop(active);
        // A failed initialization keeps its handle for the terminal owner;
        // closing this unpublished mailbox cannot require a Source-scope join.
        drop(unpublished);
        drop(starting);
        return result;
    }
}

// Existing cold-owner controls explicitly request an eager worker. They still
// exercise the real typed startup path and native handle ownership.
#[cfg(test)]
fn install<E: EngineSource + Send + Sync + 'static>(
    db: Arc<E>,
    waiters: &Arc<Waiters>,
) -> io::Result<()> {
    configure(&db, waiters)?;
    ensure(&db, waiters)
}

// Direct channel controls do not initialize a source when no channel exists.
#[cfg(test)]
fn unavailable_start() -> io::Result<()> {
    Err(io::ErrorKind::NotConnected.into())
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "work_lifecycle_tests.rs"]
mod lifecycle_tests;

#[cfg(test)]
#[path = "work_ownership_tests.rs"]
pub(crate) mod ownership_tests;

#[cfg(test)]
#[path = "work_start_tests.rs"]
mod start_tests;
