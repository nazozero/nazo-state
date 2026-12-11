//! One Lua execution owner per runtime. Network reactors hand over an entire
//! connection for one command; its socket and Session are never used by both
//! owners concurrently. The runtime's ordinary admission gate supplies the
//! data publication boundary and handles BUSY/KILL from every reactor.
use crate::{
    Connection,
    admission::Permit,
    engine::Engine,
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
    enabled: bool,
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
    pub(crate) fn configure(&mut self) {
        self.enabled = true;
    }

    pub(crate) fn configured(&self) -> bool {
        self.enabled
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

    fn sender_for<E: Engine + Send + Sync + 'static>(
        &self,
        db: &Arc<E>,
        waiters: &Arc<Waiters>,
    ) -> io::Result<&mpsc::SyncSender<Task>> {
        if let Some(sender) = self.sender.get() {
            return Ok(sender);
        }
        if !self.enabled {
            return Err(io::ErrorKind::NotConnected.into());
        }
        // The caller owns the runtime's single successful claim. It is not
        // released until this sender is published and the task is dispatched.
        self.sender
            .set(install(db.clone(), waiters)?)
            .map_err(|_| io::Error::other("script execution worker already installed"))?;
        Ok(self.sender.get().unwrap())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dispatch<E: Engine + Send + Sync + 'static>(
        &self,
        db: &Arc<E>,
        waiters: &Arc<Waiters>,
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
        self.sender_for(db, waiters)
            .and_then(|sender| {
                sender
                    .try_send(task)
                    .map_err(|error| io::Error::other(error.to_string()))
            })
            .inspect_err(|_| self.release(&waiters.clients))
    }
}

fn install<E: Engine + Send + Sync + 'static>(
    db: Arc<E>,
    waiters: &Arc<Waiters>,
) -> io::Result<mpsc::SyncSender<Task>> {
    let (sender, receiver) = mpsc::sync_channel::<Task>(1);
    let shared = Arc::downgrade(waiters);
    #[cfg(test)]
    tests::before_start()?;
    #[cfg(test)]
    let worker_panic = tests::take_worker_panic();
    std::thread::Builder::new()
        .name("nazo-lua".into())
        .spawn(move || {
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
                        .step_with_session(&*db, 0, false, &mut delivery, task.slot)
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
        })?;
    Ok(sender)
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
