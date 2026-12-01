mod engine;
#[cfg(feature = "cost-study")]
#[path = "../round82/handoff82.rs"]
mod handoff82;
#[cfg(feature = "io-isolation")]
mod isolated;
mod reactor;
mod resp;

use engine::{Engine, Memory, Sync, execute};
use resp::{Decoder, MAX_FRAME, error};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const RECEIVE: usize = 16 * 1024;
const REPLY_BATCH: usize = 32 * 1024;
const COMMAND_BUDGET: usize = 64;
const MAINTENANCE: Duration = Duration::from_millis(50);
const WAIT_LIMIT: Duration = Duration::from_secs(10);
const SYNC_TURN: Duration = Duration::from_micros(250);

// Only between complete commands: a core call, sync and publication remain
// indivisible. Memory-only instantiations compile out the clock reads.
fn sync_turn() -> Option<Duration> {
    #[cfg(feature = "study")]
    if let Ok(us) = std::env::var("NAZO77_TURN_US") {
        let us: u64 = us.parse().expect("NAZO77_TURN_US");
        return (us > 0).then(|| Duration::from_micros(us));
    }
    Some(SYNC_TURN)
}

#[cfg(feature = "study")]
fn observe(kind: &str, start: Instant) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let duration = start.elapsed();
    if duration >= Duration::from_micros(200)
        && std::env::var_os("NAZO77_TRACE").is_some()
        && COUNT.fetch_add(1, Ordering::Relaxed) < 512
    {
        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        unsafe {
            libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now);
        }
        eprintln!(
            "span,{kind},{},{},",
            now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64,
            duration.as_nanos()
        );
    }
}

struct Connection {
    socket: TcpStream,
    rx: Vec<u8>,
    tx: Vec<u8>,
    decoder: Decoder,
    sent: usize,
    closing: bool,
    buffered: bool,
    blocked: Option<Instant>,
    partial: Option<Instant>,
}

