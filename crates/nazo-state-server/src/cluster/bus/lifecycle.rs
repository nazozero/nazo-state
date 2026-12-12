//! Dynamic handles remain owned through capture, native exit observation and
//! standard join. Fixed managers only participate in terminal join.
use crate::{
    admission::WakeStream,
    reaper::{Progress, Reclaim, Slot},
    session::Waiters,
    thread_exit::{ExitProbe, ExitWitness},
};
use std::{
    any::Any,
    io,
    net::Shutdown,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, TryLockError, Weak,
        atomic::{AtomicU8, Ordering},
    },
    thread::{self, JoinHandle, ThreadId},
    time::{Duration, Instant},
};

const STOP: u8 = 1;
const FAULT: u8 = 2;

enum Capture {
    Fixed,
    Pending,
    Ready(io::Result<ExitWitness>),
}

#[cfg(test)]
enum ProbeFailure {
    Unknown(io::Error),
    WrongOwner,
}

struct Worker {
    id: ThreadId,
    handle: Option<JoinHandle<()>>,
    panic: Option<Box<dyn Any + Send>>,
    capture: Capture,
    retired: bool,
}

#[derive(Default)]
struct Registry {
    started: bool,
    permanent: bool,
    wake: Option<WakeStream>,
    workers: Vec<Worker>,
    registered: bool,
    cursor: usize,
    fault: Option<io::Error>,
}

#[derive(Default)]
pub(in crate::cluster) struct Owner {
    stopped: AtomicU8,
    service: OnceLock<Weak<Waiters>>,
    registry: Mutex<Registry>,
    terminal: Mutex<bool>,
    #[cfg(test)]
    pub(super) accept_wait: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    #[cfg(test)]
    before_capture: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    #[cfg(test)]
    capture_error: Mutex<Option<io::Error>>,
    #[cfg(test)]
    probe_failure: Mutex<Option<ProbeFailure>>,
    #[cfg(test)]
    before_reset: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    #[cfg(test)]
    before_notify: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

pub(super) struct Startup<'a>(MutexGuard<'a, Registry>);

/// Borrow the fixed manager's existing Owner; no witness or extra Arc owner.
pub(super) struct PanicGuard<'a>(&'a Owner);
impl Drop for PanicGuard<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.stopped.fetch_or(FAULT, Ordering::Release);
            let wake = {
                let mut registry = self.0.registry.lock().unwrap_or_else(|e| e.into_inner());
                self.0.fault_locked(&mut registry, &mut None)
            };
            Owner::wake(wake);
        }
    }
}

/// One spawn permission under the original registry publication gate. A
/// capacity/duplicate rejection can discard it without activating the reaper.
pub(super) struct Launcher<'a> {
    tracked: Option<(&'a Arc<Owner>, &'a mut Registry)>,
}

impl Launcher<'_> {
    pub(super) fn spawn(
        self,
        name: &'static str,
        work: impl FnOnce() + Send + 'static,
    ) -> io::Result<JoinHandle<()>> {
        let Some((owner, registry)) = self.tracked else {
            // Only the original terminal/capacity fixtures construct this
            // branch. Production dynamic factories receive a tracked launcher.
            return super::spawn_worker(name, work);
        };
        owner.activate(registry)?;
        owner.check()?;
        let weak = Arc::downgrade(owner);
        super::spawn_worker(name, move || run_captured(weak, work))
    }

    #[cfg(test)]
    pub(super) fn untracked() -> Self {
        Self { tracked: None }
    }
}

struct Retirement {
    owner: Weak<Owner>,
    id: Option<ThreadId>,
    captured: bool,
}

impl Drop for Retirement {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.upgrade() {
            owner.retire(self.id, !self.captured || thread::panicking());
        }
    }
}

fn run_captured(owner: Weak<Owner>, work: impl FnOnce()) {
    // Establish cleanup before current()/capture can unwind. Worker cleanup
    // never takes terminal: that owner may already be joining this worker.
    let mut retirement = Retirement {
        owner,
        id: None,
        captured: false,
    };
    retirement.id = Some(thread::current().id());
    let Some(owner) = retirement.owner.upgrade() else {
        drop(work);
        return;
    };
    let witness = owner.capture();
    let captured = witness.is_ok();
    let run = owner.publish_capture(retirement.id.unwrap(), witness);
    retirement.captured = captured;
    drop(owner);
    if run {
        work();
    } else {
        // Even cancelled closure destructors run with the fault guard present.
        drop(work);
    }
}

