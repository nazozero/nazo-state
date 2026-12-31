use super::{Sentinel, State, directory::Directory};
use crate::{
    resp::{self, Args},
    resp_codec::{self, Frame, Limits, RespVersion},
    sentinel::{CONFIG, Options},
};
use std::{
    fs::File,
    io::{self, Read},
    net::{TcpListener, TcpStream},
    process::Command,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

// Sentinel mode is process-wide. Derive the exact child name from the caller.
pub(super) fn isolated(module: &str, name: &str, run: impl FnOnce()) {
    let (_, path) = module.split_once("::").unwrap();
    let name = format!("{path}::{name}");
    const KEY: &str = "NAZO_SENTINEL_ORACLE";
    if std::env::var(KEY).as_deref() == Ok(name.as_str()) {
        run();
        return;
    }
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture"])
        .env(KEY, &name)
        .env("RUST_TEST_THREADS", "1")
        .status()
        .unwrap();
    assert!(
        status.success(),
        "isolated Sentinel oracle {name}: {status}"
    );
}

// Keep the directory after the Sentinel in each fixture so its lock is
// released before the directory is removed, including on Windows.
pub(super) fn setup(state: State) -> (Sentinel, Directory) {
    let directory = Directory::new();
    let file = directory.0.join("state.json");
    assert!(
        CONFIG
            .set(Options {
                file: file.clone(),
                deny_scripts: true,
            })
            .is_ok()
    );
    let sentinel = Sentinel {
        state: Mutex::new(state),
        address: "127.0.0.1:26379".parse().unwrap(),
        channels: Default::default(),
        scripts: Default::default(),
        unsynced: AtomicBool::new(false),
        _file_lock: File::create(file.with_extension("lock")).unwrap(),
    };
    sentinel.save(&sentinel.state.lock().unwrap()).unwrap();
    (sentinel, directory)
}

pub(super) fn call(this: &Sentinel, words: &[&str], expected: &[u8]) {
    let mut bytes = Vec::new();
    let spans = words
        .iter()
        .map(|word| {
            let begin = bytes.len();
            bytes.extend_from_slice(word.as_bytes());
            (begin, bytes.len())
        })
        .collect::<Vec<_>>();
    let mut reply = Vec::new();
    assert!(this.command(
        Args::from_spans(&bytes, &spans),
        RespVersion::Resp2,
        &mut reply
    ));
    assert_eq!(reply, expected, "real management command {words:?}");
}

pub(super) fn basic_reply(words: &[Vec<u8>], user: &str, reply: &mut Vec<u8>) -> bool {
    if words.len() == 1 && words[0] == command_name("PING", user).as_bytes() {
        reply.extend_from_slice(b"+PONG\r\n");
    } else if words.len() == 3 && words[0] == command_name("PUBLISH", user).as_bytes() {
        resp::int(reply, 0);
    } else if words.len() == 2 && words[0] == b"SUBSCRIBE" && words[1] == b"__sentinel__:hello" {
        reply.extend_from_slice(b"*3\r\n");
        resp::bulk(reply, Some(b"subscribe"));
        resp::bulk(reply, Some(b"__sentinel__:hello"));
        resp::int(reply, 1);
    } else {
        return false;
    }
    true
}

pub(super) fn accept_connections(
    listener: TcpListener,
    stop: &AtomicBool,
    mut spawn: impl FnMut(TcpStream) -> thread::JoinHandle<()>,
) {
    listener.set_nonblocking(true).unwrap();
    let mut connections = Vec::new();
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((socket, _)) => {
                // Only accept polls for shutdown. Accepted sockets may inherit
                // nonblocking mode, which would bypass the mock's I/O timeouts.
                socket.set_nonblocking(false).unwrap();
                let timeout = Some(Duration::from_millis(50));
                socket.set_read_timeout(timeout).unwrap();
                socket.set_write_timeout(timeout).unwrap();
                socket.set_nodelay(true).unwrap();
                connections.push(spawn(socket));
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(1));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => panic!("loopback accept: {e}"),
        }
    }
    for connection in connections {
        connection.join().unwrap();
    }
}

pub(super) fn request(
    socket: &mut TcpStream,
    input: &mut Vec<u8>,
    decoder: &mut resp_codec::Decoder,
    stop: &AtomicBool,
) -> io::Result<Option<Vec<Vec<u8>>>> {
    while !stop.load(Ordering::Acquire) {
        if let Some((frame, consumed)) = decoder
            .decode(
                input,
                RespVersion::Resp2,
                Limits {
                    max_frame: 64 * 1024,
                    max_bulk: 64 * 1024,
                    max_items: 64,
                },
            )
            .map_err(io::Error::other)?
        {
            let Frame::Array(words) = frame else {
                return Err(io::Error::other("expected command array"));
            };
            let words = words
                .into_iter()
                .map(|word| match word {
                    Frame::Bulk(value) => Ok(value.to_vec()),
                    _ => Err(io::Error::other("expected command bulk argument")),
                })
                .collect::<io::Result<Vec<_>>>()?;
            input.drain(..consumed);
            return Ok(Some(words));
        }
        let mut bytes = [0; 4096];
        match socket.read(&mut bytes) {
            Ok(0) => return Ok(None),
            Ok(n) => input.extend_from_slice(&bytes[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

pub(super) fn command_name(base: &str, user: &str) -> String {
    if user == "anonymous" {
        base.into()
    } else {
        format!("{base}_{}", user.to_ascii_uppercase())
    }
}

pub(super) fn wait_until(mut predicate: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        if Instant::now() >= until {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
    true
}