impl Connection {
    fn new(socket: TcpStream) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        socket.set_nodelay(true)?;
        Ok(Self {
            socket,
            rx: Vec::new(),
            tx: Vec::new(),
            decoder: Decoder::default(),
            sent: 0,
            closing: false,
            buffered: false,
            blocked: None,
            partial: None,
        })
    }

    fn ready_work(&self) -> bool {
        self.buffered && self.tx.is_empty()
    }

    fn interests(&self) -> i16 {
        if self.tx.is_empty() {
            libc::POLLIN
        } else {
            libc::POLLOUT
        }
    }

    fn pending_timed_out(&self, now: Instant) -> bool {
        self.blocked
            .into_iter()
            .chain(self.partial)
            .any(|start| now.duration_since(start) >= WAIT_LIMIT)
    }

    fn receive(&mut self) -> io::Result<()> {
        if self.rx.len() + RECEIVE > MAX_FRAME && self.decoder.start > 0 {
            self.decoder.compact(&mut self.rx);
        }
        let len = self.rx.len();
        let end = (len + RECEIVE).min(MAX_FRAME);
        if len == end {
            self.protocol_error("frame size exceeds limit");
            return Ok(());
        }
        self.rx.resize(end, 0);
        let result = self.socket.read(&mut self.rx[len..]);
        let n = match result {
            Ok(0) => {
                self.closing = true;
                0
            }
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
        self.rx.truncate(len + n);
        Ok(())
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
                    self.tx.clear();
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

    fn step<E: Engine>(&mut self, db: &E, events: i16, turn: Option<Duration>) -> io::Result<bool> {
        self.step_with(events, turn.filter(|_| E::MAY_BLOCK), |args, out| {
            Some(execute(db, args, out))
        })
    }

    // A deferred command retains its parsed input and reply allocation in this
    // connection. No owned command copy, speculative API call or admission.
    fn step_with(
        &mut self,
        events: i16,
        turn: Option<Duration>,
        mut run: impl FnMut(resp::Args<'_>, &mut Vec<u8>) -> Option<io::Result<bool>>,
    ) -> io::Result<bool> {
        if events & (libc::POLLERR | libc::POLLNVAL) != 0 {
            return Ok(false);
        }
        if !self.tx.is_empty() {
            self.flush()?;
            if !self.tx.is_empty() || self.closing {
                return Ok(!self.tx.is_empty());
            }
        }
        if events & (libc::POLLIN | libc::POLLHUP) != 0 && !self.buffered && !self.closing {
            self.receive()?;
        }

        self.buffered = false;
        let eof = self.closing;
        let turn_start = if turn.is_some() {
            Some(Instant::now())
        } else {
            None
        };
        let mut deferred = false;
        if !eof || self.decoder.start < self.rx.len() {
            for _ in 0..COMMAND_BUDGET {
                if self.decoder.start == self.rx.len() {
                    self.rx.clear();
                    self.decoder.consumed(0);
                    break;
                }
                let end = match self.decoder.parse(&self.rx) {
                    Ok(Some(end)) => end,
                    Ok(None) => {
                        if !self.closing && self.partial.is_none() {
                            self.partial = Some(Instant::now());
                        }
                        break;
                    }
                    Err(why) => {
                        self.protocol_error(why);
                        break;
                    }
                };
                self.partial = None;
                let reply = self.tx.len();
                #[cfg(all(feature = "study", not(feature = "cost-study")))]
                let command_start = Instant::now();
                let Some(result) = run(self.decoder.command(&self.rx), &mut self.tx) else {
                    debug_assert_eq!(self.tx.len(), reply);
                    deferred = true;
                    self.buffered = true;
                    break;
                };
                let quit = match result {
                    Ok(quit) => quit,
                    Err(e) => {
                        self.tx.truncate(reply);
                        error(&mut self.tx, "-MISCONF storage operation failed");
                        eprintln!("storage: {e}");
                        true
                    }
                };
                #[cfg(all(feature = "study", not(feature = "cost-study")))]
                observe("command", command_start);
                self.decoder.consumed(end);
                if quit {
                    self.closing = true;
                    break;
                }
                self.buffered = end < self.rx.len();
                if self.tx.len() >= REPLY_BATCH
                    || turn_start.is_some_and(|start| start.elapsed() >= turn.unwrap())
                {
                    break;
                }
            }
            // An incomplete frame waits for input instead of spinning.
            self.buffered = self.buffered && self.partial.is_none() && (!self.closing || deferred);
        }
        self.flush()?;
        Ok(deferred || !self.closing || !self.tx.is_empty())
    }
}

#[cfg(feature = "study")]
fn serve_poll(listener: TcpListener, db: impl Engine, limit: usize) -> io::Result<()> {
    let turn = sync_turn();
    listener.set_nonblocking(true)?;
    println!("{}", listener.local_addr()?);
    io::stdout().flush()?;

    let mut peers: Vec<Option<Connection>> = (0..limit).map(|_| None).collect();
    let mut events = Vec::with_capacity(limit + 1);
    let mut indexes = Vec::with_capacity(limit);
    let mut next_sweep = Instant::now() + MAINTENANCE;
    let mut maintenance_failed = false;
    let mut accept_resume: Option<Instant> = None;
    loop {
        let now = Instant::now();
        if accept_resume.is_some_and(|at| now >= at) {
            accept_resume = None;
        }
        if now >= next_sweep {
            #[cfg(feature = "study")]
            let sweep_start = Instant::now();
            if !maintenance_failed && let Err(e) = db.sweep() {
                eprintln!("maintenance: {e}");
                maintenance_failed = true;
            }
            #[cfg(feature = "study")]
            observe("sweep", sweep_start);
            next_sweep = now + MAINTENANCE;
        }
        let mut local = false;
        events.clear();
        indexes.clear();
        events.push(libc::pollfd {
            fd: if accept_resume.is_none() {
                listener.as_raw_fd()
            } else {
                -1
            },
            events: libc::POLLIN,
            revents: 0,
        });
        for (index, slot) in peers.iter_mut().enumerate() {
            if slot
                .as_ref()
                .is_some_and(|peer| peer.pending_timed_out(now))
            {
                *slot = None;
            }
            if let Some(peer) = slot {
                local |= peer.ready_work();
                indexes.push(index);
                events.push(libc::pollfd {
                    fd: peer.socket.as_raw_fd(),
                    events: peer.interests(),
                    revents: 0,
                });
            }
        }
        let delay = if local {
            0
        } else {
            accept_resume
                .map_or(next_sweep, |at| at.min(next_sweep))
                .saturating_duration_since(now)
                .as_millis()
                .max(1) as i32
        };
        // poll borrows this contiguous array for the duration of this call.
        let ready = unsafe { libc::poll(events.as_mut_ptr(), events.len() as libc::nfds_t, delay) };
        if ready < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        for (event, &index) in events[1..].iter().zip(&indexes) {
            let peer = peers[index].as_mut().unwrap();
            if (event.revents != 0 || peer.ready_work())
                && !matches!(peer.step(&db, event.revents, turn), Ok(true))
            {
                peers[index] = None;
            }
        }
        if events[0].revents & libc::POLLIN != 0 {
            // Bound accept work even if new connections are arriving continuously.
            for _ in 0..16 {
                match listener.accept() {
                    Ok((socket, _)) => {
                        if let Some(slot) = peers.iter_mut().find(|slot| slot.is_none()) {
                            *slot = Connection::new(socket).ok();
                        } else {
                            // At the connection limit, close before parsing any input.
                            drop(socket);
                        }
                    }
                    Err(e) if reactor::accept_retry(&e) => continue,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if reactor::resource_pressure(&e) => {
                        accept_resume = Some(Instant::now() + MAINTENANCE);
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    }
}

fn serve(listener: TcpListener, db: impl Engine, limit: usize) -> io::Result<()> {
    #[cfg(feature = "study")]
    if std::env::var("NAZO77_REACTOR").as_deref() == Ok("poll") {
        return serve_poll(listener, db, limit);
    }
    reactor::serve(listener, db, limit)
}

fn serve_sync(listener: TcpListener, db: Sync, limit: usize) -> io::Result<()> {
    #[cfg(feature = "io-isolation")]
    {
        #[cfg(feature = "study")]
        if std::env::var("NAZO81_EXECUTION").as_deref() == Ok("inline") {
            return serve(listener, db, limit);
        }
        isolated::serve(listener, db, limit)
    }
    #[cfg(not(feature = "io-isolation"))]
    serve(listener, db, limit)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "cost-study")]
    if std::env::args().nth(1).as_deref() == Some("--handoff82") {
        return handoff82::run();
    }
    let mut args = std::env::args_os().skip(1);
    let address: SocketAddr = args
        .next()
        .ok_or("usage: nazo-service-research LOOPBACK:PORT CONNECTION_LIMIT [DURABLE_DIRECTORY]")?
        .to_str()
        .ok_or("address encoding")?
        .parse()?;
    let clients: usize = args
        .next()
        .ok_or("connection limit")?
        .to_str()
        .ok_or("connection limit encoding")?
        .parse()?;
    if !address.ip().is_loopback() || !(1..=512).contains(&clients) {
        return Err("address must be loopback, connection limit 1..=512".into());
    }
    let durable = args.next().map(PathBuf::from);
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let socket = TcpListener::bind(address)?;
    match durable {
        Some(path) => serve_sync(
            socket,
            Sync::open_with_shards_and_clock(path, 64, engine::clock())?,
            clients,
        )?,
        None => serve(socket, Memory::with_shards(0, 64), clients)?,
    }
    Ok(())
}
