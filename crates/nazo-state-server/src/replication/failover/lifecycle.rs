//! Cold ownership only. Live-time reclamation awaits A's shared exit witness;
//! completed handles are retained here until terminal join (resource HOLD).
use std::{
    io,
    sync::{Condvar, Mutex},
    thread::{self, JoinHandle, Thread},
};

struct Worker {
    thread: Thread,
    handle: Option<JoinHandle<()>>,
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
        let handles = {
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
            state
                .workers
                .iter_mut()
                .filter_map(|worker| worker.handle.take())
                .collect::<Vec<_>>()
        };
        let mut failed = false;
        for handle in handles {
            // A failing worker (or its panic payload) must not skip later joins.
            let joined =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle.join().is_ok()));
            failed |= !matches!(joined, Ok(true));
        }
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.workers.clear();
        state.failed |= failed;
        state.joined = true;
        state.joining = false;
        let result = outcome(state.failed);
        drop(state);
        self.changed.notify_all();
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
