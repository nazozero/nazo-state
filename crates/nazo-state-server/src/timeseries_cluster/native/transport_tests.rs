//! Deterministic wire oracles for the coordinator transport. These peers speak
//! the old/disabled responses explicitly; separate cross-build tests establish
//! which real server builds produce them. No Lua engine is needed by this test.
use super::{Operation, WireFormat, begin, row};
use crate::{
    resp_codec::{Decoder, Frame, Limits, RespVersion},
    timeseries_cluster::{QUERY, Shard, TIMEOUT, collect},
};
use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

const PERMISSIONS: &[u8] = b"*2\r\n$4\r\nkeys\r\n$2\r\n~*\r\n";
const LEGACY_ROWS: &[u8] = b"*1\r\n*3\r\n$5\r\nshard\r\n*0\r\n*2\r\n:7\r\n$2\r\n42\r\n";

fn listen() -> (TcpListener, Shard) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let shard = Shard {
        id: "scripted-peer".to_owned(),
        address: listener.local_addr().unwrap(),
        password: Vec::new(),
    };
    (listener, shard)
}

fn accept(listener: &TcpListener) -> TcpStream {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                socket.set_nodelay(true).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                return socket;
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "missing shard connection");
                thread::sleep(Duration::from_millis(1));
            }
            Err(error) => panic!("accept: {error}"),
        }
    }
}

fn command(socket: &mut TcpStream) -> Vec<Vec<u8>> {
    let mut decoder = Decoder::default();
    let mut bytes = Vec::new();
    let mut byte = [0];
    loop {
        socket.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        if let Some((frame, consumed)) = decoder
            .decode(&bytes, RespVersion::Resp2, Limits::default())
            .unwrap()
        {
            assert_eq!(consumed, bytes.len());
            let Frame::Array(words) = frame else {
                panic!("request is not an array")
            };
            return words
                .into_iter()
                .map(|word| match word {
                    Frame::Bulk(word) => word.to_vec(),
                    _ => panic!("request contains a non-bulk word"),
                })
                .collect();
        }
    }
}

fn select_seven(socket: &mut TcpStream) {
    assert_eq!(command(socket), [b"SELECT".to_vec(), b"7".to_vec()]);
    socket.write_all(b"+OK\r\n").unwrap();
}

fn transaction(socket: &mut TcpStream, format: Option<WireFormat>) -> Option<u64> {
    assert_eq!(command(socket), [b"MULTI".to_vec()]);
    assert_eq!(
        command(socket),
        [b"ACL".to_vec(), b"GETUSER".to_vec(), b"reader".to_vec()]
    );
    let words = command(socket);
    let remaining = if let Some(format) = format {
        assert_eq!(
            &words[..2],
            &[b"TS._LOCAL".to_vec(), format.version().to_vec()]
        );
        assert_eq!(
            &words[3..],
            &[
                b"TS.MGET".to_vec(),
                b"FILTER".to_vec(),
                b"site=rollup".to_vec()
            ]
        );
        Some(std::str::from_utf8(&words[2]).unwrap().parse().unwrap())
    } else {
        let expected: &[&[u8]] = &[
            b"EVAL_RO", QUERY, b"0", b"1", b"1", b"0", b"site", b"0", b"1", b"rollup", b"TS.GET",
        ];
        assert_eq!(
            words,
            expected
                .iter()
                .map(|word| word.to_vec())
                .collect::<Vec<_>>()
        );
        None
    };
    assert_eq!(command(socket), [b"EXEC".to_vec()]);
    remaining
}

fn exec_reply(payload: &[u8]) -> Vec<u8> {
    [
        b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n".as_slice(),
        PERMISSIONS,
        payload,
    ]
    .concat()
}

fn old_rejection(version: bool) -> Vec<u8> {
    if version {
        exec_reply(b"-NAZOTS_UNSUPPORTED unsupported shard protocol version\r\n")
    } else {
        // The fourth reply is deliberately left unread by the coordinator.
        // Reusing this socket for the fallback would consume EXECABORT.
        b"+OK\r\n+QUEUED\r\n-ERR command not supported in MULTI\r\n-EXECABORT Transaction discarded because of previous errors.\r\n".to_vec()
    }
}

fn native_rows(format: WireFormat) -> Vec<u8> {
    let mut wire = Vec::new();
    begin(&mut wire, 1, format).unwrap();
    row(&mut wire, b"shard", &[], &[(7, 42.)], None, format).unwrap();
    wire
}

fn closed(socket: &mut TcpStream) {
    // All request bytes have been consumed. A rejected attempt must be closed,
    // never DISCARDed and reused, even when an unread EXECABORT follows it.
    let mut byte = [0];
    match socket.read(&mut byte) {
        Ok(0) => {}
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ) => {}
        result => panic!("old shard connection was not closed: {result:?}"),
    }
}

