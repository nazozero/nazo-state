//! Opt-in in-process command sessions. The host owns the backing store.
//! No listeners or reactors are started. Explicit AOF configuration may start
//! its file synchronization worker; ordinary native sessions need no worker.
use crate::{
    database::{Database, DatabaseLimit},
    engine::{self, Engine, Persisted},
    resp::{Args, Decoder, Frame},
    resp_codec::RespVersion,
    session::{Delivery, Session, Waiters},
};
use nazo_state::{ByteStore, DurableStore, WriteStore, pubsub::PubSub};
use std::io;

enum Storage<'a> {
    Memory(&'a ByteStore),
    Sync(Persisted<true, &'a DurableStore>),
    Write(Persisted<false, &'a WriteStore>),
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
        Self::new(Storage::Write(Persisted::borrowed(store)))
    }
    pub fn sync(store: &'a DurableStore) -> Self {
        Self::new(Storage::Sync(Persisted::borrowed(store)))
    }
    fn new(store: Storage<'a>) -> Self {
        let broker = PubSub::default();
        let waiters = Waiters {
            databases: DatabaseLimit::Sparse,
            channels: broker.clone(),
            ..Default::default()
        };
        // Optional CONFIG appendonly uses the same committed command stream
        // as TCP. Binding it does not enable recording or start any worker.
        waiters.primary.persistence(waiters.persistence.clone());
        Self {
            store,
            waiters,
            broker,
        }
    }
    pub fn connect(&self, version: RespVersion) -> EmbeddedConnection<'_, 'a> {
        let mut session = Session::default();
        session.bind_authority(&self.waiters.acl);
        self.waiters.clients.register(&session.record);
        session.record.attach_tracking(&self.waiters.tracking);
        session.version = version;
        EmbeddedConnection {
            store: &self.store,
            delivery: Delivery::new(&self.broker, &self.waiters),
            session,
            closed: false,
        }
    }
}

/// An independent client with Redis connection state, including SELECT, WATCH,
/// MULTI and negotiated RESP version. The host selects its own calling threads.
pub struct EmbeddedConnection<'runtime, 'store> {
    store: &'runtime Storage<'store>,
    delivery: Delivery<'runtime>,
    session: Session,
    closed: bool,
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
        let mut data = Vec::new();
        let mut spans = Vec::with_capacity(argv.len());
        for arg in argv {
            let start = data.len();
            if arg.len() > crate::resp::MAX_BULK || arg.len() > crate::resp::MAX_FRAME - start {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "command too large",
                ));
            }
            data.extend_from_slice(arg);
            spans.push((start, data.len()));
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
            ),
            Storage::Sync(db) => dispatch(
                db,
                args,
                &mut self.session,
                &mut self.delivery,
                &mut self.closed,
            ),
            Storage::Write(db) => dispatch(
                db,
                args,
                &mut self.session,
                &mut self.delivery,
                &mut self.closed,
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
) -> io::Result<Vec<u8>> {
    let _diagnostics = crate::diagnostics::enter(
        &delivery.waiters.clients,
        &session.record,
        &delivery.waiters.cluster,
    );
    delivery.waiters.memory.initialize(db)?;
    let result = dispatch_inner(db, args, session, delivery, closed);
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
                while !session.poll_wait(db, &waiters.clients, &waiters.primary, &mut out)? {
                    delivery.wait_in_process(session.wait_deadline())?;
                    if record.closed.load(std::sync::atomic::Ordering::Acquire) {
                        return Err(io::ErrorKind::NotConnected.into());
                    }
                }
                session.wait = None;
            }
            crate::client::pause::Admission::Busy { message, .. } => {
                session.reject_busy(args, message, &mut out);
                crate::diagnostics::rejected(args, &out);
                return Ok(out);
            }
            admitted => break admitted,
        }
    });
    if !waiters.clients.script_active() {
        let elapsed = delivery.waiters.clients.tick(std::time::Instant::now());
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
            waiters.primary.sweep(db, waiters)?;
        }
    }
    let _clock = crate::command_clock::CommandClock::enter();
    if waiters.follower.active()
        && crate::commands::replica_write(args)
        && !crate::script::entry(args.at(0))
    {
        session.reject_replica_write(&mut out);
        crate::diagnostics::rejected(args, &out);
        return Ok(out);
    }
    if !waiters.follower.permits(args) {
        session.poison();
        crate::resp::error(&mut out, crate::replication::follower::STALE_ERROR);
        crate::diagnostics::rejected(args, &out);
        return Ok(out);
    }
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
    let _tracking = waiters
        .tracking
        .enter(&record, !session.plain_command(args.at(0)));
    let primary = &waiters.primary;
    let mut history = None;
    let mut effects = None;
    let mut replication_before = None;
    let mut aof_before = 0;
    let mut persistence_write = false;
    let effect_database = Database::new(db, session.db).with_waiters(waiters);
    let effect_db = session.db;
    if primary.active() {
        // Match TCP's lock exclusions: these controls either acquire history
        // themselves or must remain reachable while a script owns it.
        if !admission
            .as_ref()
            .is_some_and(crate::client::pause::Admission::during_script)
            && !crate::persistence::unlocked(args)
            && !crate::replication::is_wait(args.at(0))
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
        if let Some(history) = history.as_mut() {
            primary.preflight(history, db);
        }
        persistence_write = session.may_write(args);
        if persistence_write {
            waiters.persistence.health()?;
        }
        replication_before = history.as_ref().map(|history| history.offset());
        aof_before = waiters.persistence.sequence();
        effects = Some(crate::replication::effects::Command::begin(
            &effect_database,
            effect_db,
            args,
        ));
    }
    let result = (|| {
        if !session.plain_command(args.at(0)) {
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
    if let Some(effects) = effects {
        effects.finish(&effect_database, effect_db, args, &out);
    }
    if let Some(history) = history.as_mut() {
        let offset = primary.capture(history, db);
        if replication_before != Some(offset) {
            session.write_offset = offset;
        }
        let aof_after = waiters.persistence.sequence();
        if aof_before != aof_after {
            session.aof_sequence = aof_after;
        }
    }
    let persisted = if persistence_write {
        waiters.persistence.health()
    } else {
        Ok(())
    };
    drop(history);
    // The embedded API returns io::Error on persistence failure, so none of
    // this command's buffered success response can escape to its caller.
    result.and(persisted)?;
    if out.as_slice() == b"+QUEUED\r\n" {
        observation.cancel();
    } else {
        observation.finish(args, &out, 0);
    }
    if session.wait.is_some() {
        drop(admission.take());
        session.register_wait(args, delivery, 0)?;
        let registered = session.wait_deadline();
        while !session.poll_wait(db, &waiters.clients, primary, &mut out)? {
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
mod aof_tests;

#[cfg(test)]
mod memory_tests;

#[cfg(test)]
mod session_tests;

#[cfg(test)]
mod search_tests;

#[cfg(test)]
mod patch_tests;
