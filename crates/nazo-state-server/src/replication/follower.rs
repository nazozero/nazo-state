//! Replica-side PSYNC. Only applied, committed replication bytes enter the resume cursor.
use crate::{
    database::Database,
    engine::{Engine, EngineSource, execute_version},
    resp::{self, Args},
    resp_codec::RespVersion,
    session::{Delivery, Session, Waiters},
};
#[cfg(feature = "cluster")]
use std::sync::Weak;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
pub(crate) static INITIAL: OnceLock<SocketAddr> = OnceLock::new();
pub(crate) static INITIAL_SERVE_STALE: OnceLock<bool> = OnceLock::new();
pub(crate) const STALE_ERROR: &str =
    "-MASTERDOWN Link with MASTER is down and replica-serve-stale-data is set to 'no'.";

#[path = "receiver_reap.rs"]
mod receiver_reap;
use receiver_reap::ReceiverOwner;

#[cfg(test)]
#[path = "follower_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "follower_shutdown_tests.rs"]
mod shutdown_tests;

#[cfg(test)]
#[path = "follower_terminal_wake_tests.rs"]
mod terminal_wake_tests;

#[cfg(test)]
#[path = "follower_configure_record_tests.rs"]
mod configure_record_tests;

#[cfg(test)]
#[path = "receiver_owner_tests.rs"]
mod receiver_owner_tests;

#[cfg(all(test, feature = "cluster"))]
pub(crate) fn with_rejected_transport<R>(run: impl FnOnce() -> R) -> R {
    tests::with_rejected_transport(run)
}

pub(crate) fn command_allows_stale(args: Args<'_>) -> bool {
    let Some((_, row)) = crate::commands::acl_metadata(args) else {
        return true;
    };
    let arity = row[1].as_i64().expect("command arity");
    if args.len() < arity.unsigned_abs() as usize || arity > 0 && args.len() != arity as usize {
        return true;
    }
    row[2]
        .as_array()
        .expect("command flags")
        .iter()
        .any(|flag| flag == "stale")
}
type Start =
    Box<dyn Fn(u64, SocketAddr, Arc<ReceiverOwner>) -> io::Result<JoinHandle<()>> + Send + Sync>;
type SetRole = Box<dyn Fn(bool) + Send + Sync>;
pub(crate) struct Follower {
    active: AtomicBool,
    serve_stale: AtomicBool,
    coordinating: AtomicBool,
    requested_ack: AtomicBool,
    // Serialize incoming commits with role changes without holding metadata
    // across storage work. Incoming writers acquire primary history first.
    apply: Mutex<()>,
    state: Mutex<State>,
    // No owner allocation or reaper registration until a receiver is needed.
    receivers: OnceLock<Arc<ReceiverOwner>>,
    start: OnceLock<Start>,
    set_role: OnceLock<SetRole>,
    #[cfg(feature = "cluster")]
    service: OnceLock<Weak<Waiters>>,
}
impl Default for Follower {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(false),
            serve_stale: AtomicBool::new(*INITIAL_SERVE_STALE.get().unwrap_or(&true)),
            coordinating: AtomicBool::new(false),
            requested_ack: AtomicBool::new(false),
            apply: Mutex::new(()),
            state: Mutex::default(),
            receivers: OnceLock::new(),
            start: OnceLock::new(),
            set_role: OnceLock::new(),
            #[cfg(feature = "cluster")]
            service: OnceLock::new(),
        }
    }
}
#[derive(Default)]
struct State {
    closed: bool,
    epoch: u64,
    upstream: Option<SocketAddr>,
    socket: Option<TcpStream>,
    client: Option<Arc<crate::client::Record>>,
    connected: bool,
    replid: String,
    offset: i64,
    db: u64,
    failover: bool,
    failover_refused: bool,
}

