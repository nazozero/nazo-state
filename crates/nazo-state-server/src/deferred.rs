//! The transport can postpone a complete synchronous command without moving
//! its native engine guards. Each task owns the session and request.
use crate::{
    engine::{Engine, EngineSource},
    query_queue::{Queue, QueuedArgs, lock_reply},
    resp::Args,
    session::{Delivery, Session, Waiters, Wake},
};
use std::{
    io,
    net::TcpStream,
    sync::{
        Arc, Mutex, OnceLock, RwLock, RwLockReadGuard,
        atomic::{AtomicUsize, Ordering},
    },
};

type Execute = dyn Fn(Task) + Send + Sync;

#[derive(Default)]
pub(super) struct Coordinator {
    queue: Queue<Task>,
    execute: OnceLock<Arc<Execute>>,
    pending: Arc<AtomicUsize>,
    entering: Mutex<()>,
    active: RwLock<Vec<Active>>,
    revision: Arc<AtomicUsize>,
}

pub(super) struct Completion {
    pub(super) session: Session,
    pub(super) reply: io::Result<(Vec<u8>, bool)>,
}

struct Mailbox {
    session: Option<Session>,
    completion: Option<Completion>,
}

pub(super) struct Pending {
    mailbox: Arc<Mutex<Mailbox>>,
}

impl Pending {
    pub(super) fn take(&self) -> Option<Completion> {
        lock_reply(&self.mailbox).completion.take()
    }
}

struct Task {
    args: QueuedArgs,
    socket: TcpStream,
    mailbox: Arc<Mutex<Mailbox>>,
    notifier: Arc<Wake>,
    slot: usize,
    long_running: bool,
}

type Shards = smallvec::SmallVec<[usize; 8]>;

pub(super) struct Active {
    owner: std::thread::ThreadId,
    // None covers global operations. A preparing script holds no rows.
    shards: Option<Shards>,
}

struct ActiveTurn<'a>(&'a Waiters);

/// A postponed connection keeps its original frame. Retry when the worker
/// publishes its reservation or releases its transaction.
pub(super) struct Barrier(Arc<AtomicUsize>, usize);

impl Barrier {
    pub(super) fn poll(&self) -> bool {
        self.0.load(Ordering::Acquire) != self.1
    }
}

impl<'a> ActiveTurn<'a> {
    fn enter(waiters: &'a Waiters, preparing: bool) -> io::Result<Self> {
        // Only one worker can start the transition from idle. Do not hold
        // the scope lock while waiting for in-flight commands to drain.
        let _entry = lock_reply(&waiters.deferred.entering);
        // Reopen admission only after the reservation lock is released.
        let _transition;
        let mut active = waiters.deferred.active.write().unwrap();
        if active.is_empty() {
            // Drain in-flight fast commands before acquiring any rows. Publish
            // the worker mode while admission is still closed.
            drop(active);
            _transition = waiters.clients.background_transition()?;
            active = waiters.deferred.active.write().unwrap();
            waiters
                .modes
                .set(crate::modes::DEFERRED_COMMAND, Ordering::SeqCst);
        }
        active.push(Active {
            owner: std::thread::current().id(),
            shards: preparing.then(Shards::new),
        });
        Ok(Self(waiters))
    }
}

impl Drop for ActiveTurn<'_> {
    fn drop(&mut self) {
        let mut active = self.0.deferred.active.write().unwrap();
        let owner = std::thread::current().id();
        let index = active
            .iter()
            .rposition(|turn| turn.owner == owner)
            .expect("executing worker");
        active.swap_remove(index);
        if active.is_empty() {
            self.0
                .modes
                .clear(crate::modes::DEFERRED_COMMAND, Ordering::Release);
        }
        drop(active);
        self.0.deferred.notify(self.0);
    }
}

impl Coordinator {
    pub(super) fn revision(&self) -> usize {
        self.revision.load(Ordering::Acquire)
    }

