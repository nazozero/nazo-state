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
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[derive(Default)]
pub(crate) struct Executor {
    busy: OnceLock<Arc<AtomicBool>>,
    factory: OnceLock<Mutex<Option<Starter>>>,
    sender: OnceLock<mpsc::SyncSender<Task>>,
}

pub(crate) struct Finished {
    pub(crate) slot: usize,
    pub(crate) connection: Connection,
    pub(crate) permit: Option<Permit>,
    pub(crate) result: io::Result<bool>,
}

#[derive(Default)]
pub(crate) struct Completions(Mutex<Vec<Finished>>);

impl Completions {
    pub(crate) fn take(&self) -> Vec<Finished> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

struct Task {
    connection: Connection,
    permit: Option<Permit>,
    slot: usize,
    completed: Arc<Completions>,
    wake: Arc<Wake>,
}

impl Executor {
    pub(crate) fn configured(&self) -> bool {
        self.factory.get().is_some()
    }

    pub(crate) fn busy(&self) -> &Arc<AtomicBool> {
        self.busy.get_or_init(Default::default)
    }

    pub(crate) fn claim(&self) -> bool {
        self.busy()
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub(crate) fn release(&self, clients: &crate::client::Registry) {
        if let Some(busy) = self.busy.get() {
            busy.store(false, Ordering::Release);
        }
        clients.wake_waiting();
    }

    fn sender_for(&self) -> io::Result<&mpsc::SyncSender<Task>> {
        if let Some(sender) = self.sender.get() {
            return Ok(sender);
        }
        let factory = self.factory.get().ok_or(io::ErrorKind::NotConnected)?;
        let mut factory = factory.lock().unwrap();
        let shared = factory
            .as_ref()
            .ok_or(io::ErrorKind::NotConnected)?
            .shared
            .upgrade()
            .ok_or(io::ErrorKind::NotConnected)?;
        // This cold fence shares the terminal STOPPED publication mutex. A
        // standalone atomic read would still permit a check/start race.
        shared.shutdown.with_start(|| {
            let starter = factory.as_mut().ok_or(io::ErrorKind::NotConnected)?;
            // The successful claim is held across initialization and dispatch.
            // This cold mutex never participates in an already started dispatch.
            let source = starter.source.clone();
            let (sender, receiver) = mpsc::sync_channel(1);
            let context = WorkerContext {
                receiver,
                shared: starter.shared.clone(),
                #[cfg(test)]
                worker_panic: starter.worker_panic.take(),
            };
            #[cfg(test)]
            resource_tests::before_spawn()?;
            std::thread::Builder::new()
                .name("nazo-lua".into())
                .spawn(move || source.run(context))?;
            self.sender
                .set(sender)
                .map_err(|_| io::Error::other("script execution worker already installed"))?;
            // Only the worker now owns its source lease. In particular, a worker
            // panic must not leave an otherwise unused engine owned by this slot.
            *factory = None;
            Ok(self.sender.get().unwrap())
        })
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
        let task = Task {
            connection,
            permit,
            slot,
            completed,
            wake,
        };
        let sender = match self.sender_for() {
            Ok(sender) => sender,
            Err(error) => {
                drop(task);
                self.release(clients);
                return Err(error);
            }
        };
        match sender.try_send(task) {
            Ok(()) => Ok(()),
            Err(rejected) => {
                let error = io::Error::other(rejected.to_string());
                // The rejected task owns its socket and admission permit.
                // Return them before reopening admission and waking waiters.
                drop(rejected);
                self.release(clients);
                Err(error)
            }
        }
    }
}

// Type erasure is only at worker entry. The existing Arc allocation owns the
// native source; its borrowed View is still constructed inside that thread.
trait WorkerSource: Send + Sync {
    fn run(&self, context: WorkerContext);
}

struct Starter {
    source: Arc<dyn WorkerSource>,
    shared: Weak<Waiters>,
    #[cfg(test)]
    worker_panic: Option<tests::WorkerPanic>,
}

struct WorkerContext {
    receiver: mpsc::Receiver<Task>,
    shared: Weak<Waiters>,
    #[cfg(test)]
    worker_panic: Option<tests::WorkerPanic>,
}

impl<E: EngineSource + Send + Sync + 'static> WorkerSource for E {
    fn run(&self, context: WorkerContext) {
        let WorkerContext {
            receiver,
            shared,
            #[cfg(test)]
            worker_panic,
        } = context;
        self.with_engine(|db| {
            while let Ok(mut task) = receiver.recv() {
                let Some(waiters) = shared.upgrade() else {
                    break;
                };
                let mut delivery = Delivery::remote(&waiters, task.wake.clone());
                task.connection.script_worker = true;
                task.connection.script_offload = false;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    #[cfg(test)]
                    if worker_panic.is_some() {
                        panic!("test-only Lua worker panic");
                    }
                    task.connection
                        .step_with_session(db, 0, false, &mut delivery, task.slot)
                }));
                task.connection.script_worker = false;
                let (result, panic) = match result {
                    Ok(result) => (result, None),
                    Err(panic) => (
                        Err(io::Error::other("script execution worker terminated")),
                        Some(panic),
                    ),
                };
                task.completed.0.lock().unwrap().push(Finished {
                    slot: task.slot,
                    connection: task.connection,
                    permit: task.permit,
                    result,
                });
                if let Some(panic) = panic {
                    // Close admission while still owning the claim. Otherwise
                    // another reactor can enqueue a task after release, only
                    // for this receiver to discard it during unwinding.
                    drop(receiver);
                    waiters.scripts.executor.release(&waiters.clients);
                    task.wake.ready(task.slot);
                    #[cfg(test)]
                    if let Some(worker_panic) = &worker_panic {
                        worker_panic.before_unwind();
                    }
                    std::panic::resume_unwind(panic);
                }
                waiters.scripts.executor.release(&waiters.clients);
                task.wake.ready(task.slot);
            }
        });
    }
}

/// Register a native source without creating a Lua worker or its channel.
/// The same registration remains available after an OS thread-start failure.
pub(crate) fn install<E: EngineSource + Send + Sync + 'static>(
    db: Arc<E>,
    waiters: &Arc<Waiters>,
) -> io::Result<()> {
    let starter = Starter {
        source: db,
        shared: Arc::downgrade(waiters),
        #[cfg(test)]
        worker_panic: tests::take_worker_panic(),
    };
    waiters
        .scripts
        .executor
        .factory
        .set(Mutex::new(Some(starter)))
        .map_err(|_| io::Error::other("script execution worker already installed"))
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "work/resource_tests.rs"]
mod resource_tests;
