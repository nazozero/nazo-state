mod admission;
mod engine;
mod limits;
mod memory;
mod reactor;
mod resp;
mod sync_group;

use engine::{Engine, Memory, Persisted, execute_with_get};
use resp::{Decoder, MAX_FRAME, error};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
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
    sent: usize,
    closing: bool,
    buffered: bool,
    blocked: Option<Instant>,
    partial: Option<Instant>,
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
    // The suffix, including the terminator, has a known final length.
    pending.reserve(remaining);
    for chunk in [header, value, b"\r\n"] {
        let skip = sent.min(chunk.len());
        pending.extend_from_slice(&chunk[skip..]);
        sent -= skip;
    }
    Ok(())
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
            return Ok(());
        }
        let size = end - len;
        if end > self.rx.capacity() && self.rx.capacity() >= MAX_FRAME / 2 {
            self.rx.reserve_exact(MAX_FRAME - len);
        } else {
            self.rx.reserve(size);
        }
        // recv writes at most size bytes into this allocation. Only the
        // initialized prefix becomes visible, and errors preserve the length.
        let n = unsafe {
            libc::recv(
                self.socket.as_raw_fd(),
                self.rx.spare_capacity_mut().as_mut_ptr().cast(),
                size,
                0,
            )
        };
        if n > 0 {
            unsafe {
                self.rx.set_len(len + n as usize);
            }
        } else if n == 0 {
            self.closing = true;
        } else {
            let e = io::Error::last_os_error();
            if !matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) {
                return Err(e);
            }
        }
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
                    if self.tx.capacity() > RETAIN_BUFFER {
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

    fn step<E: Engine>(&mut self, db: &E, events: i16) -> io::Result<bool> {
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
        // Yield only between complete commands. Memory mode skips the clock read.
        let turn_start = E::MAY_BLOCK.then(Instant::now);
        if !eof || self.decoder.start < self.rx.len() {
            for _ in 0..COMMAND_BUDGET {
                if self.decoder.start == self.rx.len() {
                    self.rx.clear();
                    self.decoder.consumed(0);
                    break;
                }
                let end = match self.decoder.parse(&self.rx) {
                    Ok(Some(resp::Frame::Command(end))) => end,
                    Ok(Some(resp::Frame::EmptyLine(end))) => {
                        // The official CLI puts a blank line before its ECHO sentinel.
                        self.decoder.consumed(end);
                        self.partial = None;
                        self.buffered = end < self.rx.len();
                        continue;
                    }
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
                let trailing = end == self.rx.len();
                let mut direct = None;
                let quit = match execute_with_get(
                    db,
                    self.decoder.command(&self.rx),
                    &mut self.tx,
                    |out, value| {
                        if !E::MAY_BLOCK
                            && let Some(bytes) = value
                            && bytes.len() <= resp::MAX_BULK
                            && out.len() + bytes.len()
                                >= if trailing { DIRECT_BULK } else { REPLY_BATCH }
                        {
                            direct = Some(send_large_bulk(&self.socket, out, bytes));
                        } else {
                            resp::bulk(out, value);
                        }
                    },
                ) {
                    Ok(quit) => quit,
                    Err(e) => {
                        self.tx.truncate(reply);
                        error(&mut self.tx, "-MISCONF storage operation failed");
                        eprintln!("storage: {e}");
                        true
                    }
                };
                self.decoder.consumed(end);
                if self.rx.capacity() > RETAIN_BUFFER && end == self.rx.len() {
                    self.rx = Vec::new();
                    self.decoder.consumed(0);
                }
                self.buffered = end < self.rx.len();
                if let Some(result) = direct {
                    result?;
                    if !self.tx.is_empty() {
                        self.blocked = Some(Instant::now());
                        return Ok(true);
                    }
                    // A non-final direct reply consumed the whole byte budget.
                    // Resume the pipeline on the next turn, even after a short write.
                    if self.buffered {
                        break;
                    }
                }
                if quit {
                    self.closing = true;
                    break;
                }
                // A Memory turn may coalesce up to 64 KiB of queued replies.
                // Blocking engines retain their original turn and output budgets.
                let reply_budget = if E::MAY_BLOCK {
                    DIRECT_BULK
                } else {
                    REPLY_BATCH
                };
                if self.tx.len() >= reply_budget
                    || turn_start.is_some_and(|start| start.elapsed() >= SYNC_TURN)
                {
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let address: SocketAddr = args
        .next()
        .ok_or("usage: nazo-state-server LOOPBACK:PORT CONNECTION_LIMIT [DURABLE_DIRECTORY [sync|write]]")?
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
    let policy = args.next();
    if args.next().is_some() || policy.as_ref().is_some_and(|p| p != "sync" && p != "write") {
        return Err("persistence mode must be sync or write".into());
    }
    let socket = TcpListener::bind(address)?;
    match durable {
        Some(path) if policy.as_deref() == Some(std::ffi::OsStr::new("write")) => {
            reactor::serve(socket, Persisted::<false>::open(path, clients)?, clients)?
        }
        Some(path) => admission::serve(socket, Persisted::<true>::open(path, clients)?, clients)?,
        None => admission::serve(socket, Memory::default(), clients)?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_backpressured_pipeline_resumes_after_its_owned_bulk_reply() {
        for verb in ["GET", "GETDEL"] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            reader
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let (socket, _) = listener.accept().unwrap();
            let size: libc::c_int = 4096;
            let rc = unsafe {
                libc::setsockopt(
                    socket.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_SNDBUF,
                    (&raw const size).cast(),
                    std::mem::size_of_val(&size) as libc::socklen_t,
                )
            };
            assert_eq!(rc, 0);
            let mut connection = Connection::new(socket).unwrap();
            let db = Memory::new(8);
            let value = vec![0xab; 1024 * 1024];
            db.put(b"k", &value, None).unwrap();
            connection.rx = format!(
                "*1\r\n$4\r\nPING\r\n*2\r\n${}\r\n{}\r\n$1\r\nk\r\n*3\r\n$3\r\nSET\r\n$4\r\ndone\r\n$1\r\nv\r\n",
                verb.len(), verb
            ).into_bytes();
            connection.buffered = true;
            assert!(connection.step(&db, 0).unwrap());
            assert!(!connection.tx.is_empty());
            assert!(connection.buffered);
            assert!(!connection.ready_work());
            assert!(!db.contains_key(b"done"));
            assert_eq!(db.contains_key(b"k"), verb == "GET");
            db.put(b"k", b"replacement", None).unwrap();

            let mut expected = format!("+PONG\r\n${}\r\n", value.len()).into_bytes();
            expected.extend_from_slice(&value);
            expected.extend_from_slice(b"\r\n+OK\r\n");
            std::thread::scope(|scope| {
                let read = scope.spawn(move || {
                    let mut actual = vec![0; expected.len()];
                    reader.read_exact(&mut actual).unwrap();
                    assert_eq!(actual, expected);
                });
                let deadline = Instant::now() + Duration::from_secs(10);
                while !db.contains_key(b"done") || !connection.tx.is_empty() {
                    assert!(Instant::now() < deadline);
                    assert!(connection.step(&db, libc::POLLOUT).unwrap());
                    std::thread::yield_now();
                }
                read.join().unwrap();
            });
            assert!(!connection.ready_work());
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
