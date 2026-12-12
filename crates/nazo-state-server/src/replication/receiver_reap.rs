//! Receiver ownership and normal reclamation. Native exit permission is supplied
//! by the shared witness; this module owns every original Rust JoinHandle.
use crate::{
    reaper::{Progress, Reclaim, Slot},
    session::Waiters,
    thread_exit::{ExitProbe, ExitWitness},
};
use std::{
    any::Any,
    io::{self, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, TryLockError, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle, ThreadId},
};

#[derive(Default)]
pub(super) struct ReceiverOwner {
    pub(super) state: Mutex<State>,
    pub(super) terminal: Mutex<()>,
    stopped: AtomicBool,
    faulted: AtomicBool,
    diagnosed: AtomicBool,
    service: OnceLock<Weak<Waiters>>,
    #[cfg(test)]
    manual: AtomicBool,
    #[cfg(test)]
    before_join: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) receivers: Vec<Receiver>,
    diagnostic: Option<(&'static str, Arc<io::Error>)>,
    diagnostic_recorded: bool,
    notification_error: Option<Failure>,
}

enum Failure {
    // The first original error is owned by State.diagnostic, shared only with
    // a temporary no-lock reporter. Later errors need no Arc allocation.
    Primary,
    Retained { _error: io::Error },
}

pub(super) struct Receiver {
    pub(super) id: ThreadId,
    pub(super) handle: Option<JoinHandle<()>>,
    // None is provisional ownership, never permission to consume the handle.
    capture: Option<Result<ExitWitness, Failure>>,
    retired: bool,
    probe_error: Option<Failure>,
    pub(super) panic: Option<Box<dyn Any + Send + 'static>>,
}

