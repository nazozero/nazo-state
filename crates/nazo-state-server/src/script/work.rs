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
        #[cfg(test)]
        owner_tests::before_claim(self.busy.load(Ordering::Acquire));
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

pub(crate) fn install<E: Engine + Send + Sync + 'static>(
    db: Arc<E>,
    waiters: &Arc<Waiters>,
) -> io::Result<()> {
    let (sender, receiver) = mpsc::sync_channel::<Task>(1);
    let shared = Arc::downgrade(waiters);
    #[cfg(test)]
    let worker_panic = tests::take_worker_panic();
    #[cfg(test)]
    let owner_probe = owner_tests::active();
    std::thread::Builder::new()
        .name("nazo-lua".into())
        .spawn(move || {
            #[cfg(test)]
            let _owner_lifetime = owner_probe.as_ref().map(|probe| probe.worker_lifetime());
            while let Ok(mut task) = receiver.recv() {
                let Some(waiters) = shared.upgrade() else {
                    break;
                };
                let mut delivery = Delivery::remote(&waiters, task.wake.clone());
                task.connection.script_worker = true;
                task.connection.script_offload = false;
                #[cfg(test)]
                if let Some(probe) = &owner_probe {
                    probe.worker_before(task.slot);
                }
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
                #[cfg(test)]
                if let Some(probe) = &owner_probe {
                    probe.published(
                        task.slot,
                        waiters.scripts.executor.busy.load(Ordering::Acquire),
                    );
                }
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

#[cfg(test)]
#[path = "owner_tests.rs"]
pub(crate) mod owner_tests;