/// A cold command view captured before entering an atomic storage scope.
#[derive(Clone)]
pub(crate) struct RoleView {
    upstream: Option<SocketAddr>,
    connected: bool,
    replid: String,
    offset: i64,
}
impl RoleView {
    #[cfg(any(feature = "cluster", test))]
    pub(crate) fn upstream(&self) -> Option<SocketAddr> {
        self.upstream
    }
    #[cfg(any(feature = "cluster", test))]
    pub(crate) fn offset(&self) -> i64 {
        self.offset
    }
    #[cfg(feature = "cluster")]
    pub(crate) fn configure(&mut self, target: Option<SocketAddr>) {
        if self.upstream != target {
            self.upstream = target;
            self.connected = false;
            self.replid.clear();
        }
    }
    pub(crate) fn info(&self) -> Option<String> {
        let addr = self.upstream?;
        Some(format!(
            "# Replication\r\nrole:slave\r\nmaster_host:{}\r\nmaster_port:{}\r\nmaster_link_status:{}\r\nmaster_sync_in_progress:0\r\nslave_read_only:1\r\nslave_priority:100\r\nreplica_announced:1\r\nslave_repl_offset:{}\r\nmaster_replid:{}\r\nconnected_slaves:0\r\n",
            addr.ip(),
            addr.port(),
            if self.connected { "up" } else { "down" },
            self.offset,
            self.replid
        ))
    }
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        if let Some(addr) = self.upstream {
            out.extend_from_slice(b"*5\r\n");
            resp::bulk(out, Some(b"slave"));
            resp::bulk(out, Some(addr.ip().to_string().as_bytes()));
            resp::int(out, i64::from(addr.port()));
            resp::bulk(
                out,
                Some(if self.connected {
                    b"connected"
                } else {
                    b"connect"
                }),
            );
            resp::int(out, if self.connected { self.offset } else { -1 });
        } else {
            out.extend_from_slice(b"*3\r\n");
            resp::bulk(out, Some(b"master"));
            resp::int(out, self.offset);
            out.extend_from_slice(b"*0\r\n");
        }
    }
}

impl Follower {
    #[cfg(test)]
    pub(crate) fn install_failover_lifecycle_transport(
        &self,
        role: impl Fn(bool) + Send + Sync + 'static,
    ) {
        assert!(self.set_role.set(Box::new(role)).is_ok());
        assert!(
            self.start
                .set(Box::new(|_, _, owner| {
                    owner.use_manual_reaping();
                    thread::Builder::new()
                        .name("nazo-failover-test-receiver".into())
                        .spawn(owner.wrap(|| {}))
                }))
                .is_ok()
        );
    }
    #[cfg(feature = "cluster")]
    pub(crate) fn bind_service(&self, shared: &Arc<Waiters>) -> io::Result<()> {
        self.service
            .set(Arc::downgrade(shared))
            .map_err(|_| io::Error::other("replication service already configured"))
    }

