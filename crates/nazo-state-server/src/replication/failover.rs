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
        Arc, Condvar, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    thread::{JoinHandle, Thread},
    time::{Duration, Instant},
};

#[cfg(test)]
#[path = "failover/cleanup_tests.rs"]
mod cleanup_tests;
#[cfg(test)]
#[path = "failover/lock_tests.rs"]
mod lock_tests;
#[cfg(test)]
#[path = "failover/owner_tests.rs"]
mod owner_tests;
#[cfg(test)]
#[path = "failover/phase_tests.rs"]
mod phase_tests;

const WAITING: u8 = 0;
// Cancellation stops work without erasing the role change that error cleanup
// must undo. Both facts fit in the existing phase atomic.
const SWITCHING: u8 = 1;
const CANCELLED: u8 = 2;
const OWNER_IDLE: u8 = 0;
const OWNER_PUBLISHED: u8 = 1;
const OWNER_CLOSED: u8 = 2;
struct Attempt {
    generation: u64,
    phase: AtomicU8,
    target: Option<SocketAddr>,
    deadline: Option<Instant>,
    force: bool,
}
type Execute = dyn Fn(Arc<Attempt>) + Send + Sync;
struct Worker {
    thread: Thread,
    handle: Option<JoinHandle<()>>,
}
#[derive(Default)]
struct State {
    pending: Option<Arc<Attempt>>,
    worker: Option<Worker>,
    closed: bool,
    joining: bool,
    join_failed: bool,
}
#[derive(Default)]
struct Owner {
    state: Mutex<State>,
    changed: Condvar,
}
impl Owner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    fn recover(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}
#[derive(Default)]
pub(crate) struct Failover {
    active: Mutex<Option<Arc<Attempt>>>,
    owner: OnceLock<Arc<Owner>>,
    publication: AtomicU8,
    execute: OnceLock<Arc<Execute>>,
    generation: AtomicU64,
    #[cfg(test)]
    before_publish: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    #[cfg(test)]
    after_close: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}
