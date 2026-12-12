//! Cold ownership of a standalone runtime. Stop producers inside the network
//! scope; send Lua's final mailbox message and join only after that scope ends.
use crate::session::Waiters;
use std::{
    any::Any,
    cell::RefCell,
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

#[derive(Default)]
struct Errors {
    // Retain one entry per failed cleanup attempt. Formatting or discarding a
    // later io::Error can invoke user code, so neither belongs between joins.
    failures: Vec<(&'static str, io::Error)>,
    // Preserve panic payloads until every independent cleanup has been tried.
    // Payload destructors run outside service locks. An Err is not a promise
    // that arbitrary user-provided panic payload destructors cannot panic.
    panics: Vec<Box<dyn Any + Send>>,
}

pub(crate) struct Owner {
    shared: Arc<Waiters>,
    errors: RefCell<Errors>,
    armed: bool,
}

impl Owner {
    pub(crate) fn new(shared: Arc<Waiters>) -> Self {
        Self {
            shared,
            errors: RefCell::default(),
            armed: true,
        }
    }

    fn attempt(&self, name: &'static str, run: impl FnOnce() -> io::Result<()>) {
        let (error, panic) = match catch_unwind(AssertUnwindSafe(run)) {
            Ok(Ok(())) => return,
            Ok(Err(error)) => (error, None),
            Err(payload) => (io::Error::other("panicked"), Some(payload)),
        };
        let mut errors = self.errors.borrow_mut();
        errors.failures.push((name, error));
        if let Some(payload) = panic {
            errors.panics.push(payload);
        }
    }

    fn stop(&self, name: &'static str, run: impl FnOnce()) {
        self.attempt(name, || {
            run();
            Ok(())
        });
    }

    /// No EngineSource view and no work lock may be held by this caller.
    /// A network scope must close its assignment senders before this call.
    /// Keep Lua's consumer alive until all dispatchers have actually exited.
    pub(crate) fn request_stop(&self) {
        let shared = &self.shared;
        #[cfg(feature = "lua")]
        self.stop("Lua cancellation", || shared.scripts.shutdown_terminal());
        self.stop("client transport cancellation", || {
            shared.clients.shutdown_close_terminal()
        });
        self.stop("terminal admission", || {
            shared.clients.shutdown_terminal_admission()
        });
        self.stop("shutdown cancellation", || shared.shutdown.request_stop());
        #[cfg(feature = "replication")]
        self.stop("failover cancellation", || shared.failover.request_stop());
        self.stop("snapshot cancellation", || {
            shared.persistence.request_stop()
        });
        #[cfg(feature = "timeseries")]
        self.stop("time-series cancellation", || {
            shared.timeseries.request_stop()
        });
        #[cfg(all(feature = "search", feature = "cluster"))]
        self.stop("search cancellation", || {
            shared.search_cluster.request_stop()
        });
        #[cfg(feature = "cluster")]
        if let Some(cluster) = &shared.cluster {
            self.stop("cluster cancellation", || cluster.request_stop());
        }
        #[cfg(feature = "replication")]
        self.stop("replication transport cancellation", || {
            // An in-flight FAILOVER can still restore the primary role after
            // a refused handoff. Revoke transport now but keep role changes
            // available until its real worker has joined outside the scope.
            shared.follower.revoke_receiver()
        });
        #[cfg(feature = "sentinel")]
        if let Some(sentinel) = &shared.sentinel {
            self.stop("sentinel cancellation", || sentinel.request_stop());
        }
    }

    fn join_workers(&self) {
        self.request_stop();
        let shared = &self.shared;
        // All network producers are now gone. Also cover a record registered
        // by a producer which was already in flight during the first scan.
        self.stop("final client cancellation", || {
            shared.clients.shutdown_close_terminal()
        });
        #[cfg(feature = "lua")]
        self.attempt("Lua mailbox closure", || {
            shared.scripts.executor.request_stop()
        });
        self.attempt("shutdown join", || shared.shutdown.join());
        #[cfg(feature = "replication")]
        self.attempt("failover join", || shared.failover.join());
        self.attempt("snapshot join", || shared.persistence.join());
        #[cfg(feature = "timeseries")]
        self.attempt("time-series join", || shared.timeseries.join());
        #[cfg(all(feature = "search", feature = "cluster"))]
        self.attempt("search join", || shared.search_cluster.join());
        #[cfg(feature = "sentinel")]
        if let Some(sentinel) = &shared.sentinel {
            self.attempt("sentinel join", || sentinel.join());
        }
        #[cfg(feature = "lua")]
        self.attempt("Lua join", || shared.scripts.executor.join());
        // Admission has drained background transitions and the network scope
        // has exited. Cluster's remaining producers can still use Follower;
        // stop and actually join them while normal retirement remains alive.
        #[cfg(feature = "cluster")]
        if let Some(cluster) = &shared.cluster {
            self.stop("final cluster cancellation", || cluster.request_stop());
            self.attempt("cluster join", || cluster.join());
        }
        // FAILOVER may restore a role while unwinding a cancelled handoff.
        // Its actual join and Cluster's actual join must precede this closure.
        #[cfg(feature = "replication")]
        self.stop("replication cancellation", || {
            shared.follower.request_stop()
        });
        // Module stop seals new workers and retirement notifications before
        // Reaper closes. Waiters retains both module owners until every weak
        // callback exits; stopping is not proof that receivers have exited.
        #[cfg(any(feature = "replication", feature = "cluster"))]
        {
            self.stop("retired worker cancellation", || {
                shared.reaper.request_stop()
            });
            self.attempt("retired worker join", || shared.reaper.join());
        }
        // Normal retired callbacks can no longer compete for receiver handles.
        // Follower still owes every remaining native worker and retained payload.
        #[cfg(feature = "replication")]
        self.attempt("replication join", || shared.follower.join_receivers());
    }

    pub(crate) fn stopping_scope(&self) -> Stop<'_> {
        Stop(self)
    }

    /// Transfer a successfully initialized runtime to its caller. No producer
    /// may run between this transfer and installing the outer Owner.
    pub(crate) fn disarm(mut self) {
        self.armed = false;
    }

    /// Called outside the network scope and every EngineSource callback.
    pub(crate) fn finish(mut self, result: io::Result<()>) -> io::Result<()> {
        self.join_workers();
        self.armed = false;
        let cleanup = {
            let mut errors = self.errors.borrow_mut();
            (!errors.failures.is_empty()).then(|| errors.failures.remove(0))
        };
        // Every independent join has been attempted and no RefCell borrow is
        // held when an error's Display or destructor can execute arbitrary code.
        let cleanup =
            cleanup.map(|(name, error)| io::Error::new(error.kind(), format!("{name}: {error}")));
        match (result, cleanup) {
            (Ok(()), None) => Ok(()),
            (Err(error), None) | (Ok(()), Some(error)) => Err(error),
            (Err(error), Some(cleanup)) => Err(io::Error::new(
                error.kind(),
                format!("{error}; runtime cleanup also failed: {cleanup}"),
            )),
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        if self.armed {
            self.join_workers();
        }
    }
}

pub(crate) struct Stop<'a>(&'a Owner);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        self.0.request_stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Debug)]
    struct DisplayPanics {
        completed: Arc<AtomicUsize>,
        observed: Arc<AtomicUsize>,
    }
    impl std::fmt::Display for DisplayPanics {
        fn fmt(&self, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.observed
                .store(self.completed.load(Ordering::SeqCst), Ordering::SeqCst);
            panic!("controlled cleanup error Display panic");
        }
    }
    impl std::error::Error for DisplayPanics {}

    #[derive(Debug)]
    struct DropPanics {
        completed: Arc<AtomicUsize>,
        observed: Arc<AtomicUsize>,
    }
    impl std::fmt::Display for DropPanics {
        fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            out.write_str("controlled later cleanup error")
        }
    }
    impl std::error::Error for DropPanics {}
    impl Drop for DropPanics {
        fn drop(&mut self) {
            self.observed
                .store(self.completed.load(Ordering::SeqCst), Ordering::SeqCst);
            panic!("controlled later cleanup error Drop panic");
        }
    }

    #[test]
    fn error_display_waits_for_later_cleanup_attempts() {
        let completed = Arc::new(AtomicUsize::new(0));
        let observed = Arc::new(AtomicUsize::new(usize::MAX));
        let result = catch_unwind(AssertUnwindSafe(|| {
            let owner = Owner::new(Arc::new(Waiters::default()));
            owner.attempt("first cleanup", || {
                Err(io::Error::other(DisplayPanics {
                    completed: completed.clone(),
                    observed: observed.clone(),
                }))
            });
            owner.stop("later cleanup one", || {
                completed.fetch_add(1, Ordering::SeqCst);
            });
            owner.stop("later cleanup two", || {
                completed.fetch_add(1, Ordering::SeqCst);
            });
            let _ = owner.finish(Ok(()));
        }));
        assert!(result.is_err());
        assert_eq!(completed.load(Ordering::SeqCst), 2);
        assert_eq!(observed.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn nonfirst_error_drop_waits_for_later_cleanup_attempts() {
        let completed = Arc::new(AtomicUsize::new(0));
        let observed = Arc::new(AtomicUsize::new(usize::MAX));
        let result = catch_unwind(AssertUnwindSafe(|| {
            let owner = Owner::new(Arc::new(Waiters::default()));
            owner.attempt("first cleanup", || Err(io::Error::other("first failure")));
            owner.attempt("second cleanup", || {
                Err(io::Error::other(DropPanics {
                    completed: completed.clone(),
                    observed: observed.clone(),
                }))
            });
            owner.stop("later cleanup one", || {
                completed.fetch_add(1, Ordering::SeqCst);
            });
            owner.stop("later cleanup two", || {
                completed.fetch_add(1, Ordering::SeqCst);
            });
            let _ = owner.finish(Ok(()));
        }));
        assert!(result.is_err());
        assert_eq!(completed.load(Ordering::SeqCst), 2);
        assert_eq!(observed.load(Ordering::SeqCst), 2);
    }
}