fn query(operation: &Operation) -> crate::timeseries_cluster::Request<'_> {
    let mut query = operation.request(1, false);
    query.database = 7;
    query.labels = false;
    query.filters = vec![(b"site".to_vec(), false, vec![b"rollup".to_vec()])];
    query.command = vec![b"TS.GET".to_vec()];
    query
}

#[test]
fn native_transport_unknown_and_version_fallback_use_fresh_selected_connections() {
    for rejection in [None, Some(false), Some(true)] {
        let (listener, shard) = listen();
        let operation = Operation::new(&[b"TS.MGET", b"FILTER", b"site=rollup"]);
        let query = query(&operation);
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                let mut first = accept(&listener);
                let first_address = first.peer_addr().unwrap();
                select_seven(&mut first);
                let budget = transaction(&mut first, Some(WireFormat::V2)).unwrap();
                assert!((1..=5_000).contains(&budget));
                let Some(version) = rejection else {
                    first
                        .write_all(&exec_reply(&native_rows(WireFormat::V2)))
                        .unwrap();
                    return;
                };
                first.write_all(&old_rejection(version)).unwrap();
                let mut second = accept(&listener);
                assert_ne!(first_address, second.peer_addr().unwrap());
                select_seven(&mut second);
                if version {
                    let next_budget = transaction(&mut second, Some(WireFormat::V1)).unwrap();
                    assert!((1..=budget).contains(&next_budget));
                    second
                        .write_all(&exec_reply(&native_rows(WireFormat::V1)))
                        .unwrap();
                } else {
                    transaction(&mut second, None);
                    second.write_all(&exec_reply(LEGACY_ROWS)).unwrap();
                }
                closed(&mut first);
            });
            let rows = collect(
                &shard,
                &query,
                Instant::now() + Duration::from_secs(5),
                b"reader",
            )
            .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].key, b"shard");
            assert_eq!(rows[0].samples, vec![(7, 42.)]);
            server.join().unwrap();
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        });
    }
}

#[test]
fn native_transport_rejected_v1_uses_one_fresh_legacy_connection() {
    for version in [false, true] {
        let (listener, shard) = listen();
        let operation = Operation::new(&[b"TS.MGET", b"FILTER", b"site=rollup"]);
        let query = query(&operation);
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                let mut first = accept(&listener);
                select_seven(&mut first);
                let budget = transaction(&mut first, Some(WireFormat::V2)).unwrap();
                first.write_all(&old_rejection(true)).unwrap();
                let mut second = accept(&listener);
                assert_ne!(first.peer_addr().unwrap(), second.peer_addr().unwrap());
                select_seven(&mut second);
                let next_budget = transaction(&mut second, Some(WireFormat::V1)).unwrap();
                assert!((1..=budget).contains(&next_budget));
                second.write_all(&old_rejection(version)).unwrap();
                let mut third = accept(&listener);
                assert_ne!(first.peer_addr().unwrap(), third.peer_addr().unwrap());
                assert_ne!(second.peer_addr().unwrap(), third.peer_addr().unwrap());
                select_seven(&mut third);
                transaction(&mut third, None);
                third.write_all(&exec_reply(LEGACY_ROWS)).unwrap();
                closed(&mut first);
                closed(&mut second);
            });
            let rows = collect(
                &shard,
                &query,
                Instant::now() + Duration::from_secs(5),
                b"reader",
            )
            .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].samples, vec![(7, 42.)]);
            server.join().unwrap();
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        });
    }
}

#[test]
fn native_transport_disabled_and_execution_errors_never_retry_legacy() {
    for (message, expected, terminal_when_queued) in [
        (
            b"NAZOTS_DISABLED Time-series capability is unavailable in this build".as_slice(),
            "NAZOTS_DISABLED Time-series capability is unavailable in this build",
            true,
        ),
        (
            b"CLUSTERDOWN The cluster is down",
            "CLUSTERDOWN The cluster is down",
            true,
        ),
        (
            b"NOPERM operation denied",
            "NOPERM Multi-keys command failed. operation denied",
            true,
        ),
        (
            b"ERR invalid shard operation",
            "Multi-keys command failed. ERR invalid shard operation",
            true,
        ),
        (
            b"ERR unknown command 'TS._LOCAL'",
            "Multi-keys command failed. ERR unknown command 'TS._LOCAL'",
            false,
        ),
        (
            b"ERR command not supported in MULTI",
            "Multi-keys command failed. ERR command not supported in MULTI",
            false,
        ),
    ] {
        for format in [WireFormat::V2, WireFormat::V1] {
            for queued in [false, true] {
                // An unknown queued command is a negotiation response. The
                // same text inside EXEC is an execution error, never a retry.
                if queued && !terminal_when_queued {
                    continue;
                }
                let (listener, shard) = listen();
                let operation = Operation::new(&[b"TS.MGET", b"FILTER", b"site=rollup"]);
                let query = query(&operation);
                thread::scope(|scope| {
                    let server = scope.spawn(|| {
                        let mut socket = accept(&listener);
                        select_seven(&mut socket);
                        transaction(&mut socket, Some(WireFormat::V2));
                        if format == WireFormat::V1 {
                            socket.write_all(&old_rejection(true)).unwrap();
                            let previous_address = socket.peer_addr().unwrap();
                            closed(&mut socket);
                            socket = accept(&listener);
                            assert_ne!(previous_address, socket.peer_addr().unwrap());
                            select_seven(&mut socket);
                            transaction(&mut socket, Some(WireFormat::V1));
                        }
                        let error = [b"-".as_slice(), message, b"\r\n"].concat();
                        let reply = if queued {
                            [
                                b"+OK\r\n+QUEUED\r\n".as_slice(),
                                &error,
                                b"-EXECABORT rejected\r\n",
                            ]
                            .concat()
                        } else {
                            exec_reply(&error)
                        };
                        socket.write_all(&reply).unwrap();
                    });
                    let result = collect(
                        &shard,
                        &query,
                        Instant::now() + Duration::from_secs(2),
                        b"reader",
                    );
                    let Err(error) = result else {
                        panic!("execution error became success")
                    };
                    assert_eq!(error.to_string(), expected);
                    server.join().unwrap();
                    assert_eq!(
                        listener.accept().unwrap_err().kind(),
                        io::ErrorKind::WouldBlock
                    );
                });
            }
        }
    }
}

