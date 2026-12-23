//! Opt-in in-process command sessions. The host owns the backing store.
//! No listeners, reactors or persistence workers are started. The supplied
//! native store owns its Memory/Write/Sync durability contract.
use crate::{
    database::DatabaseLimit,
    engine::{Engine, PersistedView},
    resp::{Args, Decoder, Frame},
    resp_codec::RespVersion,
    session::{
        Delivery, Session, Waiters,
        dispatch::{Command, Reply},
    },
};
use nazo_state::{ByteStore, DurableStore, WriteStore, pubsub::PubSub};
use std::io;

enum Storage<'a> {
    Memory(&'a ByteStore),
    Sync(PersistedView<'a, true>),
    Write(PersistedView<'a, false>),
}

/// Create one runtime per service and open connections on it. The
/// registered waiters and subscriptions belong to that runtime. Data resides
/// in the supplied native store.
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
        crate::client::pause::init_membarrier();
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
            observation: crate::diagnostics::Binding::registered(&self.waiters, &session.record),
            client: Client {
                delivery: Delivery::new(&self.broker, &self.waiters),
                session,
                slot,
                closed: false,
                cpu: Default::default(),
                clock: crate::session::unified::EmbeddedClock {
                    last_ms_tsc: 0,
                    ticks_1ms: 0,
                    ticks_2us: 0,
                    last_access_sec: 0,
                },
                last_cmd_id: u16::MAX,
            },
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
    observation: crate::diagnostics::Binding,
    client: Client<'runtime>,
}
struct Client<'runtime> {
    delivery: Delivery<'runtime>,
    session: Session,
    // Drop after Session has released its tracking and transport.
    slot: crate::client::EmbeddedSlot,
    closed: bool,
    cpu: crate::diagnostics::Window,
    clock: crate::session::unified::EmbeddedClock,
    last_cmd_id: u16,
}
impl EmbeddedConnection<'_, '_> {
    /// Borrow binary-safe arguments for this call. Queued work owns its inputs.
    /// A protocol error is
    /// returned as a RESP error frame. I/O and resource failures use io::Error.
    pub fn command(&mut self, argv: &[&[u8]]) -> io::Result<Vec<u8>> {
        if argv.is_empty() || argv.len() > crate::limits::MAX_COMMAND_ARGS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid argument count",
            ));
        }
        let mut bytes = 0_usize;
        for arg in argv {
            bytes = bytes.saturating_add(arg.len());
        }
        if bytes > crate::resp::MAX_BULK {
            validate_command_size(argv)?;
        }
        self.execute(Args::Borrowed(argv))
    }

    /// Execute exactly one borrowed RESP request without copying bulk arguments.
    pub fn request(&mut self, frame: &[u8]) -> io::Result<Vec<u8>> {
        let mut decoder = Decoder::default();
        let parsed = match decoder.parse(frame) {
            Ok(parsed) => parsed,
            Err(_) if self.client.session.version == RespVersion::Resp3 => {
                let Some((wire, len)) = crate::resp_codec::Decoder::default()
                    .normalize_request(frame, self.client.session.version)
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
        self.client.session.drain(&mut out)?;
        Ok(out)
    }
    fn execute(&mut self, args: Args<'_>) -> io::Result<Vec<u8>> {
        if self.client.closed
            || self
                .client
                .session
                .record
                .closed
                .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let Self {
            store,
            client:
                Client {
                    delivery,
                    session,
                    cpu,
                    clock,
                    last_cmd_id,
                    ..
                },
            ..
        } = self;
        let mut out = Vec::new();
        let mut ctx = crate::session::unified::UnifiedCtx {
            waiters: delivery.waiters,
            cpu: Some(cpu),
            last_cmd_id,
            shard: None,
            turn_cpu: None,
            tsc_ready: false,
            ticks_2us: 0,
            membarrier: crate::client::pause::membarrier_enabled(),
            embedded_tick: Some(clock),
        };
        let executed = match store {
            Storage::Memory(db) => session.try_execute_unified::<false, _>(
                *db,
                args,
                &mut out,
                &mut ctx,
                |out, reply, version| {
                    reply.append(out, version);
                    0
                },
            )?,
            Storage::Sync(db) => try_execute_persisted(session, db, args, &mut out, &mut ctx)?,
            Storage::Write(db) => try_execute_persisted(session, db, args, &mut out, &mut ctx)?,
        };
        if executed {
            return Ok(out);
        }
        self.execute_slow(args)
    }

    #[cold]
    fn execute_slow(&mut self, args: Args<'_>) -> io::Result<Vec<u8>> {
        self.client.last_cmd_id = u16::MAX;
        let _diagnostics = self.observation.enter();
        match self.store {
            Storage::Memory(db) => self.client.dispatch(*db, args),
            Storage::Sync(db) => self.client.dispatch(db, args),
            Storage::Write(db) => self.client.dispatch(db, args),
        }
    }
}

#[cold]
fn validate_command_size(argv: &[&[u8]]) -> io::Result<()> {
    let mut bytes = 0_usize;
    for arg in argv {
        if arg.len() > crate::resp::MAX_BULK || arg.len() > crate::resp::MAX_FRAME - bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "command too large",
            ));
        }
        bytes += arg.len();
    }
    Ok(())
}

