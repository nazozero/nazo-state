//! Per-peer transport state and bounded nonblocking I/O.
use super::*;
use resp::{Decoder, MAX_FRAME, error};

mod turn;
#[cfg(feature = "lua")]
pub(super) use turn::execute_deferred;
mod wire;

#[cfg(test)]
#[path = "../tests/unit/turn_admission_tests.rs"]
pub(super) mod turn_admission_tests;

pub(super) const RECEIVE: usize = 16 * 1024;
pub(super) const RETAIN_BUFFER: usize = 2 * 1024 * 1024;
pub(super) const IDLE_RETAIN_BUFFER: usize = 64 * 1024;
pub(super) const IDLE_RECLAIM_MS: u64 = 200;
// Large transient frames can outlive a request in a worker's malloc
// arena. Discard only whole pages owned by the drained buffer. The
// allocator still owns the allocation and handles its normal release.
#[cold]
pub(super) fn discard_pages<T: Copy>(buffer: Vec<T>) {
    nazo_state::ByteStore::discard_vec_pages(buffer);
}

pub(super) const REPLY_BATCH: usize = 64 * 1024;
const COMMAND_BUDGET: usize = 64;
const WAIT_LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Default)]
pub(super) struct TurnState<'a> {
    pub(super) shard: Option<&'a diagnostics::ThreadShard>,
    pub(super) cpu: Option<diagnostics::Sample>,
    pub(super) tsc_ready: bool,
    pub(super) ticks_2us: u64,
    pub(super) membarrier: bool,
}

// Select the concrete socket once per worker. A plaintext peer owns only
// a TcpStream, even when the binary also supports TLS.
pub(crate) trait Channel: Read + Write + Sized {
    fn accept_socket(socket: TcpStream) -> io::Result<Self>;
    fn tcp(&self) -> &TcpStream;
    #[cfg(feature = "tls")]
    fn tls(&self) -> Option<&crate::tls::Stream> {
        None
    }
    #[cfg(feature = "replication")]
    fn replica_socket(&self) -> io::Result<Transport>;
}

impl Channel for TcpStream {
    fn accept_socket(socket: TcpStream) -> io::Result<Self> {
        Ok(socket)
    }
    fn tcp(&self) -> &TcpStream {
        self
    }
    #[cfg(feature = "replication")]
    fn replica_socket(&self) -> io::Result<Transport> {
        let socket = self.try_clone()?;
        #[cfg(feature = "tls")]
        let socket = crate::tls::Stream::plain(socket);
        Ok(socket)
    }
}

// The reactor owns interest changes. The separate atomic in Record
// carries the completion result from the WAL owner.
#[derive(PartialEq, Eq)]
pub(super) enum WalWait {
    Idle,
    // One read event can resume an optimistic send.
    Pending,
    // Readiness arrived before completion. Only an explicit wake can resume us.
    Parked,
}

pub(super) struct Connection<S = TcpStream> {
    pub(super) socket: S,
    pub(super) rx: Vec<u8>,
    pub(super) tx: Vec<u8>,
    decoder: Decoder,
    extended: Option<Box<resp_codec::Decoder>>,
    pub(super) session: session::Session,
    last_cmd_id: u16,
    pub(super) pushes: bool,
    pub(super) sent: usize,
    pub(super) closing: bool,
    pub(super) buffered: bool,
    pub(super) wal_wait: WalWait,
    pub(super) control_reply: bool,
    #[cfg(all(
        target_os = "linux",
        target_env = "gnu",
        not(feature = "server-jemalloc")
    ))]
    pub(super) wide_request: bool,
    pub(super) coalescing: bool,
    release_tx: bool,
    blocked: Option<Instant>,
    partial: Option<Instant>,
}

