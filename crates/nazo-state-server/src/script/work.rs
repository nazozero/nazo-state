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
    pub(crate) busy: Arc<AtomicBool>,
    sender: OnceLock<mpsc::SyncSender<Task>>,
    context: OnceLock<Mutex<Option<Context>>>,
}

struct Context {
    source: Arc<dyn ScriptSource>,
    shared: Weak<Waiters>,
    affinity: Option<Affinity>,
}

trait ScriptSource: Send + Sync {
    fn start(
        self: Arc<Self>,
        shared: Weak<Waiters>,
        affinity: Option<Affinity>,
    ) -> io::Result<Started>;
}

struct Started {
    sender: mpsc::SyncSender<Task>,
    thread: std::thread::JoinHandle<()>,
}

#[derive(Clone, Copy)]
struct Affinity {
    #[cfg(target_os = "linux")]
    mask: libc::cpu_set_t,
}

impl Affinity {
    fn capture() -> io::Result<Self> {
        #[cfg(all(test, target_os = "linux"))]
        {
            if start_tests::take_capture_failure() {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
        }
        #[cfg(target_os = "linux")]
        let mask = {
            // cpu_set_t contains an integer bitset, for which all-zero is valid.
            let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
            // The pointer and size describe that live bitset; pid 0 is this
            // thread. Capture here, before runtime admission pins reactors.
            if unsafe { libc::sched_getaffinity(0, std::mem::size_of_val(&mask), &mut mask) } != 0 {
                return Err(io::Error::last_os_error());
            }
            mask
        };
        Ok(Self {
            #[cfg(target_os = "linux")]
            mask,
        })
    }

    fn apply(&self) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            let current = Self::capture()?;
            if unsafe { libc::CPU_EQUAL(&self.mask, &current.mask) } {
                return Ok(());
            }
            #[cfg(test)]
            {
                start_tests::before_affinity_set()?;
            }
            // Restore only the new worker thread. The creating reactor keeps
            // its own placement throughout startup and after a failed attempt.
            if unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&self.mask), &self.mask) }
                != 0
            {
                return Err(io::Error::last_os_error());
            }
            let restored = Self::capture()?;
            if !unsafe { libc::CPU_EQUAL(&self.mask, &restored.mask) } {
                return Err(io::Error::other(
                    "script execution worker could not restore runtime CPU affinity",
                ));
            }
        }
        Ok(())
    }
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
        self.sender.get().is_some() || self.context.get().is_some()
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
        let sender = match self.sender.get() {
            Some(sender) => sender,
            None => match self.start() {
                Ok(sender) => sender,
                Err(error) => {
                    drop(task);
                    self.release(clients);
                    return Err(error);
                }
            },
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

    fn start(&self) -> io::Result<&mpsc::SyncSender<Task>> {
        let context = self
            .context
            .get()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        let mut context = context.lock().unwrap();
        if let Some(sender) = self.sender.get() {
            return Ok(sender);
        }
        let shared = context
            .as_ref()
            .and_then(|context| context.shared.upgrade())
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        // Serializing with terminal shutdown also covers the startup handshake.
        // Neither this mutex nor the shutdown fence is used by warm dispatch.
        shared.shutdown.with_start(|| {
            let startup = context.as_ref().unwrap();
            let Started { sender, thread } = startup
                .source
                .clone()
                .start(startup.shared.clone(), startup.affinity)?;
            if let Err(sender) = self.sender.set(sender) {
                drop(sender);
                let _ = thread.join();
                return Err(io::Error::other(
                    "script execution worker already installed",
                ));
            }
            // Keep the source for a failed startup, but release this extra
            // lease once the worker owns it. A later panic must not pin an
            // otherwise unused source for the lifetime of Waiters.
            *context = None;
            drop(thread);
            Ok(self.sender.get().unwrap())
        })
    }
}

// Installing a source keeps the original Arc allocation and a weak runtime
// reference. The first claimed handoff starts the worker; ordinary commands do
// not clone the source or take an initialization lock.
pub(crate) fn install<E: EngineSource + Send + Sync + 'static>(
    db: Arc<E>,
    waiters: &Arc<Waiters>,
) -> io::Result<()> {
    let executor = &waiters.scripts.executor;
    if executor.configured() {
        return Err(io::Error::other(
            "script execution worker already installed",
        ));
    }
    // If the initial mask cannot be observed, keep the original eager
    // inheritance at this binding point. An unknown mask must not be deferred
    // until a potentially pinned reactor starts the thread.
    let affinity = Affinity::capture().ok();
    let inherit_now = affinity.is_none();
    executor
        .context
        .set(Mutex::new(Some(Context {
            source: db,
            shared: Arc::downgrade(waiters),
            affinity,
        })))
        .map_err(|_| io::Error::other("script execution worker already installed"))?;
    if inherit_now {
        // runtime::bind has not published Waiters. Return successfully only
        // once this worker has inherited the binding thread's mask and owns
        // the source; a later reactor never receives the unknown-mask case.
        executor.start()?;
    }
    Ok(())
}

impl<E: EngineSource + Send + Sync + 'static> ScriptSource for E {
    fn start(
        self: Arc<Self>,
        shared: Weak<Waiters>,
        affinity: Option<Affinity>,
    ) -> io::Result<Started> {
        let (sender, receiver) = mpsc::sync_channel::<Task>(1);
        let (initialized, ready) = mpsc::sync_channel::<io::Result<()>>(0);
        #[cfg(test)]
        let worker_panic = tests::take_worker_panic();
        #[cfg(test)]
        let start_failure = start_tests::take_start_failure();
        #[cfg(all(test, target_os = "linux"))]
        let affinity_probe = start_tests::take_affinity_probe();
        let worker = std::thread::Builder::new()
            .name("nazo-lua".into())
            .spawn(move || {
                #[cfg(all(test, target_os = "linux"))]
                let _affinity_probe = start_tests::install_affinity_probe(affinity_probe);
                let initialize = || {
                    if let Some(affinity) = affinity {
                        affinity.apply()?;
                    }
                    #[cfg(test)]
                    if start_failure.is_some() {
                        return Err(io::Error::other("test-only Lua worker startup failure"));
                    }
                    Ok(())
                };
                if let Err(error) = initialize() {
                    let _ = initialized.send(Err(error));
                    return;
                }
                self.with_engine(|db| {
                    if initialized.send(Ok(())).is_err() {
                        return;
                    }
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
                });
            })?;
        let startup = ready.recv().unwrap_or_else(|_| {
            Err(io::Error::other(
                "script execution worker exited during startup",
            ))
        });
        if let Err(error) = startup {
            // No Task has been sent. Reap a failed worker before allowing the
            // caller to release its claim and make another startup attempt.
            return match worker.join() {
                Ok(()) => Err(error),
                Err(_) => Err(io::Error::other(
                    "script execution worker panicked during startup",
                )),
            };
        }
        Ok(Started {
            sender,
            thread: worker,
        })
    }
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "work_start_tests.rs"]
mod start_tests;
