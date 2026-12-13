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
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[path = "work_affinity.rs"]
mod affinity;
use affinity::Affinity;

type Startup = Box<dyn FnOnce() -> io::Result<mpsc::SyncSender<Task>> + Send>;

#[derive(Default)]
pub(crate) struct Executor {
    pub(crate) busy: Arc<AtomicBool>,
    sender: OnceLock<mpsc::SyncSender<Task>>,
    startup: OnceLock<Mutex<Option<Startup>>>,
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
        self.sender.get().is_some() || self.startup.get().is_some()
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

    #[cold]
    fn start_sender(&self) -> io::Result<&mpsc::SyncSender<Task>> {
        let start = self
            .startup
            .get()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?
            .lock()
            .map_err(|_| io::Error::other("Lua startup state is poisoned"))?
            .take()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        // Only a claimed dispatch reaches this cold callback. Consume it
        // before invoking it; an error or unwind leaves a terminal owner.
        let sender = start()?;
        self.sender
            .set(sender)
            .map_err(|_| io::Error::other("script execution worker already installed"))?;
        Ok(self.sender.get().unwrap())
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
        let sender = match self.sender.get() {
            Some(sender) => sender,
            None => {
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.start_sender()))
                {
                    Ok(Ok(sender)) => sender,
                    Ok(Err(error)) => {
                        drop(task);
                        self.release(clients);
                        return Err(error);
                    }
                    Err(panic) => {
                        drop(task);
                        self.release(clients);
                        std::panic::resume_unwind(panic);
                    }
                }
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

pub(crate) fn install<E: EngineSource + Send + Sync + 'static>(
    db: Arc<E>,
    waiters: &Arc<Waiters>,
) -> io::Result<()> {
    if waiters.scripts.executor.configured() {
        return Err(io::Error::other(
            "script execution worker already installed",
        ));
    }
    // A pinned reactor must not choose the later Lua worker's CPU mask.
    // If capture fails, preserve the original eager kernel inheritance.
    let affinity = Affinity::capture().ok();
    let inherit_now = affinity.is_none();
    let shared = Arc::downgrade(waiters);
    #[cfg(test)]
    let worker_panic = tests::take_worker_panic();
    #[cfg(test)]
    let worker_idle = tests::take_worker_idle();
    let start = move || {
        let live = shared
            .upgrade()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        // Serialize first creation with the existing terminal stop. The
        // readiness handshake never enters a Source view or runs a script.
        live.shutdown.while_running(|| {
            let (sender, receiver) = mpsc::sync_channel::<Task>(1);
            let (initialized, ready) = mpsc::sync_channel(0);
            std::thread::Builder::new()
                .name("nazo-lua".into())
                .spawn(move || {
                    if let Err(error) = affinity.map_or(Ok(()), |affinity| affinity.apply()) {
                        drop(receiver);
                        let _ = initialized.send(Err(error));
                        return;
                    }
                    if initialized.send(Ok(())).is_err() {
                        return;
                    }
                    drop(initialized);
                    // Retain the accepted first Task outside the Source callback. If
                    // the Source fails before lending its view, the callback drops its
                    // Receiver before the outer failure path returns the Task.
                    let Ok(task) = receiver.recv() else {
                        return;
                    };
                    let mut first = Some(task);
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        db.with_engine(|db| {
                            let mut task = first.take().unwrap();
                            loop {
                                {
                                    let mut task = task;
                                    let Some(waiters) = shared.upgrade() else {
                                        break;
                                    };
                                    let mut delivery =
                                        Delivery::remote(&waiters, task.wake.clone());
                                    task.connection.script_worker = true;
                                    task.connection.script_offload = false;
                                    let result = std::panic::catch_unwind(
                                        std::panic::AssertUnwindSafe(|| {
                                            #[cfg(test)]
                                            if worker_panic.is_some() {
                                                panic!("test-only Lua worker panic");
                                            }
                                            task.connection.step_with_session(
                                                db,
                                                0,
                                                false,
                                                &mut delivery,
                                                task.slot,
                                            )
                                        }),
                                    );
                                    task.connection.script_worker = false;
                                    let (result, panic) = match result {
                                        Ok(result) => (result, None),
                                        Err(panic) => (
                                            Err(io::Error::other(
                                                "script execution worker terminated",
                                            )),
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
                                #[cfg(test)]
                                if worker_idle
                                    .as_ref()
                                    .is_some_and(|idle| idle.before_receive(&shared))
                                {
                                    break;
                                }
                                let Ok(next) = receiver.recv() else {
                                    break;
                                };
                                task = next;
                            }
                        });
                    }));
                    if let Some(mut task) = first {
                        // The uncalled callback already dropped its Receiver. Close
                        // admission before release, exactly as on a command panic.
                        if let Some(waiters) = shared.upgrade() {
                            task.connection.script_worker = false;
                            task.connection.script_offload = false;
                            task.completed.0.lock().unwrap().push(Finished {
                                slot: task.slot,
                                connection: task.connection,
                                permit: task.permit,
                                result: Err(io::Error::other("script execution worker terminated")),
                            });
                            waiters.scripts.executor.release(&waiters.clients);
                            task.wake.ready(task.slot);
                        }
                    }
                    if let Err(panic) = outcome {
                        std::panic::resume_unwind(panic);
                    }
                })?;
            ready.recv().map_err(io::Error::other)??;
            Ok(sender)
        })
    };
    let executor = &waiters.scripts.executor;
    if inherit_now {
        executor
            .sender
            .set(start()?)
            .map_err(|_| io::Error::other("script execution worker already installed"))
    } else {
        executor
            .startup
            .set(Mutex::new(Some(Box::new(start))))
            .map_err(|_| io::Error::other("script execution worker already configured"))
    }
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
