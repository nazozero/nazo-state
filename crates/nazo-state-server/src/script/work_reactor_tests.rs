//! The deferred-start failure must cross the real reactor handoff, not just the
//! Executor API. Assigned admission is the production multi-reactor source.
use super::FAIL_NEXT_START;
use crate::{
    Memory,
    admission::{self, Permit, WakeStream},
    session::Waiters,
};
use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    sync::{Arc, atomic::Ordering, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);

struct Reactor {
    db: Arc<Memory>,
    waiters: Arc<Waiters>,
    admissions: mpsc::Sender<(TcpStream, Permit)>,
    wake: WakeStream,
    join: Option<JoinHandle<io::Result<()>>>,
}

impl Reactor {
    fn start(disconnected: bool) -> Self {
        let db = Arc::new(Memory::default());
        let mut waiters = Waiters::default();
        waiters.scripts.executor.configure();
        let waiters = Arc::new(waiters);
        if disconnected {
            let (sender, receiver) = mpsc::sync_channel(1);
            drop(receiver);
            assert!(waiters.scripts.executor.sender.set(sender).is_ok());
        }
        let (admissions, receiver) = mpsc::channel();
        let (wake, reader) = admission::wake_pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        let (started, ready) = mpsc::sync_channel(0);
        let backend = db.clone();
        let shared = waiters.clone();
        let join = thread::Builder::new()
            .name("lua-reactor-fault-test".into())
            .spawn(move || {
                if !disconnected {
                    // This TLS belongs to the actual reactor, where the first
                    // deferred thread creation occurs. There is no env hook.
                    assert!(!FAIL_NEXT_START.replace(true));
                }
                let result = crate::reactor::run(
                    admission::Source::Assigned(reader, receiver),
                    &backend,
                    &shared.channels,
                    &shared,
                    2,
                    false,
                    || started.send(()).map_err(io::Error::other),
                );
                if !disconnected {
                    assert!(!FAIL_NEXT_START.get(), "start failure was not exercised");
                }
                result
            })
            .unwrap();
        let reactor = Self {
            db,
            waiters,
            admissions,
            wake,
            join: Some(join),
        };
        ready.recv_timeout(TIMEOUT).expect("reactor initialization");
        reactor
    }

    fn connect(&mut self) -> TcpStream {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client.set_nodelay(true).unwrap();
        client.set_read_timeout(Some(TIMEOUT)).unwrap();
        client.set_write_timeout(Some(TIMEOUT)).unwrap();
        let peer = listener.accept().unwrap().0;
        let permit = Permit::acquire(&self.waiters).expect("connection permit available");
        self.admissions.send((peer, permit)).unwrap();
        self.wake.write_all(&[1]).unwrap();
        client
    }

    fn finish(&mut self) -> io::Result<()> {
        // Dispatcher EOF is the real shutdown mechanism for Assigned sources.
        let _ = self.wake.shutdown(Shutdown::Both);
        self.join
            .take()
            .expect("reactor joined once")
            .join()
            .expect("reactor thread did not panic")
    }
}

