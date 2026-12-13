//! Opt-in in-process command sessions. The host owns the backing store.
//! No listeners, reactors or persistence workers are started. The supplied
//! native store owns its Memory/Write/Sync durability contract.
use crate::{
    database::{Database, DatabaseLimit},
    engine::{self, Engine, PersistedView},
    resp::{Args, Decoder, Frame},
    resp_codec::RespVersion,
    session::{Delivery, Session, Waiters},
};
use nazo_state::{ByteStore, DurableStore, WriteStore, pubsub::PubSub};
use std::io;

enum Storage<'a> {
    Memory(&'a ByteStore),
    Sync(PersistedView<'a, true>),
    Write(PersistedView<'a, false>),
}

/// Create one runtime per service and open connections on it. The script cache,
/// registered waiters and subscriptions belong to that runtime. Data and
/// function library definitions are stored in the supplied native store.
pub struct EmbeddedCommands<'a> {
    store: Storage<'a>,
    waiters: Waiters,
    broker: PubSub,
}
impl<'a> EmbeddedCommands<'a> {
    pub fn memory(store: &'a ByteStore) -> Self {
        Self::new(Storage::Memory(store))
    }
    pub fn write(store: &'a WriteStore) -> Self {
        Self::new(Storage::Write(PersistedView::borrowed(store)))
    }
    pub fn sync(store: &'a DurableStore) -> Self {
        Self::new(Storage::Sync(PersistedView::borrowed(store)))
    }
    fn new(store: Storage<'a>) -> Self {
        let broker = PubSub::default();
        let waiters = Waiters {
            databases: DatabaseLimit::Sparse,
            channels: broker.clone(),
            ..Default::default()
        };
        Self {
            store,
            waiters,
            broker,
        }
    }
    pub fn connect(&self, version: RespVersion) -> EmbeddedConnection<'_, 'a> {
        let mut session = Session::default();
        session.bind_authority(&self.waiters.acl);
        let slot = self.waiters.clients.register_embedded(&session.record);
        session.record.attach_tracking(&self.waiters.tracking);
        session.version = version;
        EmbeddedConnection {
            store: &self.store,
            delivery: Delivery::new(&self.broker, &self.waiters),
            session,
            _slot: slot,
            closed: false,
            cpu: Default::default(),
        }
    }
}

/// An independent client with Redis connection state, including SELECT, WATCH,
/// MULTI and negotiated RESP version. The host selects its own calling threads.
///
/// On Linux and Android the slow log can reuse a CPU start less than 8 µs old
/// on this connection and calling thread. Prior work can count towards that
/// estimate and affect off-CPU classification near the 10 ms boundary.
/// Timing, slow-log admission and command totals remain per command.
pub struct EmbeddedConnection<'runtime, 'store> {
    store: &'runtime Storage<'store>,
    delivery: Delivery<'runtime>,
    session: Session,
    // Drop after Session has released its tracking and transport.
    _slot: crate::client::EmbeddedSlot,
    closed: bool,
    cpu: crate::diagnostics::Window,
}
impl EmbeddedConnection<'_, '_> {
    /// Execute a command with binary-safe arguments. A protocol error is
    /// returned as a RESP error frame. I/O and resource failures use io::Error.
    pub fn command(&mut self, argv: &[&[u8]]) -> io::Result<Vec<u8>> {
        if argv.is_empty() || argv.len() > crate::limits::MAX_COMMAND_ARGS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid argument count",
            ));
        }
        let mut bytes = 0;
        let mut spans = Vec::with_capacity(argv.len());
        for arg in argv {
            let start = bytes;
            if arg.len() > crate::resp::MAX_BULK || arg.len() > crate::resp::MAX_FRAME - start {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "command too large",
                ));
            }
            bytes += arg.len();
            spans.push((start, bytes));
        }
        let mut data = Vec::with_capacity(bytes);
        for arg in argv {
            data.extend_from_slice(arg);
        }
        self.execute(Args::from_spans(&data, &spans))
    }

    /// Execute exactly one borrowed RESP request without copying bulk arguments.
    pub fn request(&mut self, frame: &[u8]) -> io::Result<Vec<u8>> {
        let mut decoder = Decoder::default();
        let parsed = match decoder.parse(frame) {
            Ok(parsed) => parsed,
            Err(_) if self.session.version == RespVersion::Resp3 => {
                let Some((wire, len)) = crate::resp_codec::Decoder::default()
                    .normalize_request(frame, self.session.version)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?
                else {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                };
                if len == frame.len()
                    && matches!(Decoder::default().parse(&wire), Ok(Some(Frame::Command(_))))
                {
                    return self.request(&wire);
                }
                return Err(io::ErrorKind::InvalidInput.into());
            }
            Err(msg) => return Err(io::Error::new(io::ErrorKind::InvalidInput, msg)),
        };
        match parsed {
            Some(Frame::Command(end)) if end == frame.len() => self.execute(decoder.command(frame)),
            Some(Frame::Inline(end)) if end == frame.len() => {
                self.execute(decoder.inline_command())
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected one complete command",
            )),
        }
    }
    /// Drain already-available messages without waiting for a publisher.
    pub fn drain_pushes(&mut self) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        self.session.drain(&mut out)?;
        Ok(out)
    }
    fn execute(&mut self, args: Args<'_>) -> io::Result<Vec<u8>> {
        if self.closed
            || self
                .session
                .record
                .closed
                .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(io::ErrorKind::NotConnected.into());
        }
        match self.store {
            Storage::Memory(db) => dispatch(
                *db,
                args,
                &mut self.session,
                &mut self.delivery,
                &mut self.closed,
                &mut self.cpu,
            ),
            Storage::Sync(db) => dispatch(
                db,
                args,
                &mut self.session,
                &mut self.delivery,
                &mut self.closed,
                &mut self.cpu,
            ),
            Storage::Write(db) => dispatch(
                db,
                args,
                &mut self.session,
                &mut self.delivery,
                &mut self.closed,
                &mut self.cpu,
            ),
        }
    }
}
fn dispatch<E: Engine>(
    db: &E,
    args: Args<'_>,
    session: &mut Session,
    delivery: &mut Delivery<'_>,
    closed: &mut bool,
    cpu: &mut crate::diagnostics::Window,
) -> io::Result<Vec<u8>> {
    let _diagnostics = crate::diagnostics::enter_embedded(delivery.waiters, &session.record);
    delivery.waiters.memory.initialize(db)?;
    let result = dispatch_inner(db, args, session, delivery, closed, cpu);
    match result {
        Ok(mut out) => {
            session.finish_command(&mut out, 0);
            Ok(out)
        }
        Err(error) => {
            session.finish_command(&mut Vec::new(), 0);
            Err(error)
        }
    }
}
fn dispatch_inner<E: Engine>(
    db: &E,
    args: Args<'_>,
    session: &mut Session,
    delivery: &mut Delivery<'_>,
    closed: &mut bool,
    cpu: &mut crate::diagnostics::Window,
) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    delivery.waiters.clients.observe(&session.record);
    if !session.authorize(&delivery.waiters.acl, args, &mut out) {
        session.poison();
        crate::diagnostics::rejected(args, &out);
        return Ok(out);
    }
    let waiters = delivery.waiters;
    let record = session.record.clone();
    let mut admission = Some(loop {
        match waiters.clients.admit_command(
            &record,
            session.pause_barrier(args),
            crate::client::pause::interrupt(args),
            || session.pause_classification(args),
        ) {
            crate::client::pause::Admission::Blocked(pause) => {
                session.wait = Some(Box::new(crate::session::Blocked::ClientPause(pause)));
                session.register_wait(args, delivery, 0)?;
                while !session.poll_wait(db, waiters, &mut out)? {
                    delivery.wait_in_process(session.wait_deadline())?;
                    if record.closed.load(std::sync::atomic::Ordering::Acquire) {
                        return Err(io::ErrorKind::NotConnected.into());
                    }
                }
                session.wait = None;
            }
            #[cfg(feature = "lua")]
            crate::client::pause::Admission::Busy { message, .. } => {
                session.reject_busy(args, message, &mut out);
                crate::diagnostics::rejected(args, &out);
                return Ok(out);
            }
            admitted => break admitted,
        }
    });
    let now = std::time::Instant::now();
    cpu.cpu_at(now);
    if !waiters.clients.script_active() {
        let elapsed = delivery.waiters.clients.tick(now);
        // The embedded adapter owns no background thread. One connection performs
        // a bounded maintenance cycle on behalf of this runtime each second.
        let next = delivery
            .waiters
            .embedded_sweep
            .load(std::sync::atomic::Ordering::Relaxed);
        if elapsed >= next
            && delivery
                .waiters
                .embedded_sweep
                .compare_exchange(
                    next,
                    elapsed.saturating_add(1000),
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                )
                .is_ok()
        {
            crate::runtime::sweep(db, waiters)?;
        }
    }
    let _clock = crate::command_clock::CommandClock::enter();
    #[cfg(feature = "replication")]
    if waiters.follower.active()
        && crate::commands::replica_write(args)
        && !crate::commands::script_entry(args.at(0))
    {
        session.reject_replica_write(&mut out);
        crate::diagnostics::rejected(args, &out);
        return Ok(out);
    }
    #[cfg(feature = "replication")]
    if !waiters.follower.permits(args) {
        session.poison();
        crate::resp::error(&mut out, crate::replication::follower::STALE_ERROR);
        crate::diagnostics::rejected(args, &out);
        return Ok(out);
    }
    #[cfg(all(feature = "lua", feature = "cluster"))]
    let _script_routing = waiters
        .cluster
        .as_ref()
        .map(|_| crate::script::Routing::enter(session.asking, session.readonly));
    let pressure = waiters.memory.preflight(
        db,
        waiters,
        admission
            .as_ref()
            .is_some_and(crate::client::pause::Admission::script_owner),
    )?;
    if pressure.oom() && session.deny_oom(args) {
        session.reject_oom(args, &mut out);
        crate::diagnostics::rejected(args, &out);
        return Ok(out);
    }
    let _access = nazo_state::AccessNoTouch::client(
        record.no_touch.load(std::sync::atomic::Ordering::Relaxed),
    );
    let observation = crate::diagnostics::Probe::start(args);
    let _authority = session.authority_scope();
    let plain = session.plain_command(args.at(0));
    let _tracking = waiters.tracking.enter(&record, !plain);
    #[cfg(feature = "replication")]
    let primary = &waiters.primary;
    #[cfg(feature = "replication")]
    let mut history = None;
    #[cfg(feature = "replication")]
    let mut effects = None;
    #[cfg(feature = "replication")]
    let mut replication_before = None;
    #[cfg(feature = "replication")]
    let effect_database = Database::new(db, session.db).with_waiters(waiters);
    #[cfg(feature = "replication")]
    let effect_db = session.db;
    #[cfg(feature = "replication")]
    if primary.active() {
        // Match TCP's lock exclusions: these controls either acquire history
        // themselves or must remain reachable while a script owns it.
        if !admission
            .as_ref()
            .is_some_and(crate::client::pause::Admission::during_script)
            && !crate::persistence::unlocked(args)
            && !waiters.search_unlocked(args)
            && !crate::acknowledgement::is_wait(args.at(0))
            && ![
                b"ROLE".as_slice(),
                b"INFO",
                b"REPLICAOF",
                b"SLAVEOF",
                b"CLUSTER",
            ]
            .iter()
            .any(|name| args.at(0).eq_ignore_ascii_case(name))
        {
            history = primary.lock_if_active();
        }
        #[cfg(feature = "replication")]
        if let Some(history) = history.as_mut() {
            primary.preflight(history, db);
        }
        replication_before = history.as_ref().map(|history| history.offset());
        effects = Some(crate::replication::effects::Command::begin(
            &effect_database,
            effect_db,
            args,
        ));
    }
    let result = (|| {
        if !plain {
            if let Some(done) = session.transaction(db, args, &mut out, delivery, 0) {
                return done;
            }
            if session.control(db, args, &mut out, delivery, 0)? {
                return Ok(());
            }
        }
        let named = Database::new(db, session.db).with_waiters(waiters);
        *closed = engine::execute_version(&named, args, &mut out, session.version)?;
        Ok(())
    })();
    #[cfg(feature = "replication")]
    if let Some(effects) = effects {
        effects.finish(&effect_database, effect_db, args, &out);
    }
    #[cfg(feature = "replication")]
    if let Some(history) = history.as_mut() {
        let offset = primary.capture(history, db);
        if replication_before != Some(offset) {
            session.write_offset = offset;
        }
    }
    #[cfg(feature = "replication")]
    drop(history);
    result?;
    if out.as_slice() == b"+QUEUED\r\n" {
        observation.cancel();
    } else {
        observation.finish(args, &out, 0);
    }
    if session.wait.is_some() {
        drop(admission.take());
        session.register_wait(args, delivery, 0)?;
        let registered = session.wait_deadline();
        while !session.poll_wait(db, waiters, &mut out)? {
            delivery.wait_in_process(session.wait_deadline())?;
        }
        session.wait = None;
        if let Some(deadline) = registered {
            delivery.deadlines.remove(&(deadline, 0));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod native_persistence_tests;

#[cfg(test)]
mod memory_tests;

#[cfg(test)]
mod session_tests;

#[cfg(all(test, feature = "search"))]
mod search_tests;

#[cfg(test)]
mod patch_tests;