    pub(super) fn since(&self, revision: usize) -> Barrier {
        Barrier(self.revision.clone(), revision)
    }

    pub(super) fn active_barrier(&self, waiters: &Waiters) -> Option<Barrier> {
        let revision = self.revision();
        (waiters.modes.raw() & crate::modes::DEFERRED_COMMAND != 0).then(|| self.since(revision))
    }

    fn notify(&self, waiters: &Waiters) {
        self.revision.fetch_add(1, Ordering::Release);
        waiters.clients.wake_waiting();
    }

    /// Publish before taking any rows. The write guard drains inline readers
    /// of the previous scope, including when a fixed plan becomes global.
    pub(crate) fn reserve_rows(&self, waiters: &Waiters, db: &impl Engine, keys: Option<&[&[u8]]>) {
        if waiters.modes.raw() & crate::modes::DEFERRED_COMMAND == 0 {
            return;
        }
        let shards = keys
            .filter(|keys| keys.len() <= nazo_state::MAX_WRITE_KEYS)
            .and_then(|keys| {
                let store = db.memory_view()?;
                let mut ids = keys
                    .iter()
                    .map(|key| store.key_shard(key))
                    .collect::<Option<Shards>>()?;
                ids.sort_unstable();
                ids.dedup();
                Some(ids)
            });
        let owner = std::thread::current().id();
        let mut active = self.active.write().unwrap();
        if let Some(turn) = active
            .iter_mut()
            .find(|turn| turn.owner == owner && turn.shards.is_some())
        {
            turn.shards = shards;
            // A reactor that raced the transition or the write guard could
            // not inspect the reservation. Let it retry before the VM runs.
            drop(active);
            self.notify(waiters);
        }
    }

    /// Pin the published scope until the inline command has released its rows.
    /// Never wait on a worker from the reactor.
    #[inline(never)]
    pub(crate) fn independent(
        &self,
        db: &impl Engine,
        database: u64,
        cmd: crate::engine::FastCmd,
        args: Args<'_>,
    ) -> Option<RwLockReadGuard<'_, Vec<Active>>> {
        let active = self.active.try_read().ok()?;
        if active.is_empty() || active.iter().any(|turn| turn.shards.is_none()) {
            return None;
        }
        let store = db.memory_view()?;
        let metadata = &crate::commands::metadata::names()[usize::from(cmd.id())];
        crate::commands::visit_keys(args, 0, metadata, |key, _| {
            nazo_state::DatabaseId(database).with_key(key, |physical| {
                if store.key_shard(physical).is_some_and(|id| {
                    active.iter().all(|turn| {
                        turn.shards
                            .as_ref()
                            .is_some_and(|ids| ids.binary_search(&id).is_err())
                    })
                }) {
                    Ok(())
                } else {
                    Err("contended shard")
                }
            })
        })
        .ok()?;
        Some(active)
    }

    pub(super) fn bind<E: EngineSource + Send + Sync + 'static>(
        &self,
        db: &Arc<E>,
        waiters: &Arc<Waiters>,
    ) {
        let db = Arc::downgrade(db);
        let waiters = Arc::downgrade(waiters);
        let execute = move |task: Task| {
            let (Some(db), Some(waiters)) = (db.upgrade(), waiters.upgrade()) else {
                task.fail(io::ErrorKind::NotConnected.into());
                return;
            };
            db.with_engine(|db| task.run(db, &waiters));
        };
        let _ = self.execute.set(Arc::new(execute));
    }

    pub(super) fn submit(
        &self,
        session: &mut Session,
        args: Args<'_>,
        delivery: &mut Delivery<'_>,
        slot: usize,
        socket: &TcpStream,
        long_running: bool,
    ) -> io::Result<Option<Pending>> {
        let Some(execute) = self.execute.get() else {
            if session.requires_strict_commit(args) {
                return Err(io::Error::other("deferred command worker unavailable"));
            }
            return Ok(None);
        };
        let Some(args) = QueuedArgs::capture(args, &self.pending) else {
            return Err(io::Error::other("deferred request budget exhausted"));
        };
        let notifier = delivery.notifier()?;
        let socket = socket.try_clone()?;
        // Publish the reactor's waiting registration before scheduling. The
        // worker may immediately rebind the same record to its local notifier
        // when admission is transitioning; the reactor must not overwrite it.
        session
            .record
            .postponed
            .store(false, std::sync::atomic::Ordering::Release);
        session.record.wait(&notifier, slot);
        let mailbox = Arc::new(Mutex::new(Mailbox {
            session: Some(session.suspend()),
            completion: None,
        }));
        let task = Task {
            args,
            socket,
            mailbox: mailbox.clone(),
            notifier,
            slot,
            long_running,
        };
        let execute = execute.clone();
        if let Err(error) = self.queue.submit(
            task,
            "nazo-script",
            || move |task| execute(task),
            || io::Error::other("deferred command workers are busy"),
        ) {
            let mut mailbox = lock_reply(&mailbox);
            *session = mailbox
                .session
                .take()
                .expect("rejected task still owns session");
            session
                .record
                .waiting
                .store(false, std::sync::atomic::Ordering::Release);
            return Err(error);
        }
        Ok(Some(Pending { mailbox }))
    }
}

