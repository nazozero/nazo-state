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
        Arc, Mutex, OnceLock,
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
    active: Mutex<usize>,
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
    shared_slot: Option<SharedSlot>,
}

struct ActiveTurn<'a>(&'a Waiters);

pub(super) struct Barrier(crate::modes::Modes);

impl Barrier {
    pub(super) fn new(modes: &crate::modes::Modes) -> Self {
        Self(modes.clone())
    }

    pub(super) fn poll(&self) -> bool {
        self.0.raw() & crate::modes::DEFERRED_COMMAND == 0
    }
}

impl<'a> ActiveTurn<'a> {
    fn enter(waiters: &'a Waiters) -> io::Result<Self> {
        let mut active = lock_reply(&waiters.deferred.active);
        if *active == 0 {
            // Drain in-flight fast commands before acquiring any rows. Publish
            // the worker mode while admission is still closed.
            let _transition = waiters.clients.background_transition()?;
            waiters
                .modes
                .set(crate::modes::DEFERRED_COMMAND, Ordering::SeqCst);
        }
        *active += 1;
        Ok(Self(waiters))
    }
}

impl Drop for ActiveTurn<'_> {
    fn drop(&mut self) {
        let mut active = lock_reply(&self.0.deferred.active);
        *active -= 1;
        if *active == 0 {
            self.0
                .modes
                .clear(crate::modes::DEFERRED_COMMAND, Ordering::Release);
            drop(active);
            self.0.clients.wake_waiting();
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
        let long_running = matches!(lane, Lane::Script { long_running: true });
        let (queue, name, shared_slot) = self.queues.select(lane);
        let task = Task {
            shared_slot,
            args,
            socket,
            mailbox: mailbox.clone(),
            notifier,
            slot,
            long_running,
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
            // Queued tasks own no rows. Only executing long commands need
            // the transition, and incidental native work must not extend it.
            let _turn = self
                .long_running
                .then(|| ActiveTurn::enter(waiters))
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
        drop(self.shared_slot);
        self.notifier.ready(self.slot);
    }
}

#[cfg(test)]
#[path = "../tests/unit/deferred.rs"]
mod tests;
