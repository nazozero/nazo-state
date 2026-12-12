//! Thin standalone fixture for the unchanged public TCP cache contract.
//! Only the executable locator and construction-time cleanup differ from the
//! original fixture. Command framing and HELLO/message helpers are unchanged.

#[path = "protocol/script_cache_contract.rs"]
mod script_cache_contract;
#[path = "support/directory.rs"]
mod directory;

use directory::Directory;
use nazo_state_server::resp_codec::{Decoder, Frame, Limits, RespVersion, decode};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Server {
    child: Child,
    address: SocketAddr,
}

impl Server {
    fn start_mode(directory: Option<&Path>, mode: Option<&str>) -> Self {
        let binary = PathBuf::from(
            std::env::var_os("NAZO_SERVER_UNDER_TEST")
                .expect("bind the arm's actual retained release server"),
        );
        assert!(binary.is_absolute() && binary.is_file(), "absolute server ELF required");
        let mut command = Command::new(&binary);
        command.args(["127.0.0.1:0", "8"]).stdout(Stdio::piped());
        if let Some(path) = directory {
            command.arg(path);
            if let Some(mode) = mode {
                command.arg(mode);
            }
        }
        // Arm Drop immediately after spawn, before reading or parsing stdout.
        // The caller's owned group also contains this child; no nested session.
        let mut server = Self {
            child: command.spawn().expect("spawn the frozen release server"),
            address: SocketAddr::from(([127, 0, 0, 1], 0)),
        };
        let mut line = String::new();
        BufReader::new(server.child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        server.address = line.trim().parse().expect("server startup address");
        assert!(server.address.ip().is_loopback() && server.address.port() != 0);
        server
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect_timeout(&self.address, Duration::from_secs(3)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn frame(args: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    write!(out, "*{}\r\n", args.len()).unwrap();
    for &arg in args {
        write!(out, "${}\r\n", arg.len()).unwrap();
        out.extend_from_slice(arg);
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn message(socket: &mut TcpStream, version: RespVersion) -> Vec<u8> {
    let mut decoder = Decoder::default();
    let mut bytes = Vec::new();
    let mut byte = [0; 1];
    loop {
        socket.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        if decoder
            .decode(&bytes, version, Limits::default())
            .unwrap()
            .is_some()
        {
            return bytes;
        }
    }
}

fn hello(socket: &mut TcpStream, version: RespVersion) {
    let (number, text) = match version {
        RespVersion::Resp2 => (2, b"2"),
        RespVersion::Resp3 => (3, b"3"),
    };
    socket
        .write_all(&frame(&[b"HELLO", text, b"SETNAME", b"wire-test"]))
        .unwrap();
    let bytes = message(socket, version);
    let value = decode(&bytes, version, Limits::default())
        .unwrap()
        .unwrap()
        .0;
    match value {
        Frame::Map(pairs) if version == RespVersion::Resp3 => {
            assert!(pairs.contains(&(Frame::Bulk(b"proto"), Frame::Integer(number))))
        }
        Frame::Array(values) if version == RespVersion::Resp2 => assert!(
            values
                .as_chunks::<2>()
                .0
                .contains(&[Frame::Bulk(b"proto"), Frame::Integer(number)])
        ),
        _ => panic!("unexpected HELLO reply {value:?}"),
    }
}
