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

#[derive(Default)]
pub(crate) struct Executor {
    pub(crate) busy: Arc<AtomicBool>,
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
        let task = Task {
            connection,
            permit,
            slot,
            completed,
            wake,
        };
        let Some(sender) = self.sender.get() else {
            drop(task);
            self.release(clients);
            return Err(io::ErrorKind::NotConnected.into());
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
    let (sender, receiver) = mpsc::sync_channel::<Task>(1);
    let shared = Arc::downgrade(waiters);
    #[cfg(test)]
    let worker_panic = tests::take_worker_panic();
    #[cfg(test)]
    let worker_idle = tests::take_worker_idle();
    std::thread::Builder::new()
        .name("nazo-lua".into())
        .spawn(move || {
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
                            let mut delivery = Delivery::remote(&waiters, task.wake.clone());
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
                                        task.slot,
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
    waiters
        .scripts
        .executor
        .sender
        .set(sender)
        .map_err(|_| io::Error::other("script execution worker already installed"))
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
