//! RESP command sessions over the native store, in process or over TCP.
mod acknowledgement;
mod acl;
mod admission;
mod blocking_list;
mod blocking_stream;
mod client;
#[cfg(feature = "cluster")]
mod cluster;
mod command_clock;
mod commands;
mod config;
mod database;
mod debug;
mod diagnostics;
mod embedded;
mod engine;
mod hash_slot;
mod himport;
mod identity;
mod indexing;
mod keyspace;
mod limits;
mod lolwut;
mod memory;
mod memory_controls;
mod modes;
mod native_io;
mod persistence;
mod pipeline;
mod pubsub;
mod rdb;
mod reactor;
mod replay;
#[cfg(feature = "replication")]
mod replication;
mod resp;
pub mod resp_codec;
mod runtime;
pub use embedded::{EmbeddedCommands, EmbeddedConnection};

#[cfg(feature = "search")]
mod search;
#[cfg(not(feature = "search"))]
#[path = "search_absent.rs"]
mod search;
#[cfg(feature = "search")]
mod search_cluster;
#[cfg(feature = "sentinel")]
mod sentinel;
mod session;
mod shutdown;
#[cfg(feature = "timeseries")]
mod timeseries_cluster;
#[cfg(any(feature = "timeseries", all(feature = "search", feature = "cluster")))]
mod topology;
mod transaction;
mod transfer;
#[cfg(test)]
mod turn_admission_tests;

use engine::{Engine, EngineSource, Memory, Persisted, ReadReply};
use resp::{Decoder, MAX_FRAME, error};
use session::dispatch::{Command, Reply};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const RECEIVE: usize = 16 * 1024;
const RETAIN_BUFFER: usize = 2 * 1024 * 1024;
// Large transient frames can outlive a request in a worker's malloc
// arena. Discard only whole pages owned by the drained buffer. The
// allocator still owns the allocation and handles its normal release.
#[cold]
fn discard_pages<T: Copy>(mut buffer: Vec<T>) {
    buffer.clear();
    #[cfg(target_os = "linux")]
    {
        // SAFETY: sysconf reads a constant process property.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if page <= 0 {
            return;
        }
        let page = page as usize;
        let ptr = buffer.as_mut_ptr().cast::<u8>();
        let skip = ptr.addr().next_multiple_of(page) - ptr.addr();
        let bytes = (buffer.capacity() * size_of::<T>()).saturating_sub(skip) / page * page;
        if bytes != 0 {
            // SAFETY: this page-aligned range lies entirely in exclusive
            // spare capacity. No elements or allocator headers overlap it.
            unsafe {
                libc::madvise(ptr.add(skip).cast(), bytes, libc::MADV_DONTNEED);
            }
        }
    }
}

const DIRECT_BULK: usize = 32 * 1024;
const REPLY_BATCH: usize = 64 * 1024;
const COMMAND_BUDGET: usize = 64;
const MAINTENANCE: Duration = Duration::from_millis(50);
const WAIT_LIMIT: Duration = Duration::from_secs(10);
const SYNC_TURN: Duration = Duration::from_micros(250);

#[derive(Clone, Copy, Default)]
struct TurnState<'a> {
    shard: Option<&'a diagnostics::ThreadShard>,
    cpu: Option<diagnostics::Sample>,
    tsc_ready: bool,
    ticks_2us: u64,
    membarrier: bool,
}

