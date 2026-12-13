//! Server lifecycle: quiesce writes, wait for replicas, flush, then stop owners.
use crate::{
    engine::EngineSource,
    resp::{self, Args},
    session::Waiters,
};
#[cfg(feature = "replication")]
use std::time::Duration;
use std::{
    io,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::Instant,
};

const PREPARING: u8 = 0;
const WAITING: u8 = 1;
const FINISHING: u8 = 2;
const CANCELLED: u8 = 3;
const STOPPED: u8 = 4;
const FAILURE: &str = "-ERR Errors trying to SHUTDOWN. Check logs.";

#[derive(Clone, Copy, Default)]
struct Flags {
    save: bool,
    nosave: bool,
    now: bool,
    force: bool,
}
struct Attempt {
    generation: u64,
    phase: AtomicU8,
    deadline: Mutex<Option<Instant>>,
}
type Execute = dyn Fn(Flags, Arc<Attempt>) + Send + Sync;

#[derive(Default)]
pub(crate) struct Shutdown {
    active: Mutex<Option<Arc<Attempt>>>,
    execute: OnceLock<Arc<Execute>>,
    stopped: AtomicBool,
    generation: AtomicU64,
}
pub(crate) struct Wait(Arc<Attempt>);
impl Wait {
    pub(crate) fn poll(&self, out: &mut Vec<u8>) -> io::Result<bool> {
        match self.0.phase.load(Ordering::Acquire) {
            CANCELLED => {
                resp::error(out, FAILURE);
                Ok(true)
            }
            STOPPED => Err(io::ErrorKind::NotConnected.into()),
            _ => Ok(false),
        }
    }
}

impl Shutdown {
    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    /// Cold worker creation must finish before a terminal stop is published.
    /// A pending or failed SAVE remains resumable, so it does not close this
    /// gate. The callback must not enter an EngineSource view or run a command.
    #[cfg(feature = "lua")]
    #[cold]
    pub(crate) fn while_running<T>(&self, start: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        let active = self
            .active
            .lock()
            .map_err(|_| io::Error::other("shutdown state is poisoned"))?;
        if self.stopped() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(start));
        // A failed cold initialization must not poison the live lifecycle.
        drop(active);
        match result {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
    pub(crate) fn finishing(&self) -> bool {
        self.active.lock().unwrap().as_ref().is_some_and(|attempt| {
            matches!(attempt.phase.load(Ordering::Acquire), FINISHING | STOPPED)
        })
    }
    pub(crate) fn info(&self) -> String {
        self.active
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|attempt| {
                attempt.deadline.lock().unwrap().map(|deadline| {
                    format!(
                        "shutdown_in_milliseconds:{}\r\n",
                        deadline
                            .saturating_duration_since(Instant::now())
                            .as_millis()
                    )
                })
            })
            .unwrap_or_default()
    }
    pub(crate) fn command(
        self: &Arc<Self>,
        shared: &Waiters,
        a: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<Option<Wait>> {
        let mut flags = Flags::default();
        let mut abort = false;
        for arg in a.tail(1) {
            if arg.eq_ignore_ascii_case(b"SAVE") {
                flags.save = true;
            } else if arg.eq_ignore_ascii_case(b"NOSAVE") {
                flags.nosave = true;
            } else if arg.eq_ignore_ascii_case(b"NOW") {
                flags.now = true;
            } else if arg.eq_ignore_ascii_case(b"FORCE") {
                flags.force = true;
            } else if arg.eq_ignore_ascii_case(b"ABORT") {
                abort = true;
            } else {
                resp::error(out, "-ERR syntax error");
                return Ok(None);
            }
        }
        if flags.save && flags.nosave
            || abort && (flags.save || flags.nosave || flags.now || flags.force)
        {
            resp::error(out, "-ERR syntax error");
            return Ok(None);
        }
        if abort {
            let mut active = self.active.lock().unwrap();
            if active
                .as_ref()
                .is_some_and(|attempt| attempt.phase.load(Ordering::Acquire) == WAITING)
            {
                active
                    .take()
                    .unwrap()
                    .phase
                    .store(CANCELLED, Ordering::Release);
                shared.clients.wake_waiting();
                out.extend_from_slice(resp::OK);
            } else {
                resp::error(out, "-ERR No shutdown in progress.");
            }
            return Ok(None);
        }
        if !flags.nosave
            && let Some(message) = shared.clients.script_busy_message()
        {
            resp::error(out, message);
            return Ok(None);
        }
        let Some(execute) = self.execute.get().cloned() else {
            resp::error(out, "-ERR SHUTDOWN requires a running server lifecycle");
            return Ok(None);
        };
        let mut active = self.active.lock().unwrap();
        if let Some(attempt) = active.as_ref() {
            return Ok(Some(Wait(attempt.clone())));
        }
        let attempt = Arc::new(Attempt {
            generation: self.generation.fetch_add(1, Ordering::Relaxed) + 1,
            phase: AtomicU8::new(PREPARING),
            deadline: Mutex::new(None),
        });
        *active = Some(attempt.clone());
        let worker = attempt.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("nazo-shutdown".into())
            .spawn(move || execute(flags, worker))
        {
            active.take();
            attempt.phase.store(CANCELLED, Ordering::Release);
            return Err(error);
        }
        Ok(Some(Wait(attempt)))
    }
    fn finish(&self, shared: &Waiters, attempt: &Arc<Attempt>, result: io::Result<()>) {
        let mut active = self.active.lock().unwrap();
        if !active
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, attempt))
        {
            return;
        }
        if let Err(error) = result {
            eprintln!("shutdown: {error}");
            active.take();
            attempt.phase.store(CANCELLED, Ordering::Release);
        } else {
            attempt.phase.store(STOPPED, Ordering::Release);
            self.stopped.store(true, Ordering::Release);
            shared.clients.shutdown_close();
        }
        shared.clients.wake_waiting();
    }
}

