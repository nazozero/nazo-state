//! Cold ownership of the one monitor and its script cleanup. No service-state
//! lock is held while joining; concurrent callers observe the same completion.
use super::scripts;
use std::{
    io,
    sync::{
        Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle, Thread},
};

#[derive(Default)]
struct State {
    started: bool,
    handle: Option<JoinHandle<()>>,
    joining: bool,
    joined: bool,
    monitor_panicked: bool,
    error: Option<(io::ErrorKind, String)>,
}

#[derive(Default)]
pub(super) struct Owner {
    stopped: AtomicBool,
    thread: OnceLock<Thread>,
    state: Mutex<State>,
    completed: Condvar,
}

impl Owner {
    pub(super) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(super) fn spawn(&self, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        self.spawn_with(|| {
            thread::Builder::new()
                .name("nazo-sentinel".into())
                .spawn(work)
        })
    }

    fn spawn_with(&self, spawn: impl FnOnce() -> io::Result<JoinHandle<()>>) -> io::Result<()> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if self.stopped() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "sentinel is stopped",
            ));
        }
        if state.started {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "sentinel monitor already started",
            ));
        }
        // Publication and join use the same cold mutex. A stop racing this
        // admitted spawn remains permanent, and join cannot miss its handle.
        let handle = spawn()?;
        let worker = handle.thread().clone();
        let _ = self.thread.set(worker);
        state.started = true;
        state.handle = Some(handle);
        if self.stopped() {
            self.wake();
        }
        Ok(())
    }

    fn wake(&self) {
        if let Some(worker) = self.thread.get() {
            worker.unpark();
        }
    }

    pub(super) fn request_stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.wake();
    }

    fn on_worker(&self) -> bool {
        self.thread
            .get()
            .is_some_and(|worker| worker.id() == thread::current().id())
    }

    pub(super) fn join(&self, scripts: &scripts::Queue) -> io::Result<()> {
        if self.on_worker() {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "sentinel monitor cannot join itself",
            ));
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        // Also check after an in-progress spawn publishes its thread identity.
        if self.on_worker() {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "sentinel monitor cannot join itself",
            ));
        }
        while state.joining {
            state = self
                .completed
                .wait(state)
                .unwrap_or_else(|poison| poison.into_inner());
        }
        if state.joined {
            return result(&state.error);
        }
        state.joining = true;
        let handle = state.handle.take();
        let previous_panic = state.monitor_panicked;
        drop(state);

        // The owner mutex, Sentinel.state and all service locks are absent.
        // Script cleanup still runs after a monitor panic. It is part of the
        // same completion: another joiner cannot return while children remain.
        // A panic payload can wait for or reenter this terminal owner in Drop.
        // Keep it until scripts are cleaned and the completion gate is open.
        let panic_payload = handle.and_then(|worker| worker.join().err());
        let panicked = previous_panic || panic_payload.is_some();
        let scripts_result = scripts.join();
        let scripts_reaped = scripts_result.is_ok();
        let outcome = if panicked {
            Err(io::Error::other("sentinel monitor panicked"))
        } else {
            scripts_result
        };
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        state.error = outcome
            .as_ref()
            .err()
            .map(|error| (error.kind(), error.to_string()));
        state.monitor_panicked = panicked;
        // A transient process error does not retire its ownership. A later
        // join retries remaining children without restarting the monitor.
        state.joined = scripts_reaped;
        state.joining = false;
        drop(state);
        self.completed.notify_all();
        drop(panic_payload);
        outcome
    }

    #[cfg(test)]
    pub(super) fn publication_for_payload_test(&self) -> (bool, bool) {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        (state.joining, state.joined)
    }
}

fn result(error: &Option<(io::ErrorKind, String)>) -> io::Result<()> {
    error.as_ref().map_or(Ok(()), |(kind, message)| {
        Err(io::Error::new(*kind, message.clone()))
    })
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
