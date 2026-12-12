//! Terminal correctness baseline; resource gate HOLD, not an adopted reaper.
//! Completed handles remain here until terminal join. This proves ownership and
//! native thread exit, but metadata grows with connection churn during service.
use crate::admission::WakeStream;
use std::{
    any::Any,
    io,
    net::Shutdown,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle, ThreadId},
    time::{Duration, Instant},
};

struct Worker {
    id: ThreadId,
    handle: Option<JoinHandle<()>>,
    panic: Option<Box<dyn Any + Send>>,
}

#[derive(Default)]
struct Registry {
    started: bool,
    permanent: bool,
    wake: Option<WakeStream>,
    workers: Vec<Worker>,
}

#[derive(Default)]
pub(in crate::cluster) struct Owner {
    stopped: AtomicBool,
    registry: Mutex<Registry>,
    terminal: Mutex<bool>,
    #[cfg(test)]
    pub(super) accept_wait: Mutex<Option<std::sync::mpsc::Sender<()>>>,
}

pub(super) struct Startup<'a>(MutexGuard<'a, Registry>);

impl Registry {
    fn reserve(&mut self) -> io::Result<()> {
        self.workers.try_reserve(1).map_err(io::Error::other)
    }

    fn publish(&mut self, handle: JoinHandle<()>) {
        // Capacity is reserved before spawn; no fallible allocation separates
        // successful thread creation from publication under this same gate.
        self.workers.push(Worker {
            id: handle.thread().id(),
            handle: Some(handle),
            panic: None,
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
        self.0.publish(handle);
        Ok(())
    }
}

impl Owner {
    pub(super) fn check(&self) -> io::Result<()> {
        if self.stopped.load(Ordering::Acquire) {
            Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "cluster bus is stopped",
            ))
        } else {
            Ok(())
        }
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
            registry.publish(handle);
        }
        Ok(())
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
            self.stopped.store(true, Ordering::Release);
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
        *failed |= self.registry.is_poisoned();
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
            let completed = std::mem::take(&mut registry.workers);
            // The same publication gate serializes this reset with permanent
            // stop. Native joins are complete; a fresh attempt may now publish
            // new handles. Public stop/join never clears this permanent bit.
            if !permanent && !registry.permanent && !*failed {
                registry.started = false;
                self.stopped.store(false, Ordering::Release);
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
            Err(io::Error::other(
                "cluster worker or terminal owner panicked",
            ))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