    /// Only background topology ingestion may enter this service boundary.
    /// Configure itself remains usable by an already exclusive command/EXEC.
    #[cfg(feature = "cluster")]
    pub(crate) fn with_service_transition<R>(
        &self,
        run: impl FnOnce() -> io::Result<R>,
    ) -> io::Result<R> {
        let shared = self
            .service
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| io::Error::other("cluster admission runtime is unavailable"))?;
        let _transition = shared.clients.background_transition()?;
        run()
    }

    pub(crate) fn role_view(&self) -> RoleView {
        let state = self.state.lock().unwrap();
        RoleView {
            upstream: state.upstream,
            connected: state.connected,
            replid: state.replid.clone(),
            offset: state.offset,
        }
    }
    #[cfg(all(test, feature = "cluster"))]
    pub(crate) fn recover_test_role_unwind(&self) -> io::Result<()> {
        // A deliberately panicking storage-role callback poisons only apply.
        // Tests inspect the publication fence first, then revoke the receiver
        // epoch and socket instead of leaving its background retry alive.
        self.apply.clear_poison();
        self.configure(None)
    }
    #[cfg(feature = "cluster")]
    pub(crate) fn check_target(&self, target: Option<SocketAddr>) -> io::Result<()> {
        if target.is_some() {
            if let Some(owner) = self.receivers.get() {
                owner.check_start()?;
            }
        }
        if target.is_some() && self.start.get().is_none() {
            Err(io::Error::other("replication transport unavailable"))
        } else {
            Ok(())
        }
    }
    pub(crate) fn request_ack(&self) {
        self.requested_ack.store(true, Ordering::Release);
    }
    pub(crate) fn serve_stale(&self) -> bool {
        self.serve_stale.load(Ordering::Acquire)
    }
    pub(crate) fn set_serve_stale(&self, enabled: bool) {
        self.serve_stale.store(enabled, Ordering::Release);
    }
    pub(crate) fn stale(&self) -> bool {
        !self.serve_stale() && self.active() && !self.connected()
    }
    pub(crate) fn permits(&self, args: Args<'_>) -> bool {
        crate::replay::replaying()
            || !self.stale()
            || crate::commands::script_entry(args.at(0))
            || command_allows_stale(args)
    }
    pub(crate) fn connected(&self) -> bool {
        self.state.lock().unwrap().connected
    }
    #[cfg(feature = "cluster")]
    pub(crate) fn offset(&self) -> i64 {
        self.state.lock().unwrap().offset
    }
    pub(crate) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub(crate) fn coordinating(&self, value: bool) {
        self.coordinating.store(value, Ordering::Release);
    }
    pub(crate) fn failover_refused(&self) -> bool {
        self.state.lock().unwrap().failover_refused
    }
    pub(crate) fn configure(&self, target: Option<SocketAddr>) -> io::Result<()> {
        self.configure_inner(target, None, None)
    }

    /// Cancel the current receiver generation without changing replication role
    /// or its resume metadata. The service owner must first fence new role and
    /// background transitions; this leaf does not prohibit later configure calls.
    /// Call without shutdown/owner locks that can be needed by an incoming commit.
    pub(crate) fn revoke_receiver(&self) {
        self.cancel_receivers(false);
    }

    /// Permanently reject configuration and revoke transport without joining.
    /// The outer owner must fence and drain service admission first. Call
    /// without active/history/control/storage or replication work locks held.
    pub(crate) fn request_stop(&self) {
        self.cancel_receivers(true);
    }

    fn cancel_receivers(&self, terminal: bool) {
        let (client, socket) = {
            // Terminal cancellation must not panic again while unwinding an
            // owner. Recover the guards only to revoke; leave both poison bits
            // set so normal business paths cannot resume from partial state.
            let _apply = self
                .apply
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            state.closed |= terminal;
            if terminal {
                if let Some(owner) = self.receivers.get() {
                    owner.request_stop();
                }
            }
            state.epoch = state.epoch.wrapping_add(1);
            state.connected = false;
            (state.client.take(), state.socket.take())
        };
        // Do not hold either replication lock while waking or closing transport.
        // Epoch revocation also covers connect/handshake and retry-sleep phases.
        if let Some(client) = client.as_ref() {
            client.closed.store(true, Ordering::Release);
        }
        if let Some(socket) = socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
        if let Some(client) = client {
            client.wake_terminal();
        }
    }

    /// Join every actual receiver outside all service working locks. Normal
    /// reclamation and terminal ownership share one handle-consumption gate.
    pub(crate) fn join_receivers(&self) -> io::Result<()> {
        {
            // Preserve the old spawn/publication synchronization before the
            // self-join check, including receiver body and TLS reentry.
            let _apply = self
                .apply
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Some(owner) = self.receivers.get() {
                owner.check_external()?;
            }
        }
        self.request_stop();
        self.receivers.get().map_or(Ok(()), |owner| owner.join())
    }
    pub(crate) fn configure_failover(
        &self,
        target: SocketAddr,
        id: String,
        offset: i64,
    ) -> io::Result<()> {
        self.configure_inner(Some(target), Some((id, offset)), None)
    }
    pub(crate) fn promote_failover(&self, id: &[u8]) -> io::Result<()> {
        self.configure_inner(None, None, Some(id))
    }
    fn configure_inner(
        &self,
        target: Option<SocketAddr>,
        resume: Option<(String, i64)>,
        expected: Option<&[u8]>,
    ) -> io::Result<()> {
        let _apply = self.apply.lock().unwrap();
        let mut state = self.state.lock().unwrap();
        if state.closed {
            return Err(io::Error::other("replication receiver owner is stopped"));
        }
        if target.is_some() {
            if let Some(owner) = self.receivers.get() {
                owner.check_start()?;
            }
        }
        if let Some(expected) = expected {
            if state.upstream.is_none() {
                return Err(io::Error::other(
                    "PSYNC FAILOVER can't be sent to a master.",
                ));
            }
            if state.replid.as_bytes() != expected {
                return Err(io::Error::other(
                    "PSYNC FAILOVER replid must match my replid.",
                ));
            }
        }
        if state.upstream == target {
            return Ok(());
        }
        if target.is_some() && self.start.get().is_none() {
            return Err(io::Error::other("replication transport unavailable"));
        }
        if target.is_some() {
            // No fallible allocation is allowed between a successful spawn
            // and publication of its sole JoinHandle owner.
            self.receivers.get_or_init(Default::default).reserve()?;
        }
        if let Some(client) = state.client.as_ref() {
            client.closed.store(true, Ordering::Release);
            client.wake();
        }
        state.client = None;
        if let Some(s) = state.socket.take() {
            let _ = s.shutdown(Shutdown::Both);
        }
        let epoch = state.epoch.wrapping_add(1);
        drop(state);
        // Expiry role changes can wait for storage. Keep role metadata readable
        // by an EXEC that already owns storage, even when history is inactive.
        if let Some(set_role) = self.set_role.get() {
            set_role(target.is_some());
        }
        let mut state = self.state.lock().unwrap();
        state.epoch = epoch;
        state.upstream = target;
        state.connected = false;
        state.replid.clear();
        state.failover = resume.is_some();
        state.failover_refused = false;
        if let Some((id, offset)) = resume {
            state.replid = id;
            state.offset = offset;
        }
        self.active.store(target.is_some(), Ordering::Release);
        drop(state);
        if let Some(addr) = target {
            let start = self
                .start
                .get()
                .ok_or_else(|| io::Error::other("replication transport unavailable"))?;
            let owner = self
                .receivers
                .get()
                .expect("receiver capacity was reserved");
            match owner.start(|owner| start(epoch, addr, owner)) {
                Ok(()) => {}
                Err(e) => {
                    self.state.lock().unwrap().upstream = None;
                    self.active.store(false, Ordering::Release);
                    if let Some(set_role) = self.set_role.get() {
                        set_role(false);
                    }
                    return Err(e);
                }
            }
        }
        Ok(())
    }
    pub(crate) fn info(&self) -> Option<String> {
        self.role_view().info()
    }
    pub(crate) fn command(&self, args: Args<'_>, out: &mut Vec<u8>) -> bool {
        let verb = args.at(0);
        if verb.eq_ignore_ascii_case(b"ROLE") {
            if args.len() != 1 {
                resp::wrong_arity(out, b"role");
                return true;
            }
            self.role_view().write(out);
            true
        } else if verb.eq_ignore_ascii_case(b"REPLICAOF") || verb.eq_ignore_ascii_case(b"SLAVEOF") {
            if self.coordinating.load(Ordering::Acquire) {
                resp::error(out, "-ERR REPLICAOF not allowed while failing over.");
            } else if args.len() != 3 {
                resp::wrong_arity(out, verb);
            } else if args.at(1).eq_ignore_ascii_case(b"NO")
                && args.at(2).eq_ignore_ascii_case(b"ONE")
            {
                if !self.active() {
                    out.extend_from_slice(b"+OK Already master\r\n");
                } else {
                    match self.configure(None) {
                        Ok(()) => out.extend_from_slice(resp::OK),
                        Err(_) => resp::error(out, "-ERR cannot promote replica"),
                    }
                }
            } else {
                use std::net::ToSocketAddrs;
                let parsed = std::str::from_utf8(args.at(1))
                    .ok()
                    .zip(
                        std::str::from_utf8(args.at(2))
                            .ok()
                            .and_then(|s| s.parse::<u16>().ok()),
                    )
                    .and_then(|(h, p)| (h, p).to_socket_addrs().ok()?.next());
                match parsed {
                    Some(addr) => match self.configure(Some(addr)) {
                        Ok(()) => out.extend_from_slice(resp::OK),
                        Err(_) => resp::error(out, "-ERR replication transport unavailable"),
                    },
                    None => resp::error(out, "-ERR invalid upstream address"),
                }
            }
            true
        } else if verb.eq_ignore_ascii_case(b"INFO")
            && args.len() == 2
            && args.at(1).eq_ignore_ascii_case(b"REPLICATION")
            && self.active()
        {
            let s = self.state.lock().unwrap();
            if let Some(addr) = s.upstream {
                let info = format!(
                    "# Replication\r\nrole:slave\r\nmaster_host:{}\r\nmaster_port:{}\r\nmaster_link_status:{}\r\nslave_read_only:1\r\nslave_repl_offset:{}\r\nmaster_replid:{}\r\nconnected_slaves:0\r\n",
                    addr.ip(),
                    addr.port(),
                    if s.connected { "up" } else { "down" },
                    s.offset,
                    s.replid
                );
                resp::bulk(out, Some(info.as_bytes()));
                return true;
            }
            false
        } else {
            false
        }
    }
}

