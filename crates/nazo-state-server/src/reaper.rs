//! Per-service cold reaper for dynamically enabled worker owners.
//!
//! Bind the two module owners weakly, then activate before the module's first
//! dynamic worker spawn. Activation failure leaves the module responsible for
//! rejecting that spawn. Notify only coalesces work; it never starts a thread.
//! Terminal owners must close module spawn admission before stopping this owner.
//!
//! Callbacks run on this independent worker with no reaper mutex or inherited
//! Source/View, pause, history or configure guard. A module may consume a Rust
//! JoinHandle only after its native probe is Exited, outside all work locks.
//! The module retains any panic payload, closes further spawn after errors, and
//! leaves payload disposal to its outer terminal owner. This mechanism neither
//! supplies fallback joins nor repairs a failed module's lifecycle policy.
//! Modules must remain externally owned while they retain handles or payloads;
//! a weak slot is not storage for either. Reaper Drop only requests stop: the
//! outer service owner must perform its actual join outside all work locks.

use std::{
    any::Any,
    io,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::{JoinHandle, Thread},
    time::{Duration, Instant},
};

// A scheduling request, not a realtime or absolute resource bound.
const RETRY: Duration = Duration::from_millis(25);

#[derive(Clone, Copy)]
pub(crate) enum Slot {
    Receiver,
    #[cfg(any(feature = "cluster", test))]
    Cluster,
}
impl Slot {
    fn index(self) -> usize {
        match self {
            Self::Receiver => 0,
            #[cfg(any(feature = "cluster", test))]
            Self::Cluster => 1,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Progress {
    Idle,
    Pending,
}

pub(crate) trait Reclaim: Send + Sync {
    fn reclaim(&self) -> Progress;
}

#[derive(Default)]
struct Entry {
    owner: Option<Weak<dyn Reclaim>>,
    dirty: bool,
    retry: Option<Instant>,
}
struct Worker {
    thread: Thread,
    handle: Option<JoinHandle<()>>,
}
#[derive(Default)]
struct State {
    entries: [Entry; 2],
    cursor: usize,
    worker: Option<Worker>,
    closed: bool,
    joining: bool,
    join_failed: bool,
    #[cfg(test)]
    join_waiters: usize,
}
#[derive(Default)]
struct Inner {
    state: Mutex<State>,
    changed: Condvar,
}
impl Inner {
    fn recover(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
    fn close(&self) {
        let mut state = self.recover();
        state.closed = true;
        for entry in &mut state.entries {
            entry.dirty = false;
            entry.retry = None;
        }
        drop(state);
        self.changed.notify_all();
    }
}

#[derive(Default)]
pub(crate) struct Reaper {
    inner: OnceLock<Arc<Inner>>,
    closed: AtomicBool,
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "cold reaper is stopped")
}

impl Reaper {
    fn inner(&self) -> io::Result<&Arc<Inner>> {
        if self.closed.load(Ordering::Acquire) {
            return Err(stopped());
        }
        Ok(self.inner.get_or_init(Default::default))
    }
    fn check_open(&self, state: &State) -> io::Result<()> {
        if state.closed || self.closed.load(Ordering::Acquire) {
            Err(stopped())
        } else {
            Ok(())
        }
    }

    /// One persistent owner per module slot. Re-registering that owner is
    /// idempotent; an expired weak binding may be replaced. No thread starts.
    pub(crate) fn register(&self, slot: Slot, owner: Weak<dyn Reclaim>) -> io::Result<()> {
        let inner = self.inner()?;
        let mut state = inner
            .state
            .lock()
            .map_err(|_| io::Error::other("cold reaper state is poisoned"))?;
        self.check_open(&state)?;
        let entry = &mut state.entries[slot.index()];
        if let Some(current) = &entry.owner {
            if current.ptr_eq(&owner) {
                return Ok(());
            }
            if current.strong_count() != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "cold reaper slot already has a live module owner",
                ));
            }
        }
        entry.owner = Some(owner);
        entry.dirty = false;
        entry.retry = None;
        Ok(())
    }

    /// Must succeed before a module creates its first dynamic worker. A
    /// failed OS spawn is retryable; a worker that panics is never restarted.
    pub(crate) fn activate(&self) -> io::Result<()> {
        self.activate_with(|inner| {
            std::thread::Builder::new()
                .name("nazo-reaper".into())
                .spawn(move || run(inner))
        })
    }

    fn activate_with(
        &self,
        spawn: impl FnOnce(Arc<Inner>) -> io::Result<JoinHandle<()>>,
    ) -> io::Result<()> {
        let inner = self.inner()?;
        let mut state = inner
            .state
            .lock()
            .map_err(|_| io::Error::other("cold reaper state is poisoned"))?;
        self.check_open(&state)?;
        if state.worker.is_some() {
            return Ok(());
        }
        // Stop/join cannot pass this publication critical section. After OS
        // spawn, only infallible handle moves precede storing the real owner.
        let handle = spawn(inner.clone())?;
        state.worker = Some(Worker {
            thread: handle.thread().clone(),
            handle: Some(handle),
        });
        // A permanent stop may have won while OS spawn was in progress. Its
        // handle remains owned even when this activation now returns an error.
        if self.closed.load(Ordering::Acquire) {
            state.closed = true;
            drop(state);
            inner.changed.notify_all();
            return Err(stopped());
        }
        Ok(())
    }

