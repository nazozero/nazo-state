//! Coordinated primary handoff: stop writes, await an applied offset, and PSYNC.
use crate::{
    engine::{Engine, EngineSource},
    resp::{self, Args},
    session::Waiters,
};
use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

mod lifecycle;

#[cfg(test)]
#[path = "failover/cleanup_tests.rs"]
mod cleanup_tests;
#[cfg(test)]
#[path = "failover/lifecycle_tests.rs"]
mod lifecycle_tests;
#[cfg(test)]
#[path = "failover/lock_tests.rs"]
mod lock_tests;

const WAITING: u8 = 0;
const SWITCHING: u8 = 1;
const CANCELLED: u8 = 2;
struct Attempt {
    generation: u64,
    phase: AtomicU8,
    target: Option<SocketAddr>,
    deadline: Option<Instant>,
    force: bool,
}
type Execute = dyn Fn(Arc<Attempt>) + Send + Sync;
#[derive(Default)]
pub(crate) struct Failover {
    active: Mutex<Option<Arc<Attempt>>>,
    execute: OnceLock<Arc<Execute>>,
    generation: AtomicU64,
    closed: AtomicBool,
    workers: OnceLock<Box<lifecycle::Workers>>,
}
impl Drop for Failover {
    fn drop(&mut self) {
        self.request_stop();
    }
}
impl Failover {
    /// Permanently fence attempts without rolling back a published replica role.
    /// The outer owner first closes/drains command admission. Unlike ABORT this
    /// only cancels background progress; receiver cancellation is a separate leaf.
    /// Do not hold active/history/apply/storage/control guards when calling.
    pub(crate) fn request_stop(&self) {
        {
            let _active = self
                .active
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            // Spawn and handle publication both happen under this same lock.
            self.closed.store(true, Ordering::Release);
        }
        if let Some(workers) = self.workers.get() {
            workers.wake();
        }
    }
    /// Wait for every actual attempt thread, including retired generations/TLS.
    /// Call only from the final owner, outside all service working locks.
    pub(crate) fn join(&self) -> io::Result<()> {
        self.request_stop();
        let result = self.workers.get().map_or(Ok(()), |workers| workers.join());
        if !matches!(&result, Err(error) if error.kind() == io::ErrorKind::WouldBlock) {
            self.active
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take();
        }
        result
    }
    pub(crate) fn active(&self) -> bool {
        self.active.lock().unwrap().is_some()
    }
    pub(crate) fn state(&self) -> &'static str {
        self.active
            .lock()
            .unwrap()
            .as_ref()
            .map_or("no-failover", |a| {
                if a.phase.load(Ordering::Acquire) == SWITCHING {
                    "failover-in-progress"
                } else {
                    "waiting-for-sync"
                }
            })
    }
    fn begin_switch(
        &self,
        shared: &Waiters,
        attempt: &Arc<Attempt>,
        target: SocketAddr,
        capture: impl FnOnce() -> (String, i64),
    ) -> io::Result<bool> {
        // The command or EXEC that aborts this attempt can already own history.
        // Capture before active, then revalidate the attempt before changing role.
        let (id, offset) = capture();
        let active = self.active.lock().unwrap();
        if self.closed.load(Ordering::Acquire)
            || !active.as_ref().is_some_and(|a| Arc::ptr_eq(a, attempt))
        {
            return Ok(false);
        }
        attempt.phase.store(SWITCHING, Ordering::Release);
        shared.follower.configure_failover(target, id, offset)?;
        shared.primary.disconnect_replicas();
        Ok(true)
    }
    pub(crate) fn abort(&self, shared: &Waiters) -> bool {
        let mut current = self.active.lock().unwrap();
        let Some(attempt) = current.take() else {
            return false;
        };
        if attempt.phase.swap(CANCELLED, Ordering::AcqRel) == SWITCHING {
            let _ = shared.follower.configure(None);
        }
        shared.follower.coordinating(false);
        true
    }
    pub(crate) fn command(
        self: &Arc<Self>,
        shared: &Waiters,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        if self.closed.load(Ordering::Acquire) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if shared.cluster_mode() {
            resp::error(
                out,
                "-ERR FAILOVER not allowed in cluster mode. Use CLUSTER FAILOVER command instead.",
            );
            return Ok(());
        }
        if args.len() == 2 && args.at(1).eq_ignore_ascii_case(b"ABORT") {
            if self.abort(shared) {
                out.extend_from_slice(resp::OK);
            } else {
                resp::error(out, "-ERR No failover in progress.");
            }
            return Ok(());
        }
        let mut timeout = None;
        let mut target = None;
        let mut force = false;
        let mut at = 1;
        while at < args.len() {
            let word = args.at(at);
            if word.eq_ignore_ascii_case(b"TIMEOUT") && timeout.is_none() && at + 1 < args.len() {
                let value = match crate::commands::integer::<i64>(args.at(at + 1)) {
                    Ok(v) => v,
                    Err(e) => {
                        resp::error(out, &format!("-{e}"));
                        return Ok(());
                    }
                };
                if value <= 0 {
                    resp::error(out, "-ERR FAILOVER timeout must be greater than 0");
                    return Ok(());
                }
                timeout = Some(Duration::from_millis(value as u64));
                at += 2;
            } else if word.eq_ignore_ascii_case(b"TO") && target.is_none() && at + 2 < args.len() {
                let port = match crate::commands::integer::<i64>(args.at(at + 2)) {
                    Ok(v) => v,
                    Err(e) => {
                        resp::error(out, &format!("-{e}"));
                        return Ok(());
                    }
                };
                target = Some((args.at(at + 1), port));
                at += 3;
            } else if word.eq_ignore_ascii_case(b"FORCE") && !force {
                force = true;
                at += 1;
            } else {
                resp::error(out, "-ERR syntax error");
                return Ok(());
            }
        }
        let mut active = self.active.lock().unwrap();
        if self.closed.load(Ordering::Acquire) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if active.is_some() {
            resp::error(out, "-ERR FAILOVER already in progress.");
            return Ok(());
        }
        if shared.follower.active() {
            resp::error(out, "-ERR FAILOVER is not valid when server is a replica.");
            return Ok(());
        }
        let peers = shared.primary.failover_replicas();
        if peers.is_empty() {
            resp::error(out, "-ERR FAILOVER requires connected replicas.");
            return Ok(());
        }
        if force && (timeout.is_none() || target.is_none()) {
            resp::error(
                out,
                "-ERR FAILOVER with force option requires both a timeout and target HOST and IP.",
            );
            return Ok(());
        }
        let target = if let Some((host, port)) = target {
            let Some((address, ack)) = peers.iter().find(|(address, _)| {
                address
                    .ip()
                    .to_string()
                    .as_bytes()
                    .eq_ignore_ascii_case(host)
                    && i64::from(address.port()) == port
            }) else {
                resp::error(out, "-ERR FAILOVER target HOST and PORT is not a replica.");
                return Ok(());
            };
            if ack.is_none() {
                resp::error(out, "-ERR FAILOVER target replica is not online.");
                return Ok(());
            }
            Some(*address)
        } else {
            None
        };
        let Some(execute) = self.execute.get().cloned() else {
            resp::error(out, "-ERR replication transport unavailable");
            return Ok(());
        };
        let attempt = Arc::new(Attempt {
            generation: self.generation.fetch_add(1, Ordering::Relaxed) + 1,
            phase: AtomicU8::new(WAITING),
            target,
            deadline: timeout.and_then(|v| Instant::now().checked_add(v)),
            force,
        });
        self.start(shared, &mut active, attempt, execute)?;
        out.extend_from_slice(resp::OK);
        Ok(())
    }
    fn start(
        &self,
        shared: &Waiters,
        active: &mut MutexGuard<'_, Option<Arc<Attempt>>>,
        attempt: Arc<Attempt>,
        execute: Arc<Execute>,
    ) -> io::Result<()> {
        if self.closed.load(Ordering::Acquire) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        **active = Some(attempt.clone());
        shared.follower.coordinating(true);
        shared.clients.failover_request(attempt.generation);
        if let Err(error) = self
            .workers
            .get_or_init(Default::default)
            .spawn(move || execute(attempt))
        {
            let attempt = active.take().unwrap();
            shared.follower.coordinating(false);
            shared.clients.failover_cancel(attempt.generation);
            return Err(error);
        }
        Ok(())
    }
}

