//! RESP command sessions over the native store, in process or over TCP.
mod acl;
mod admission;
mod blocking_list;
mod blocking_stream;
mod client;
mod cluster;
mod collect;
mod command_clock;
mod commands;
mod config;
mod database;
mod debug;
mod diagnostics;
mod embedded;
mod engine;
mod himport;
mod keyspace;
mod limits;
mod lolwut;
mod memory;
mod memory_controls;
mod native_io;
mod persistence;
mod pipeline;
mod published;
mod pubsub;
mod reactor;
mod replication;
mod resp;
pub mod resp_codec;
pub use embedded::{EmbeddedCommands, EmbeddedConnection};
mod script;
mod search;
mod search_cluster;
#[cfg(feature = "sentinel")]
mod sentinel;
mod session;
mod shutdown;
mod sync_group;
#[cfg(feature = "timeseries")]
mod timeseries_cluster;
mod transaction;
mod transfer;

use engine::{Engine, Memory, Persisted, ReadReply, execute_with_reply};
use resp::{Decoder, MAX_FRAME, error};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const RECEIVE: usize = 16 * 1024;
const RETAIN_BUFFER: usize = 2 * 1024 * 1024;
const DIRECT_BULK: usize = 32 * 1024;
const REPLY_BATCH: usize = 64 * 1024;
const COMMAND_BUDGET: usize = 64;
const MAINTENANCE: Duration = Duration::from_millis(50);
const WAIT_LIMIT: Duration = Duration::from_secs(10);
const SYNC_TURN: Duration = Duration::from_micros(250);

struct Connection {
    socket: TcpStream,
    rx: Vec<u8>,
    tx: Vec<u8>,
    decoder: Decoder,
    extended: Option<Box<resp_codec::Decoder>>,
    session: session::Session,
    pushes: bool,
    sent: usize,
    closing: bool,
    buffered: bool,
    coalescing: bool,
    release_tx: bool,
    blocked: Option<Instant>,
    partial: Option<Instant>,
    script_offload: bool,
    script_worker: bool,
}

/// Try one nonblocking scatter/gather send while the read guard pins the value.
/// Pending bytes become connection-owned before the guard is released.
fn send_large_bulk(mut socket: impl Write, pending: &mut Vec<u8>, value: &[u8]) -> io::Result<()> {
    let mut header = [0; 24];
    let header = resp::numeric_line(&mut header, b'$', value.len() as i64);
    let prefix = pending.len();
    let chunks = [
        io::IoSlice::new(pending),
        io::IoSlice::new(header),
        io::IoSlice::new(value),
        io::IoSlice::new(b"\r\n"),
    ];
    let mut sent = match socket.write_vectored(&chunks) {
        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
        Ok(sent) => sent,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            0
        }
        Err(e) => return Err(e),
    };
    let consumed = sent.min(prefix);
    if consumed == prefix {
        pending.clear();
    } else if consumed != 0 {
        pending.drain(..consumed);
    }
    sent -= consumed;
    let remaining = header.len() + value.len() + 2 - sent;
    if remaining == 0 {
        return Ok(());
    }
    let final_len = pending.len() + remaining;
    // Keep the existing release decision when geometric growth can cross the
    // retention bound. Else both growth policies keep or discard this buffer.
    if final_len <= RETAIN_BUFFER / 2 || final_len > RETAIN_BUFFER {
        pending.reserve(remaining);
    }
    for chunk in [header, value, b"\r\n"] {
        let skip = sent.min(chunk.len());
        pending.extend_from_slice(&chunk[skip..]);
        sent -= skip;
    }
    Ok(())
}

// The caller has checked every size limit before emitting the array prefix.
fn send_large_array<V: AsRef<[u8]> + ?Sized>(
    mut socket: impl Write,
    pending: &mut Vec<u8>,
    values: &[Option<&V>],
    size: usize,
    version: resp_codec::RespVersion,
) -> io::Result<()> {
    use std::io::IoSlice;

    debug_assert!(pending.is_empty());
    let mut headers = vec![[0; 24]; values.len()];
    let mut prefix = [0; 24];
    let mut parts = Vec::with_capacity(1 + 2 * values.len() + usize::from(!values.is_empty()));
    parts.push(IoSlice::new(resp::numeric_line(
        &mut prefix,
        b'*',
        values.len() as i64,
    )));
    // Join each interior bulk terminator to the next header. Payload slices
    // remain borrowed, and only the final bulk needs its own terminator slice.
    let mut previous_bulk = false;
    for (value, header) in values.iter().zip(&mut headers) {
        if let Some(value) = value {
            let bytes = value.as_ref();
            let mut start =
                header.len() - resp::numeric_line(header, b'$', bytes.len() as i64).len();
            if previous_bulk {
                // Preflight bounds lengths to MAX_BULK, leaving at least two
                // bytes before the numeric header in its existing slot.
                start -= 2;
                header[start..start + 2].copy_from_slice(b"\r\n");
            }
            parts.push(IoSlice::new(&header[start..]));
            parts.push(IoSlice::new(bytes));
            previous_bulk = true;
        } else {
            let nil: &[u8] = match (previous_bulk, version) {
                (true, resp_codec::RespVersion::Resp2) => b"\r\n$-1\r\n",
                (true, resp_codec::RespVersion::Resp3) => b"\r\n_\r\n",
                (false, _) => resp::nil(version),
            };
            parts.push(IoSlice::new(nil));
            previous_bulk = false;
        }
    }
    if previous_bulk {
        parts.push(IoSlice::new(b"\r\n"));
    }
    let sent = match socket.write_vectored(&parts) {
        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
        Ok(n) => n,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            0
        }
        Err(e) => return Err(e),
    };
    if sent < size {
        pending.reserve(size - sent);
        let mut rest = parts.as_mut_slice();
        IoSlice::advance_slices(&mut rest, sent);
        for part in rest {
            pending.extend_from_slice(part);
        }
    }
    Ok(())
}

