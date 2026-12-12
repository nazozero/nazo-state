//! Cold ownership only. Live-time reclamation awaits A's shared exit witness;
//! completed handles are retained here until terminal join (resource HOLD).
use std::{
    any::Any,
    io,
    sync::{Condvar, Mutex},
    thread::{self, JoinHandle, Thread},
};

struct Worker {
    thread: Thread,
    handle: Option<JoinHandle<()>>,
    panic: Option<Box<dyn Any + Send>>,
}
#[derive(Default)]
struct State {
    workers: Vec<Worker>,
    joining: bool,
    joined: bool,
    failed: bool,
}
#[derive(Default)]
pub(super) struct Workers {
    state: Mutex<State>,
    changed: Condvar,
}
impl Workers {
    /// The caller holds Failover.active until the real handle is published.
    pub(super) fn spawn(&self, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.workers.try_reserve(1).map_err(io::Error::other)?;
        #[cfg(test)]
        super::lifecycle_tests::before_spawn()?;
        let handle = thread::Builder::new()
            .name("nazo-failover".into())
            .spawn(work)?;
        state.workers.push(Worker {
            thread: handle.thread().clone(),
            handle: Some(handle),
            panic: None,
        });
        Ok(())
    }
    pub(super) fn wake(&self) {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        for worker in &state.workers {
            worker.thread.unpark();
        }
    }
    pub(super) fn join(&self) -> io::Result<()> {
        let count = {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            loop {
                // Thread identity stays present while another caller owns the
                // handle, including while the worker is running TLS destructors.
                if state
                    .workers
                    .iter()
                    .any(|worker| worker.thread.id() == thread::current().id())
                {
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "failover worker cannot join itself",
                    ));
                }
                if !state.joining {
                    break;
                }
                state = self
                    .changed
                    .wait(state)
                    .unwrap_or_else(|error| error.into_inner());
            }
            if state.joined {
                return outcome(state.failed);
            }
            state.joining = true;
            self.changed.notify_all();
            state.workers.len()
        };
        let mut failed = false;
        for index in 0..count {
            let handle = self
                .state
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .workers[index]
                .handle
                .take();
            #[cfg(test)]
            self.changed.notify_all();
            if let Some(handle) = handle {
                // Retain every identity and panic payload until all native joins
                // finish. A payload destructor may reenter this same owner.
                if let Err(payload) = handle.join() {
                    failed = true;
                    self.state
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .workers[index]
                        .panic = Some(payload);
                }
            }
        }
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let completed = std::mem::take(&mut state.workers);
        state.failed |= failed;
        state.joined = true;
        state.joining = false;
        let result = outcome(state.failed);
        drop(state);
        self.changed.notify_all();
        // Publish native completion and release the terminal gate before any
        // user payload destructor runs. Preserve the sticky worker error if a
        // destructor itself panics; every native join has already completed.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(completed)));
        result
    }
    #[cfg(test)]
    pub(super) fn wait_until_joining(&self) {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let (state, timeout) = self
            .changed
            .wait_timeout_while(state, super::lifecycle_tests::TIMEOUT, |state| {
                !state.joining
            })
            .unwrap_or_else(|error| error.into_inner());
        assert!(
            state.joining && !timeout.timed_out(),
            "join was not admitted"
        );
    }
    #[cfg(test)]
    pub(super) fn wait_until_taken_for_test(&self, index: usize) {
        let taken = |state: &State| {
            state.joining
                && state
                    .workers
                    .get(index)
                    .is_some_and(|worker| worker.handle.is_none())
        };
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let (state, timeout) = self
            .changed
            .wait_timeout_while(state, super::lifecycle_tests::TIMEOUT, |state| {
                !taken(state)
            })
            .unwrap_or_else(|error| error.into_inner());
        assert!(
            taken(&state) && !timeout.timed_out(),
            "controlled worker handle was not taken"
        );
    }
    #[cfg(test)]
    pub(super) fn poison_for_test(&self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _state = self.state.lock().unwrap();
            panic!("controlled failover registry poison");
        }));
    }
    #[cfg(test)]
    pub(super) fn is_poisoned_for_test(&self) -> bool {
        self.state.is_poisoned()
    }
}
fn outcome(failed: bool) -> io::Result<()> {
    if failed {
        Err(io::Error::other("failover worker panicked"))
    } else {
        Ok(())
    }
}