impl Drop for Reactor {
    fn drop(&mut self) {
        // Also stop and join when an assertion or a socket timeout unwinds.
        let _ = self.wake.shutdown(Shutdown::Both);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn wire(args: &[&[u8]]) -> Vec<u8> {
    let mut bytes = format!("*{}\r\n", args.len()).into_bytes();
    for arg in args {
        bytes.extend_from_slice(format!("${}\r\n", arg.len()).as_bytes());
        bytes.extend_from_slice(arg);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes
}

fn request(client: &mut TcpStream, args: &[&[u8]], expected: &[u8]) {
    client.write_all(&wire(args)).unwrap();
    let mut reply = vec![0; expected.len()];
    client.read_exact(&mut reply).unwrap();
    assert_eq!(reply, expected);
}

fn closed(client: &mut TcpStream) {
    match client.read(&mut [0]) {
        Ok(0) => {}
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ) => {}
        result => panic!("expected this peer to close without a Lua reply: {result:?}"),
    }
}

#[test]
fn first_start_failure_keeps_reactor_kv_live_and_allows_later_lua_retry() {
    for prefix_in_pipeline in [false, true] {
        let mut reactor = Reactor::start(false);
        let mut kv = reactor.connect();
        request(&mut kv, &[b"SET", b"counter", b"0"], b"+OK\r\n");
        request(&mut kv, &[b"SET", b"prefix", b"0"], b"+OK\r\n");
        request(
            &mut kv,
            &[b"CONFIG", b"SET", b"maxclients", b"2"],
            b"+OK\r\n",
        );
        assert!(reactor.waiters.scripts.executor.sender.get().is_none());
        let mut lua = reactor.connect();
        // Exercise both a separately acknowledged prefix and a prefix whose
        // reply is flushed by the same receive turn that requests offload.
        // INCR makes a rollback or replay visible rather than idempotent.
        let mut pipeline = if prefix_in_pipeline {
            wire(&[b"INCR", b"prefix"])
        } else {
            request(&mut lua, &[b"INCR", b"prefix"], b":1\r\n");
            Vec::new()
        };
        assert_eq!(reactor.waiters.clients.active.load(Ordering::Relaxed), 2);
        let script = b"return redis.call('INCR', KEYS[1])";
        pipeline.extend_from_slice(&wire(&[b"EVAL", script, b"1", b"counter"]));
        pipeline.extend_from_slice(&wire(&[b"SET", b"suffix", b"forbidden"]));
        lua.write_all(&pipeline).unwrap();
        if prefix_in_pipeline {
            let mut prefix_reply = [0; 4];
            lua.read_exact(&mut prefix_reply).unwrap();
            assert_eq!(&prefix_reply, b":1\r\n");
        }
        closed(&mut lua);

        // These are requests on the same, previously established KV connection.
        // Successful replies also order the checks after the failed handoff.
        request(&mut kv, &[b"PING"], b"+PONG\r\n");
        request(&mut kv, &[b"GET", b"prefix"], b"$1\r\n1\r\n");
        request(&mut kv, &[b"GET", b"counter"], b"$1\r\n0\r\n");
        request(&mut kv, &[b"GET", b"suffix"], b"$-1\r\n");
        assert!(reactor.waiters.scripts.executor.sender.get().is_none());
        assert!(
            !reactor
                .waiters
                .scripts
                .executor
                .busy
                .load(Ordering::Acquire)
        );
        assert_eq!(reactor.waiters.clients.active.load(Ordering::Relaxed), 1);
        drop(lua);

        let mut retry = reactor.connect();
        request(&mut retry, &[b"EVAL", script, b"1", b"counter"], b":1\r\n");
        request(&mut retry, &[b"GET", b"counter"], b"$1\r\n1\r\n");
        request(&mut kv, &[b"GET", b"prefix"], b"$1\r\n1\r\n");
        request(&mut kv, &[b"GET", b"suffix"], b"$-1\r\n");
        assert!(reactor.waiters.scripts.executor.sender.get().is_some());
        assert!(
            !reactor
                .waiters
                .scripts
                .executor
                .busy
                .load(Ordering::Acquire)
        );
        assert_eq!(reactor.waiters.clients.active.load(Ordering::Relaxed), 2);
        request(&mut retry, &[b"QUIT"], b"+OK\r\n");
        closed(&mut retry);
        request(&mut kv, &[b"PING"], b"+PONG\r\n");
        assert_eq!(reactor.waiters.clients.active.load(Ordering::Relaxed), 1);
        drop(retry);
        let mut reused = reactor.connect();
        request(&mut reused, &[b"EVAL", b"return 13", b"0"], b":13\r\n");
        request(&mut reused, &[b"PING"], b"+PONG\r\n");

        reactor.finish().unwrap();
        assert_eq!(reactor.waiters.clients.active.load(Ordering::Relaxed), 0);
        assert!(
            !reactor
                .waiters
                .scripts
                .executor
                .busy
                .load(Ordering::Acquire)
        );
        let db = reactor.db.clone();
        let shared = Arc::downgrade(&reactor.waiters);
        drop(reactor);
        let deadline = Instant::now() + TIMEOUT;
        while Arc::strong_count(&db) != 1 {
            assert!(Instant::now() < deadline, "idle worker retained backend");
            thread::yield_now();
        }
        assert!(shared.upgrade().is_none());
    }
}

#[test]
fn disconnected_existing_worker_remains_a_fatal_reactor_error() {
    let mut reactor = Reactor::start(true);
    let mut kv = reactor.connect();
    request(&mut kv, &[b"SET", b"ordinary", b"still-live"], b"+OK\r\n");
    let mut lua = reactor.connect();
    lua.write_all(&wire(&[b"EVAL", b"return 13", b"0"]))
        .unwrap();
    closed(&mut lua);
    let error = reactor.finish().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Other);
    closed(&mut kv);
    // A published owner is never erased or silently restarted after failure.
    assert!(reactor.waiters.scripts.executor.sender.get().is_some());
    assert!(
        !reactor
            .waiters
            .scripts
            .executor
            .busy
            .load(Ordering::Acquire)
    );
    assert_eq!(reactor.waiters.clients.active.load(Ordering::Relaxed), 0);
    assert_eq!(Arc::strong_count(&reactor.db), 1);
}
