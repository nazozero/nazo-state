use crate::resp_codec::{self, Frame, Limits, RespVersion};
use std::{
    io::{self, Read},
    net::{TcpListener, TcpStream},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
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
