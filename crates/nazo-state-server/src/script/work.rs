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

#[derive(Default)]
pub(crate) struct Executor {
    pub(crate) busy: Arc<AtomicBool>,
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
}

pub(crate) struct Finished {
    pub(crate) slot: usize,
    pub(crate) connection: Connection,
    pub(crate) permit: Option<Permit>,
    pub(crate) result: io::Result<bool>,
}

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
        let sender = self.sender.get().cloned();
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
        state.worker = Worker::Joined { failed };
        self.changed.notify_all();
        drop(state);
        // Publish before dropping a possible panic payload: no concurrent
        // joiner may remain stuck in Joining during error reporting.
        drop(result);
        joined_result(failed)
    }

    pub(crate) fn configured(&self) -> bool {
        self.sender.get().is_some()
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

    pub(crate) fn dispatch(
        &self,
        clients: &crate::client::Registry,
        connection: Connection,
        permit: Option<Permit>,
        slot: usize,
        completed: Arc<Completions>,
        wake: Arc<Wake>,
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
        let Some(sender) = self.sender.get() else {
            task.completion.armed = false;
            drop(task);
            clients.wake_waiting();
            return Err(io::ErrorKind::NotConnected.into());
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
        Err(io::Error::other("Lua execution worker panicked"))
    } else {
        Ok(())
    }
}

pub(crate) fn install<E: EngineSource + Send + Sync + 'static>(
    db: Arc<E>,
    waiters: &Arc<Waiters>,
) -> io::Result<()> {
    let executor = &waiters.scripts.executor;
    let mut state = executor
        .lifecycle
        .lock()
        .map_err(|_| io::Error::other("Lua owner state is poisoned"))?;
    if state.stop != Stop::Open {
        return Err(io::ErrorKind::NotConnected.into());
    }
    if !matches!(state.worker, Worker::Absent) || executor.sender.get().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "script execution worker already installed",
        ));
    }
    let (sender, receiver) = mpsc::sync_channel::<Message>(1);
    let shared = Arc::downgrade(waiters);
    #[cfg(test)]
    let worker_panic = tests::take_worker_panic();
    let worker = std::thread::Builder::new()
        .name("nazo-lua".into())
        .spawn(move || {
            db.with_engine(|db| {
                while let Ok(Message::Run(mut task)) = receiver.recv() {
                    let Some(waiters) = shared.upgrade() else {
                        break;
                    };
                    let mut delivery = Delivery::remote(&waiters, task.completion.wake.clone());
                    task.connection.script_worker = true;
                    task.connection.script_offload = false;
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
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
            });
        })?;
    state.worker = Worker::Running(worker);
    if let Err(sender) = executor.sender.set(sender) {
        // No task can use this unpublished channel. Stop its registered worker
        // and release the cold lock before joining even on publication failure.
        let _ = sender.try_send(Message::Stop);
        state.stop = Stop::Sent;
        executor.changed.notify_all();
        drop(state);
        executor.join()?;
        return Err(io::Error::other(
            "script execution worker already installed",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "work_lifecycle_tests.rs"]
mod lifecycle_tests;

#[cfg(test)]
#[path = "work_ownership_tests.rs"]
mod ownership_tests;