impl<S: Channel> Connection<S> {
    pub(super) fn new(socket: TcpStream) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        socket.set_nodelay(true)?;
        let remote = socket.peer_addr()?;
        let session = session::Session::default().with_local(remote.ip().is_loopback());
        session
            .record
            .attach_socket(socket.try_clone()?, remote, socket.local_addr()?)?;
        let socket = S::accept_socket(socket)?;
        Ok(Self {
            #[cfg(feature = "tls")]
            blocked: socket.tls().map(|_| Instant::now()),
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
            wal_wait: WalWait::Idle,
            control_reply: false,
            #[cfg(all(
                target_os = "linux",
                target_env = "gnu",
                not(feature = "server-jemalloc")
            ))]
            wide_request: false,
            coalescing: false,
            release_tx: false,
            #[cfg(not(feature = "tls"))]
            blocked: None,
            partial: None,
        })
    }

    // A successful plaintext write can leave ciphertext pending. Keep the
    // descriptor registered until the last record (including QUIT) drains.
    #[cfg(feature = "tls")]
    pub(super) fn finish_tls_turn(&mut self, live: bool) -> io::Result<bool> {
        let Some(tls) = self.socket.tls() else {
            return Ok(live);
        };
        if !live && !self.closing {
            return Ok(live);
        }
        if !live
            && self.wal_wait == WalWait::Idle
            && let Err(e) = tls.close_notify()
            && e.kind() != io::ErrorKind::WouldBlock
        {
            return Err(e);
        }
        let pending = tls.wants_write();
        if pending {
            self.blocked.get_or_insert_with(Instant::now);
        } else if self.tx.is_empty() && !tls.handshaking() {
            self.blocked = None;
        }
        Ok(live || pending)
    }

    pub(super) fn ready_work(&self) -> bool {
        #[cfg(feature = "tls")]
        if let Some(tls) = self.socket.tls() {
            if tls.wants_write() {
                return false;
            }
            if self.wal_wait == WalWait::Idle && self.tx.is_empty() && tls.read_ready() {
                return true;
            }
        }
        self.wal_wait == WalWait::Idle
            && (self.coalescing || ((self.buffered || self.pushes) && self.tx.is_empty()))
    }

    pub(super) fn interests(&self) -> i16 {
        match self.wal_wait {
            WalWait::Pending => return native_io::READ,
            WalWait::Parked => return 0,
            WalWait::Idle => {}
        }
        #[cfg(feature = "tls")]
        if self
            .socket
            .tls()
            .is_some_and(crate::tls::Stream::wants_write)
        {
            return native_io::WRITE;
        }
        if self.tx.is_empty() || self.coalescing {
            native_io::READ
        } else {
            native_io::WRITE
        }
    }

    pub(super) fn unregister(&self, delivery: &mut session::Delivery<'_>, slot: usize) {
        self.unregister_wait_deadline(delivery, slot);
        // PSYNC transfers a live client to the replication thread.
        if !self.session.detached() {
            delivery.waiters.clients.unregister(&self.session.record);
        }
    }

    fn register_wait_deadline(&self, delivery: &mut session::Delivery<'_>, slot: usize) {
        if let Some(at) = self.session.wait_deadline() {
            delivery.deadlines.insert((at, slot));
        }
    }

    pub(super) fn unregister_wait_deadline(
        &self,
        delivery: &mut session::Delivery<'_>,
        slot: usize,
    ) {
        if let Some(at) = self.session.wait_deadline() {
            delivery.deadlines.remove(&(at, slot));
        }
    }

    pub(super) fn pending_timed_out(&self, now: Instant) -> bool {
        self.blocked
            .into_iter()
            .chain(self.partial)
            .any(|start| now.duration_since(start) >= WAIT_LIMIT)
    }

    // Reclaim oversized buffers only after genuine inactivity (from client
    // `seen` timestamp) with empty buffers and no partial frame or in-flight I/O.
    pub(super) fn reclaim_idle_buffers(&mut self, idle_ms: u64) {
        if idle_ms < IDLE_RECLAIM_MS {
            return;
        }
        if self.rx.is_empty()
            && self.tx.is_empty()
            && self.decoder.start == 0
            && !self.buffered
            && !self.coalescing
            && self.wal_wait == WalWait::Idle
            && self.partial.is_none()
            && self.blocked.is_none()
            && (self.rx.capacity() > IDLE_RETAIN_BUFFER
                || self.tx.capacity() > IDLE_RETAIN_BUFFER
                || self.decoder.spans_bytes() > IDLE_RETAIN_BUFFER
                || self.extended.is_some())
        {
            self.discard_oversized_buffers();
        }
    }

    #[cold]
    pub(super) fn discard_oversized_buffers(&mut self) {
        if self.rx.capacity() > IDLE_RETAIN_BUFFER {
            discard_pages(std::mem::take(&mut self.rx));
        }
        if self.tx.capacity() > IDLE_RETAIN_BUFFER {
            discard_pages(std::mem::take(&mut self.tx));
        }
        self.decoder.reclaim_idle(IDLE_RETAIN_BUFFER);
        self.extended = None;
    }

    #[cfg(all(target_os = "linux", feature = "io-uring"))]
    pub(super) fn append_received(&mut self, bytes: &[u8]) {
        if self.rx.len() + bytes.len() > 1024 * 1024 && self.decoder.start != 0 {
            self.decoder.compact(&mut self.rx);
        }
        self.rx.extend_from_slice(bytes);
        self.buffered = true;
    }

    fn receive(&mut self) -> io::Result<()> {
        self.receive_chunk(0).map(drop)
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
            let n = self.receive_chunk(total)?;
            total += n;
            if n < RECEIVE || total >= budget || self.rx.len() == MAX_FRAME {
                return Ok(());
            }
        }
    }

    // An EOF after a successful read may follow several turns of commands.
    // Finish those bytes first. An empty read on the next input turn closes.
    fn receive_chunk(&mut self, received: usize) -> io::Result<usize> {
        let quantum = received.max(RECEIVE);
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
        #[cfg(feature = "tls")]
        if self.socket.tls().is_some() {
            self.rx.resize(end, 0);
            let result = self.socket.read(&mut self.rx[len..]);
            self.rx
                .truncate(len + result.as_ref().copied().unwrap_or(0));
            return match result {
                Ok(0) => {
                    self.closing = received == 0;
                    Ok(0)
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    Ok(0)
                }
                other => other,
            };
        }
        match native_io::recv(self.socket.tcp(), &mut self.rx.spare_capacity_mut()[..size]) {
            Ok(0) => self.closing = received == 0,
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

    pub(super) fn flush(&mut self) -> io::Result<()> {
        if self.tx.is_empty() {
            return Ok(());
        }
        // One send attempt per event. Once a reply is pending, only output
        // readiness is registered and no further request can be executed.
        let result = self.socket.write(&self.tx[self.sent..]);
        self.finish_send(result)
    }

    pub(super) fn finish_send(&mut self, result: io::Result<usize>) -> io::Result<()> {
        match result {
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
}

#[cfg(test)]
#[path = "../tests/unit/connection.rs"]
mod tests;