struct Connection {
    socket: TcpStream,
    rx: Vec<u8>,
    tx: Vec<u8>,
    decoder: Decoder,
    extended: Option<Box<resp_codec::Decoder>>,
    session: session::Session,
    last_cmd_id: u16,
    pushes: bool,
    sent: usize,
    closing: bool,
    buffered: bool,
    wal_wait: bool,
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    wide_request: bool,
    wal_readable: bool,
    coalescing: bool,
    release_tx: bool,
    blocked: Option<Instant>,
    partial: Option<Instant>,
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn emit_wire_reply(
    socket: &TcpStream,
    release_tx: &mut bool,
    direct_allowed: bool,
    direct: &mut Option<io::Result<()>>,
    borrowed_reply: &mut bool,
    out: &mut Vec<u8>,
    reply: ReadReply<'_>,
    version: resp_codec::RespVersion,
) -> usize {
    let mut direct_reply_bytes = 0;
    match reply {
        ReadReply::Array(values) => match resp::array_size_version(values, version) {
            Ok(size) if direct_allowed && out.is_empty() && size >= DIRECT_BULK => {
                direct_reply_bytes = size;
                *direct = Some(send_large_array(socket, out, values, size, version));
                // A short write must not turn an oversized array into an idle buffer.
                *release_tx = size > RETAIN_BUFFER && !out.is_empty();
            }
            Ok(size) => resp::append_array(out, values, size, version),
            Err(msg) => error(out, msg),
        },
        ReadReply::Value {
            bytes: value,
            detached,
        } => {
            *borrowed_reply = !detached;
            if direct_allowed
                && let Some(bytes) = value
                && bytes.len() <= resp::MAX_BULK
                && (bytes.len() >= DIRECT_BULK
                    || (detached && out.len() + bytes.len() >= DIRECT_BULK))
            {
                direct_reply_bytes = bytes.len()
                    + 2
                    + resp::numeric_line(&mut [0; 24], b'$', bytes.len() as i64).len();
                *direct = Some(send_large_bulk(socket, out, bytes));
            } else {
                resp::bulk(out, value);
            }
        }
    }
    direct_reply_bytes
}

enum SlowOutcome {
    Continue,
    Break,
    #[cfg(feature = "replication")]
    Close,
    Executed {
        direct: Option<io::Result<()>>,
        borrowed_reply: bool,
        control: bool,
        quit: bool,
    },
}

/// Borrow transport state for this turn only. Buffered in-process sessions
/// need neither a socket nor an inbound pipeline.
struct WireReply<'a> {
    socket: &'a TcpStream,
    release_tx: &'a mut bool,
    direct_allowed: bool,
    enabled: bool,
    direct: Option<io::Result<()>>,
    borrowed_reply: bool,
}

impl Reply for WireReply<'_> {
    fn emit(
        &mut self,
        out: &mut Vec<u8>,
        reply: ReadReply<'_>,
        version: resp_codec::RespVersion,
    ) -> usize {
        if !self.enabled {
            return 0;
        }
        emit_wire_reply(
            self.socket,
            self.release_tx,
            self.direct_allowed,
            &mut self.direct,
            &mut self.borrowed_reply,
            out,
            reply,
            version,
        )
    }
    fn failed(&mut self, out: &mut Vec<u8>, start: usize, error: io::Error) -> io::Result<bool> {
        out.truncate(start);
        resp::error(out, "-MISCONF storage operation failed");
        eprintln!("storage: {error}");
        Ok(true)
    }
}