impl Connection {
    fn new(socket: TcpStream) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        socket.set_nodelay(true)?;
        let local = socket.peer_addr()?.ip().is_loopback();
        let session = session::Session::default().with_local(local);
        session.record.socket(&socket)?;
        Ok(Self {
            socket,
            rx: Vec::new(),
            tx: Vec::new(),
            decoder: Decoder::default(),
            extended: None,
            session,
            pushes: false,
            sent: 0,
            closing: false,
            buffered: false,
            coalescing: false,
            release_tx: false,
            blocked: None,
            partial: None,
            script_offload: false,
            script_worker: false,
        })
    }

    fn ready_work(&self) -> bool {
        self.coalescing || ((self.buffered || self.pushes) && self.tx.is_empty())
    }

    fn interests(&self) -> i16 {
        if self.tx.is_empty() || self.coalescing {
            native_io::READ
        } else {
            native_io::WRITE
        }
    }

    fn unregister_wait_deadline(&self, delivery: &mut session::Delivery<'_>, slot: usize) {
        if let Some(at) = self.session.wait_deadline() {
            delivery.deadlines.remove(&(at, slot));
        }
    }

    fn pending_timed_out(&self, now: Instant) -> bool {
        self.blocked
            .into_iter()
            .chain(self.partial)
            .any(|start| now.duration_since(start) >= WAIT_LIMIT)
    }

    fn receive(&mut self) -> io::Result<bool> {
        // Reclaim consumed pipeline prefixes independently of the legal frame size.
        if self.rx.len() + RECEIVE > 1024 * 1024 && self.decoder.start > 0 {
            self.decoder.compact(&mut self.rx);
            if self.rx.capacity() > RETAIN_BUFFER && self.rx.len() <= RECEIVE {
                self.rx.shrink_to(RECEIVE);
            }
        }
        let len = self.rx.len();
        let end = (len + self.decoder.receive_quantum(len, RECEIVE)).min(MAX_FRAME);
        if len == end {
            self.protocol_error("frame size exceeds limit");
            return Ok(false);
        }
        self.read_available(end - len)
    }

    fn read_group_tail(&mut self) {
        let limit = crate::collect::BATCH_BYTES
            .saturating_sub(self.rx.len() - self.decoder.start)
            .min(MAX_FRAME - self.rx.len())
            .min(REPLY_BATCH);
        if limit > 0
            && let Ok(available) = native_io::bytes_available(&self.socket)
            && available > 0
            && self.read_available(limit.min(available)).is_err()
        {
            // A reset on the optional second read still permits executing
            // complete requests that the first read already delivered.
            self.closing = true;
        }
    }

    fn read_available(&mut self, size: usize) -> io::Result<bool> {
        let len = self.rx.len();
        let end = len + size;
        if end > self.rx.capacity() && self.rx.capacity() >= MAX_FRAME / 2 {
            self.rx.reserve_exact(MAX_FRAME - len);
        } else {
            self.rx.reserve(size);
        }
        // recv writes at most size bytes into this allocation. Only the
        // initialized prefix becomes visible, and errors preserve the length.
        match native_io::recv(&self.socket, &mut self.rx.spare_capacity_mut()[..size]) {
            Ok(0) => self.closing = true,
            Ok(n) => {
                // recv initialized this prefix of the reserved capacity.
                unsafe { self.rx.set_len(len + n) };
                return Ok(n == size);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
        Ok(false)
    }

    fn protocol_error(&mut self, why: &str) {
        self.tx.extend_from_slice(b"-ERR Protocol error: ");
        error(&mut self.tx, why);
        self.closing = true;
        self.buffered = false;
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.tx.is_empty() {
            return Ok(());
        }
        // One send attempt per event. Once a reply is pending, only output
        // readiness is registered and no further request can be executed.
        match self.socket.write(&self.tx[self.sent..]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                self.sent += n;
                if self.sent == self.tx.len() {
                    if std::mem::take(&mut self.release_tx) || self.tx.capacity() > RETAIN_BUFFER {
                        self.tx = Vec::new();
                    } else {
                        self.tx.clear();
                    }
                    self.sent = 0;
                    self.blocked = None;
                } else {
                    self.blocked = Some(Instant::now());
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                if self.blocked.is_none() {
                    self.blocked = Some(Instant::now());
                }
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }

    #[cfg(test)]
    fn step<E: Engine>(&mut self, db: &E, events: i16, exclusive: bool) -> io::Result<bool> {
        self.step_with_session(
            db,
            events,
            exclusive,
            &mut session::Delivery::new(
                &nazo_state::pubsub::PubSub::default(),
                &session::Waiters::default(),
            ),
            0,
        )
    }
    fn step_with_session<E: Engine>(
        &mut self,
        db: &E,
        events: i16,
        exclusive: bool,
        delivery: &mut session::Delivery<'_>,
        slot: usize,
    ) -> io::Result<bool> {
        if self
            .session
            .record
            .closed
            .load(std::sync::atomic::Ordering::Acquire)
        {
            self.closing = true;
            if self.tx.is_empty() {
                return Ok(false);
            }
        }
        delivery.waiters.clients.observe(&self.session.record);
        let record = self.session.record.clone();
        let _diagnostics = diagnostics::enter(
            &delivery.waiters.clients,
            &record,
            &delivery.waiters.cluster,
        );
        if events & native_io::ERROR != 0 {
            return Ok(false);
        }
        let continuation = std::mem::take(&mut self.coalescing);
        if !self.tx.is_empty() && !continuation {
            self.flush()?;
            if !self.tx.is_empty() || self.closing {
                return Ok(!self.tx.is_empty());
            }
        }
        if self.session.wait.is_some() {
            if events & native_io::HUP != 0 {
                return Ok(false);
            }
            if events & native_io::READ != 0 {
                self.receive()?;
                if self.closing {
                    return Ok(false);
                }
            }
            self.unregister_wait_deadline(delivery, slot);
            let reply_start = self.tx.len();
            let paused = self
                .session
                .wait
                .as_deref()
                .is_some_and(session::Blocked::postponed);
            if !self.session.poll_wait(
                db,
                &delivery.waiters.clients,
                &delivery.waiters.primary,
                &mut self.tx,
            )? {
                if let Some(at) = self.session.wait_deadline() {
                    delivery.deadlines.insert((at, slot));
                }
                return Ok(true);
            }
            if !paused {
                self.session.finish_command(&mut self.tx, reply_start);
            }
            self.session.wait = None;
            self.buffered = self.decoder.start < self.rx.len();
        }
        self.pushes = self.session.drain(&mut self.tx)?;
        if self.pushes
            && (self.session.ack_pending() || (!self.buffered && events & native_io::READ == 0))
        {
            self.flush()?;
            return Ok(true);
        }
        if events & (native_io::READ | native_io::HUP) != 0
            && !self.buffered
            && !self.closing
            && self.receive()?
            && exclusive
            && db.grouped_input()
        {
            // A second connection on this worker keeps its original turn budget.
            self.read_group_tail();
        }

        self.buffered = false;
        let eof = self.closing;
        // Yield only between complete commands. Memory mode skips the clock read.
        let turn_start = E::MAY_BLOCK.then(Instant::now);
        if !eof || self.decoder.start < self.rx.len() {
            let request_start = self.decoder.start;
            let reply_budget = if E::MAY_BLOCK {
                DIRECT_BULK
            } else if continuation {
                2 * REPLY_BATCH
            } else {
                REPLY_BATCH
            };
            let mut remaining = if self.script_worker {
                1
            } else {
                COMMAND_BUDGET
            };
            while remaining > 0 {
                remaining -= 1;
                if self.decoder.start == self.rx.len() {
                    self.rx.clear();
                    self.decoder.consumed(0);
                    break;
                }
                let mut alternate = None;
                let mut inline = false;
                let mut end = match self.decoder.parse(&self.rx) {
                    Ok(Some(resp::Frame::Command(end))) => end,
                    Ok(Some(resp::Frame::Inline(end))) => {
                        inline = true;
                        end
                    }
                    Ok(Some(resp::Frame::EmptyLine(end))) => {
                        // The official CLI puts a blank line before its ECHO sentinel.
                        self.decoder.consumed(end);
                        self.partial = None;
                        self.buffered = end < self.rx.len();
                        continue;
                    }
                    Ok(None) => {
                        if self.closing {
                            self.protocol_error("truncated request");
                            break;
                        }
                        if self.partial.is_none() {
                            self.partial = Some(Instant::now());
                        }
                        break;
                    }
                    Err(_) if self.session.version == resp_codec::RespVersion::Resp3 => {
                        let start = self.decoder.start;
                        let decoder = self.extended.get_or_insert_with(Default::default);
                        match decoder.normalize_request(&self.rx[start..], self.session.version) {
                            Ok(Some((wire, length))) => {
                                let mut normal = Decoder::default();
                                if !matches!(normal.parse(&wire), Ok(Some(resp::Frame::Command(_))))
                                {
                                    self.protocol_error("invalid RESP3 command");
                                    break;
                                }
                                alternate = Some((normal, wire));
                                self.extended = None;
                                start + length
                            }
                            Ok(None) => {
                                if self.closing {
                                    self.protocol_error("truncated request");
                                    break;
                                }
                                self.partial.get_or_insert_with(Instant::now);
                                break;
                            }
                            Err(why) => {
                                self.protocol_error(&why.to_string());
                                break;
                            }
                        }
                    }
                    Err(why) => {
                        self.protocol_error(why);
                        break;
                    }
                };
                self.partial = None;
                let response_start = self.tx.len();
                let mut reply = self.tx.len();
                let trailing = end == self.rx.len();
                let mut direct = None;
                let mut direct_reply_bytes = 0;
                let mut borrowed_reply = false;
                let args = match &alternate {
                    Some((decoder, wire)) => decoder.command(wire),
                    None if inline => self.decoder.inline_command(),
                    None => self.decoder.command(&self.rx),
                };
                let _clock = command_clock::CommandClock::enter();
                if !self
                    .session
                    .authorize(&delivery.waiters.acl, args, &mut self.tx)
                {
                    self.session.poison();
                    diagnostics::rejected(args, self.tx.get(response_start..).unwrap_or_default());
                    self.session.finish_command(&mut self.tx, response_start);
                    self.decoder.consumed(end);
                    self.buffered = end < self.rx.len();
                    continue;
                }
                let _authority = self.session.authority_scope();
                let asking = self.session.asking;
                let waiters = delivery.waiters;
                if !self.script_worker
                    && matches!(
                        args.at(0).first().map(u8::to_ascii_uppercase),
                        Some(b'E' | b'F')
                    )
                    && waiters.scripts.executor.configured()
                    && self.session.pause_barrier(args) == client::pause::Barrier::Script
                    && !waiters.clients.script_active()
                {
                    if waiters.scripts.executor.claim() {
                        self.script_offload = true;
                        self.buffered = true;
                    } else {
                        let pause = waiters
                            .clients
                            .wait_for_worker(waiters.scripts.executor.busy.clone());
                        self.session.wait = Some(Box::new(session::Blocked::ClientPause(pause)));
                        self.session.register_wait(args, delivery, slot)?;
                        self.buffered = false;
                    }
                    break;
                }
                let _admission = match waiters.clients.admit_command(
                    &record,
                    self.session.pause_barrier(args),
                    client::pause::interrupt(args),
                    || self.session.pause_classification(args),
                ) {
                    client::pause::Admission::Blocked(pause) => {
                        self.session.asking = asking;
                        if let Some(at) = pause.deadline() {
                            delivery.deadlines.insert((at, slot));
                        }
                        self.session.wait = Some(Box::new(session::Blocked::ClientPause(pause)));
                        self.session.register_wait(args, delivery, slot)?;
                        self.buffered = false;
                        break;
                    }
                    admitted => admitted,
                };
                let busy = _admission.busy_message();
                if let Some(cluster) = delivery.waiters.cluster.as_ref() {
                    let before = self.tx.len();
                    let route = cluster.route(
                        args,
                        self.session.asking,
                        self.session.readonly,
                        self.session.route_keys(args),
                        &mut self.tx,
                    );
                    self.session.asking = false;
                    match route {
                        cluster::Route::Local => {}
                        cluster::Route::Migration(migration) if _admission.during_script() => {
                            self.session
                                .defer_script_route(migration, args, busy, delivery, slot)?;
                            self.decoder.consumed(end);
                            self.buffered = false;
                            break;
                        }
                        cluster::Route::Migration(migration) => {
                            let at = Instant::now();
                            migration.resolve(
                                |key| db.routing_entry(key, at, |entry| entry.is_some()),
                                &mut self.tx,
                            )?;
                        }
                    }
                    if self.tx.len() != before {
                        self.session
                            .reject_routing(args.at(0).eq_ignore_ascii_case(b"EXEC"));
                        diagnostics::rejected(
                            args,
                            self.tx.get(response_start..).unwrap_or_default(),
                        );
                        self.session.finish_command(&mut self.tx, response_start);
                        self.decoder.consumed(end);
                        self.buffered = end < self.rx.len();
                        continue;
                    }
                }
                if let Some(message) = busy {
                    self.session.reject_busy(args, message, &mut self.tx);
                    diagnostics::rejected(args, self.tx.get(response_start..).unwrap_or_default());
                    self.session.finish_command(&mut self.tx, response_start);
                    self.decoder.consumed(end);
                    self.buffered = end < self.rx.len();
                    continue;
                }
                if waiters.follower.active()
                    && commands::replica_write(args)
                    && !script::entry(args.at(0))
                {
                    self.session.reject_replica_write(&mut self.tx);
                    diagnostics::rejected(args, self.tx.get(response_start..).unwrap_or_default());
                    self.session.finish_command(&mut self.tx, response_start);
                    self.decoder.consumed(end);
                    self.buffered = end < self.rx.len();
                    continue;
                }
                if !waiters.follower.permits(args) {
                    self.session.poison();
                    resp::error(&mut self.tx, replication::follower::STALE_ERROR);
                    diagnostics::rejected(args, self.tx.get(response_start..).unwrap_or_default());
                    self.session.finish_command(&mut self.tx, response_start);
                    self.decoder.consumed(end);
                    self.buffered = end < self.rx.len();
                    continue;
                }
                if (args.at(0).eq_ignore_ascii_case(b"PSYNC")
                    || args.at(0).eq_ignore_ascii_case(b"SYNC"))
                    && self.session.can_sync()
                {
                    let required = if args.at(0).eq_ignore_ascii_case(b"SYNC") {
                        1
                    } else {
                        3
                    };
                    let handoff = args.at(0).eq_ignore_ascii_case(b"PSYNC")
                        && args.len() == 4
                        && args.at(3).eq_ignore_ascii_case(b"FAILOVER");
                    if args.len() != required && !handoff {
                        resp::wrong_arity(&mut self.tx, args.at(0));
                        diagnostics::rejected(
                            args,
                            self.tx.get(response_start..).unwrap_or_default(),
                        );
                        self.session.finish_command(&mut self.tx, response_start);
                        self.decoder.consumed(end);
                        self.buffered = end < self.rx.len();
                        continue;
                    }
                    if !self.tx.is_empty() {
                        self.buffered = true;
                        break;
                    }
                    let failure = if waiters.failover.active() {
                        Some("-NOMASTERLINK Can't SYNC while failing over".to_owned())
                    } else if handoff {
                        waiters
                            .follower
                            .promote_failover(args.at(1))
                            .err()
                            .map(|e| format!("-ERR {e}"))
                    } else {
                        None
                    };
                    if let Some(error) = failure {
                        resp::error(&mut self.tx, &error);
                        self.session.finish_command(&mut self.tx, response_start);
                        self.decoder.consumed(end);
                        self.buffered = end < self.rx.len();
                        continue;
                    }
                    match delivery.waiters.primary.attach(
                        db,
                        &self.socket,
                        self.session.replica_port,
                        args,
                        self.session.replica_options,
                        self.session.replica_ip.clone(),
                        self.session.record.clone(),
                    ) {
                        Ok(()) => {
                            self.session.detach_replica(waiters);
                            return Ok(false);
                        }
                        Err(e) => {
                            self.tx.extend_from_slice(b"-ERR ");
                            resp::error(&mut self.tx, &e.to_string());
                            self.session.finish_command(&mut self.tx, response_start);
                            self.decoder.consumed(end);
                            self.buffered = end < self.rx.len();
                            continue;
                        }
                    }
                }
                let _script_routing = waiters
                    .cluster
                    .as_ref()
                    .map(|_| script::Routing::enter(asking, self.session.readonly));
                let pressure = delivery.waiters.memory.preflight(
                    db,
                    delivery.waiters,
                    _admission.script_owner(),
                )?;
                if pressure.oom() && self.session.deny_oom(args) {
                    self.session.reject_oom(args, &mut self.tx);
                    diagnostics::rejected(args, self.tx.get(response_start..).unwrap_or_default());
                    self.session.finish_command(&mut self.tx, response_start);
                    self.decoder.consumed(end);
                    self.buffered = end < self.rx.len();
                    continue;
                }
                let _access = nazo_state::AccessNoTouch::client(
                    record.no_touch.load(std::sync::atomic::Ordering::Relaxed),
                );
                let replication = &delivery.waiters.primary;
                let mut history = replication.lock_if_active_unless(|| {
                    _admission.during_script()
                        || crate::search_cluster::unlocked(waiters, args)
                        || crate::persistence::unlocked(args)
                        || crate::replication::is_wait(args.at(0))
                        || [
                            b"ROLE".as_slice(),
                            b"INFO",
                            b"REPLICAOF",
                            b"SLAVEOF",
                            b"CLUSTER",
                        ]
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case(args.at(0)))
                });
                if let Some(history) = history.as_mut() {
                    replication.preflight(history, db);
                }
                let replication_before = history.as_ref().map(|state| state.offset());
                let effect_database =
                    database::Database::new(db, self.session.db).with_waiters(delivery.waiters);
                let effect_db = self.session.db;
                let effect_command =
                    replication::effects::Command::begin(&effect_database, effect_db, args);
                if let Some(cluster) = delivery.waiters.cluster.as_ref()
                    && cluster.paused()
                    && self.session.may_write(args)
                {
                    let pause = cluster.wait();
                    delivery.deadlines.insert((pause.deadline(), slot));
                    self.session.wait = Some(Box::new(session::Blocked::Pause(pause)));
                    self.session.asking = asking;
                    self.session.register_wait(args, delivery, slot)?;
                    self.buffered = false;
                    break;
                }
                let plain = self.session.plain_command(args.at(0));
                let tracking = waiters.tracking.enter(&record, !plain);
                let follower = &delivery.waiters.follower;
                let observation = diagnostics::Probe::start(args);
                let (control, transaction_error) = if plain {
                    (false, None)
                } else {
                    match self
                        .session
                        .transaction(db, args, &mut self.tx, delivery, slot)
                    {
                        None => (
                            self.session
                                .control(db, args, &mut self.tx, delivery, slot)?,
                            None,
                        ),
                        Some(result) => (true, result.err()),
                    }
                };
                let version = self.session.version;
                let group = if let Some(error) = transaction_error {
                    Err(error)
                } else if !control
                    && E::MAY_BLOCK
                    && self.session.replies.enabled()
                    && !record.tracking.load(std::sync::atomic::Ordering::Relaxed)
                    && !delivery.waiters.clients.pause_active()
                    && !delivery.waiters.memory.enabled()
                    && !follower.active()
                    && self.session.authority_unrestricted()
                    && history.is_none()
                    && delivery.waiters.cluster.is_none()
                    && !trailing
                    && remaining > 0
                    && end - self.decoder.start <= collect::BATCH_BYTES
                {
                    db.pipeline_in(
                        self.session.db,
                        version,
                        args,
                        &self.rx[end..],
                        remaining,
                        &mut self.tx,
                        &record,
                    )
                } else {
                    Ok(None)
                };
                let grouped = matches!(&group, Ok(Some(_)));
                let execution = match group {
                    Ok(Some((bytes, extra))) => {
                        end += bytes;
                        remaining -= extra;
                        Ok(false)
                    }
                    Err(error) => {
                        reply = self.tx.len();
                        Err(error)
                    }
                    Ok(None) if control => Ok(false),
                    Ok(None) => {
                        let database = database::Database::new(db, self.session.db)
                            .with_waiters(delivery.waiters);
                        let emit = self.session.replies.enabled();
                        execute_with_reply(&database, args, &mut self.tx, version, |out, reply| {
                            if !emit {
                                return;
                            }
                            match reply {
                                ReadReply::Array(values) => {
                                    match resp::array_size_version(values, version) {
                                        Ok(size)
                                            if !E::MAY_BLOCK
                                                && trailing
                                                && out.is_empty()
                                                && size >= DIRECT_BULK =>
                                        {
                                            direct_reply_bytes = size;
                                            direct = Some(send_large_array(
                                                &self.socket,
                                                out,
                                                values,
                                                size,
                                                version,
                                            ));
                                            // A short write must not turn an oversized array into an idle buffer.
                                            self.release_tx =
                                                size > RETAIN_BUFFER && !out.is_empty();
                                        }
                                        Ok(size) => resp::append_array(out, values, size, version),
                                        Err(msg) => error(out, msg),
                                    }
                                }
                                ReadReply::Value {
                                    bytes: value,
                                    detached,
                                } => {
                                    borrowed_reply = !detached;
                                    if !E::MAY_BLOCK
                                        && trailing
                                        && let Some(bytes) = value
                                        && bytes.len() <= resp::MAX_BULK
                                        && (bytes.len() >= DIRECT_BULK
                                            || (detached && out.len() + bytes.len() >= DIRECT_BULK))
                                    {
                                        direct_reply_bytes = bytes.len()
                                            + 2
                                            + resp::numeric_line(
                                                &mut [0; 24],
                                                b'$',
                                                bytes.len() as i64,
                                            )
                                            .len();
                                        direct = Some(send_large_bulk(&self.socket, out, bytes));
                                    } else {
                                        resp::bulk(out, value);
                                    }
                                }
                            }
                        })
                    }
                };
                let quit = match execution {
                    Ok(quit) => quit,
                    Err(e) => {
                        self.tx.truncate(reply);
                        error(&mut self.tx, "-MISCONF storage operation failed");
                        eprintln!("storage: {e}");
                        true
                    }
                };
                effect_command.finish(
                    &effect_database,
                    effect_db,
                    args,
                    self.tx.get(reply..).unwrap_or_default(),
                );
                if let Some(history) = history.as_mut() {
                    let offset = replication.capture(history, db);
                    if replication_before != Some(offset) {
                        self.session.write_offset = offset;
                    }
                }
                drop(history);
                drop(tracking);
                if grouped
                    || self.tx.get(response_start..) == Some(b"+QUEUED\r\n")
                    || match self.session.wait.as_deref() {
                        #[cfg(feature = "timeseries")]
                        Some(session::Blocked::Timeseries(_)) => true,
                        Some(session::Blocked::Search(_)) => true,
                        _ => false,
                    }
                {
                    observation.cancel();
                } else {
                    if direct_reply_bytes != 0 {
                        observation.finish(args, &[], direct_reply_bytes);
                    } else {
                        observation.finish(
                            args,
                            self.tx.get(response_start..).unwrap_or_default(),
                            0,
                        );
                    }
                }
                if self.session.wait.is_some() {
                    self.session.register_wait(args, delivery, slot)?;
                } else {
                    self.session.finish_command(&mut self.tx, response_start);
                }
                // A script interrupted by SHUTDOWN has no command reply. Its
                // committed effects have already reached both ordered logs;
                // dropping admission lets the lifecycle owner flush and exit.
                if _admission.script_owner() && waiters.shutdown.finishing() {
                    self.tx.clear();
                    return Ok(false);
                }
                self.decoder.consumed(end);
                if self.rx.capacity() > RETAIN_BUFFER && end == self.rx.len() {
                    self.rx = Vec::new();
                    self.decoder.consumed(0);
                }
                if let Some(result) = direct {
                    result?;
                    if !self.tx.is_empty() {
                        self.blocked = Some(Instant::now());
                        self.buffered = false;
                        return Ok(true);
                    }
                }
                if quit
                    || self
                        .session
                        .record
                        .closed
                        .load(std::sync::atomic::Ordering::Acquire)
                {
                    self.closing = true;
                    break;
                }
                self.buffered = end < self.rx.len();
                if self.session.wait.is_some() {
                    self.buffered = false;
                    break;
                }
                if control {
                    self.pushes = self.session.drain(&mut self.tx)?;
                    if self.session.ack_pending() {
                        break;
                    }
                }
                if self.tx.len() >= reply_budget {
                    // A reply-heavy turn can amortize one more output quantum. The
                    // command cap is unchanged, including when more input is ready.
                    if borrowed_reply
                        && !E::MAY_BLOCK
                        && !continuation
                        && !self.closing
                        && self.buffered
                        && self.tx.len() < 2 * REPLY_BATCH
                        && end.saturating_sub(request_start) <= REPLY_BATCH / 16
                    {
                        // The first quantum is completely owned. Schedule one
                        // more ready turn without waiting for input or writability.
                        self.coalescing = true;
                        return Ok(true);
                    }
                    break;
                }
                if turn_start.is_some_and(|start| start.elapsed() >= SYNC_TURN) {
                    break;
                }
            }
            // An incomplete frame waits for input instead of spinning.
            self.buffered = self.buffered && self.partial.is_none() && !self.closing;
        }
        self.flush()?;
        Ok(!self.closing || !self.tx.is_empty())
    }
}

/// Run the standalone TCP service using the process command-line arguments.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let address: SocketAddr = args
        .next()
        .ok_or(
            "usage: nazo-state-server LOOPBACK:PORT CONNECTION_LIMIT [DURABLE_DIRECTORY [MODE]] [--databases COUNT|unlimited]",
        )?
        .to_str()
        .ok_or("address encoding")?
        .parse()?;
    let mut options = args.collect::<Vec<_>>();
    #[cfg(not(feature = "sentinel"))]
    {
        // Inspect option positions, not values such as a password beginning
        // with "--sentinel". All other options take one value, except the
        // replica endpoint's host and port. This scan performs no I/O.
        let mut remaining = options.iter();
        while let Some(arg) = remaining.next() {
            if arg.as_encoded_bytes().starts_with(b"--sentinel") {
                return Err("Sentinel support is not compiled in".into());
            }
            if arg.as_encoded_bytes().starts_with(b"--") {
                remaining.next();
                if arg == "--replicaof" {
                    remaining.next();
                }
            }
        }
    }
    let persistence_options = persistence::arguments(&mut options)?;
    persistence::INITIAL
        .set(persistence_options)
        .map_err(|_| "persistence already configured")?;
    #[cfg(feature = "sentinel")]
    if let Some(index) = options.iter().position(|arg| arg == "--sentinel") {
        options.remove(index);
        let mut file = PathBuf::from("sentinel-state.json");
        let mut deny_scripts = true;
        if let Some(index) = options
            .iter()
            .position(|arg| arg == "--sentinel-config-file")
        {
            file = PathBuf::from(
                options
                    .get(index + 1)
                    .ok_or("missing Sentinel state path")?,
            );
            options.drain(index..index + 2);
        }
        if let Some(index) = options
            .iter()
            .position(|arg| arg == "--sentinel-deny-scripts-reconfig")
        {
            deny_scripts = match options.get(index + 1).and_then(|arg| arg.to_str()) {
                Some("yes") => true,
                Some("no") => false,
                _ => return Err("--sentinel-deny-scripts-reconfig requires yes|no".into()),
            };
            options.drain(index..index + 2);
        }
        sentinel::CONFIG
            .set(sentinel::Options { file, deny_scripts })
            .map_err(|_| "Sentinel already configured")?;
    }
    let mut initial = config::Initial::default();
    let mut diagnostic_options = diagnostics::Options::default();
    let mut diagnostic_index = 0;
    while diagnostic_index < options.len() {
        let Some(name) = options[diagnostic_index]
            .to_str()
            .and_then(|name| name.strip_prefix("--"))
        else {
            diagnostic_index += 1;
            continue;
        };
        let Some(value) = options.get(diagnostic_index + 1) else {
            diagnostic_index += 1;
            continue;
        };
        if let Some(result) = diagnostic_options.set(name.as_bytes(), value.as_encoded_bytes()) {
            result?;
            options.drain(diagnostic_index..diagnostic_index + 2);
        } else {
            diagnostic_index += 1;
        }
    }
    diagnostics::INITIAL
        .set(diagnostic_options)
        .map_err(|_| "diagnostics already configured")?;
    let mut memory_options = memory_controls::Options::default();
    let mut memory_index = 0;
    while memory_index < options.len() {
        let Some(name) = options[memory_index]
            .to_str()
            .and_then(|name| name.strip_prefix("--"))
        else {
            memory_index += 1;
            continue;
        };
        let Some(value) = options.get(memory_index + 1) else {
            memory_index += 1;
            continue;
        };
        if let Some(result) = memory_options.set(name.as_bytes(), value.as_encoded_bytes()) {
            result?;
            options.drain(memory_index..memory_index + 2);
        } else {
            memory_index += 1;
        }
    }
    memory_controls::INITIAL
        .set(memory_options)
        .map_err(|_| "memory policy already configured")?;
    let mut serve_stale = true;
    while let Some(index) = options
        .iter()
        .position(|arg| arg == "--replica-serve-stale-data" || arg == "--slave-serve-stale-data")
    {
        serve_stale = match options.get(index + 1).and_then(|arg| arg.to_str()) {
            Some(value) if value.eq_ignore_ascii_case("yes") => true,
            Some(value) if value.eq_ignore_ascii_case("no") => false,
            _ => return Err("--replica-serve-stale-data requires yes|no".into()),
        };
        options.drain(index..index + 2);
    }
    replication::follower::INITIAL_SERVE_STALE
        .set(serve_stale)
        .map_err(|_| "replica serving policy already configured")?;
    if options
        .first()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.bytes().all(|b| b.is_ascii_digit()) && !value.is_empty())
    {
        initial.max_clients = options
            .remove(0)
            .to_str()
            .ok_or("connection limit encoding")?
            .parse()?;
    }
    if !address.ip().is_loopback()
        || initial.max_clients == 0
        || initial.max_clients > u32::MAX as usize
    {
        return Err("address must be loopback, connection limit 1..=4294967295".into());
    }
    for name in [
        "--maxclients",
        "--proto-max-bulk-len",
        "--client-query-buffer-limit",
        "--lua-time-limit",
        "--timeout",
        "--stream-node-max-bytes",
        "--stream-node-max-entries",
        "--stream-idmp-duration",
        "--stream-idmp-maxsize",
        "--bitmap-default-roaring",
        "--array-slice-size",
        "--array-sparse-kmax",
        "--array-sparse-kmin",
    ] {
        if let Some(index) = options.iter().position(|arg| arg == name) {
            let value = options
                .get(index + 1)
                .ok_or("missing configuration option value")?
                .as_encoded_bytes();
            match name {
                "--maxclients" => {
                    initial.max_clients =
                        config::integer(value, 1, u32::MAX as u64, false)? as usize
                }
                "--proto-max-bulk-len" => {
                    initial.bulk_limit = usize::try_from(config::integer(
                        value,
                        1024 * 1024,
                        i64::MAX as u64,
                        true,
                    )?)?
                }
                "--client-query-buffer-limit" => {
                    initial.query_limit = usize::try_from(config::integer(
                        value,
                        1024 * 1024,
                        i64::MAX as u64,
                        true,
                    )?)?
                }
                "--lua-time-limit" => {
                    initial.lua_time_limit = config::integer(value, 0, i64::MAX as u64, false)?
                }
                "--timeout" => initial.timeout = config::integer(value, 0, i64::MAX as u64, false)?,
                "--stream-node-max-bytes" => {
                    initial.stream.node_max_bytes =
                        config::integer(value, 0, i64::MAX as u64, true)?
                }
                "--stream-node-max-entries" => {
                    initial.stream.node_max_entries =
                        config::integer(value, 0, i64::MAX as u64, false)?
                }
                "--stream-idmp-duration" => {
                    initial.stream.idmp_duration = config::integer(value, 1, 86400, false)?
                }
                "--stream-idmp-maxsize" => {
                    initial.stream.idmp_max_size = config::integer(value, 1, 10000, false)? as usize
                }
                "--bitmap-default-roaring" => {
                    if value.eq_ignore_ascii_case(b"yes") || value.eq_ignore_ascii_case(b"no") {
                        initial.bitmap_roaring = value.eq_ignore_ascii_case(b"yes");
                    } else {
                        return Err("bitmap-default-roaring must be 'yes' or 'no'".into());
                    }
                }
                "--array-slice-size" => {
                    initial.array.slice_size = config::integer(value, 256, 65536, false)? as u32
                }
                "--array-sparse-kmax" => {
                    initial.array.sparse_max = config::integer(value, 0, 256, false)? as u32
                }
                "--array-sparse-kmin" => {
                    initial.array.sparse_min = config::integer(value, 0, 256, false)? as u32
                }
                _ => unreachable!(),
            }
            options.drain(index..index + 2);
        }
    }
    initial.array.validate()?;
    initial.stream.validate()?;
    let clients = initial.max_clients;
    config::INITIAL
        .set(initial)
        .map_err(|_| "server settings already configured")?;
    let mut auth = acl::Options {
        password: None,
        file: None,
    };
    for flag in ["--requirepass", "--aclfile"] {
        if let Some(i) = options.iter().position(|arg| arg == flag) {
            let value = options
                .get(i + 1)
                .ok_or("missing authentication option value")?;
            if flag == "--requirepass" {
                auth.password = Some(value.as_encoded_bytes().to_vec());
            } else {
                auth.file = Some(PathBuf::from(value));
            }
            options.drain(i..i + 2);
        }
    }
    acl::OPTIONS
        .set(auth)
        .map_err(|_| "authentication already configured")?;
    if let Some(i) = options.iter().position(|a| a == "--enable-debug-command") {
        let mode = match options.get(i + 1).and_then(|value| value.to_str()) {
            Some("yes") => debug::Mode::Yes,
            Some("local") => debug::Mode::Local,
            Some("no") => debug::Mode::No,
            _ => return Err("--enable-debug-command requires yes|no|local".into()),
        };
        debug::MODE
            .set(mode)
            .map_err(|_| "debug mode already configured")?;
        options.drain(i..i + 2);
    }
    if let Some(i) = options.iter().position(|a| a == "--replicaof") {
        use std::net::ToSocketAddrs;
        let addr = options
            .get(i + 1)
            .and_then(|h| h.to_str())
            .zip(
                options
                    .get(i + 2)
                    .and_then(|s| s.to_str())
                    .and_then(|p| p.parse::<u16>().ok()),
            )
            .ok_or("--replicaof HOST PORT")?;
        let endpoint = addr
            .to_socket_addrs()?
            .next()
            .ok_or("unresolved upstream")?;
        replication::follower::INITIAL
            .set(endpoint)
            .map_err(|_| "upstream already configured")?;
        options.drain(i..i + 3);
    }
    if let Some(i) = options.iter().position(|a| a == "--cluster-enabled") {
        let enabled = options.get(i + 1).is_some_and(|a| a == "yes");
        if !enabled && !options.get(i + 1).is_some_and(|a| a == "no") {
            return Err("--cluster-enabled requires yes|no".into());
        }
        options.drain(i..i + 2);
        if enabled {
            let mut cfg = cluster::Options {
                bus_port: None,
                protected: true,
                file: PathBuf::from("nodes.conf"),
                timeout: Duration::from_millis(15000),
            };
            for name in [
                "--cluster-port",
                "--cluster-config-file",
                "--cluster-node-timeout",
                "--cluster-bus-port-protected-mode",
            ] {
                if let Some(i) = options.iter().position(|a| a == name) {
                    let value = options.get(i + 1).ok_or("missing cluster option value")?;
                    match name {
                        "--cluster-port" => {
                            cfg.bus_port =
                                Some(value.to_str().ok_or("invalid cluster port")?.parse()?)
                        }
                        "--cluster-config-file" => cfg.file = value.into(),
                        "--cluster-bus-port-protected-mode" => {
                            cfg.protected = match value.to_str() {
                                Some("yes") => true,
                                Some("no") => false,
                                _ => return Err("invalid cluster protected mode".into()),
                            };
                        }
                        _ => {
                            cfg.timeout = Duration::from_millis(
                                value.to_str().ok_or("invalid cluster timeout")?.parse()?,
                            )
                        }
                    }
                    options.drain(i..i + 2);
                }
            }
            cluster::CONFIG
                .set(cfg)
                .map_err(|_| "cluster already configured")?;
        }
    }
    let limit = match options.as_slice() {
        [.., flag, value] if flag == "--databases" => {
            let limit = database::DatabaseLimit::from_option(value)?;
            options.truncate(options.len() - 2);
            limit
        }
        [.., flag] if flag == "--databases" => return Err("--databases requires a value".into()),
        _ => database::DatabaseLimit::Redis(16),
    };
    database::DATABASES
        .set(if cluster::CONFIG.get().is_some() {
            database::DatabaseLimit::Redis(1)
        } else {
            limit
        })
        .map_err(|_| "databases already configured")?;
    if options
        .first()
        .is_some_and(|arg| arg.as_encoded_bytes().starts_with(b"--"))
    {
        return Err("unknown server option".into());
    }
    #[cfg(feature = "sentinel")]
    if sentinel::enabled()
        && (cluster::CONFIG.get().is_some() || replication::follower::INITIAL.get().is_some())
    {
        return Err("Sentinel mode cannot be combined with a data-node role".into());
    }
    let mut positional = options.into_iter();
    let durable = positional.next().map(PathBuf::from);
    let policy = positional.next();
    if positional.next().is_some() {
        return Err("too many arguments".into());
    }
    let policy = policy
        .as_ref()
        .map(|p| p.to_str().ok_or("invalid persistence mode"))
        .transpose()?
        .unwrap_or("sync");
    let socket = TcpListener::bind(address)?;
    match durable {
        Some(path) => match policy {
            "sync" | "sync-group" => admission::serve(
                socket,
                Persisted::<true>::open(path, clients, policy == "sync-group")?,
                clients,
            )?,
            "write" | "write-group" => reactor::serve(
                socket,
                Persisted::<false>::open(path, clients, policy == "write-group")?,
                clients,
            )?,
            "sync-published" => {
                admission::serve(socket, published::Published::<true>::open(&path)?, clients)?
            }
            "write-published" => {
                admission::serve(socket, published::Published::<false>::open(&path)?, clients)?
            }
            _ => return Err("unknown persistence mode".into()),
        },
        None => admission::serve(socket, Memory::default(), clients)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_prefix_yields_once_and_flushes_before_waiting_for_input() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        reader
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut connection = Connection::new(listener.accept().unwrap().0).unwrap();
        let db = Memory::new(8);
        let old = vec![b'x'; 4096];
        db.put(b"k", &old, None).unwrap();
        let get = b"*2\r\n$3\r\nGET\r\n$1\r\nk\r\n";
        connection.rx = get.repeat(17);
        connection.rx.extend_from_slice(b"*1\r\n$4\r\nPI");
        connection.buffered = true;

        assert!(connection.step(&db, 0, false).unwrap());
        assert_eq!(connection.decoder.start, 16 * get.len());
        assert!(connection.coalescing && connection.ready_work());
        db.put(b"k", b"new", None).unwrap();
        assert!(connection.step(&db, 0, false).unwrap());
        assert!(!connection.coalescing && !connection.ready_work());
        assert!(connection.partial.is_some());

        let mut expected = Vec::new();
        for _ in 0..16 {
            resp::bulk(&mut expected, Some(&old));
        }
        resp::bulk(&mut expected, Some(b"new"));
        let mut bytes = vec![0; expected.len()];
        reader.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, expected);
    }

    #[test]
    fn grouped_receive_uses_queued_bytes_and_respects_unconsumed_input_limit() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (socket, _) = listener.accept().unwrap();
        let mut connection = Connection::new(socket).unwrap();
        connection.read_group_tail();
        assert_eq!(connection.rx.capacity(), 0);
        sender.write_all(b"abcd").unwrap();
        let limit = Instant::now() + Duration::from_secs(3);
        let mut pending = [0; 4];
        while !matches!(connection.socket.peek(&mut pending), Ok(4)) {
            assert!(Instant::now() < limit);
            std::thread::yield_now();
        }
        connection.rx.resize(collect::BATCH_BYTES - 1, 0);
        connection.read_group_tail();
        assert_eq!(connection.rx.len(), collect::BATCH_BYTES);
        assert_eq!(connection.rx.last(), Some(&b'a'));
        connection.read_group_tail();
        assert_eq!(connection.rx.len(), collect::BATCH_BYTES);
        connection.rx.clear();
        connection.read_group_tail();
        assert_eq!(connection.rx, b"bcd");
    }

    fn check_partial_array_writes(values: &[Option<&[u8]>], version: resp_codec::RespVersion) {
        struct Sink {
            result: io::Result<usize>,
            calls: usize,
            bytes: Vec<u8>,
        }
        impl Write for Sink {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                unreachable!()
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
            fn write_vectored(&mut self, slices: &[io::IoSlice<'_>]) -> io::Result<usize> {
                self.calls += 1;
                let n = *self
                    .result
                    .as_ref()
                    .map_err(|e| io::Error::from(e.kind()))?;
                self.bytes
                    .extend(slices.iter().flat_map(|s| s.iter().copied()).take(n));
                Ok(self.bytes.len())
            }
        }

        let mut frame = Vec::new();
        let size = match version {
            resp_codec::RespVersion::Resp2 => {
                resp::bulk_array(&mut frame, values);
                resp::array_size(values).unwrap()
            }
            resp_codec::RespVersion::Resp3 => {
                resp::bulk_array_version(&mut frame, values, version);
                resp::array_size_version(values, version).unwrap()
            }
        };
        assert_eq!(size, frame.len());

        for n in 1..=size {
            let mut sock = Sink {
                result: Ok(n),
                bytes: Vec::new(),
                calls: 0,
            };
            let mut pending = Vec::new();
            send_large_array(&mut sock, &mut pending, values, size, version).unwrap();
            assert_eq!(sock.calls, 1);
            assert_eq!(sock.bytes, &frame[..n]);
            assert_eq!(pending, &frame[n..]);
        }
        for error in [io::ErrorKind::Interrupted, io::ErrorKind::WouldBlock] {
            let mut sock = Sink {
                result: Err(error.into()),
                bytes: Vec::new(),
                calls: 0,
            };
            let mut pending = Vec::new();
            send_large_array(&mut sock, &mut pending, values, size, version).unwrap();
            assert_eq!(sock.calls, 1);
            assert!(sock.bytes.is_empty());
            assert_eq!(pending, frame);
        }
        for (result, expected) in [
            (Ok(0), io::ErrorKind::WriteZero),
            (
                Err(io::ErrorKind::BrokenPipe.into()),
                io::ErrorKind::BrokenPipe,
            ),
        ] {
            let mut sock = Sink {
                result,
                bytes: Vec::new(),
                calls: 0,
            };
            let mut pending = Vec::new();
            let err = send_large_array(&mut sock, &mut pending, values, size, version).unwrap_err();
            assert_eq!(err.kind(), expected);
            assert_eq!(sock.calls, 1);
            assert!(sock.bytes.is_empty());
            assert!(pending.is_empty());
        }
    }

    #[test]
    fn partial_array_writes_own_exactly_the_unsent_frame() {
        let values: [Option<&[u8]>; 4] = [Some(b"abc"), None, Some(b""), Some(b"xyz")];
        check_partial_array_writes(&values, resp_codec::RespVersion::Resp2);
    }

    #[test]
    fn partial_array_writes_preserve_protocols_across_inline_directory_limit() {
        use resp_codec::RespVersion::{Resp2, Resp3};

        for count in [8, 9] {
            let dense = vec![Some(b"a\0\r\n".as_slice()); count];
            let mixed: Vec<_> = (0..count)
                .map(|index| match index % 3 {
                    0 => Some(b"a\0\r\n".as_slice()),
                    1 => None,
                    _ => Some(b"".as_slice()),
                })
                .collect();
            let missing = vec![None; count];
            for version in [Resp2, Resp3] {
                // Dense arrays fill every I/O slot on either side of the
                // inline limit. Missing and empty values exercise different
                // frame shapes and both protocol versions' null encodings.
                for values in [&dense, &mixed, &missing] {
                    check_partial_array_writes(values, version);
                }
            }
        }
    }

    #[test]
    fn partial_array_writes_preserve_adjacent_framing() {
        use resp_codec::RespVersion::{Resp2, Resp3};

        // Every ordering of null, empty and binary payloads up to length five
        // exercises all adjacent framing transitions and either possible tail.
        for count in 0..=5 {
            for mut pattern in 0..3_usize.pow(count) {
                let values: Vec<_> = (0..count)
                    .map(|_| {
                        let value = match pattern % 3 {
                            0 => None,
                            1 => Some(b"".as_slice()),
                            _ => Some(b"\0\r\n$*_".as_slice()),
                        };
                        pattern /= 3;
                        value
                    })
                    .collect();
                for version in [Resp2, Resp3] {
                    check_partial_array_writes(&values, version);
                }
            }
        }
    }

    #[test]
    fn partial_array_writes_preserve_frames_with_limited_iovec_writes() {
        use resp_codec::RespVersion::{Resp2, Resp3};

        struct LimitedSink {
            iov_limit: usize,
            byte_limit: usize,
            calls: usize,
            bytes: Vec<u8>,
        }
        impl Write for LimitedSink {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                unreachable!()
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
            fn write_vectored(&mut self, slices: &[io::IoSlice<'_>]) -> io::Result<usize> {
                self.calls += 1;
                // Count even empty payload slices against the iovec limit. The
                // accepted prefix can also stop partway through an offered slice.
                let n = slices
                    .iter()
                    .take(self.iov_limit)
                    .map(|slice| slice.len())
                    .sum::<usize>()
                    .min(self.byte_limit);
                self.bytes.extend(
                    slices
                        .iter()
                        .flat_map(|slice| slice.iter().copied())
                        .take(n),
                );
                Ok(n)
            }
        }

        const VALUE: [u8; 128] = [0xa5; 128];
        for count in [1, 340, 341, 342, 400, 511, 512] {
            let dense = vec![Some(VALUE.as_slice()); count];
            let empty = vec![Some(b"".as_slice()); count];
            let mixed: Vec<_> = (0..count)
                .map(|index| match index % 3 {
                    0 => Some(VALUE.as_slice()),
                    1 => None,
                    _ => Some(b"".as_slice()),
                })
                .collect();
            let missing = vec![None; count];
            for values in [&dense, &empty, &mixed, &missing] {
                for version in [Resp2, Resp3] {
                    let mut frame = Vec::new();
                    resp::bulk_array_version(&mut frame, values, version);
                    let size = resp::array_size_version(values, version).unwrap();
                    assert_eq!(size, frame.len());
                    for iov_limit in [1, 2, 3, 4, 1023, 1024, 1025] {
                        for byte_limit in [1, size / 2, size - 1, usize::MAX] {
                            let mut sock = LimitedSink {
                                iov_limit,
                                byte_limit,
                                calls: 0,
                                bytes: Vec::new(),
                            };
                            let mut pending = Vec::new();
                            send_large_array(&mut sock, &mut pending, values, size, version)
                                .unwrap();
                            let sent = sock.bytes.len();
                            assert_eq!(sock.calls, 1);
                            assert_eq!(sock.bytes, frame[..sent]);
                            assert_eq!(pending, frame[sent..]);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn partial_bulk_writes_preserve_the_queued_prefix_and_reply_order() {
        struct Sink(usize, Vec<u8>);
        impl Write for Sink {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                unreachable!()
            }
            fn write_vectored(&mut self, src: &[io::IoSlice<'_>]) -> io::Result<usize> {
                if self.0 == 0 {
                    return Err(io::ErrorKind::WouldBlock.into());
                }
                self.1
                    .extend(src.iter().flat_map(|v| v.iter()).copied().take(self.0));
                Ok(self.1.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let expected = b"+OK\r\n$3\r\na\0b\r\n";
        for n in 0..=expected.len() {
            let mut sink = Sink(n, Vec::new());
            let mut pending = b"+OK\r\n".to_vec();
            send_large_bulk(&mut sink, &mut pending, b"a\0b").unwrap();
            assert_eq!(sink.1, expected[..n]);
            assert_eq!(pending, expected[n..]);
        }
    }

    #[test]
    fn blocked_bulk_writes_preserve_the_idle_buffer_release_boundary() {
        struct Blocked;
        impl Write for Blocked {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::WouldBlock.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        // Compare with the original header/value/terminator growth sequence.
        // A capacity above RETAIN_BUFFER is freed when the connection drains.
        for width in [
            RETAIN_BUFFER / 2 - 32,
            RETAIN_BUFFER / 2,
            RETAIN_BUFFER * 3 / 4,
            RETAIN_BUFFER + 1,
        ] {
            let value = vec![33; width];
            let mut header = [0; 24];
            let header = resp::numeric_line(&mut header, b'$', width as i64);
            for capacity in [0, 64, RETAIN_BUFFER * 3 / 4] {
                let mut pending = Vec::with_capacity(capacity);
                pending.extend_from_slice(b"+OK\r\n");
                let mut previous = Vec::with_capacity(capacity);
                previous.extend_from_slice(&pending);
                for part in [header, &value, b"\r\n".as_slice()] {
                    previous.extend_from_slice(part);
                }
                send_large_bulk(Blocked, &mut pending, &value).unwrap();
                assert_eq!(pending, previous);
                assert_eq!(
                    pending.capacity() > RETAIN_BUFFER,
                    previous.capacity() > RETAIN_BUFFER
                );
            }
        }
    }

    #[test]
    fn receiving_compacts_a_consumed_prefix_while_a_large_frame_is_pending() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut connection = Connection::new(listener.accept().unwrap().0).unwrap();
        connection.rx.resize(1024 * 1024, 0);
        connection.decoder.consumed(connection.rx.len());
        let prefix = b"*1\r\n$8388608\r\nhello";
        connection.rx.extend_from_slice(prefix);
        assert!(connection.decoder.parse(&connection.rx).unwrap().is_none());
        connection.receive().unwrap();
        assert_eq!(connection.rx, prefix);
        assert!(connection.decoder.parse(&connection.rx).unwrap().is_none());
    }

    #[test]
    fn empty_lines_yield_after_each_command_budget() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let mut connection = Connection::new(stream).unwrap();
        let db = Memory::new(8);
        connection.rx = b"\r\n".repeat(COMMAND_BUDGET * 2 + 1);
        connection
            .rx
            .extend_from_slice(b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$1\r\nv\r\n");
        connection.buffered = true;
        for turns in 1..=2 {
            assert!(connection.step(&db, 0, false).unwrap());
            assert_eq!(connection.decoder.start, turns * COMMAND_BUDGET * 2);
            assert!(connection.ready_work());
            assert!(!db.get(b"k", |v| v.is_some()).unwrap());
        }
        assert!(connection.step(&db, 0, false).unwrap());
        let mut response = [0; 5];
        peer.read_exact(&mut response).unwrap();
        assert_eq!(&response, b"+OK\r\n");
        assert_eq!(
            db.get(b"k", |v| v.map(<[u8]>::to_vec)).unwrap(),
            Some(b"v".to_vec())
        );
        assert!(!connection.ready_work());
    }
}