impl Drop for Failover {
    fn drop(&mut self) {
        if self.owner.get().is_some() {
            self.request_stop();
        }
    }
}
impl Failover {
    fn publish_owner(&self) -> io::Result<&Arc<Owner>> {
        if self.publication.load(Ordering::Acquire) == OWNER_CLOSED {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let owner = self.owner.get_or_init(Default::default);
        #[cfg(test)]
        {
            let checkpoint = self.before_publish.lock().unwrap().take();
            if let Some(checkpoint) = checkpoint {
                checkpoint();
            }
        }
        // A published owner always exists. A stop that wins before publication
        // prevents a late command from creating a mailbox entry or a worker.
        match self.publication.compare_exchange(
            OWNER_IDLE,
            OWNER_PUBLISHED,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) | Err(OWNER_PUBLISHED) => Ok(owner),
            Err(_) => Err(io::ErrorKind::NotConnected.into()),
        }
    }
    /// Permanently cancel handoff work without changing the follower's role.
    /// The service owner may revoke receiver transport first, but must keep
    /// follower role changes available until this worker has actually joined.
    pub(crate) fn request_stop(&self) {
        let _ = self.stop_owner();
    }
    fn stop_owner(&self) -> Option<&Arc<Owner>> {
        let previous = self.publication.swap(OWNER_CLOSED, Ordering::AcqRel);
        #[cfg(test)]
        {
            let checkpoint = self.after_close.lock().unwrap().take();
            if let Some(checkpoint) = checkpoint {
                checkpoint();
            }
        }
        if previous == OWNER_IDLE {
            return None;
        }
        let owner = self.owner.get()?;
        let worker = {
            // Command publication and stop share active -> owner. No history,
            // admission control, storage or follower role operation is entered.
            let active = self
                .active
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let mut state = owner.recover();
            state.closed = true;
            if let Some(attempt) = active.as_ref() {
                attempt.phase.fetch_or(CANCELLED, Ordering::Release);
            }
            if let Some(attempt) = state.pending.as_ref() {
                attempt.phase.fetch_or(CANCELLED, Ordering::Release);
            }
            state.worker.as_ref().map(|worker| worker.thread.clone())
        };
        owner.changed.notify_all();
        if let Some(worker) = worker {
            worker.unpark();
        }
        Some(owner)
    }
    /// Wait for the actual worker and its TLS destructors, outside service locks.
    pub(crate) fn join(&self) -> io::Result<()> {
        let Some(owner) = self.stop_owner() else {
            return Ok(());
        };
        let handle = {
            let mut state = owner.recover();
            loop {
                // Preserve identity even while another caller owns the handle.
                if state
                    .worker
                    .as_ref()
                    .is_some_and(|worker| worker.thread.id() == std::thread::current().id())
                {
                    return Err(io::Error::other("failover worker cannot join itself"));
                }
                if !state.joining {
                    break;
                }
                state = owner
                    .changed
                    .wait(state)
                    .unwrap_or_else(|error| error.into_inner());
            }
            let Some(handle) = state
                .worker
                .as_mut()
                .and_then(|worker| worker.handle.take())
            else {
                return Self::join_result(state.join_failed);
            };
            state.joining = true;
            handle
        };
        let joined = handle.join();
        let failed = joined.is_err();
        let mut state = owner.recover();
        state.worker = None;
        state.joining = false;
        state.join_failed |= failed;
        let result = Self::join_result(state.join_failed);
        drop(state);
        // A failed source upgrade or a worker panic can leave its cancelled
        // metadata behind. Actual thread completion now makes it safe to retire.
        self.active
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        owner.changed.notify_all();
        // A payload destructor may unwind this caller only after every waiter
        // can observe the actual join and its sticky failure, outside all locks.
        drop(joined);
        result
    }
    fn join_result(failed: bool) -> io::Result<()> {
        if failed {
            Err(io::Error::other("failover worker panicked"))
        } else {
            Ok(())
        }
    }
    pub(crate) fn active(&self) -> bool {
        self.active
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|attempt| attempt.phase.load(Ordering::Acquire) & CANCELLED == 0)
    }
    pub(crate) fn state(&self) -> &'static str {
        self.active
            .lock()
            .unwrap()
            .as_ref()
            .filter(|attempt| attempt.phase.load(Ordering::Acquire) & CANCELLED == 0)
            .map_or("no-failover", |a| {
                if a.phase.load(Ordering::Acquire) & SWITCHING != 0 {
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
        if self.publication.load(Ordering::Acquire) == OWNER_CLOSED
            || attempt.phase.load(Ordering::Acquire) & CANCELLED != 0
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
        if self.publication.load(Ordering::Acquire) == OWNER_CLOSED {
            return false;
        }
        let Some(attempt) = current.take() else {
            return false;
        };
        if attempt.phase.fetch_or(CANCELLED, Ordering::AcqRel) & SWITCHING != 0 {
            let _ = shared.follower.configure(None);
        }
        shared.follower.coordinating(false);
        drop(current);
        if let Some(owner) = self.owner.get() {
            let worker = owner
                .lock()
                .worker
                .as_ref()
                .map(|worker| worker.thread.clone());
            owner.changed.notify_one();
            if let Some(worker) = worker {
                worker.unpark();
            }
        }
        true
    }
    pub(crate) fn command(
        self: &Arc<Self>,
        shared: &Waiters,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        if self.publication.load(Ordering::Acquire) == OWNER_CLOSED {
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
        let owner = self.publish_owner()?;
        let mut active = self.active.lock().unwrap();
        if self.publication.load(Ordering::Acquire) == OWNER_CLOSED {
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
        let mut state = owner.lock();
        if state.closed {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let attempt = Arc::new(Attempt {
            generation: self.generation.fetch_add(1, Ordering::Relaxed) + 1,
            phase: AtomicU8::new(WAITING),
            target,
            deadline: timeout.and_then(|v| Instant::now().checked_add(v)),
            force,
        });
        *active = Some(attempt.clone());
        shared.follower.coordinating(true);
        shared.clients.failover_request(attempt.generation);
        // An ABORT can retire a queued generation before the running one exits.
        // Only that cancelled pending entry may be replaced; never grow a queue.
        debug_assert!(
            state
                .pending
                .as_ref()
                .is_none_or(|pending| { pending.phase.load(Ordering::Acquire) & CANCELLED != 0 })
        );
        state.pending = Some(attempt.clone());
        if state.worker.is_none() {
            let worker_owner = owner.clone();
            match std::thread::Builder::new()
                .name("nazo-failover".into())
                .spawn(move || run(worker_owner, execute))
            {
                Ok(handle) => {
                    state.worker = Some(Worker {
                        thread: handle.thread().clone(),
                        handle: Some(handle),
                    });
                }
                Err(error) => {
                    active.take();
                    state.pending.take();
                    attempt.phase.fetch_or(CANCELLED, Ordering::Release);
                    shared.follower.coordinating(false);
                    shared.clients.failover_cancel(attempt.generation);
                    return Err(error);
                }
            }
        }
        drop(state);
        drop(active);
        owner.changed.notify_one();
        out.extend_from_slice(resp::OK);
        Ok(())
    }
}

fn run(owner: Arc<Owner>, execute: Arc<Execute>) {
    struct Exit(Arc<Owner>);
    impl Drop for Exit {
        fn drop(&mut self) {
            let mut state = self.0.recover();
            state.closed = true;
            if let Some(pending) = state.pending.take() {
                pending.phase.fetch_or(CANCELLED, Ordering::Release);
            }
            drop(state);
            self.0.changed.notify_all();
        }
    }
    let _exit = Exit(owner.clone());
    loop {
        let attempt = {
            let mut state = owner.lock();
            loop {
                // The final cancelled mailbox entry still owns an admission
                // generation. Run its cleanup before exiting the closed owner.
                if let Some(pending) = state.pending.take() {
                    break pending;
                }
                if state.closed {
                    return;
                }
                state = owner.changed.wait(state).unwrap();
            }
        };
        // The closure holds only Weak source/service bindings between attempts.
        execute(attempt);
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
            if result.is_err() && attempt.phase.load(Ordering::Acquire) & SWITCHING != 0 {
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
                if attempt.phase.load(Ordering::Acquire) & CANCELLED == 0 {
                    shared.clients.failover_quiesce(db, attempt.generation);
                }
                let result = (|| -> io::Result<()> {
                    if attempt.phase.load(Ordering::Acquire) & CANCELLED != 0 {
                        return Ok(());
                    }
                    let (_, target_offset) = shared.primary.failover_cursor(db);
                    shared.primary.getack();
                    shared.primary.flush_getack(&shared.clients);
                    let target = loop {
                        if attempt.phase.load(Ordering::Acquire) & CANCELLED != 0 {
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
                        if attempt.phase.load(Ordering::Acquire) & CANCELLED != 0 {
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