impl ReceiverOwner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poison| {
            self.faulted.store(true, Ordering::Release);
            let mut state = poison.into_inner();
            if !state.diagnostic_recorded {
                Self::retain_error(
                    &mut state,
                    "registry",
                    io::Error::other("receiver registry is poisoned"),
                );
            }
            state
        })
    }

    fn retain_error(state: &mut State, stage: &'static str, error: io::Error) -> Failure {
        if !state.diagnostic_recorded {
            state.diagnostic = Some((stage, Arc::new(error)));
            state.diagnostic_recorded = true;
            Failure::Primary
        } else {
            Failure::Retained { _error: error }
        }
    }

    fn report(&self, diagnostic: Option<(&'static str, Arc<io::Error>)>) {
        if let Some((stage, error)) = diagnostic {
            if !self.diagnosed.swap(true, Ordering::AcqRel) {
                // A failed stderr write must not panic inside retirement Drop.
                let _ = writeln!(io::stderr().lock(), "replica receiver {stage}: {error}");
            }
        }
    }

    fn report_pending(&self) {
        if !self.faulted.load(Ordering::Acquire) || self.diagnosed.load(Ordering::Acquire) {
            return;
        }
        let diagnostic = self.state().diagnostic.clone();
        self.report(diagnostic);
    }

    pub(super) fn is_sealed(&self) -> bool {
        self.stopped.load(Ordering::Acquire) || self.faulted.load(Ordering::Acquire)
    }

    pub(super) fn check_start(&self) -> io::Result<()> {
        if self.stopped.load(Ordering::Acquire) {
            Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "replication receiver starts are stopped",
            ))
        } else if self.faulted.load(Ordering::Acquire) {
            Err(io::Error::other("replication receiver reclamation failed"))
        } else {
            Ok(())
        }
    }

    /// Only new receiver generations are fenced here. Follower's global closed
    /// state separately rejects role cleanup after permanent service stop.
    pub(super) fn request_stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    /// Called under Follower.apply before changing role. Reclamation removes
    /// entries without shrinking or taking this Vec, preserving the reservation.
    pub(super) fn reserve(&self) -> io::Result<()> {
        let mut state = self.state();
        self.check_start()?;
        state.receivers.try_reserve(1).map_err(io::Error::other)
    }

    /// Register only on real demand. Re-check the shared owner's health before
    /// every dynamic spawn, including after another module killed the reaper.
    pub(super) fn prepare(self: &Arc<Self>, shared: &Arc<Waiters>) -> io::Result<()> {
        self.check_start()?;
        if let Some(bound) = self.service.get() {
            if !std::ptr::eq(bound.as_ptr(), Arc::as_ptr(shared)) {
                return Err(io::Error::other(
                    "receiver owner belongs to another service",
                ));
            }
        } else {
            let owner: Arc<dyn Reclaim> = self.clone();
            shared
                .reaper
                .register(Slot::Receiver, Arc::downgrade(&owner))?;
            // start holds the registry gate. Publish this binding only after
            // registration succeeds, so failed first setup remains retryable.
            self.service
                .set(Arc::downgrade(shared))
                .map_err(|_| io::Error::other("receiver service was already bound"))?;
        }
        shared.reaper.activate()?;
        self.check_start()
    }

    /// Follower.apply serializes role changes. This separate registry gate
    /// covers spawn through publication, including an early-running child.
    pub(super) fn start(
        self: &Arc<Self>,
        spawn: impl FnOnce(Arc<Self>) -> io::Result<JoinHandle<()>>,
    ) -> io::Result<()> {
        let mut state = self.state();
        self.check_start()?;
        state.receivers.try_reserve(1).map_err(io::Error::other)?;
        let handle = spawn(self.clone())?;
        state.receivers.push(Receiver {
            id: handle.thread().id(),
            handle: Some(handle),
            capture: None,
            retired: false,
            probe_error: None,
            panic: None,
        });
        // The child cannot publish capture or enter the source before this
        // gate opens. Record a failed first notification here, without logging
        // from configure's caller locks; the child reports it at bootstrap.
        if let Err(error) = self.notify_service() {
            if !self.is_sealed() {
                self.faulted.store(true, Ordering::Release);
                let retained = Self::retain_error(&mut state, "notification", error);
                state.notification_error = Some(retained);
            }
        }
        drop(state);
        // Also wakes a provisional capture. A child notification may otherwise
        // precede its handle publication. Notify failure is asynchronous: the
        // successful spawn remains owned and is not reported as OS spawn Err.
        Ok(())
    }

    pub(super) fn wrap(
        self: &Arc<Self>,
        work: impl FnOnce() + Send + 'static,
    ) -> impl FnOnce() + Send + 'static {
        self.wrap_with_capture(work, ExitWitness::capture)
    }

    fn wrap_with_capture(
        self: &Arc<Self>,
        work: impl FnOnce() + Send + 'static,
        capture: impl FnOnce() -> io::Result<ExitWitness> + Send + 'static,
    ) -> impl FnOnce() + Send + 'static {
        let owner = self.clone();
        move || {
            let mut retirement = Retirement {
                owner,
                id: thread::current().id(),
                captured: false,
            };
            // Move the source-owning closure into a local declared after the
            // retirement guard. Its captures drop before retirement, on either
            // return or unwind, even when capture itself fails or panics.
            let work = work;
            let captured = capture();
            let ready = captured.is_ok();
            if !ready {
                retirement.owner.faulted.store(true, Ordering::Release);
            }
            retirement.captured = retirement.owner.publish_capture(retirement.id, captured);
            retirement.owner.report_pending();
            if ready && retirement.captured && !retirement.owner.is_sealed() {
                work();
            } else {
                drop(work);
            }
        }
    }

    fn publish_capture(&self, id: ThreadId, capture: io::Result<ExitWitness>) -> bool {
        let mut state = self.state();
        let capture = capture.map_err(|error| {
            self.faulted.store(true, Ordering::Release);
            Self::retain_error(&mut state, "bootstrap", error)
        });
        if let Some(receiver) = state.receivers.iter_mut().find(|entry| entry.id == id) {
            if receiver.capture.is_none() {
                receiver.capture = Some(capture);
                return true;
            }
        }
        self.faulted.store(true, Ordering::Release);
        if !state.diagnostic_recorded {
            Self::retain_error(
                &mut state,
                "bootstrap",
                io::Error::other("receiver capture has no unique owner entry"),
            );
        }
        drop(state);
        drop(capture);
        false
    }

    fn notify(&self) {
        if let Err(error) = self.notify_service() {
            self.notification_failed(error);
        }
        self.report_pending();
    }

    fn notify_service(&self) -> io::Result<()> {
        #[cfg(test)]
        if self.manual.load(Ordering::Acquire) {
            return Ok(());
        }
        self.service
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "receiver service is gone"))
            .and_then(|shared| shared.reaper.notify(Slot::Receiver))
    }

    fn notification_failed(&self, error: io::Error) {
        // A normally retiring worker may notify after module seal and reaper
        // stop. Re-check after the failed notify before recording a new fault.
        if self.is_sealed() {
            return;
        }
        self.faulted.store(true, Ordering::Release);
        let mut state = self.state();
        if state.notification_error.is_none() {
            let retained = Self::retain_error(&mut state, "notification", error);
            state.notification_error = Some(retained);
        } else {
            drop(state);
            drop(error);
        }
    }

    pub(super) fn check_external(&self) -> io::Result<()> {
        let current = catch_unwind(|| thread::current().id())
            .map_err(|_| io::Error::other("receiver join caller identity unavailable"))?;
        if self
            .state()
            .receivers
            .iter()
            .any(|entry| entry.id == current)
        {
            Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "receiver cannot join itself",
            ))
        } else {
            Ok(())
        }
    }

    pub(super) fn reap_ready(&self) -> bool {
        self.reap_with(|witness, handle| witness.probe(handle))
    }

    fn reap_with(&self, mut probe: impl FnMut(&ExitWitness, &JoinHandle<()>) -> ExitProbe) -> bool {
        let pending = self.reap_inner(&mut probe);
        // reap_inner has released both the registry and the join gate. Never
        // format/log an OS error in either lock, or inspect a panic payload.
        self.report_pending();
        pending
    }

    fn reap_inner(
        &self,
        probe: &mut impl FnMut(&ExitWitness, &JoinHandle<()>) -> ExitProbe,
    ) -> bool {
        if self.is_sealed() {
            return false;
        }
        let _terminal = match self.terminal.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::WouldBlock) => return !self.is_sealed(),
            Err(TryLockError::Poisoned(_)) => {
                self.faulted.store(true, Ordering::Release);
                let mut state = self.state();
                if !state.diagnostic_recorded {
                    Self::retain_error(
                        &mut state,
                        "join gate",
                        io::Error::other("receiver join gate is poisoned"),
                    );
                }
                return false;
            }
        };
        let count = self.state().receivers.len();
        let mut pending = false;
        // Reverse removal leaves lower, not-yet-visited entries unchanged.
        // Concurrent appends are separately notified and keep reserved capacity.
        for index in (0..count).rev() {
            let handle = {
                let mut state = self.state();
                if self.is_sealed() {
                    return false;
                }
                let receiver = &mut state.receivers[index];
                let Some(handle) = receiver.handle.as_ref() else {
                    self.faulted.store(true, Ordering::Release);
                    if !state.diagnostic_recorded {
                        Self::retain_error(
                            &mut state,
                            "registry",
                            io::Error::other(
                                "receiver handle is unavailable during normal reclamation",
                            ),
                        );
                    }
                    return false;
                };
                let Some(captured) = receiver.capture.as_ref() else {
                    if handle.is_finished() {
                        self.faulted.store(true, Ordering::Release);
                        let error = Self::retain_error(
                            &mut state,
                            "bootstrap",
                            io::Error::other("receiver exited without capture"),
                        );
                        state.receivers[index].probe_error = Some(error);
                        return false;
                    }
                    pending = true;
                    continue;
                };
                let Ok(witness) = captured else {
                    self.faulted.store(true, Ordering::Release);
                    return false;
                };
                if !receiver.retired {
                    continue;
                }
                match probe(witness, handle) {
                    ExitProbe::Running => {
                        pending = true;
                        continue;
                    }
                    ExitProbe::Exited => receiver.handle.take(),
                    ExitProbe::Unknown(error) => {
                        self.faulted.store(true, Ordering::Release);
                        let error = Self::retain_error(&mut state, "exit probe", error);
                        state.receivers[index].probe_error = Some(error);
                        return false;
                    }
                    ExitProbe::WrongOwner => {
                        self.faulted.store(true, Ordering::Release);
                        let error = Self::retain_error(
                            &mut state,
                            "exit probe",
                            io::Error::other("receiver witness belongs to another thread"),
                        );
                        state.receivers[index].probe_error = Some(error);
                        return false;
                    }
                }
            };
            if let Some(handle) = handle {
                // Native permission precedes consuming the original handle.
                // No state/apply/history/control/storage lock survives here.
                if let Err(payload) = self.join_handle(handle) {
                    self.faulted.store(true, Ordering::Release);
                    let mut state = self.state();
                    state.receivers[index].panic = Some(payload);
                    if !state.diagnostic_recorded {
                        Self::retain_error(
                            &mut state,
                            "native join",
                            io::Error::other("receiver worker panicked"),
                        );
                    }
                    return false;
                }
                let completed = {
                    let mut state = self.state();
                    if self.is_sealed() {
                        // Another worker faulted during this join. Preserve
                        // its peers and every payload for the terminal owner.
                        return false;
                    }
                    state.receivers.swap_remove(index)
                };
                // Successful metadata has no arbitrary panic payload or source.
                // Keep the witness alive through join; drop outside state.
                drop(completed);
            }
        }
        pending && !self.is_sealed()
    }

    /// Caller is the external service owner, without any working guard. IDs
    /// remain present until all actual joins, including TLS, have completed.
    pub(super) fn join(&self) -> io::Result<()> {
        self.check_external()?;
        self.request_stop();
        let terminal = self.terminal.lock().unwrap_or_else(|poison| {
            self.faulted.store(true, Ordering::Release);
            let mut state = self.state();
            if !state.diagnostic_recorded {
                Self::retain_error(
                    &mut state,
                    "join gate",
                    io::Error::other("receiver join gate is poisoned"),
                );
            }
            poison.into_inner()
        });
        let count = self.state().receivers.len();
        for index in 0..count {
            let handle = self.state().receivers[index].handle.take();
            if let Some(handle) = handle {
                if let Err(payload) = self.join_handle(handle) {
                    self.faulted.store(true, Ordering::Release);
                    let mut state = self.state();
                    state.receivers[index].panic = Some(payload);
                    if !state.diagnostic_recorded {
                        Self::retain_error(
                            &mut state,
                            "native join",
                            io::Error::other("receiver worker panicked"),
                        );
                    }
                }
            }
        }
        let completed = {
            let mut state = self.state();
            (
                std::mem::take(&mut state.receivers),
                state.notification_error.take(),
                state.diagnostic.take(),
            )
        };
        drop(terminal);
        self.report(completed.2.clone());
        let cleanup = catch_unwind(AssertUnwindSafe(|| drop(completed)));
        if let Err(payload) = cleanup {
            std::panic::resume_unwind(payload);
        }
        if self.faulted.load(Ordering::Acquire) {
            Err(io::Error::other("a receiver or receiver owner failed"))
        } else {
            Ok(())
        }
    }

    #[cfg(test)]
    pub(super) fn use_manual_reaping(&self) {
        assert!(self.service.get().is_none());
        self.manual.store(true, Ordering::Release);
    }

    fn join_handle(&self, handle: JoinHandle<()>) -> thread::Result<()> {
        #[cfg(test)]
        {
            let hook = self.before_join.lock().unwrap().take();
            if let Some(hook) = hook {
                // Local controls use a non-panicking, bounded gate here. The
                // original handle is still consumed by standard join below.
                hook();
            }
        }
        handle.join()
    }
}

struct Retirement {
    owner: Arc<ReceiverOwner>,
    id: ThreadId,
    captured: bool,
}

impl Drop for Retirement {
    fn drop(&mut self) {
        if !self.captured || thread::panicking() {
            self.owner.faulted.store(true, Ordering::Release);
        }
        {
            let mut state = self.owner.state();
            if (!self.captured || thread::panicking()) && !state.diagnostic_recorded {
                ReceiverOwner::retain_error(
                    &mut state,
                    "worker",
                    io::Error::other("receiver bootstrap or work panicked"),
                );
            }
            if let Some(receiver) = state.receivers.iter_mut().find(|entry| entry.id == self.id) {
                receiver.retired = true;
            } else {
                self.owner.faulted.store(true, Ordering::Release);
                if !state.diagnostic_recorded {
                    ReceiverOwner::retain_error(
                        &mut state,
                        "retirement",
                        io::Error::other("receiver retirement has no owner entry"),
                    );
                }
            }
        }
        self.owner.notify();
    }
}

impl Reclaim for ReceiverOwner {
    fn reclaim(&self) -> Progress {
        if self.reap_ready() {
            Progress::Pending
        } else {
            Progress::Idle
        }
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
#[path = "receiver_reap_tests.rs"]
mod tests;