fn finish_attempt(
    db: &impl Engine,
    shared: &Waiters,
    attempt: &Arc<Attempt>,
    result: io::Result<()>,
) {
    {
        let mut active = shared.failover.active.lock().unwrap();
        if active.as_ref().is_some_and(|a| Arc::ptr_eq(a, attempt)) {
            if result.is_err() && attempt.phase.load(Ordering::Acquire) == SWITCHING {
                let _ = shared.follower.configure(None);
            }
            active.take();
            shared.follower.coordinating(false);
        }
    }
    shared.clients.failover_resume(db, attempt.generation);
    if let Err(error) = result {
        eprintln!("failover: {error}");
    }
}

pub(crate) fn bind<E: EngineSource + Send + Sync + 'static>(
    db: &Arc<E>,
    shared: &Arc<Waiters>,
) -> io::Result<()> {
    let backend = Arc::downgrade(db);
    let waiters = Arc::downgrade(shared);
    shared
        .failover
        .execute
        .set(Arc::new(move |attempt| {
            let (Some(db), Some(shared)) = (backend.upgrade(), waiters.upgrade()) else {
                return;
            };
            db.with_engine(|db| {
                shared.clients.failover_quiesce(db, attempt.generation);
                let result = (|| -> io::Result<()> {
                    let (_, target_offset) = shared.primary.failover_cursor(db);
                    shared.primary.getack();
                    shared.primary.flush_getack(&shared.clients);
                    let target = loop {
                        if attempt.phase.load(Ordering::Acquire) == CANCELLED
                            || shared.failover.closed.load(Ordering::Acquire)
                        {
                            return Ok(());
                        }
                        if attempt.deadline.is_some_and(|at| Instant::now() >= at) {
                            if attempt.force {
                                break attempt.target.unwrap();
                            }
                            return Err(io::Error::new(
                                io::ErrorKind::TimedOut,
                                "replica never caught up before failover timeout",
                            ));
                        }
                        let target = shared.primary.failover_replicas().into_iter().find(
                            |(address, ack)| {
                                attempt.target.is_none_or(|target| target == *address)
                                    && ack.is_some_and(|offset| offset >= target_offset)
                            },
                        );
                        if let Some((target, _)) = target {
                            break target;
                        }
                        std::thread::park_timeout(Duration::from_millis(10));
                    };
                    if !shared
                        .failover
                        .begin_switch(&shared, &attempt, target, || {
                            shared.primary.failover_cursor(db)
                        })?
                    {
                        return Ok(());
                    }
                    loop {
                        if attempt.phase.load(Ordering::Acquire) == CANCELLED
                            || shared.failover.closed.load(Ordering::Acquire)
                        {
                            return Ok(());
                        }
                        if shared.follower.connected() {
                            return Ok(());
                        }
                        if shared.follower.failover_refused() {
                            return Err(io::Error::other("target refused PSYNC FAILOVER"));
                        }
                        std::thread::park_timeout(Duration::from_millis(10));
                    }
                })();
                finish_attempt(db, &shared, &attempt, result);
            });
        }))
        .map_err(|_| io::Error::other("failover already bound"))?;
    Ok(())
}
