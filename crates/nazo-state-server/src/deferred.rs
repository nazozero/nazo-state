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
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

type Execute = dyn Fn(Task) + Send + Sync;

/// One script may share the ordinary workers. Only overlapping scripts
/// start the overflow pool, so a lone script does not double worker arenas.
/// The permit covers both queued and executing tasks, including rejection
/// and unwind. It publishes no data and has no role in transaction ordering.
struct SharedSlot(Arc<AtomicBool>);
impl Drop for SharedSlot {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

struct Lanes<T> {
    primary: Queue<T>,
    overflow: Queue<T>,
    occupied: Arc<AtomicBool>,
}
impl<T> Default for Lanes<T> {
    fn default() -> Self {
        Self {
            primary: Queue::default(),
            overflow: Queue::default(),
            occupied: Arc::default(),
        }
    }
}
pub(super) enum Lane {
    Script { long_running: bool },
    Native,
}
impl<T> Lanes<T> {
    fn select(&self, lane: Lane) -> (&Queue<T>, &'static str, Option<SharedSlot>) {
        if matches!(lane, Lane::Native) {
            return (&self.primary, "nazo-command", None);
        }
        if self.occupied.swap(true, Ordering::Relaxed) {
            (&self.overflow, "nazo-script", None)
        } else {
            (
                &self.primary,
                "nazo-command",
                Some(SharedSlot(self.occupied.clone())),
            )
        }
    }
}

#[derive(Default)]
pub(super) struct Coordinator {
    queues: Lanes<Task>,
    execute: OnceLock<Arc<Execute>>,
    pending: Arc<AtomicUsize>,
    owner: OnceLock<Weak<Waiters>>,
    active: OnceLock<Arc<Active>>,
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
    admission: Option<ActiveTurn>,
    shared_slot: Option<SharedSlot>,
}

struct Active {
    state: Mutex<(usize, bool)>,
    modes: crate::modes::Modes,
    owner: Weak<Waiters>,
}

struct ActiveTurn(Arc<Active>);

pub(super) struct Barrier(crate::modes::Modes);

impl Barrier {
    pub(super) fn new(modes: &crate::modes::Modes) -> Self {
        Self(modes.clone())
    }

    pub(super) fn poll(&self) -> bool {
        self.0.raw() & crate::modes::DEFERRED_COMMAND == 0
    }
}

impl Active {
    fn enter(self: &Arc<Self>) -> ActiveTurn {
        let mut state = lock_reply(&self.state);
        if state.0 == 0 {
            state.1 = false;
            self.modes.set(
                crate::modes::DEFERRED_COMMAND,
                std::sync::atomic::Ordering::SeqCst,
            );
        }
        state.0 += 1;
        ActiveTurn(self.clone())
    }
}

impl ActiveTurn {
    fn prepare(&self, waiters: &Waiters) -> io::Result<()> {
        let mut state = lock_reply(&self.0.state);
        if !state.1 {
            // Existing fast command activities must leave before the first
            // deferred native operation acquires a potentially contended row.
            drop(waiters.clients.background_transition()?);
            state.1 = true;
        }
        Ok(())
    }
}

impl Drop for ActiveTurn {
    fn drop(&mut self) {
        let mut state = lock_reply(&self.0.state);
        state.0 -= 1;
        if state.0 == 0 {
            self.0.modes.clear(
                crate::modes::DEFERRED_COMMAND,
                std::sync::atomic::Ordering::Release,
            );
            drop(state);
            if let Some(waiters) = self.0.owner.upgrade() {
                waiters.clients.wake_waiting();
            }
        }
    }
}

impl Coordinator {
    pub(super) fn bind<E: EngineSource + Send + Sync + 'static>(
        &self,
        db: &Arc<E>,
        waiters: &Arc<Waiters>,
    ) {
        let db = Arc::downgrade(db);
        let waiters = Arc::downgrade(waiters);
        let _ = self.owner.set(waiters.clone());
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
        lane: Lane,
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
        // Incidental native requests must not extend a long-running epoch:
        // sustained ordinary traffic could otherwise keep the service on its
        // worker lane forever, even after the last long command completed.
        let admission = matches!(lane, Lane::Script { long_running: true }).then(|| {
            self.active
                .get_or_init(|| {
                    Arc::new(Active {
                        state: Mutex::new((0, false)),
                        modes: delivery.waiters.modes.clone(),
                        owner: self
                            .owner
                            .get()
                            .expect("bound deferred coordinator")
                            .clone(),
                    })
                })
                .enter()
        });
        let (queue, name, shared_slot) = self.queues.select(lane);
        let task = Task {
            shared_slot,
            args,
            socket,
            mailbox: mailbox.clone(),
            notifier,
            slot,
            admission,
        };
        let execute = execute.clone();
        if let Err(error) = queue.submit(
            task,
            name,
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
        drop(self.shared_slot);
        self.notifier.ready(self.slot);
    }

    fn run<E: Engine>(self, db: &E, waiters: &Waiters) {
        let mut session = lock_reply(&self.mailbox)
            .session
            .take()
            .expect("pending session");
        let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(admission) = &self.admission {
                admission.prepare(waiters)?;
            }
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
        drop(self.shared_slot);
        self.notifier.ready(self.slot);
    }
}

#[cfg(test)]
#[path = "../tests/unit/deferred.rs"]
mod tests;