#[inline(never)]
fn try_execute_persisted(
    session: &mut Session,
    db: &impl Engine,
    args: Args<'_>,
    out: &mut Vec<u8>,
    ctx: &mut crate::session::unified::UnifiedCtx<'_>,
) -> io::Result<bool> {
    session.try_execute_unified::<false, _>(db, args, out, ctx, |out, reply, version| {
        reply.append(out, version);
        0
    })
}

impl Client<'_> {
    fn dispatch(&mut self, db: &impl Engine, args: Args<'_>) -> io::Result<Vec<u8>> {
        self.delivery.waiters.memory.initialize(db)?;
        let mut result = self.dispatch_inner(db, args);
        self.session
            .finish_command(result.as_mut().unwrap_or(&mut Vec::new()), 0);
        result
    }

    fn dispatch_inner(&mut self, db: &impl Engine, args: Args<'_>) -> io::Result<Vec<u8>> {
        let Self {
            session,
            delivery,
            closed,
            cpu,
            slot,
            ..
        } = self;
        // The registration outlives every admission, including a blocked command.
        let record = slot.record();
        let mut out = Vec::new();
        delivery.waiters.clients.observe(record);
        let waiters = delivery.waiters;
        if !session.accept(waiters, args, &mut out) {
            return Ok(out);
        }
        let admission = loop {
            match session.admit(waiters, record, args) {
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

                admitted => break admitted,
            }
        };
        let now = std::time::Instant::now();
        cpu.cpu_at(&waiters.clients, now);
        {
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
        if !session.replica_permits(db, waiters, args, &mut out)? {
            return Ok(out);
        }
        let Some(_pressure) = session.memory_permits(db, waiters, args, &mut out)? else {
            return Ok(out);
        };
        let _access = nazo_state::AccessNoTouch::client(
            record.no_touch.load(std::sync::atomic::Ordering::Relaxed),
        );
        let _authority = session.authority_scope();
        #[cfg(feature = "replication")]
        let history = waiters.history(db, args);
        let (_, quit) = session.run_command(
            Command {
                db,
                args,
                slot: 0,
                cluster_routed: false,
            },
            delivery,
            &mut out,
            #[cfg(feature = "replication")]
            history,
            &mut Buffered,
        )?;
        *closed |= quit;
        if session.wait.is_some() {
            drop(admission);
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
}
struct Buffered;
impl Reply for Buffered {}

#[cfg(test)]
#[path = "../tests/unit/embedded/native_persistence_tests.rs"]
mod native_persistence_tests;

#[cfg(test)]
#[path = "../tests/unit/embedded/memory_tests.rs"]
mod memory_tests;

#[cfg(test)]
#[path = "../tests/unit/embedded/session_tests.rs"]
mod session_tests;

#[cfg(all(test, feature = "search"))]
#[path = "../tests/unit/embedded/search_tests.rs"]
mod search_tests;

#[cfg(test)]
#[path = "../tests/unit/embedded/patch_tests.rs"]
mod patch_tests;

#[cfg(test)]
#[path = "../tests/unit/embedded/fast_path_tests.rs"]
mod fast_path_tests;