#[cfg(test)]
mod receiver_revoke_tests {
    #[test]
    fn revoke_receiver_preserves_role_while_releasing_worker() {
        super::shutdown_tests::check_receiver_revocation(super::Follower::revoke_receiver);
    }

    #[test]
    fn revoke_receiver_cancels_poisoned_locks_without_unpoisoning() {
        use std::{
            io::Read,
            net::{TcpListener, TcpStream},
            sync::{Arc, atomic::Ordering},
            thread,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let socket = TcpStream::connect(address).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let follower = Arc::new(super::Follower::default());
        // Keep Session alive: its Drop disconnects the record, which would
        // otherwise make the cancellation assertion below vacuously true.
        let session = crate::session::Session::default();
        let client = session.record.clone();
        assert!(!client.closed.load(Ordering::Acquire));
        {
            let mut state = follower.state.lock().unwrap();
            state.epoch = 17;
            state.upstream = Some(address);
            state.replid = "a".repeat(40);
            state.offset = 123;
            state.db = 2;
            state.connected = true;
            state.socket = Some(socket);
            state.client = Some(client.clone());
        }
        follower.active.store(true, Ordering::Release);
        let poisoned = follower.clone();
        let panic = thread::spawn(move || {
            let _apply = poisoned.apply.lock().unwrap();
            let _state = poisoned.state.lock().unwrap();
            panic!("test-only poison before terminal receiver cancellation");
        })
        .join();
        assert!(panic.is_err());
        assert!(!client.closed.load(Ordering::Acquire));
        follower.revoke_receiver();
        assert!(follower.apply.is_poisoned());
        assert!(follower.state.is_poisoned());
        let state = follower
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        assert_eq!(state.epoch, 18);
        assert_eq!(state.upstream, Some(address));
        assert_eq!(state.replid, "a".repeat(40));
        assert_eq!(state.offset, 123);
        assert_eq!(state.db, 2);
        assert!(!state.connected && state.client.is_none() && state.socket.is_none());
        drop(state);
        assert!(client.closed.load(Ordering::Acquire));
        assert!(follower.active());
        assert_eq!(peer.read(&mut [0; 1]).unwrap(), 0);
    }
}
pub(crate) fn initialize<E: EngineSource + Send + Sync + 'static>(
    db: &Arc<E>,
    waiters: &Arc<Waiters>,
    port: u16,
) -> io::Result<()> {
    if <E::View<'static> as Engine>::ATOMIC_COMMANDS {
        let backend = Arc::downgrade(db);
        waiters
            .follower
            .set_role
            .set(Box::new(move |replica| {
                if let Some(backend) = backend.upgrade() {
                    backend.with_engine(|backend| backend.set_replica_mode(replica));
                }
            }))
            .map_err(|_| io::Error::other("replication role already configured"))?;
        let backend = Arc::downgrade(db);
        let shared = Arc::downgrade(waiters);
        waiters
            .follower
            .start
            .set(Box::new(move |epoch, addr, owner| {
                let backend = backend.upgrade().ok_or(io::ErrorKind::NotConnected)?;
                let shared = shared.upgrade().ok_or(io::ErrorKind::NotConnected)?;
                owner.prepare(&shared)?;
                #[cfg(all(test, feature = "cluster"))]
                tests::reject_transport_if_armed()?;
                thread::Builder::new()
                    .name("nazo-replica".into())
                    .spawn(owner.wrap(move || {
                        backend.with_engine(|backend| {
                            while shared.follower.state.lock().unwrap().epoch == epoch {
                                let result = receive(backend, &shared, addr, port, epoch);
                                #[cfg(test)]
                                shutdown_tests::record_receive_result(&result);
                                let mut state = shared.follower.state.lock().unwrap();
                                if state.epoch != epoch {
                                    break;
                                }
                                state.connected = false;
                                state.socket = None;
                                drop(state);
                                if let Err(e) = result {
                                    eprintln!("replica upstream {addr}: {e}");
                                }
                                thread::sleep(Duration::from_millis(250));
                            }
                        })
                    }))
            }))
            .map_err(|_| io::Error::other("replication already configured"))?;
    }
    Ok(())
}
fn write_command(s: &mut TcpStream, words: &[&[u8]]) -> io::Result<()> {
    let mut msg = Vec::new();
    msg.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', words.len() as i64));
    for word in words {
        resp::bulk(&mut msg, Some(word));
    }
    s.write_all(&msg)
}
fn line(r: &mut BufReader<TcpStream>) -> io::Result<String> {
    let mut bytes = Vec::new();
    if r.take(4096).read_until(b'\n', &mut bytes)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    if bytes == b"\n" {
        return Ok(String::new());
    }
    let bytes = bytes
        .strip_suffix(b"\r\n")
        .ok_or_else(|| io::Error::other("invalid replication header"))?;
    String::from_utf8(bytes.to_vec()).map_err(io::Error::other)
}
fn receive(
    db: &impl Engine,
    shared: &Waiters,
    addr: SocketAddr,
    port: u16,
    epoch: u64,
) -> io::Result<()> {
    let sock = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    sock.set_read_timeout(Some(Duration::from_secs(15)))?;
    sock.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut r = BufReader::new(sock);
    let mut tx = r.get_ref().try_clone()?;
    let (id, mut offset, mut selected, failover) = {
        let mut s = shared.follower.state.lock().unwrap();
        if s.epoch != epoch {
            return Ok(());
        }
        s.socket = Some(tx.try_clone()?);
        (s.replid.clone(), s.offset, s.db, s.failover)
    };
    for words in [
        &[b"PING".as_slice()][..],
        &[b"REPLCONF", b"listening-port", port.to_string().as_bytes()],
        &[b"REPLCONF", b"capa", b"psync2"],
    ] {
        write_command(&mut tx, words)?;
        let reply = line(&mut r)?;
        if !reply.starts_with('+') {
            return Err(io::Error::other(reply));
        }
    }
    if failover {
        write_command(
            &mut tx,
            &[
                b"PSYNC",
                id.as_bytes(),
                (offset + 1).to_string().as_bytes(),
                b"FAILOVER",
            ],
        )?;
    } else if id.is_empty() {
        write_command(&mut tx, &[b"PSYNC", b"?", b"-1"])?;
    } else {
        write_command(
            &mut tx,
            &[b"PSYNC", id.as_bytes(), (offset + 1).to_string().as_bytes()],
        )?;
    }
    let header = loop {
        let h = line(&mut r)?;
        if !h.is_empty() {
            break h;
        }
    };
    if let Some(full) = header.strip_prefix("+FULLRESYNC ") {
        let (id, start) = full
            .split_once(' ')
            .ok_or_else(|| io::Error::other("invalid FULLRESYNC"))?;
        if id.len() != 40 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(io::Error::other("invalid replication id"));
        }
        offset = start.parse().map_err(io::Error::other)?;
        if offset < 0 {
            return Err(io::Error::other("invalid replication offset"));
        }
        let length = loop {
            let h = line(&mut r)?;
            if !h.is_empty() {
                break h;
            }
        };
        let n = length
            .strip_prefix('$')
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| *n <= resp::MAX_BULK)
            .ok_or_else(|| io::Error::other("unsupported full sync framing or RDB size"))?;
        let mut snapshot = vec![0; n];
        r.read_exact(&mut snapshot)?;
        // Bootstrap has no registered client activity yet. Enter the same cold
        // service gate before history/apply so a closing owner can reject this
        // late snapshot, while failed shutdowns can reopen admission normally.
        let _transition = shared.clients.background_transition()?;
        let mut history = shared.primary.lock_if_active();
        let _apply = shared.follower.apply.lock().unwrap();
        if shared.follower.state.lock().unwrap().epoch != epoch {
            return Ok(());
        }
        selected = crate::rdb::install(db, &snapshot, shared.databases, || {
            #[cfg(feature = "lua")]
            shared.scripts.reload_functions();
            if let Some(state) = history.as_mut() {
                shared.primary.snapshot_installed(state);
            }
        })?;
        if let Some(state) = history.as_mut() {
            shared.primary.capture(state, db);
        }
        let mut s = shared.follower.state.lock().unwrap();
        s.replid = id.to_owned();
        s.offset = offset;
        s.db = selected;
        s.connected = true;
        s.failover = false;
    } else if header == "+CONTINUE"
        || header
            .strip_prefix("+CONTINUE ")
            .is_some_and(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        let mut s = shared.follower.state.lock().unwrap();
        if s.epoch != epoch {
            return Ok(());
        }
        if id.is_empty() {
            return Err(io::Error::other("unexpected partial synchronization"));
        }
        if let Some(new) = header.strip_prefix("+CONTINUE ") {
            s.replid = new.to_owned();
        }
        s.connected = true;
        s.failover = false;
    } else {
        if failover {
            let mut state = shared.follower.state.lock().unwrap();
            if state.epoch == epoch {
                state.failover_refused = true;
            }
        }
        return Err(io::Error::other(header));
    }
    let mut session = Session::default();
    session.db = selected;
    if header.starts_with("+CONTINUE") {
        let state = shared.follower.state.lock().unwrap();
        if state.epoch != epoch {
            return Ok(());
        }
        if let Some(cached) = &state.client {
            session = session.with_record(cached.clone());
        }
    }
    let record = session.record.clone();
    record.socket(&tx)?;
    record.set_master();
    record.connection_state(b"", b"default", selected, RespVersion::Resp2);
    shared.clients.register(&record);
    {
        let mut state = shared.follower.state.lock().unwrap();
        if state.epoch != epoch {
            return Ok(());
        }
        state.client = Some(record.clone());
    }
    let mut diagnostic_scope = None;
    let broker = nazo_state::pubsub::PubSub::default();
    let mut delivery = Delivery::new(&broker, shared);
    let mut buf = Vec::new();
    let mut decoder = resp::Decoder::default();
    let mut in_multi = false;
    let mut last_ack = Instant::now();
    write_command(
        &mut tx,
        &[b"REPLCONF", b"ACK", offset.to_string().as_bytes()],
    )?;
    tx.set_read_timeout(Some(Duration::from_millis(250)))?;
    loop {
        let mut acknowledge = false;
        if let Some(frame) = decoder.parse(&buf).map_err(io::Error::other)? {
            let resp::Frame::Command(end) = frame else {
                return Err(io::Error::other("unexpected upstream command framing"));
            };
            let _replay = crate::replay::Replay::enter();
            let _clock = crate::command_clock::CommandClock::enter();
            let original = decoder.command(&buf);
            #[cfg(feature = "search")]
            let rewritten = replay_search(original);
            #[cfg(feature = "search")]
            let mut command = resp::Decoder::default();
            #[cfg(feature = "search")]
            let a = if let Some(bytes) = rewritten.as_ref() {
                command.parse(bytes).map_err(io::Error::other)?;
                command.command(bytes)
            } else {
                original
            };
            #[cfg(not(feature = "search"))]
            let a = original;
            let verb = a.at(0);
            let _admission = loop {
                match shared.clients.admit_replication(&record, || {
                    session
                        .pause_classification(a)
                        .is_some_and(|class| class.writes)
                }) {
                    crate::client::pause::Admission::Blocked(pause) => {
                        session.wait = Some(Box::new(crate::session::Blocked::ClientPause(pause)));
                        session.register_wait(a, &mut delivery, 0)?;
                        let mut ignored = Vec::new();
                        while !session.poll_wait(db, shared, &mut ignored)? {
                            delivery.wait_in_process(session.wait_deadline())?;
                        }
                        session.wait = None;
                    }
                    admitted => break admitted,
                }
            };
            shared.clients.observe(&record);
            record.note_command(a);
            let observation = [b"MULTI".as_slice(), b"EXEC", b"DISCARD", b"SELECT", b"PING"]
                .iter()
                .any(|word| verb.eq_ignore_ascii_case(word))
                .then(|| crate::diagnostics::Probe::start(a));
            let get_ack = verb.eq_ignore_ascii_case(b"REPLCONF")
                && a.get(1).is_some_and(|v| v.eq_ignore_ascii_case(b"GETACK"));
            // GETACK remains reachable while a script owns history. Applying
            // data follows the same history -> role boundary as full sync.
            let mut history = (!get_ack)
                .then(|| shared.primary.lock_if_active())
                .flatten();
            let _apply = (!get_ack).then(|| shared.follower.apply.lock().unwrap());
            if shared.follower.state.lock().unwrap().epoch != epoch {
                return Ok(());
            }
            if get_ack {
                acknowledge = true;
            } else {
                let mut out = Vec::new();
                if let Some(done) = session.transaction(db, a, &mut out, &mut delivery, 0) {
                    done?;
                } else if !verb.eq_ignore_ascii_case(b"SELECT")
                    && !verb.eq_ignore_ascii_case(b"PING")
                {
                    session.replay_command(db, a, &mut out, &mut delivery)?;
                } else if !session.control(db, a, &mut out, &mut delivery, 0)? {
                    let named = Database::new(db, session.db).with_waiters(shared);
                    execute_version(&named, a, &mut out, RespVersion::Resp2)?;
                }
                if let Some(observation) = observation {
                    if out == b"+QUEUED\r\n" {
                        observation.cancel();
                    } else {
                        observation.finish(a, &out, 0);
                    }
                }
                let valid = crate::resp_codec::decode(&out, RespVersion::Resp2, Default::default())
                    .ok()
                    .flatten()
                    .is_some_and(|(frame, n)| {
                        fn valid(frame: &crate::resp_codec::Frame<'_>, nested: bool) -> bool {
                            match frame {
                                // Redis can propagate a transaction containing
                                // deterministic command errors, including a
                                // full non-scaling Bloom filter. Accepted work
                                // before/after that element must still replay.
                                crate::resp_codec::Frame::Error(error) => {
                                    nested
                                        && !error.starts_with(b"ERR unknown command")
                                        && !error.starts_with(b"ERR unsupported")
                                        && !error.starts_with(b"ERR wrong number of arguments")
                                }
                                crate::resp_codec::Frame::Array(items) => {
                                    items.iter().all(|item| valid(item, true))
                                }
                                _ => true,
                            }
                        }
                        n == out.len() && valid(&frame, false)
                    });
                if !valid || session.wait.is_some() {
                    return Err(io::Error::other(format!(
                        "upstream apply: {}",
                        String::from_utf8_lossy(&out)
                    )));
                }
                if verb.eq_ignore_ascii_case(b"MULTI") {
                    in_multi = true;
                }
                if verb.eq_ignore_ascii_case(b"EXEC") {
                    in_multi = false;
                }
                if !in_multi && let Some(state) = history.as_mut() {
                    shared.primary.capture(state, db);
                }
            }
            offset = offset
                .checked_add(i64::try_from(end).map_err(io::Error::other)?)
                .ok_or_else(|| io::Error::other("offset overflow"))?;
            if !in_multi {
                let mut s = shared.follower.state.lock().unwrap();
                // A GETACK does not own apply and can race a role change.
                if s.epoch != epoch {
                    return Ok(());
                }
                s.offset = offset;
                s.db = session.db;
            }
            buf.drain(..end);
            decoder.consumed(0);
        } else {
            let mut chunk = [0; 16384];
            match r.read(&mut chunk) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    // One CPU checkpoint per received batch, like the TCP reactor.
                    drop(diagnostic_scope.take());
                    diagnostic_scope = Some(crate::diagnostics::enter(
                        &shared.clients,
                        &record,
                        #[cfg(feature = "cluster")]
                        &shared.cluster,
                    ));
                    if buf.len() + n > resp::MAX_FRAME {
                        return Err(io::Error::other("replication frame exceeds limit"));
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) => {}
                Err(e) => return Err(e),
            }
        }
        if acknowledge
            || shared.follower.requested_ack.swap(false, Ordering::AcqRel)
            || last_ack.elapsed() >= Duration::from_secs(1)
        {
            let s = shared.follower.state.lock().unwrap();
            if s.epoch != epoch {
                return Ok(());
            }
            let applied = s.offset;
            drop(s);
            let ack = applied.to_string();
            write_command(&mut tx, &[b"REPLCONF", b"ACK", ack.as_bytes()])?;
            last_ack = Instant::now();
        }
    }
}