    /// Coalesce a module's cold-path notification. Never spawn implicitly.
    pub(crate) fn notify(&self, slot: Slot) -> io::Result<()> {
        let Some(inner) = self.inner.get() else {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "cold reaper was not activated",
            ));
        };
        let mut state = inner
            .state
            .lock()
            .map_err(|_| io::Error::other("cold reaper state is poisoned"))?;
        self.check_open(&state)?;
        if state.worker.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "cold reaper was not activated",
            ));
        }
        let entry = &mut state.entries[slot.index()];
        if entry.owner.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "cold reaper slot is not registered",
            ));
        }
        entry.dirty = true;
        drop(state);
        inner.changed.notify_all();
        Ok(())
    }

    /// Permanently stop admitting callbacks. An already claimed callback may
    /// finish; joins and module-owned payload disposal belong outside locks.
    pub(crate) fn request_stop(&self) {
        self.closed.store(true, Ordering::Release);
        if let Some(inner) = self.inner.get() {
            inner.close();
        }
    }

    pub(crate) fn join(&self) -> io::Result<()> {
        self.request_stop();
        let Some(inner) = self.inner.get() else {
            return Ok(());
        };
        let handle = {
            let mut state = inner.recover();
            loop {
                if state
                    .worker
                    .as_ref()
                    .is_some_and(|worker| worker.thread.id() == std::thread::current().id())
                {
                    return Err(io::Error::other("cold reaper cannot join itself"));
                }
                if !state.joining {
                    break;
                }
                #[cfg(test)]
                {
                    state.join_waiters += 1;
                }
                state = inner
                    .changed
                    .wait(state)
                    .unwrap_or_else(|error| error.into_inner());
                #[cfg(test)]
                {
                    state.join_waiters -= 1;
                }
            }
            let Some(handle) = state
                .worker
                .as_mut()
                .and_then(|worker| worker.handle.take())
            else {
                return join_result(state.join_failed);
            };
            state.joining = true;
            handle
        };
        let joined = handle.join();
        let failed = joined.is_err();
        let mut state = inner.recover();
        state.worker = None;
        state.joining = false;
        state.join_failed |= failed;
        let result = join_result(state.join_failed);
        drop(state);
        inner.changed.notify_all();
        // Unexpected callback panic payloads are retained by standard join.
        // A destructor can unwind only after terminal state is published.
        drop(joined);
        result
    }
}

fn join_result(failed: bool) -> io::Result<()> {
    if failed {
        Err(io::Error::other("cold reaper worker panicked"))
    } else {
        Ok(())
    }
}

impl Drop for Reaper {
    fn drop(&mut self) {
        self.request_stop();
    }
}

// A last owner reference may itself panic on drop. Retain it together with the
// original callback payload until standard join has finished and its terminal
// state is published; neither destructor belongs on the worker's panic path.
struct CallbackPanic {
    _owner: Arc<dyn Reclaim>,
    _payload: Box<dyn Any + Send>,
}

fn run(inner: Arc<Inner>) {
    struct Exit<'a>(&'a Inner);
    impl Drop for Exit<'_> {
        fn drop(&mut self) {
            self.0.close();
        }
    }
    let _exit = Exit(&inner);
    loop {
        let (index, weak) = {
            let mut state = inner.state.lock().unwrap();
            loop {
                if state.closed {
                    return;
                }
                let now = Instant::now();
                let selected = (0..2)
                    .map(|offset| (state.cursor + offset) % 2)
                    .find(|&index| {
                        let entry = &state.entries[index];
                        entry.owner.is_some()
                            && (entry.dirty || entry.retry.is_some_and(|at| at <= now))
                    });
                if let Some(index) = selected {
                    let entry = &mut state.entries[index];
                    let weak = entry.owner.as_ref().unwrap().clone();
                    entry.dirty = false;
                    entry.retry = None;
                    state.cursor = (index + 1) % 2;
                    break (index, weak);
                }
                let next = state.entries.iter().filter_map(|entry| entry.retry).min();
                state = if let Some(next) = next {
                    inner
                        .changed
                        .wait_timeout(state, next.saturating_duration_since(now))
                        .unwrap()
                        .0
                } else {
                    inner.changed.wait(state).unwrap()
                };
            }
        };
        let progress = if let Some(owner) = weak.upgrade() {
            let result = catch_unwind(AssertUnwindSafe(|| owner.reclaim()));
            match result {
                Ok(progress) => {
                    drop(owner);
                    progress
                }
                Err(payload) => {
                    inner.close();
                    resume_unwind(Box::new(CallbackPanic {
                        _owner: owner,
                        _payload: payload,
                    }));
                }
            }
        } else {
            Progress::Idle
        };
        // No upgraded module owner survives into state locking or sleeping.
        let mut state = inner.state.lock().unwrap();
        if state.closed {
            return;
        }
        let entry = &mut state.entries[index];
        if entry
            .owner
            .as_ref()
            .is_some_and(|owner| owner.ptr_eq(&weak))
        {
            if weak.strong_count() == 0 {
                entry.owner = None;
                entry.retry = None;
                entry.dirty = false;
            } else {
                entry.retry = match progress {
                    Progress::Idle => None,
                    Progress::Pending => Some(Instant::now() + RETRY),
                };
                // A notification received during the callback remains dirty.
            }
        }
    }
}

#[cfg(test)]
#[path = "reaper/tests.rs"]
mod tests;