impl Registry {
    fn reserve(&mut self) -> io::Result<()> {
        self.workers.try_reserve(1).map_err(io::Error::other)
    }

    fn publish(&mut self, handle: JoinHandle<()>, capture: Capture) {
        // Capacity is reserved before spawn; no fallible allocation separates
        // successful thread creation from publication under this same gate.
        self.workers.push(Worker {
            id: handle.thread().id(),
            handle: Some(handle),
            panic: None,
            capture,
            retired: false,
        });
    }
}

impl Startup<'_> {
    pub(super) fn spawn(
        &mut self,
        name: &'static str,
        work: impl FnOnce() + Send + 'static,
    ) -> io::Result<()> {
        self.0.reserve()?;
        let handle = super::spawn_worker(name, work)?;
        self.0.publish(handle, Capture::Fixed);
        Ok(())
    }
}

impl Owner {
    pub(super) fn panic_guard(&self) -> PanicGuard<'_> {
        PanicGuard(self)
    }

    pub(super) fn check(&self) -> io::Result<()> {
        if self.stopped.load(Ordering::Acquire) != 0 {
            Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "cluster bus is stopped",
            ))
        } else {
            Ok(())
        }
    }

    pub(in crate::cluster) fn bind_service(&self, shared: &Arc<Waiters>) -> io::Result<()> {
        let weak = Arc::downgrade(shared);
        match self.service.set(weak) {
            Ok(()) => Ok(()),
            Err(weak) if self.service.get().is_some_and(|bound| bound.ptr_eq(&weak)) => Ok(()),
            Err(_) => Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "cluster bus owner is already bound to another service",
            )),
        }
    }

    fn activate(self: &Arc<Self>, registry: &mut Registry) -> io::Result<()> {
        let shared = self.service.get().and_then(Weak::upgrade).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotConnected, "cluster service is gone")
        })?;
        if !registry.registered {
            let target: Arc<dyn Reclaim> = self.clone();
            shared
                .reaper
                .register(Slot::Cluster, Arc::downgrade(&target))?;
            registry.registered = true;
        }
        // Recheck scheduler closure before each new dynamic spawn. Errors at
        // this point own no new dynamic handle and can reject this attempt.
        shared.reaper.activate()
    }

    fn capture(&self) -> io::Result<ExitWitness> {
        #[cfg(test)]
        {
            let hook = self.before_capture.lock().unwrap().take();
            if let Some(hook) = hook {
                hook();
            }
            if let Some(error) = self.capture_error.lock().unwrap().take() {
                return Err(error);
            }
        }
        ExitWitness::capture()
    }

    fn probe(&self, witness: &ExitWitness, handle: &JoinHandle<()>) -> ExitProbe {
        #[cfg(test)]
        {
            let failure = self.probe_failure.lock().unwrap().take();
            if let Some(failure) = failure {
                return match failure {
                    ProbeFailure::Unknown(error) => ExitProbe::Unknown(error),
                    ProbeFailure::WrongOwner => ExitProbe::WrongOwner,
                };
            }
        }
        // Tests can inject only failure, never a fabricated Exited permission.
        witness.probe(handle)
    }

    pub(super) fn begin_start(&self, wake: WakeStream) -> io::Result<Startup<'_>> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| io::Error::other("cluster bus owner is poisoned"))?;
        self.check()?;
        if registry.started {
            return Err(io::Error::other("cluster bus is already started"));
        }
        registry.started = true;
        registry.wake = Some(wake);
        Ok(Startup(registry))
    }

    #[cfg(test)]
    pub(super) fn spawn(
        &self,
        launch: impl FnOnce() -> io::Result<Option<JoinHandle<()>>>,
    ) -> io::Result<()> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| io::Error::other("cluster bus owner is poisoned"))?;
        self.check()?;
        registry.reserve()?;
        if let Some(handle) = launch()? {
            registry.publish(handle, Capture::Fixed);
        }
        Ok(())
    }

    pub(super) fn spawn_dynamic(
        self: &Arc<Self>,
        launch: impl FnOnce(Launcher<'_>) -> io::Result<Option<JoinHandle<()>>>,
    ) -> io::Result<()> {
        let published = {
            let mut registry = self
                .registry
                .lock()
                .map_err(|_| io::Error::other("cluster bus owner is poisoned"))?;
            self.check()?;
            registry.reserve()?;
            let handle = launch(Launcher {
                tracked: Some((self, &mut registry)),
            })?;
            if let Some(handle) = handle {
                // Child capture waits for this same gate. After OS spawn no
                // fallible allocation separates the handle from its owner.
                registry.publish(handle, Capture::Pending);
                true
            } else {
                false
            }
        };
        if published {
            self.notify()?;
        }
        Ok(())
    }

    fn publish_capture(&self, id: ThreadId, witness: io::Result<ExitWitness>) -> bool {
        let failed = witness.is_err();
        if failed {
            self.stopped.fetch_or(FAULT, Ordering::Release);
        }
        let (run, wake) = {
            let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            let poisoned = self.registry.is_poisoned();
            let worker = registry
                .workers
                .iter_mut()
                .find(|worker| worker.id == id)
                .expect("owned cluster worker missing during capture");
            assert!(matches!(worker.capture, Capture::Pending));
            worker.capture = Capture::Ready(witness);
            let wake = if failed || poisoned {
                self.fault_locked(&mut registry, &mut None)
            } else {
                None
            };
            (!failed && self.stopped.load(Ordering::Acquire) == 0, wake)
        };
        Self::wake(wake);
        run
    }

    fn retire(&self, id: Option<ThreadId>, mut failed: bool) {
        if failed {
            self.stopped.fetch_or(FAULT, Ordering::Release);
        }
        let wake = {
            let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            failed |= self.registry.is_poisoned();
            if let Some(worker) = registry
                .workers
                .iter_mut()
                .find(|worker| Some(worker.id) == id)
            {
                worker.retired = true;
            } else {
                // IDs survive until actual native join, including when the
                // terminal caller has already taken the handle for that join.
                failed = true;
            }
            if failed {
                self.fault_locked(&mut registry, &mut None)
            } else {
                None
            }
        };
        Self::wake(wake);
        if !failed {
            let _ = self.notify();
        }
    }

    fn notify(&self) -> io::Result<()> {
        {
            let registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            if registry.permanent {
                return Ok(());
            }
        }
        #[cfg(test)]
        {
            let hook = self.before_notify.lock().unwrap().take();
            if let Some(hook) = hook {
                hook();
            }
        }
        let result = self
            .service
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "cluster service is gone"))
            .and_then(|shared| shared.reaper.notify(Slot::Cluster));
        match result {
            Ok(()) => Ok(()),
            Err(error) => self.notification_failed(error),
        }
    }

    fn notification_failed(&self, error: io::Error) -> io::Result<()> {
        let mut error = Some(error);
        let wake = {
            let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            // Stop may have won after notify's initial check. Only permanent
            // seal excuses the scheduler's closed result; recheck under gate.
            if registry.permanent && error.as_ref().unwrap().kind() == io::ErrorKind::NotConnected {
                drop(registry);
                return Ok(());
            }
            self.fault_locked(&mut registry, &mut error)
        };
        Self::wake(wake);
        // A repeated error is destroyed outside registry/work/terminal locks.
        drop(error);
        Err(io::Error::other("cluster cold reaper notification failed"))
    }

    fn fault_locked(
        &self,
        registry: &mut Registry,
        error: &mut Option<io::Error>,
    ) -> Option<WakeStream> {
        self.stopped.fetch_or(FAULT, Ordering::Release);
        registry.permanent = true;
        if registry.fault.is_none() {
            registry.fault = error.take();
        }
        for worker in &registry.workers {
            if let Some(handle) = &worker.handle {
                handle.thread().unpark();
            }
        }
        registry.wake.take()
    }

    fn wake(wake: Option<WakeStream>) {
        if let Some(wake) = wake {
            let _ = wake.shutdown(Shutdown::Both);
        }
    }

    pub(super) fn pause(&self, duration: Duration) -> io::Result<()> {
        let deadline = Instant::now() + duration;
        loop {
            self.check()?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(());
            }
            // Unrelated/spurious unparks must not accelerate gossip cadence.
            thread::park_timeout(remaining);
        }
    }

    /// Close new spawn admission and wake parked/accepting owners. Current
    /// blocking I/O retains its original timeout; wire boundaries observe stop.
    /// This never joins and never takes cluster/history/control/storage locks.
    pub(in crate::cluster) fn request_stop(&self) {
        self.cancel(true);
    }

    fn cancel(&self, permanent: bool) {
        let wake = {
            let mut registry = self
                .registry
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            registry.permanent |= permanent;
            self.stopped.fetch_or(STOP, Ordering::Release);
            for worker in &registry.workers {
                if let Some(handle) = &worker.handle {
                    handle.thread().unpark();
                }
            }
            registry.wake.take()
        };
        if let Some(wake) = wake {
            let _ = wake.shutdown(Shutdown::Both);
        }
    }

    /// External service owner only, after permanent service admission/drain,
    /// without activity, Exclusive, history, apply, state or storage guards.
    /// Follow the service's producer dependency order: join the failover
    /// producer before permanently stopping its follower consumer. A failed
    /// SAVE must not call this API. Success proves native joins and TLS exit.
    pub(in crate::cluster) fn join(&self) -> io::Result<()> {
        self.finish(true)
    }

    /// Pre-service startup rollback only. Cleanly joined failed activation may
    /// retry; a concurrent permanent stop, panic or poison can never be reset.
    pub(super) fn rollback_start(&self) -> io::Result<()> {
        self.finish(false)
    }

    fn finish(&self, permanent: bool) -> io::Result<()> {
        // current() can be unavailable during late TLS teardown on some targets.
        // Fail closed before locks in unwind builds; no abort recovery is claimed.
        let current = catch_unwind(|| thread::current().id())
            .map_err(|_| io::Error::other("cluster join caller identity unavailable"))?;
        {
            // Synchronize with spawn -> publication before waiting on terminal.
            let registry = self
                .registry
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if registry.workers.iter().any(|worker| worker.id == current) {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "cluster worker cannot join itself",
                ));
            }
        }
        self.cancel(permanent);
        let mut failed = self.terminal.lock().unwrap_or_else(|poison| {
            let mut failed = poison.into_inner();
            *failed = true;
            failed
        });
        *failed |= self.registry.is_poisoned() || self.stopped.load(Ordering::Acquire) & FAULT != 0;
        let count = self
            .registry
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .workers
            .len();
        for index in 0..count {
            let handle = self
                .registry
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .workers[index]
                .handle
                .take();
            if let Some(handle) = handle {
                // No spawn/registry or work lock is held across a native join.
                // Keep all IDs until all joins complete, including TLS cleanup.
                if let Err(payload) = handle.join() {
                    *failed = true;
                    self.registry
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner())
                        .workers[index]
                        .panic = Some(payload);
                }
            }
        }
        let completed = {
            let mut registry = self.registry.lock().unwrap_or_else(|poison| {
                *failed = true;
                poison.into_inner()
            });
            let completed = (std::mem::take(&mut registry.workers), registry.fault.take());
            registry.cursor = 0;
            *failed |= self.stopped.load(Ordering::Acquire) & FAULT != 0;
            // The same publication gate serializes this reset with permanent
            // stop. Native joins are complete; a fresh attempt may now publish
            // new handles. Public stop/join never clears this permanent bit.
            if !permanent && !registry.permanent && !*failed {
                registry.started = false;
                #[cfg(test)]
                {
                    let hook = self.before_reset.lock().unwrap().take();
                    if let Some(hook) = hook {
                        hook();
                    }
                }
                // A fault writer need not be a joined worker. Its monotonic
                // seal must survive a concurrent clean startup rollback.
                let previous = self.stopped.fetch_and(!STOP, Ordering::Release);
                *failed |= previous & FAULT != 0;
                registry.permanent |= previous & FAULT != 0;
            }
            completed
        };
        let panicked = *failed;
        drop(failed);
        // Payload destructors can panic or reenter this owner. Native joins and
        // locks are complete, but arbitrary payload resources are NOT promised
        // released by another caller's concurrent sticky-error return.
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(completed))) {
            std::panic::resume_unwind(payload);
        }
        if panicked {
            Err(io::Error::other("cluster worker or terminal owner failed"))
        } else {
            Ok(())
        }
    }
}