/// Redis Search uses coordinator-only command names in its replication stream.
/// Rewrite only the supported mutations, before MULTI queues command metadata.
/// Client requests never pass through this path; ordinary frames stay borrowed.
#[cfg(feature = "search")]
fn replay_search(a: Args<'_>) -> Option<Vec<u8>> {
    if !crate::replay::replaying() {
        return None;
    }
    let public = a.at(0).strip_prefix(b"_")?;
    if ![
        b"FT.CREATE".as_slice(),
        b"FT._CREATEIFNX",
        b"FT.ALTER",
        b"FT._ALTERIFNX",
        b"FT.DROP",
        b"FT._DROPIFX",
        b"FT.DROPINDEX",
        b"FT._DROPINDEXIFX",
        b"FT.SYNUPDATE",
        b"FT.DICTADD",
        b"FT.DICTDEL",
        b"FT.ALIASADD",
        b"FT._ALIASADDIFNX",
        b"FT.ALIASDEL",
        b"FT._ALIASDELIFX",
        b"FT.ALIASUPDATE",
    ]
    .iter()
    .any(|name| public.eq_ignore_ascii_case(name))
    {
        return None;
    }
    let mut out = Vec::new();
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', a.len() as i64));
    resp::bulk(&mut out, Some(public));
    for arg in a.tail(1) {
        resp::bulk(&mut out, Some(arg));
    }
    Some(out)
}