pub(crate) fn bind<E: EngineSource + Send + Sync + 'static>(
    db: &Arc<E>,
    shared: &Arc<Waiters>,
) -> io::Result<()> {
    let backend = Arc::downgrade(db);
    let waiters = Arc::downgrade(shared);
    shared
        .shutdown
        .execute
        .set(Arc::new(move |flags, attempt| {
            let (Some(db), Some(shared)) = (backend.upgrade(), waiters.upgrade()) else {
                return;
            };
            db.with_engine(|db| {
                let shutdown = &shared.shutdown;
                // Admission has its own generation so an aborted attempt cannot reopen
                // writes after another connection has already requested a new shutdown.
                shared.clients.shutdown_request(attempt.generation);
                let busy = shared.clients.script_busy_message().is_some();
                if !busy {
                    shared
                        .clients
                        .shutdown_quiesce(db, attempt.generation, false);
                }
                let mut quiesced = !busy;
                let result = (|| -> io::Result<()> {
                    #[cfg(feature = "replication")]
                    let timeout = shared.persistence.options().shutdown_timeout;
                    #[cfg(feature = "replication")]
                    if !flags.now && timeout != 0 && !shared.primary.shutdown_ready() {
                        let deadline = Instant::now() + Duration::from_secs(timeout);
                        *attempt.deadline.lock().unwrap() = Some(deadline);
                        attempt.phase.store(WAITING, Ordering::Release);
                        shared.primary.getack();
                        shared.primary.flush_getack(&shared.clients);
                        loop {
                            if attempt.phase.load(Ordering::Acquire) == CANCELLED {
                                return Err(io::Error::other("shutdown aborted"));
                            }
                            if shared.primary.shutdown_ready() || Instant::now() >= deadline {
                                break;
                            }
                            std::thread::park_timeout(Duration::from_millis(10));
                        }
                    }
                    // Linearize ABORT against the irreversible durability/exit stage.
                    {
                        let active = shutdown.active.lock().unwrap();
                        if !active
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &attempt))
                        {
                            return Err(io::Error::other("shutdown aborted"));
                        }
                        attempt.phase.store(FINISHING, Ordering::Release);
                    }
                    // NOSAVE may stop a write-producing Lua loop, but only after the
                    // grace period can no longer be aborted. ABORT preserves that loop.
                    if busy {
                        #[cfg(feature = "lua")]
                        shared.scripts.shutdown();
                    }
                    #[cfg(feature = "replication")]
                    shared.failover.abort(&shared);
                    shared
                        .clients
                        .shutdown_quiesce(db, attempt.generation, true);
                    quiesced = true;
                    let save = flags.save && !shared.sentinel_mode();
                    shared.persistence.shutdown(db, &shared, save, flags.force)
                })();
                let failed = result.is_err();
                shutdown.finish(&shared, &attempt, result);
                if failed {
                    shared
                        .clients
                        .shutdown_resume(db, attempt.generation, quiesced);
                }
            });
        }))
        .map_err(|_| io::Error::other("shutdown already bound"))?;
    Ok(())
}

#[cfg(all(test, feature = "lua"))]
#[path = "shutdown_start_tests.rs"]
mod start_tests;