impl Reclaim for Owner {
    fn reclaim(&self) -> Progress {
        let mut failed = match self.terminal.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => return Progress::Pending,
            Err(TryLockError::Poisoned(poison)) => {
                let mut guard = poison.into_inner();
                *guard = true;
                let wake = {
                    let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
                    self.fault_locked(&mut registry, &mut None)
                };
                Self::wake(wake);
                return Progress::Idle;
            }
        };
        // One callback visits at most its initial population. Cursor rotation
        // gives other module callbacks a turn even during continuing churn.
        let budget = self
            .registry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .workers
            .len();
        for _ in 0..budget {
            let selected = {
                let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
                if self.registry.is_poisoned() {
                    *failed = true;
                    let wake = self.fault_locked(&mut registry, &mut None);
                    drop(registry);
                    Self::wake(wake);
                    return Progress::Idle;
                }
                let flags = self.stopped.load(Ordering::Acquire);
                if flags != 0 {
                    *failed |= flags & FAULT != 0;
                    return Progress::Idle;
                }
                if registry.workers.is_empty() {
                    return Progress::Idle;
                }
                let index = registry.cursor % registry.workers.len();
                registry.cursor = (index + 1) % registry.workers.len();
                let worker = &mut registry.workers[index];
                match &worker.capture {
                    Capture::Fixed | Capture::Pending => None,
                    Capture::Ready(Err(_)) => {
                        *failed = true;
                        let wake = self.fault_locked(&mut registry, &mut None);
                        drop(registry);
                        Self::wake(wake);
                        return Progress::Idle;
                    }
                    Capture::Ready(Ok(_)) if !worker.retired => None,
                    Capture::Ready(Ok(witness)) => {
                        let handle = worker
                            .handle
                            .as_ref()
                            .expect("cold cluster handle already consumed");
                        match self.probe(witness, handle) {
                            ExitProbe::Running => None,
                            ExitProbe::Exited => Some((index, worker.handle.take().unwrap())),
                            probe => {
                                let mut error = Some(match probe {
                                    ExitProbe::Unknown(error) => error,
                                    ExitProbe::WrongOwner => io::Error::other(
                                        "cluster exit witness belongs to another worker",
                                    ),
                                    _ => unreachable!(),
                                });
                                *failed = true;
                                let wake = self.fault_locked(&mut registry, &mut error);
                                drop(registry);
                                Self::wake(wake);
                                drop(error);
                                return Progress::Idle;
                            }
                        }
                    }
                }
            };
            let Some((index, handle)) = selected else {
                continue;
            };
            // Normal and terminal consumers share one gate. Native permission
            // belongs to this exact original handle; no work lock spans join.
            let joined = handle.join();
            let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(payload) = joined {
                registry.workers[index].panic = Some(payload);
                *failed = true;
                let wake = self.fault_locked(&mut registry, &mut None);
                drop(registry);
                Self::wake(wake);
                return Progress::Idle;
            }
            let completed = registry.workers.swap_remove(index);
            if registry.workers.is_empty() {
                registry.cursor = 0;
            } else {
                let count = registry.workers.len();
                registry.cursor %= count;
            }
            let wake = if self.registry.is_poisoned() {
                *failed = true;
                self.fault_locked(&mut registry, &mut None)
            } else {
                None
            };
            drop(registry);
            Self::wake(wake);
            // Success carries no user payload. Keep the native witness until
            // standard join has consumed the original thread handle.
            drop(completed);
        }
        let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        if self.registry.is_poisoned() {
            *failed = true;
            let wake = self.fault_locked(&mut registry, &mut None);
            drop(registry);
            Self::wake(wake);
            return Progress::Idle;
        }
        if registry
            .workers
            .iter()
            .any(|worker| matches!(worker.capture, Capture::Pending) || worker.retired)
        {
            Progress::Pending
        } else {
            Progress::Idle
        }
    }
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "reclaim_tests.rs"]
mod reclaim_tests;
