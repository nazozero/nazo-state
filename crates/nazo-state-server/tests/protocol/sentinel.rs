use super::{Directory, Frame, Limits, RespVersion, Server, decode, expect, frame, message};
use std::ffi::OsStr;
use std::io::Write;
use std::net::TcpStream;

fn hello_mode(socket: &mut TcpStream, version: RespVersion, sentinel: bool) {
    let protocol: &[u8] = match version {
        RespVersion::Resp2 => b"2",
        RespVersion::Resp3 => b"3",
    };
    socket.write_all(&frame(&[b"HELLO", protocol])).unwrap();
    let reply = message(socket, version);
    let response = decode(&reply, version, Limits::default())
        .unwrap()
        .unwrap()
        .0;
    let mode: &[u8] = if sentinel { b"sentinel" } else { b"standalone" };
    match response {
        Frame::Array(fields) if version == RespVersion::Resp2 => {
            assert_eq!(fields.len(), if sentinel { 12 } else { 14 });
            assert!(
                fields
                    .as_chunks::<2>()
                    .0
                    .contains(&[Frame::Bulk(b"mode"), Frame::Bulk(mode)])
            );
        }
        Frame::Map(fields) if version == RespVersion::Resp3 => {
            assert_eq!(fields.len(), if sentinel { 6 } else { 7 });
            assert!(fields.contains(&(Frame::Bulk(b"mode"), Frame::Bulk(mode))));
        }
        other => panic!("unexpected HELLO response: {other:?}"),
    }
    socket.write_all(&frame(&[b"INFO", b"SERVER"])).unwrap();
    let reply = message(socket, version);
    let response = decode(&reply, version, Limits::default())
        .unwrap()
        .unwrap()
        .0;
    let text = match response {
        Frame::Bulk(text) | Frame::Verbatim { data: text, .. } => text,
        other => panic!("unexpected INFO response: {other:?}"),
    };
    let line = [b"redis_mode:".as_slice(), mode, b"\r\n"].concat();
    assert!(text.windows(line.len()).any(|window| window == line));
}

#[test]
fn sentinel_capability_leaves_data_mode_and_metadata_unchanged() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello_mode(&mut socket, version, false);
        expect(
            &mut socket,
            &[&[b"SET", b"mode", b"data"], &[b"GET", b"mode"]],
            b"+OK\r\n$4\r\ndata\r\n",
        );
        socket
            .write_all(&frame(&[b"COMMAND", b"INFO", b"SENTINEL"]))
            .unwrap();
        let reply = message(&mut socket, version);
        let response = decode(&reply, version, Limits::default())
            .unwrap()
            .unwrap()
            .0;
        let Frame::Array(rows) = response else {
            panic!("COMMAND INFO must be an array: {response:?}");
        };
        assert_eq!(rows.len(), 1);
        assert!(matches!(
            rows[0],
            Frame::Null | Frame::NullBulk | Frame::NullArray
        ));
    }
}

pub(super) fn configured_server(options: &[&OsStr]) -> Server {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    let mut child = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"))
        .args(["127.0.0.1:0", "8"])
        .args(options)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    if line.is_empty() {
        let output = child.wait_with_output().unwrap();
        panic!(
            "configured server failed to start: {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Server {
        child,
        address: line.trim().parse().expect("server startup address"),
    }
}

#[test]
fn sentinel_capability_does_not_reinterpret_ordinary_option_values() {
    for password in [
        "--sentinel-secret",
        "--sentinel-config-file",
        "--sentinel-deny-scripts-reconfig",
    ] {
        let server = configured_server(&[OsStr::new("--requirepass"), OsStr::new(password)]);
        let mut socket = server.connect();
        expect(
            &mut socket,
            &[&[b"AUTH", password.as_bytes()], &[b"PING"]],
            b"+OK\r\n+PONG\r\n",
        );
    }
}

#[cfg(feature = "sentinel")]
#[test]
fn sentinel_capability_preserves_mode_catalog_and_persisted_identity() {
    let directory = Directory::new();
    let path = directory.0.join("sentinel.json");
    let mut identity = None;
    for _restart in 0..2 {
        let server = configured_server(&[
            OsStr::new("--sentinel"),
            OsStr::new("--sentinel-config-file"),
            path.as_os_str(),
        ]);
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut socket = server.connect();
            hello_mode(&mut socket, version, true);
            expect(
                &mut socket,
                &[&[b"ROLE"]],
                b"*2\r\n$8\r\nsentinel\r\n*0\r\n",
            );
            expect(
                &mut socket,
                &[&[b"PUBLISH", b"ordinary", b"message"]],
                b"-ERR Only HELLO messages are accepted by Sentinel instances.\r\n",
            );
            socket
                .write_all(&frame(&[b"COMMAND", b"INFO", b"SENTINEL"]))
                .unwrap();
            let reply = message(&mut socket, version);
            let response = decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0;
            let Frame::Array(rows) = response else {
                panic!("COMMAND INFO must be an array: {response:?}");
            };
            assert_eq!(rows.len(), 1);
            let Frame::Array(fields) = &rows[0] else {
                panic!("missing Sentinel command metadata: {rows:?}");
            };
            assert_eq!(fields.first(), Some(&Frame::Bulk(b"sentinel")));
            socket.write_all(&frame(&[b"SENTINEL", b"MYID"])).unwrap();
            let reply = message(&mut socket, version);
            let response = decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0;
            let Frame::Bulk(id) = response else {
                panic!("missing Sentinel identity: {response:?}");
            };
            assert_eq!(id.len(), 40);
            assert!(id.iter().all(u8::is_ascii_hexdigit));
            if let Some(previous) = &identity {
                assert_eq!(id, previous);
            } else {
                identity = Some(id.to_vec());
            }
        }
    }
    assert!(path.is_file());
}

#[cfg(not(feature = "sentinel"))]
#[test]
fn sentinel_capability_absence_rejects_flags_before_listen_or_store_creation() {
    use std::net::TcpListener;
    use std::process::Command;

    let directory = Directory::new();
    let state = directory.0.join("sentinel.json");
    let marker = b"existing Sentinel state must remain untouched\n";
    std::fs::write(&state, marker).unwrap();
    let store = directory.0.join("must-not-create-store");
    // A capability error must win before even attempting this occupied bind.
    // This also bounds the expected red result on the ungated parent version.
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = occupied.local_addr().unwrap().to_string();
    for options in [
        vec!["--sentinel"],
        vec!["--sentinel-config-file", state.to_str().unwrap()],
        vec!["--sentinel-deny-scripts-reconfig", "yes"],
        vec![
            "--sentinel",
            "--sentinel-config-file",
            state.to_str().unwrap(),
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"))
            .args([address.as_str(), "8"])
            .arg(&store)
            .arg("sync")
            .args(options)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("Sentinel support is not compiled in"),
            "{error}"
        );
        assert_eq!(std::fs::read(&state).unwrap(), marker);
        assert!(!store.exists());
    }
}