/// Try one nonblocking scatter/gather send while the read guard pins the value.
/// Pending bytes become connection-owned before the guard is released.
#[cold]
#[inline(never)]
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
#[cold]
#[inline(never)]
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
    let mut parts = Vec::with_capacity(1 + 3 * values.len());
    parts.push(IoSlice::new(resp::numeric_line(
        &mut prefix,
        b'*',
        values.len() as i64,
    )));
    for (value, header) in values.iter().zip(&mut headers) {
        if let Some(value) = value {
            let bytes = value.as_ref();
            parts.push(IoSlice::new(resp::numeric_line(
                header,
                b'$',
                bytes.len() as i64,
            )));
            parts.push(IoSlice::new(bytes));
            parts.push(IoSlice::new(b"\r\n"));
        } else {
            parts.push(IoSlice::new(resp::nil(version)));
        }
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
        let remote = socket.peer_addr()?;
        let session = session::Session::default().with_local(remote.ip().is_loopback());
        session
            .record
            .attach_socket(socket.try_clone()?, remote, socket.local_addr()?)?;
        Ok(Self {
            socket,
            rx: Vec::new(),
            tx: Vec::new(),
            decoder: Decoder::default(),
            extended: None,
            session,
            last_cmd_id: u16::MAX,
            pushes: false,
            sent: 0,
            closing: false,
            buffered: false,
            wal_wait: false,
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            wide_request: false,
            wal_readable: false,
            coalescing: false,
            release_tx: false,
            blocked: None,
            partial: None,
        })
    }

    fn ready_work(&self) -> bool {
        !self.wal_wait
            && (self.coalescing || ((self.buffered || self.pushes) && self.tx.is_empty()))
    }

    fn interests(&self) -> i16 {
        if self.wal_wait {
            return if self.wal_readable {
                native_io::READ
            } else {
                0
            };
        }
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

    fn receive(&mut self) -> io::Result<()> {
        self.receive_chunk(RECEIVE).map(drop)
    }

    // A readiness event may contain many bulk commands. Drain only bytes
    // available now, growing from actual reads, never a declared frame size.
    fn receive_durable(&mut self, budget: usize) -> io::Result<()> {
        // A turn can end exactly at the command budget, before the
        // decoder loop gets another iteration to release a consumed prefix.
        if self.decoder.start != 0 && self.decoder.start == self.rx.len() {
            self.rx.clear();
            self.decoder.consumed(0);
        }
        let mut total = 0;
        loop {
            let n = self.receive_chunk(total.max(RECEIVE))?;
            total += n;
            if n < RECEIVE || total >= budget || self.rx.len() == MAX_FRAME {
                return Ok(());
            }
        }
    }

    fn receive_chunk(&mut self, quantum: usize) -> io::Result<usize> {
        // Reclaim consumed pipeline prefixes independently of the legal frame size.
        if self.rx.len() + RECEIVE > 1024 * 1024 && self.decoder.start > 0 {
            self.decoder.compact(&mut self.rx);
            if self.rx.capacity() > RETAIN_BUFFER && self.rx.len() <= RECEIVE {
                self.rx.shrink_to(RECEIVE);
            }
        }
        let len = self.rx.len();
        let end = (len + self.decoder.receive_quantum(len, quantum).min(256 * 1024)).min(MAX_FRAME);
        if len == end {
            self.protocol_error("frame size exceeds limit");
            return Ok(0);
        }
        let size = end - len;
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
                return Ok(n);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
        Ok(0)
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
                        discard_pages(std::mem::take(&mut self.tx));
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
    fn step<E: Engine>(&mut self, db: &E, events: i16) -> io::Result<bool> {
        let mut turn = TurnState {
            membarrier: client::pause::membarrier_enabled(),
            ..TurnState::default()
        };
        self.step_with_session(
            db,
            events,
            &mut session::Delivery::new(
                &nazo_state::pubsub::PubSub::default(),
                &session::Waiters::default(),
            ),
            0,
            &mut turn,
        )
    }
    fn step_with_session<E: Engine>(
        &mut self,
        db: &E,
        events: i16,
        delivery: &mut session::Delivery<'_>,
        slot: usize,
        turn: &mut TurnState<'_>,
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
            let record = self.session.record.clone();
            let _diagnostics = diagnostics::enter(
                &delivery.waiters.clients,
                &record,
                #[cfg(feature = "cluster")]
                &delivery.waiters.cluster,
            );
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
            if !self.session.poll_wait(db, delivery.waiters, &mut self.tx)? {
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
            if !E::MAY_BLOCK || !nazo_state::CommitPort::pending() {
                self.flush()?;
            }
            return Ok(true);
        }
        if events & (native_io::READ | native_io::HUP) != 0 && !self.buffered && !self.closing {
            if E::MAY_BLOCK {
                // Count actual bytes, not declared lengths. Leave headroom
                // for protocol headers beyond a full large-value pipeline.
                self.receive_durable(if E::NEEDS_SYNC {
                    512 * 1024
                } else {
                    256 * 1024
                })?;
            } else {
                self.receive()?;
            }
        }

        self.buffered = false;
        let eof = self.closing;
        // Yield only between complete commands. Memory mode skips the clock read.
        let turn_start = E::MAY_BLOCK.then(Instant::now);
        if self.decoder.start == self.rx.len() {
            if !eof {
                self.rx.clear();
                self.decoder.consumed(0);
            }
        } else {
            let request_start = self.decoder.start;
            let reply_budget = if E::MAY_BLOCK {
                DIRECT_BULK
            } else if continuation {
                2 * REPLY_BATCH
            } else {
                REPLY_BATCH
            };

            let mut remaining = COMMAND_BUDGET;
            while remaining > 0 {
                remaining -= 1;
                if self.decoder.start == self.rx.len() {
                    self.rx.clear();
                    self.decoder.consumed(0);
                    break;
                }
                #[cfg(test)]
                if self.decoder.start != request_start {
                    turn_admission_tests::before_next_frame_parse();
                }
                let mut alternate = None;
                let mut inline = false;
                let end = match self.decoder.parse(&self.rx) {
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
                let trailing = end == self.rx.len();
                let args = match &alternate {
                    Some((decoder, wire)) => decoder.command(wire),
                    None if inline => self.decoder.inline_command(),
                    None => self.decoder.command(&self.rx),
                };
                let mut direct: Option<io::Result<()>> = None;
                let mut borrowed_reply = false;
                let mut control = false;
                let mut quit = false;
                let direct_allowed = !E::MAY_BLOCK && trailing;
                let executed = {
                    let mut ctx = session::unified::UnifiedCtx {
                        waiters: delivery.waiters,
                        cpu: None,
                        last_cmd_id: &mut self.last_cmd_id,
                        shard: turn.shard,
                        turn_cpu: turn.cpu,
                        tsc_ready: turn.tsc_ready,
                        ticks_2us: turn.ticks_2us,
                        membarrier: turn.membarrier,
                        embedded_tick: None,
                    };
                    let res = self.session.try_execute_unified::<true, _>(
                        db,
                        args,
                        &mut self.tx,
                        &mut ctx,
                        |out, reply, version| {
                            emit_wire_reply(
                                &self.socket,
                                &mut self.release_tx,
                                direct_allowed,
                                &mut direct,
                                &mut borrowed_reply,
                                out,
                                reply,
                                version,
                            )
                        },
                    );
                    turn.cpu = ctx.turn_cpu;
                    match res {
                        Ok(done) => done,
                        Err(error) => {
                            self.tx.truncate(response_start);
                            resp::error(&mut self.tx, "-MISCONF storage operation failed");
                            eprintln!("storage: {error}");
                            quit = true;
                            true
                        }
                    }
                };
                if !executed {
                    self.last_cmd_id = u16::MAX;
                    match step_slow_command(
                        &self.socket,
                        &mut self.release_tx,
                        &mut self.tx,
                        &mut self.session,
                        &mut self.buffered,
                        db,
                        args,
                        trailing,
                        response_start,
                        delivery,
                        slot,
                    )? {
                        SlowOutcome::Continue => {
                            self.decoder.consumed(end);
                            self.buffered = end < self.rx.len();
                            continue;
                        }
                        SlowOutcome::Break => break,
                        #[cfg(feature = "replication")]
                        SlowOutcome::Close => return Ok(false),
                        SlowOutcome::Executed {
                            direct: slow_direct,
                            borrowed_reply: slow_borrowed,
                            control: slow_control,
                            quit: slow_quit,
                        } => {
                            if turn.cpu.is_some()
                                && let Some(fresh) = diagnostics::latest_cpu_sample()
                            {
                                turn.cpu = Some(fresh);
                            }
                            direct = slow_direct;
                            borrowed_reply = slow_borrowed;
                            control = slow_control;
                            quit = slow_quit;
                        }
                    }
                }
                #[cfg(all(target_os = "linux", target_env = "gnu"))]
                if E::MAY_BLOCK && self.decoder.wide_frame() {
                    self.wide_request = true;
                }
                self.decoder.consumed(end);
                if self.rx.capacity() > RETAIN_BUFFER && end == self.rx.len() {
                    discard_pages(std::mem::take(&mut self.rx));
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
                // A large returning mutation (e.g. GETDEL) should not split
                // the durable prefix at the small read-only response limit.
                if self.tx.len() >= reply_budget
                    && !(E::MAY_BLOCK
                        && self.tx.len() < 512 * 1024
                        && nazo_state::CommitPort::pending())
                {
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
                if E::MAY_BLOCK
                    && ((!executed && nazo_state::CommitPort::control_pending())
                        || turn_start.is_some_and(|start| {
                            // Give a byte-heavy Sync turn time to finish a pipeline.
                            // The command, reply and control boundaries still apply.
                            let bulk = E::NEEDS_SYNC
                                && (end.saturating_sub(request_start) >= REPLY_BATCH
                                    || self.tx.len() >= REPLY_BATCH);
                            start.elapsed() >= if bulk { SYNC_TURN * 2 } else { SYNC_TURN }
                        }))
                {
                    break;
                }
                #[cfg(test)]
                turn_admission_tests::before_next_command();
            }
            // An incomplete frame waits for input instead of spinning.
            self.buffered = self.buffered && self.partial.is_none() && !self.closing;
        }
        let replied = E::MAY_BLOCK
            && !E::NEEDS_SYNC
            && nazo_state::CommitPort::pending()
            && db.finish_buffered(|| {
                self.flush()?;
                Ok(delivery
                    .waiters
                    .clients
                    .active
                    .load(std::sync::atomic::Ordering::Relaxed)
                    == 1)
            })?;
        if !replied && (!E::MAY_BLOCK || !nazo_state::CommitPort::pending()) {
            self.flush()?;
        }
        Ok(!self.closing || !self.tx.is_empty())
    }
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn step_slow_command<E: Engine>(
    socket: &TcpStream,
    release_tx: &mut bool,
    tx: &mut Vec<u8>,
    session: &mut session::Session,
    buffered: &mut bool,
    db: &E,
    args: resp::Args<'_>,
    trailing: bool,
    response_start: usize,
    delivery: &mut session::Delivery<'_>,
    slot: usize,
) -> io::Result<SlowOutcome> {
    let record = session.record.clone();
    let _diagnostics = diagnostics::enter(
        &delivery.waiters.clients,
        &record,
        #[cfg(feature = "cluster")]
        &delivery.waiters.cluster,
    );
    let _clock = command_clock::CommandClock::enter();
    if !session.accept(delivery.waiters, args, tx) {
        session.finish_command(tx, response_start);
        return Ok(SlowOutcome::Continue);
    }
    let _authority = session.authority_scope();
    #[cfg(feature = "cluster")]
    let asking = session.asking;
    let waiters = delivery.waiters;

    let admission = session.admit(waiters, &record, args);
    let _admission = match admission {
        client::pause::Admission::Blocked(pause) => {
            #[cfg(feature = "cluster")]
            {
                session.asking = asking;
            }
            if let Some(at) = pause.deadline() {
                delivery.deadlines.insert((at, slot));
            }
            session.wait = Some(Box::new(session::Blocked::ClientPause(pause)));
            session.register_wait(args, delivery, slot)?;
            *buffered = false;
            return Ok(SlowOutcome::Break);
        }
        admitted => admitted,
    };

    #[cfg(feature = "cluster")]
    if let Some(cluster) = delivery.waiters.cluster.as_ref() {
        let before = tx.len();
        let route = cluster.route(
            args,
            session.asking,
            session.readonly,
            session.route_keys(args),
            tx,
        );
        session.asking = false;
        match route {
            cluster::Route::Local => {}
            cluster::Route::Migration(migration) => {
                let at = Instant::now();
                migration.resolve(|key| db.routing_entry(key, at, |entry| entry.is_some()), tx)?;
            }
        }
        if tx.len() != before {
            session.reject_routing(args.at(0).eq_ignore_ascii_case(b"EXEC"));
            diagnostics::rejected(args, tx.get(response_start..).unwrap_or_default());
            session.finish_command(tx, response_start);
            return Ok(SlowOutcome::Continue);
        }
    }

    #[cfg(feature = "replication")]
    if !session.replica_permits(waiters, args, tx) {
        session.finish_command(tx, response_start);
        return Ok(SlowOutcome::Continue);
    }
    #[cfg(feature = "replication")]
    if (args.at(0).eq_ignore_ascii_case(b"PSYNC") || args.at(0).eq_ignore_ascii_case(b"SYNC"))
        && session.can_sync()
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
            resp::wrong_arity(tx, args.at(0));
            diagnostics::rejected(args, tx.get(response_start..).unwrap_or_default());
            session.finish_command(tx, response_start);
            return Ok(SlowOutcome::Continue);
        }
        if !tx.is_empty() {
            *buffered = true;
            return Ok(SlowOutcome::Break);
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
            resp::error(tx, &error);
            session.finish_command(tx, response_start);
            return Ok(SlowOutcome::Continue);
        }
        match delivery.waiters.primary.attach(
            db,
            socket,
            session.replica_port,
            args,
            session.replica_options,
            session.replica_ip.clone(),
            session.record.clone(),
        ) {
            Ok(()) => {
                session.detach_replica(waiters);
                return Ok(SlowOutcome::Close);
            }
            Err(e) => {
                tx.extend_from_slice(b"-ERR ");
                resp::error(tx, &e.to_string());
                session.finish_command(tx, response_start);
                return Ok(SlowOutcome::Continue);
            }
        }
    }

    if !session.memory_permits(db, waiters, args, tx)? {
        session.finish_command(tx, response_start);
        return Ok(SlowOutcome::Continue);
    }
    let _access = nazo_state::AccessNoTouch::client(
        record.no_touch.load(std::sync::atomic::Ordering::Relaxed),
    );
    #[cfg(feature = "replication")]
    let history = waiters.history(db, args);
    #[cfg(feature = "cluster")]
    if let Some(cluster) = delivery.waiters.cluster.as_ref()
        && cluster.paused()
        && session.may_write(args)
    {
        let pause = cluster.wait();
        delivery.deadlines.insert((pause.deadline(), slot));
        session.wait = Some(Box::new(session::Blocked::Pause(pause)));
        session.asking = asking;
        session.register_wait(args, delivery, slot)?;
        *buffered = false;
        return Ok(SlowOutcome::Break);
    }
    let mut wire = WireReply {
        socket,
        release_tx,
        direct_allowed: !E::MAY_BLOCK && trailing,
        enabled: session.replies.enabled(),
        direct: None,
        borrowed_reply: false,
    };
    let (control, quit) = session.run_command(
        Command { db, args, slot },
        delivery,
        tx,
        #[cfg(feature = "replication")]
        history,
        &mut wire,
    )?;
    let WireReply {
        direct,
        borrowed_reply,
        ..
    } = wire;
    if session.wait.is_some() {
        session.register_wait(args, delivery, slot)?;
    } else {
        session.finish_command(tx, response_start);
    }
    Ok(SlowOutcome::Executed {
        direct,
        borrowed_reply,
        control,
        quit,
    })
}

fn cluster_configured() -> bool {
    #[cfg(feature = "cluster")]
    {
        cluster::CONFIG.get().is_some()
    }
    #[cfg(not(feature = "cluster"))]
    {
        false
    }
}

#[cfg(any(not(feature = "replication"), not(feature = "sentinel")))]
fn validate_capability_options(options: &[std::ffi::OsString]) -> Result<(), &'static str> {
    // Inspect option positions only: an option-like password is a value.
    // Sentinel is a flag; a replica endpoint takes a host and a port.
    let mut remaining = options.iter();
    while let Some(option) = remaining.next() {
        let name = option.as_encoded_bytes();
        #[cfg(not(feature = "sentinel"))]
        if name.starts_with(b"--sentinel") {
            return Err("Sentinel support is not compiled in");
        }
        #[cfg(not(feature = "replication"))]
        if matches!(
            name,
            b"--replicaof"
                | b"--replica-serve-stale-data"
                | b"--slave-serve-stale-data"
                | b"--replica-ignore-maxmemory"
                | b"--slave-ignore-maxmemory"
        ) {
            return Err("replication capability is disabled in this build");
        }
        if name == b"--sentinel" {
            continue;
        }
        if name.starts_with(b"--") {
            remaining.next();
            if name == b"--replicaof" {
                remaining.next();
            }
        }
    }
    Ok(())
}

/// Run the standalone TCP service using the process command-line arguments.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Register private expedited membarrier while the process is still
    // single-threaded so Linux skips multi-thread synchronize_rcu() on first command.
    client::pause::init_membarrier();
    let mut args = std::env::args_os().skip(1);
    let address: SocketAddr = args
        .next()
        .ok_or(
            "usage: nazo-state-server LOOPBACK:PORT CONNECTION_LIMIT [DURABLE_DIRECTORY [sync]] [--appendonly yes|no] [--appendfsync no|everysec|always] [--ack-after-write yes|no] [--databases COUNT|unlimited]",
        )?
        .to_str()
        .ok_or("address encoding")?
        .parse()?;
    let mut options = args.collect::<Vec<_>>();
    #[cfg(any(not(feature = "replication"), not(feature = "sentinel")))]
    validate_capability_options(&options)?;
    let mut persistence_options = persistence::arguments(&mut options)?;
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
    #[cfg(feature = "replication")]
    let mut serve_stale = true;
    #[cfg(feature = "replication")]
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
    #[cfg(feature = "replication")]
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
    #[cfg(feature = "replication")]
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
            #[cfg(not(feature = "cluster"))]
            return Err("cluster capability is disabled in this build".into());
            #[cfg(feature = "cluster")]
            {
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
        .set(if cluster_configured() {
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
    let data_role = {
        #[cfg(feature = "replication")]
        {
            cluster_configured() || replication::follower::INITIAL.get().is_some()
        }
        #[cfg(not(feature = "replication"))]
        {
            cluster_configured()
        }
    };
    #[cfg(feature = "sentinel")]
    if sentinel::enabled() && data_role {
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
        .transpose()?;
    let durable = persistence_options.resolve(durable, policy)?;
    let policy = persistence_options.appendfsync;
    persistence::INITIAL
        .set(persistence_options)
        .map_err(|_| "persistence already configured")?;
    let socket = TcpListener::bind(address)?;
    match durable {
        Some(path) => serve_durable(socket, path, policy.expect("resolved WAL policy"), clients)?,
        None => admission::serve(socket, Memory::default(), clients)?,
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn serve_durable(
    socket: TcpListener,
    path: PathBuf,
    policy: persistence::Fsync,
    clients: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    match policy {
        persistence::Fsync::Always => {
            admission::serve(socket, Persisted::<true>::open(path)?, clients)?
        }
        persistence::Fsync::No | persistence::Fsync::Everysec => {
            admission::serve(socket, Persisted::<false>::open(path)?, clients)?
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "replication"))]
    #[test]
    fn replication_option_admission_distinguishes_flags_from_values() {
        for name in [
            "--replicaof",
            "--replica-serve-stale-data",
            "--slave-serve-stale-data",
            "--replica-ignore-maxmemory",
            "--slave-ignore-maxmemory",
        ] {
            let values = ["--requirepass".into(), name.into()];
            assert!(validate_capability_options(&values).is_ok(), "{name}");
            let options = [name.into(), "yes".into()];
            assert_eq!(
                validate_capability_options(&options),
                Err("replication capability is disabled in this build")
            );
        }
        #[cfg(feature = "sentinel")]
        assert_eq!(
            validate_capability_options(&[
                "--sentinel".into(),
                "--replicaof".into(),
                "127.0.0.1".into(),
                "1".into()
            ]),
            Err("replication capability is disabled in this build")
        );
    }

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

        assert!(connection.step(&db, 0).unwrap());
        assert_eq!(connection.decoder.start, 16 * get.len());
        assert!(connection.coalescing && connection.ready_work());
        db.put(b"k", b"new", None).unwrap();
        assert!(connection.step(&db, 0).unwrap());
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
    fn partial_array_writes_own_exactly_the_unsent_frame() {
        struct Sink {
            result: io::Result<usize>,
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
                let n = *self
                    .result
                    .as_ref()
                    .map_err(|e| io::Error::from(e.kind()))?;
                self.bytes
                    .extend(slices.iter().flat_map(|s| s.iter().copied()).take(n));
                Ok(self.bytes.len())
            }
        }

        let values: [Option<&[u8]>; 4] = [Some(b"abc"), None, Some(b""), Some(b"xyz")];
        let mut frame = Vec::new();
        resp::bulk_array(&mut frame, &values);
        let size = resp::array_size(&values).unwrap();
        assert_eq!(size, frame.len());

        for n in 1..=size {
            let mut sock = Sink {
                result: Ok(n),
                bytes: Vec::new(),
            };
            let mut pending = Vec::new();
            send_large_array(
                &mut sock,
                &mut pending,
                &values,
                size,
                resp_codec::RespVersion::Resp2,
            )
            .unwrap();
            assert_eq!(sock.bytes, &frame[..n]);
            assert_eq!(pending, &frame[n..]);
        }
        for error in [io::ErrorKind::Interrupted, io::ErrorKind::WouldBlock] {
            let mut sock = Sink {
                result: Err(error.into()),
                bytes: Vec::new(),
            };
            let mut pending = Vec::new();
            send_large_array(
                &mut sock,
                &mut pending,
                &values,
                size,
                resp_codec::RespVersion::Resp2,
            )
            .unwrap();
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
            };
            let mut pending = Vec::new();
            let err = send_large_array(
                &mut sock,
                &mut pending,
                &values,
                size,
                resp_codec::RespVersion::Resp2,
            )
            .unwrap_err();
            assert_eq!(err.kind(), expected);
            assert!(pending.is_empty());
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
            assert!(connection.step(&db, 0).unwrap());
            assert_eq!(connection.decoder.start, turns * COMMAND_BUDGET * 2);
            assert!(connection.ready_work());
            assert!(!db.get(b"k", |v| v.is_some()).unwrap());
        }
        assert!(connection.step(&db, 0).unwrap());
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