#[test]
fn native_transport_wrong_reply_version_is_terminal() {
    let (listener, shard) = listen();
    let operation = Operation::new(&[b"TS.MGET", b"FILTER", b"site=rollup"]);
    let query = query(&operation);
    thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut socket = accept(&listener);
            select_seven(&mut socket);
            transaction(&mut socket, Some(WireFormat::V2));
            socket
                .write_all(&exec_reply(&native_rows(WireFormat::V1)))
                .unwrap();
        });
        let result = collect(
            &shard,
            &query,
            Instant::now() + Duration::from_secs(2),
            b"reader",
        );
        let Err(error) = result else {
            panic!("mismatched version became success")
        };
        assert_eq!(error.to_string(), "ERR Invalid native shard version");
        server.join().unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    });
}

#[test]
fn native_transport_select_error_cannot_fall_back_to_database_zero() {
    let (listener, shard) = listen();
    let operation = Operation::new(&[b"TS.MGET", b"FILTER", b"site=rollup"]);
    let query = query(&operation);
    thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut socket = accept(&listener);
            assert_eq!(command(&mut socket), [b"SELECT".to_vec(), b"7".to_vec()]);
            socket
                .write_all(b"-ERR DB index is out of range\r\n")
                .unwrap();
            let mut byte = [0];
            assert_eq!(
                socket.read(&mut byte).unwrap(),
                0,
                "query followed failed SELECT"
            );
        });
        let result = collect(
            &shard,
            &query,
            Instant::now() + Duration::from_secs(2),
            b"reader",
        );
        let Err(error) = result else {
            panic!("failed SELECT became success")
        };
        assert_eq!(
            error.to_string(),
            "Multi-keys command failed. ERR DB index is out of range"
        );
        server.join().unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    });
}

#[test]
fn native_transport_fallback_spends_the_original_absolute_deadline() {
    for version in [false, true] {
        let (listener, shard) = listen();
        let operation = Operation::new(&[b"TS.MGET", b"FILTER", b"site=rollup"]);
        let query = query(&operation);
        let deadline = Instant::now() + Duration::from_secs(1);
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                let mut first = accept(&listener);
                select_seven(&mut first);
                let budget = transaction(&mut first, Some(WireFormat::V2)).unwrap();
                assert!((1..=1_000).contains(&budget));
                thread::sleep(Duration::from_millis(200));
                first.write_all(&old_rejection(version)).unwrap();
                let mut second = accept(&listener);
                select_seven(&mut second);
                let mut final_socket = if version {
                    let next_budget = transaction(&mut second, Some(WireFormat::V1)).unwrap();
                    assert!(next_budget < budget);
                    second.write_all(&old_rejection(true)).unwrap();
                    let mut third = accept(&listener);
                    select_seven(&mut third);
                    transaction(&mut third, None);
                    third
                } else {
                    transaction(&mut second, None);
                    second
                };
                // The response arrives after the original deadline, but before
                // a new one-second budget started at fallback would expire.
                let release = deadline + Duration::from_millis(100);
                thread::sleep(release.saturating_duration_since(Instant::now()));
                let _ = final_socket.write_all(&exec_reply(LEGACY_ROWS));
            });
            let result = collect(&shard, &query, deadline, b"reader");
            let Err(error) = result else {
                panic!("expired query succeeded")
            };
            assert_eq!(error.to_string(), TIMEOUT);
            server.join().unwrap();
        });
    }
}