impl Task {
    fn fail(self, error: io::Error) {
        let mut mailbox = lock_reply(&self.mailbox);
        let session = mailbox.session.take().expect("pending session");
        mailbox.completion = Some(Completion {
            session,
            reply: Err(error),
        });
        drop(mailbox);

        self.notifier.ready(self.slot);
    }

    fn run<E: Engine>(self, db: &E, waiters: &Waiters) {
        let mut session = lock_reply(&self.mailbox)
            .session
            .take()
            .expect("pending session");
        let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // Queued tasks own no rows.
            let _turn = self
                .long_running
                .then(|| {
                    let verb = self.args.as_args().at(0);
                    ActiveTurn::enter(
                        waiters,
                        crate::scripting::is_eval(verb) || crate::scripting::is_fcall(verb),
                    )
                })
                .transpose()?;
            let execute = |session: &mut Session| {
                crate::connection::execute_deferred(
                    &self.socket,
                    session,
                    db,
                    waiters,
                    self.args.as_args(),
                    self.notifier.clone(),
                    self.slot,
                )
            };
            if !E::MAY_BLOCK {
                return execute(&mut session);
            }
            let Some(port) = db.commit_port() else {
                return execute(&mut session);
            };
            if session.requires_strict_commit(self.args.as_args()) {
                return execute(&mut session);
            }
            port.prepare_worker();
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            let (reply, pending) = port.turn(
                &mut session,
                || {
                    if E::NEEDS_SYNC {
                        waiters
                            .clients
                            .active
                            .load(std::sync::atomic::Ordering::Relaxed)
                    } else {
                        0
                    }
                },
                |session| {
                    let result = execute(session);
                    // Preserve the existing Write-mode early-ack cutoff.
                    if !E::NEEDS_SYNC && nazo_state::CommitPort::pending() {
                        db.finish_buffered(|| Ok(false))?;
                    }
                    result
                },
                |_, _| {
                    Some(Box::new(move |result| {
                        let _ = send.send(result);
                    }))
                },
            );
            if pending {
                receive
                    .recv()
                    .map_err(|_| io::ErrorKind::BrokenPipe)?
                    .map_err(io::Error::from)?;
            }
            reply
        }))
        .unwrap_or_else(|_| Err(io::Error::other("command worker unwound")));
        self.finish(session, reply);
    }

    fn finish(self, session: Session, reply: io::Result<(Vec<u8>, bool)>) {
        let mut mailbox = lock_reply(&self.mailbox);
        mailbox.completion = Some(Completion { session, reply });
        drop(mailbox);

        self.notifier.ready(self.slot);
    }
}

#[cfg(test)]
#[path = "../tests/unit/deferred.rs"]
mod tests;
