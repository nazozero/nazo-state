mod catalog_family;
mod diagnostics;
#[cfg(feature = "disk")]
mod disk;
mod json_capability;

#[cfg(not(feature = "lua"))]
mod no_scripting;
mod probabilistic_capability;
mod replication_capability;
#[cfg(feature = "lua")]
mod scripting;
#[cfg(feature = "lua")]
mod scripting_scope;
#[cfg(feature = "search")]
mod search;
mod search_capability;
mod sentinel;
mod timeseries_capability;
mod vector;
mod vector_capability;
use super::{Directory, Server, expect, frame};
use nazo_state_server::resp_codec::{Decoder, Frame, Limits, RespVersion, decode};
use std::io::{Read, Write};
use std::net::TcpStream;

fn request(socket: &mut TcpStream, version: RespVersion, args: &[&[u8]]) -> Vec<u8> {
    socket.write_all(&frame(args)).unwrap();
    message(socket, version)
}

#[cfg(feature = "lua")]
fn resp2_requests(server: &Server) -> impl FnMut(&[&[u8]]) -> Vec<u8> {
    let mut peer = server.connect();
    move |args| request(&mut peer, RespVersion::Resp2, args)
}

fn contains_pair(value: &Frame<'_>, name: &[u8], expected: &[u8]) -> bool {
    match value {
        Frame::Map(rows) => rows
            .iter()
            .any(|(key, value)| key == &Frame::Bulk(name) && value == &Frame::Bulk(expected)),
        Frame::Array(rows) => {
            let (pairs, remainder) = rows.as_chunks::<2>();
            assert!(remainder.is_empty(), "protocol map has an unmatched key");
            pairs
                .iter()
                .any(|pair| pair == &[Frame::Bulk(name), Frame::Bulk(expected)])
        }
        other => panic!("expected protocol map: {other:?}"),
    }
}

fn assert_modules(socket: &mut TcpStream, version: RespVersion, expected: &[(&[u8], bool)]) {
    let reply = request(socket, version, &[b"MODULE", b"LIST"]);
    let Frame::Array(modules) = decode(&reply, version, Limits::default())
        .unwrap()
        .unwrap()
        .0
    else {
        panic!("MODULE LIST is not an array");
    };
    for &(name, enabled) in expected {
        assert_eq!(
            modules.iter().any(|row| contains_pair(row, b"name", name)),
            enabled,
            "MODULE LIST: {name:?}"
        );
    }
}

fn documented_commands(module: &str) -> std::collections::BTreeSet<Vec<u8>> {
    let documents: serde_json::Value =
        serde_json::from_str(include_str!("../../src/commands/documentation.json")).unwrap();
    documents
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, row)| row["module"] == module)
        .map(|(name, _)| name.as_bytes().to_vec())
        .collect()
}

fn assert_inventory(
    socket: &mut TcpStream,
    version: RespVersion,
    module: &[u8],
    expected: &std::collections::BTreeSet<Vec<u8>>,
    enabled: impl Fn(&[u8]) -> bool,
) {
    use std::collections::BTreeSet;
    let reply = request(
        socket,
        version,
        &[b"COMMAND", b"LIST", b"FILTERBY", b"MODULE", module],
    );
    let Frame::Array(names) = decode(&reply, version, Limits::default())
        .unwrap()
        .unwrap()
        .0
    else {
        panic!("COMMAND LIST is not an array");
    };
    let actual: BTreeSet<Vec<u8>> = names
        .into_iter()
        .map(|name| {
            let Frame::Bulk(name) = name else {
                panic!("invalid command name")
            };
            if module == b"vectorset" {
                name.to_vec()
            } else {
                name.to_ascii_lowercase()
            }
        })
        .collect();
    let exposed = expected
        .iter()
        .filter(|name| enabled(name))
        .cloned()
        .collect();
    assert_eq!(actual, exposed);
    for name in expected {
        assert_command_metadata(socket, version, name, enabled(name));
    }
}

fn assert_command_metadata(
    socket: &mut TcpStream,
    version: RespVersion,
    name: &[u8],
    enabled: bool,
) {
    let reply = request(socket, version, &[b"COMMAND", b"INFO", name]);
    let Frame::Array(rows) = decode(&reply, version, Limits::default())
        .unwrap()
        .unwrap()
        .0
    else {
        panic!("COMMAND INFO is not an array");
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(matches!(&rows[0], Frame::Array(_)), enabled);
    if !enabled {
        assert!(matches!(
            rows[0],
            Frame::Null | Frame::NullBulk | Frame::NullArray
        ));
    }
    let reply = request(socket, version, &[b"COMMAND", b"DOCS", name]);
    let count = match decode(&reply, version, Limits::default())
        .unwrap()
        .unwrap()
        .0
    {
        Frame::Map(rows) => rows.len(),
        Frame::Array(rows) => rows.len() / 2,
        other => panic!("invalid command docs: {other:?}"),
    };
    assert_eq!(count, usize::from(enabled));
}

/// Read precisely one message without swallowing any following push or reply.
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

#[cfg(feature = "timeseries")]
#[test]
fn timeseries_read_rejects_short_requests_without_losing_the_connection() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        expect(&mut socket, &[
            &[b"TS.READ"], &[b"TS.READ", b"missing"], &[b"PING"],
            &[b"TS.READ", b"missing", b"-"], &[b"PING"],
        ], b"-ERR wrong number of arguments for 'ts.read' command\r\n-ERR wrong number of arguments for 'ts.read' command\r\n+PONG\r\n*0\r\n+PONG\r\n");
    }
}

#[test]
fn negotiation_fragmented_metadata_pipeline_and_framing_errors() {
    let server = Server::start(None);
    let mut socket = server.connect();
    hello(&mut socket, RespVersion::Resp3);
    expect(
        &mut socket,
        &[&[b"CLIENT", b"GETNAME"], &[b"GET", b"absent"]],
        b"$9\r\nwire-test\r\n_\r\n",
    );
    socket
        .write_all(&frame(&[b"HELLO", b"17", b"SETNAME", b"bad"]))
        .unwrap();
    assert!(message(&mut socket, RespVersion::Resp3).starts_with(b"-NOPROTO "));
    // Validate both retained version and name after a failed renegotiation.
    expect(
        &mut socket,
        &[&[b"CLIENT", b"GETNAME"], &[b"MGET", b"absent"]],
        b"$9\r\nwire-test\r\n*1\r\n_\r\n",
    );
    let annotated = b"|1\r\n+note\r\n~1\r\n#t\r\n*?\r\n$3\r\nSET\r\n$1\r\nk\r\n|0\r\n$?\r\n;2\r\n\xff\0\r\n;1\r\nX\r\n;0\r\n.\r\n";
    for byte in annotated {
        socket.write_all(&[*byte]).unwrap();
    }
    socket.write_all(&frame(&[b"GET", b"k"])).unwrap();
    let mut replies = [0; 14];
    socket.read_exact(&mut replies).unwrap();
    assert_eq!(&replies, b"+OK\r\n$3\r\n\xff\0X\r\n");
    hello(&mut socket, RespVersion::Resp2);
    expect(&mut socket, &[&[b"GET", b"absent"]], b"$-1\r\n");
    hello(&mut socket, RespVersion::Resp3);
    // A protocol error terminates this connection only, after earlier replies.
    let mut packet = frame(&[b"PING"]);
    packet.extend_from_slice(b"|?\r\n");
    packet.extend_from_slice(&frame(&[b"SET", b"never", b"y"]));
    socket.write_all(&packet).unwrap();
    assert_eq!(message(&mut socket, RespVersion::Resp3), b"+PONG\r\n");
    assert!(message(&mut socket, RespVersion::Resp3).starts_with(b"-ERR Protocol error"));
    let mut rest = Vec::new();
    socket.read_to_end(&mut rest).unwrap();
    assert!(rest.is_empty());
    expect(&mut server.connect(), &[&[b"GET", b"never"]], b"$-1\r\n");
}

#[test]
fn idle_subscribers_receive_binary_cross_database_pushes_in_both_protocols() {
    let server = Server::start(None);
    let mut publisher = server.connect();
    for (version, header) in [(RespVersion::Resp2, b'*'), (RespVersion::Resp3, b'>')] {
        let mut sub = server.connect();
        hello(&mut sub, version);
        expect(&mut sub, &[&[b"SELECT", b"13"]], b"+OK\r\n");
        sub.write_all(&frame(&[b"SUBSCRIBE", b"a\0b"])).unwrap();
        let mut ack = b"*3\r\n$9\r\nsubscribe\r\n$3\r\na\0b\r\n:1\r\n".to_vec();
        ack[0] = header;
        assert_eq!(message(&mut sub, version), ack);
        expect(
            &mut publisher,
            &[&[b"PUBLISH", b"a\0b", b"\0\xff"]],
            b":1\r\n",
        );
        let mut push = b"*3\r\n$7\r\nmessage\r\n$3\r\na\0b\r\n$2\r\n\0\xff\r\n".to_vec();
        push[0] = header;
        assert_eq!(message(&mut sub, version), push);
        sub.write_all(&frame(&[b"GET", b"missing"])).unwrap();
        let reply = message(&mut sub, version);
        if version == RespVersion::Resp3 {
            assert_eq!(reply, b"_\r\n");
        } else {
            assert!(reply.starts_with(b"-ERR"));
        }
        sub.write_all(&frame(&[b"UNSUBSCRIBE"])).unwrap();
        let mut ack = b"*3\r\n$11\r\nunsubscribe\r\n$3\r\na\0b\r\n:0\r\n".to_vec();
        ack[0] = header;
        assert_eq!(message(&mut sub, version), ack);
        expect(
            &mut publisher,
            &[&[b"PUBLISH", b"a\0b", b"ignored"]],
            b":0\r\n",
        );
    }
}

#[test]
fn accepted_self_publish_precedes_unsubscribe_ack_in_same_pipeline() {
    let server = Server::start(None);
    let mut socket = server.connect();
    hello(&mut socket, RespVersion::Resp3);
    expect(&mut socket, &[
        &[b"SUBSCRIBE",b"a"], &[b"PUBLISH",b"a",b"event"], &[b"UNSUBSCRIBE",b"a"], &[b"PING"],
    ], b">3\r\n$9\r\nsubscribe\r\n$1\r\na\r\n:1\r\n:1\r\n>3\r\n$7\r\nmessage\r\n$1\r\na\r\n$5\r\nevent\r\n>3\r\n$11\r\nunsubscribe\r\n$1\r\na\r\n:0\r\n+PONG\r\n");
}

#[test]
fn unsubscribing_from_all_channels_yields_and_preserves_pipeline_order() {
    let server = Server::start(None);
    let mut socket = server.connect();
    hello(&mut socket, RespVersion::Resp3);
    let names: Vec<_> = (0u8..100).map(|id| vec![id; 2048]).collect();
    let mut packet = Vec::new();
    let mut subscribed = Vec::new();
    let mut unsubscribed_len = 0;
    for (i, name) in names.iter().enumerate() {
        packet.extend(frame(&[b"SUBSCRIBE", name]));
        let ack = ">3\r\n$9\r\nsubscribe\r\n$2048\r\n";
        subscribed.extend_from_slice(ack.as_bytes());
        subscribed.extend(name);
        write!(subscribed, "\r\n:{}\r\n", i + 1).unwrap();
        unsubscribed_len += b">3\r\n$11\r\nunsubscribe\r\n$2048\r\n".len()
            + name.len()
            + format!("\r\n:{i}\r\n").len();
    }
    socket.write_all(&packet).unwrap();
    let mut received = vec![0; subscribed.len()];
    socket.read_exact(&mut received).unwrap();
    assert_eq!(received, subscribed);
    socket
        .write_all(&[frame(&[b"UNSUBSCRIBE"]), frame(&[b"PING"])].concat())
        .unwrap();
    let mut output = vec![0; unsubscribed_len + 7];
    socket.read_exact(&mut output).unwrap();
    let mut remaining = output.as_slice();
    let mut names_seen = std::collections::HashSet::new();
    for count in (0..names.len()).rev() {
        let Some((Frame::Push(parts), size)) =
            decode(remaining, RespVersion::Resp3, Limits::default()).unwrap()
        else {
            panic!("missing unsubscribe push")
        };
        assert_eq!(parts[0], Frame::Bulk(b"unsubscribe"));
        assert_eq!(parts[2], Frame::Integer(count as i64));
        let Frame::Bulk(name) = parts[1] else {
            panic!("missing channel")
        };
        assert_eq!(name, names[name[0] as usize]);
        assert!(names_seen.insert(name[0]));
        remaining = &remaining[size..];
    }
    assert_eq!(remaining, b"+PONG\r\n");
}

#[test]
fn invalid_select_preserves_database_for_later_commands_in_same_pipeline() {
    let server = Server::with_databases(None, None, Some("unlimited"));
    let mut socket = server.connect();
    expect(
        &mut socket,
        &[&[b"SELECT", b"18446744073709551615"], &[b"SET", b"k", b"v"]],
        b"+OK\r\n+OK\r\n",
    );
    for &invalid in &[
        b"00".as_slice(),
        b"01",
        b"+1",
        b"-1",
        b"18446744073709551616",
        b"",
    ] {
        expect(
            &mut socket,
            &[&[b"SELECT", invalid], &[b"GET", b"k"]],
            b"-ERR invalid DB index\r\n$1\r\nv\r\n",
        );
    }
    expect(
        &mut socket,
        &[&[b"SELECT", b"0"], &[b"GET", b"k"]],
        b"+OK\r\n$-1\r\n",
    );
}

#[test]
fn xadd_preserves_binary_fields_and_order_across_inline_capacity() {
    let server = Server::start(None);
    let mut peer = server.connect();
    expect(
        &mut peer,
        &[
            &[b"XADD", b"s", b"1-0", b"f", b"v"],
            &[b"XADD", b"s", b"2-0", b"a", b"\x00", b"a", b"", b"b", b"\xff"],
            &[b"XRANGE", b"s", b"2-0", b"2-0"],
        ],
        b"$3\r\n1-0\r\n$3\r\n2-0\r\n*1\r\n*2\r\n$3\r\n2-0\r\n*6\r\n$1\r\na\r\n$1\r\n\x00\r\n$1\r\na\r\n$0\r\n\r\n$1\r\nb\r\n$1\r\n\xff\r\n",
    );
}

#[test]
fn xread_negotiates_map_or_array_and_returns_null_when_caught_up() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        expect(
            &mut peer,
            &[&[b"DEL", b"s"]],
            if version == RespVersion::Resp2 {
                b":0\r\n"
            } else {
                b":1\r\n"
            },
        );
        expect(
            &mut peer,
            &[
                &[b"XADD", b"s", b"5-1", b"f", b"\xff"],
                &[b"XADD", b"s", b"6-0", b"f", b"x"],
            ],
            b"$3\r\n5-1\r\n$3\r\n6-0\r\n",
        );
        let mut result = if version == RespVersion::Resp3 {
            b"%1\r\n".to_vec()
        } else {
            b"*1\r\n*2\r\n".to_vec()
        };
        result.extend_from_slice(
            b"$1\r\ns\r\n*1\r\n*2\r\n$3\r\n5-1\r\n*2\r\n$1\r\nf\r\n$1\r\n\xff\r\n",
        );
        expect(
            &mut peer,
            &[&[
                b"XREAD", b"COUNT", b"1", b"STREAMS", b"none", b"s", b"0", b"5",
            ]],
            &result,
        );
        expect(
            &mut peer,
            &[&[b"XREAD", b"STREAMS", b"s", b"$"]],
            if version == RespVersion::Resp3 {
                b"_\r\n"
            } else {
                b"*-1\r\n"
            },
        );
        expect(
            &mut peer,
            &[
                &[b"XREAD", b"BLOCK", b"10", b"STREAMS", b"s", b"$"],
                &[b"PING"],
            ],
            if version == RespVersion::Resp3 {
                b"_\r\n+PONG\r\n"
            } else {
                b"*-1\r\n+PONG\r\n"
            },
        );
    }
}

#[test]
fn xread_plus_returns_last_survivor_after_sync_reopen() {
    let directory = Directory::new();
    for reopen in [false, true] {
        let server = Server::start_mode(Some(&directory.0), Some("sync"));
        if !reopen {
            expect(
                &mut server.connect(),
                &[
                    &[b"XADD", b"s", b"1-0", b"f", b"oldest"],
                    &[b"XADD", b"s", b"2-0", b"f", b"kept"],
                    &[b"XADD", b"s", b"3-0", b"f", b"removed"],
                    &[b"XDEL", b"s", b"3-0"],
                ],
                b"$3\r\n1-0\r\n$3\r\n2-0\r\n$3\r\n3-0\r\n:1\r\n",
            );
        }
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut peer = server.connect();
            hello(&mut peer, version);
            let mut result = if version == RespVersion::Resp3 {
                b"%1\r\n".to_vec()
            } else {
                b"*1\r\n*2\r\n".to_vec()
            };
            result.extend_from_slice(
                b"$1\r\ns\r\n*1\r\n*2\r\n$3\r\n2-0\r\n*2\r\n$1\r\nf\r\n$4\r\nkept\r\n",
            );
            expect(
                &mut peer,
                &[&[b"XREAD", b"COUNT", b"5", b"STREAMS", b"s", b"+"]],
                &result,
            );
        }
    }
}

#[test]
#[cfg(feature = "vector")]
fn exact_vector_search_in_both_protocols_and_after_reopening() {
    let directory = Directory::new();
    {
        let server = Server::start(Some(&directory.0));
        let mut s = server.connect();
        expect(
            &mut s,
            &[&[b"VDIM", b"missing"]],
            b"-ERR key does not exist\r\n",
        );
        expect(
            &mut s,
            &[
                &[b"VADD", b"k", b"VALUES", b"2", b"1", b"0", b"a", b"NOQUANT"],
                &[
                    b"VADD",
                    b"k",
                    b"FP32",
                    b"\x00\x00\x00\x00\x00\x00\x80\x3f",
                    b"b",
                    b"NOQUANT",
                ],
                &[
                    b"VSIM",
                    b"k",
                    b"VALUES",
                    b"2",
                    b"1",
                    b"0",
                    b"WITHSCORES",
                    b"TRUTH",
                ],
                &[b"VDIM", b"k"],
            ],
            b":1\r\n:1\r\n*4\r\n$1\r\na\r\n$1\r\n1\r\n$1\r\nb\r\n$3\r\n0.5\r\n:2\r\n",
        );
        hello(&mut s, RespVersion::Resp3);
        expect(
            &mut s,
            &[
                &[b"VADD", b"k", b"VALUES", b"2", b"1", b"0", b"a", b"NOQUANT"],
                &[
                    b"VSIM",
                    b"k",
                    b"VALUES",
                    b"2",
                    b"1",
                    b"0",
                    b"WITHSCORES",
                    b"COUNT",
                    b"1",
                ],
                &[b"VREM", b"k", b"a"],
                &[b"VCARD", b"k"],
            ],
            b"#f\r\n%1\r\n$1\r\na\r\n,1\r\n#t\r\n:1\r\n",
        );
        expect(&mut s, &[&[b"NZSYNC"]], b"+OK\r\n");
    }
    let server = Server::start(Some(&directory.0));
    expect(
        &mut server.connect(),
        &[
            &[b"TYPE", b"k"],
            &[b"VSIM", b"k", b"VALUES", b"2", b"1", b"0", b"COUNT", b"1"],
        ],
        b"+vectorset\r\n*1\r\n$1\r\nb\r\n",
    );
}

#[test]
fn multi_queues_reads_own_writes_and_commits_once_in_memory_and_wal() {
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let path = mode.map(|_| dir.0.as_path());
        let server = Server::start_mode(path, mode);
        for v in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut tx = server.connect();
            let mut outsider = server.connect();
            hello(&mut tx, v);
            expect(
                &mut tx,
                &[
                    &[b"SELECT", b"7"],
                    &[b"MULTI"],
                    &[b"SET", b"a", b"not-number"],
                    &[b"INCR", b"a"],
                    &[b"SET", b"b", b"value"],
                    &[b"GET", b"b"],
                ],
                b"+OK\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n",
            );
            expect(
                &mut outsider,
                &[&[b"SELECT", b"7"], &[b"GET", b"a"], &[b"GET", b"b"]],
                b"+OK\r\n$-1\r\n$-1\r\n",
            );
            expect(&mut tx, &[&[b"EXEC"]], b"*4\r\n+OK\r\n-ERR value is not an integer or out of range\r\n+OK\r\n$5\r\nvalue\r\n");
            expect(
                &mut outsider,
                &[&[b"MGET", b"a", b"b"]],
                b"*2\r\n$10\r\nnot-number\r\n$5\r\nvalue\r\n",
            );
            expect(
                &mut tx,
                &[&[b"MULTI"], &[b"DEL", b"a", b"b"], &[b"EXEC"]],
                b"+OK\r\n+QUEUED\r\n*1\r\n:2\r\n",
            );

            // Queue failures abort all writes; DISCARD and disconnect do too.
            expect(&mut tx, &[&[b"MULTI"], &[b"SET", b"a", b"x"], &[b"GET"], &[b"EXEC"]], b"+OK\r\n+QUEUED\r\n-ERR wrong number of arguments for 'get' command\r\n-EXECABORT Transaction discarded because of previous errors.\r\n");
            expect(
                &mut tx,
                &[&[b"MULTI"], &[b"SET", b"a", b"x"], &[b"DISCARD"]],
                b"+OK\r\n+QUEUED\r\n+OK\r\n",
            );
            expect(
                &mut tx,
                &[&[b"MULTI"], &[b"SET", b"a", b"x"]],
                b"+OK\r\n+QUEUED\r\n",
            );
            drop(tx);
            expect(&mut outsider, &[&[b"GET", b"a"]], b"$-1\r\n");
        }
        let mut tx = server.connect();
        expect(
            &mut tx,
            &[&[b"MULTI"], &[b"MSET", b"a", b"1", b"b", b"2"], &[b"EXEC"]],
            b"+OK\r\n+QUEUED\r\n*1\r\n+OK\r\n",
        );
        // Sync already guarantees durability before the EXEC reply.
        if mode == Some("write") {
            expect(&mut tx, &[&[b"NZSYNC"]], b"+OK\r\n");
        }
        drop(tx);
        drop(server);
        if mode.is_some() {
            let reopened = Server::start_mode(path, mode);
            expect(
                &mut reopened.connect(),
                &[&[b"MGET", b"a", b"b"]],
                b"*2\r\n$1\r\n1\r\n$1\r\n2\r\n",
            );
        }
    }
}

#[test]
fn watch_is_precise_across_commands_expiry_and_logical_databases() {
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let server = Server::start_mode(mode.map(|_| dir.0.as_path()), mode);
        for v in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut tx = server.connect();
            let mut other = server.connect();
            hello(&mut tx, v);
            let exec = |tx: &mut std::net::TcpStream, aborted: bool| {
                expect(
                    tx,
                    &[&[b"MULTI"], &[b"INCR", b"side-effect"]],
                    b"+OK\r\n+QUEUED\r\n",
                );
                let reply: &[u8] = if !aborted {
                    b"*1\r\n:1\r\n"
                } else if v == RespVersion::Resp2 {
                    b"*-1\r\n"
                } else {
                    b"_\r\n"
                };
                expect(tx, &[&[b"EXEC"]], reply);
                if !aborted {
                    expect(tx, &[&[b"DEL", b"side-effect"]], b":1\r\n");
                }
            };
            expect(&mut other, &[&[b"SET", b"c", b"1"]], b"+OK\r\n");
            // Same-value SET and ABA invalidate; refreshing a WATCH can't hide either.
            expect(&mut tx, &[&[b"WATCH", b"c", b"missing"]], b"+OK\r\n");
            expect(&mut other, &[&[b"SET", b"c", b"1"]], b"+OK\r\n");
            expect(&mut tx, &[&[b"WATCH", b"c"]], b"+OK\r\n");
            exec(&mut tx, true);
            expect(&mut tx, &[&[b"WATCH", b"c"]], b"+OK\r\n");
            expect(
                &mut other,
                &[&[b"SET", b"c", b"2"], &[b"SET", b"c", b"1"]],
                b"+OK\r\n+OK\r\n",
            );
            exec(&mut tx, true);
            // Failed conditional write and DEL of a missing watched key are no-ops.
            expect(&mut tx, &[&[b"WATCH", b"c", b"missing"]], b"+OK\r\n");
            expect(
                &mut other,
                &[
                    &[b"SETNX", b"c", b"ignored"],
                    &[b"DEL", b"missing"],
                    &[b"SET", b"other", b"1"],
                ],
                b":0\r\n:0\r\n+OK\r\n",
            );
            exec(&mut tx, false);
            // Keep registration next to the write on one connection, so a slow
            // CI scheduler cannot expire the key between two client round trips.
            expect(
                &mut tx,
                &[&[b"PSETEX", b"ttl", b"1000", b"v"], &[b"WATCH", b"ttl"]],
                b"+OK\r\n+OK\r\n",
            );
            std::thread::sleep(std::time::Duration::from_millis(1100));
            exec(&mut tx, true);
            // Discarded and empty EXECs release their watch registrations.
            expect(
                &mut tx,
                &[&[b"WATCH", b"c"], &[b"UNWATCH"]],
                b"+OK\r\n+OK\r\n",
            );
            expect(&mut other, &[&[b"INCR", b"c"]], b":2\r\n");
            exec(&mut tx, false);
            expect(
                &mut tx,
                &[&[b"SELECT", b"11"], &[b"WATCH", b"c"], &[b"SELECT", b"0"]],
                b"+OK\r\n+OK\r\n+OK\r\n",
            );
            expect(&mut other, &[&[b"SET", b"c", b"3"]], b"+OK\r\n");
            exec(&mut tx, false);
            expect(
                &mut tx,
                &[&[b"SELECT", b"11"], &[b"WATCH", b"c"], &[b"SELECT", b"0"]],
                b"+OK\r\n+OK\r\n+OK\r\n",
            );
            expect(
                &mut other,
                &[
                    &[b"SELECT", b"11"],
                    &[b"SET", b"c", b"3"],
                    &[b"SELECT", b"0"],
                ],
                b"+OK\r\n+OK\r\n+OK\r\n",
            );
            exec(&mut tx, true);
            expect(
                &mut tx,
                &[&[b"WATCH", b"missing"], &[b"MULTI"], &[b"DISCARD"]],
                b"+OK\r\n+OK\r\n+OK\r\n",
            );
            expect(
                &mut other,
                &[
                    &[b"MULTI"],
                    &[b"SET", b"missing", b"1"],
                    &[b"DEL", b"missing"],
                    &[b"EXEC"],
                ],
                b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n+OK\r\n:1\r\n",
            );
            exec(&mut tx, false);
            expect(&mut tx, &[&[b"WATCH", b"missing"]], b"+OK\r\n");
            expect(
                &mut other,
                &[
                    &[b"MULTI"],
                    &[b"SET", b"missing", b"1"],
                    &[b"DEL", b"missing"],
                    &[b"EXEC"],
                ],
                b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n+OK\r\n:1\r\n",
            );
            exec(&mut tx, true);
        }
    }
}

#[test]
fn scan_cursor_collects_only_live_matching_keys_in_selected_database() {
    use std::{collections::BTreeSet, io::Write};
    fn request(page: &mut impl std::io::BufRead, cmd: &[&[u8]]) -> (Vec<u8>, Vec<Vec<u8>>) {
        fn line(r: &mut impl std::io::BufRead, marker: u8) -> usize {
            let mut bytes = Vec::new();
            r.read_until(b'\n', &mut bytes).unwrap();
            assert_eq!(bytes[0], marker, "{bytes:?}");
            std::str::from_utf8(&bytes[1..bytes.len() - 2])
                .unwrap()
                .parse()
                .unwrap()
        }
        fn bulk(r: &mut impl std::io::BufRead) -> Vec<u8> {
            let len = line(r, b'$');
            let mut bytes = vec![0; len];
            r.read_exact(&mut bytes).unwrap();
            let mut end = [0; 2];
            r.read_exact(&mut end).unwrap();
            assert_eq!(&end, b"\r\n");
            bytes
        }
        assert_eq!(line(page, b'*'), 2, "{cmd:?}");
        let cursor = bulk(page);
        let n = line(page, b'*');
        (cursor, (0..n).map(|_| bulk(page)).collect())
    }
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let server = Server::start_mode(mode.map(|_| dir.0.as_path()), mode);
        let mut tx = server.connect();
        expect(
            &mut tx,
            &[
                &[b"SET", b"demo:db0", b"hidden"],
                &[b"SELECT", b"7"],
                &[b"SET", b"demo:\xff\0", b"stored"],
                &[b"SET", b"demo:x", b"stored"],
                &[b"SET", b"not-demo", b"hidden"],
                &[b"HSET", b"demo:hash", b"a", b"b"],
                &[b"SET", b"demo:expired", b"x", b"PXAT", b"1"],
            ],
            b"+OK\r\n+OK\r\n+OK\r\n+OK\r\n+OK\r\n:1\r\n+OK\r\n",
        );
        expect(
            &mut tx,
            &[&[b"SCAN", b"-1"], &[b"SCAN", b"0", b"COUNT", b"0"]],
            b"-ERR invalid cursor\r\n-ERR syntax error\r\n",
        );
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            hello(&mut tx, version);
            let mut reader = std::io::BufReader::new(&mut tx);
            let mut cursor = b"0".to_vec();
            let mut found = BTreeSet::new();
            let mut complete = false;
            for _ in 0..8192 {
                let cmd = &[
                    b"SCAN".as_slice(),
                    &cursor,
                    b"COUNT",
                    b"3",
                    b"TYPE",
                    b"string",
                    b"MATCH",
                    b"demo:*",
                ];
                let mut wire = format!("*{}\r\n", cmd.len()).into_bytes();
                for arg in cmd {
                    write!(wire, "${}\r\n", arg.len()).unwrap();
                    wire.extend_from_slice(arg);
                    wire.extend_from_slice(b"\r\n");
                }
                reader.get_mut().write_all(&wire).unwrap();
                let (next, keys) = request(&mut reader, cmd);
                found.extend(keys);
                cursor = next;
                if cursor == b"0" {
                    complete = true;
                    break;
                }
            }
            assert!(complete);
            assert_eq!(
                found,
                [b"demo:x".to_vec(), b"demo:\xff\0".to_vec()]
                    .into_iter()
                    .collect()
            );
        }
    }
}

#[test]
fn stream_group_pending_claim_and_deleted_body_survive_sync_reopen() {
    let dir = Directory::new();
    let path = Some(dir.0.as_path());
    {
        let server = Server::start_mode(path, Some("sync"));
        let mut conn = server.connect();
        expect(&mut conn, &[
            &[b"XGROUP", b"CREATE", b"s", b"g", b"0", b"MKSTREAM"],
            &[b"XADD", b"s", b"1-0", b"f", b"a"],
            &[b"XADD", b"s", b"2-0", b"f", b"b"],
            &[b"TYPE", b"s"],
            &[b"XLEN", b"s"],
            &[b"XREADGROUP", b"GROUP", b"g", b"alice", b"COUNT", b"1", b"STREAMS", b"s", b">"],
            &[b"XPENDING", b"s", b"g"]
        ], b"+OK\r\n$3\r\n1-0\r\n$3\r\n2-0\r\n+stream\r\n:2\r\n*1\r\n*2\r\n$1\r\ns\r\n*1\r\n*2\r\n$3\r\n1-0\r\n*2\r\n$1\r\nf\r\n$1\r\na\r\n*4\r\n:1\r\n$3\r\n1-0\r\n$3\r\n1-0\r\n*1\r\n*2\r\n$5\r\nalice\r\n$1\r\n1\r\n");
        expect(
            &mut conn,
            &[
                &[b"XCLAIM", b"s", b"g", b"bob", b"0", b"1-0", b"JUSTID"],
                &[b"XDEL", b"s", b"1-0"],
                &[b"XGROUP", b"CREATE", b"s", b"latest", b"$"],
                &[
                    b"XREADGROUP",
                    b"GROUP",
                    b"latest",
                    b"alice",
                    b"STREAMS",
                    b"s",
                    b">",
                ],
            ],
            b"*1\r\n$3\r\n1-0\r\n:1\r\n+OK\r\n*-1\r\n",
        );
    }
    {
        let server = Server::start_mode(path, Some("sync"));
        let mut conn = server.connect();
        expect(&mut conn, &[
            &[b"XPENDING", b"s", b"g"],
            &[b"XREADGROUP", b"GROUP", b"g", b"alice", b"STREAMS", b"s", b"0"],
            &[b"XREADGROUP", b"GROUP", b"g", b"bob", b"STREAMS", b"s", b"0"],
            &[b"XACK", b"s", b"g", b"1-0", b"1-0"],
            &[b"XACK", b"s", b"g", b"1-0"],
            &[b"XLEN", b"s"],
        ], b"*4\r\n:1\r\n$3\r\n1-0\r\n$3\r\n1-0\r\n*1\r\n*2\r\n$3\r\nbob\r\n$1\r\n1\r\n*1\r\n*2\r\n$1\r\ns\r\n*0\r\n*1\r\n*2\r\n$1\r\ns\r\n*1\r\n*2\r\n$3\r\n1-0\r\n*-1\r\n:1\r\n:0\r\n:1\r\n");
        hello(&mut conn, RespVersion::Resp3);
        expect(&mut conn, &[
            &[b"XREADGROUP", b"GROUP", b"g", b"bob", b"NOACK", b"STREAMS", b"s", b">"],
            &[b"XREADGROUP", b"GROUP", b"g", b"bob", b"STREAMS", b"s", b">"],
            &[b"XPENDING", b"s", b"g"],
            &[b"XGROUP", b"DESTROY", b"s", b"g"],
            &[b"XGROUP", b"DESTROY", b"s", b"latest"],
            &[b"XLEN", b"s"]
        ], b"%1\r\n$1\r\ns\r\n*1\r\n*2\r\n$3\r\n2-0\r\n*2\r\n$1\r\nf\r\n$1\r\nb\r\n_\r\n*4\r\n:0\r\n_\r\n_\r\n_\r\n:1\r\n:1\r\n:1\r\n");
    }
}

#[test]
fn blocking_list_wake_timeout_disconnect_and_durable_ack() {
    use std::{io::Write, time::Duration};
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let path = mode.map(|_| dir.0.as_path());
        let server = Server::start_mode(path, mode);
        let mut one = server.connect();
        let mut two = server.connect();
        let mut producer = server.connect();
        // PONG only proves the worker saw the prefix; wait until each socket
        // has no response, then use a distinct push to test ordered wakeup.
        let send = |conn: &mut std::net::TcpStream, cmds: &[&[&[u8]]]| {
            let data: Vec<_> = cmds.iter().flat_map(|args| super::frame(args)).collect();
            conn.write_all(&data).unwrap();
        };
        let read = |conn: &mut std::net::TcpStream, expected: &[u8]| {
            let mut actual = vec![0; expected.len()];
            conn.read_exact(&mut actual).unwrap();
            assert_eq!(&actual, expected);
        };
        expect(&mut one, &[&[b"SELECT", b"11"]], b"+OK\r\n");
        expect(&mut two, &[&[b"SELECT", b"11"]], b"+OK\r\n");
        expect(&mut producer, &[&[b"SELECT", b"11"]], b"+OK\r\n");
        send(&mut one, &[&[b"PING"], &[b"BLPOP", b"k", b"2"], &[b"PING"]]);
        read(&mut one, b"+PONG\r\n");
        send(&mut two, &[&[b"PING"], &[b"BRPOP", b"k", b"2"]]);
        read(&mut two, b"+PONG\r\n");
        expect(&mut producer, &[&[b"PING"]], b"+PONG\r\n");
        expect(&mut producer, &[&[b"RPUSH", b"k", b"a", b"b"]], b":2\r\n");
        read(&mut one, b"*2\r\n$1\r\nk\r\n$1\r\na\r\n+PONG\r\n");
        read(&mut two, b"*2\r\n$1\r\nk\r\n$1\r\nb\r\n");
        expect(
            &mut producer,
            &[
                &[b"RPUSH", b"first", b"front"],
                &[b"RPUSH", b"second", b"other"],
            ],
            b":1\r\n:1\r\n",
        );
        expect(
            &mut one,
            &[&[b"BLPOP", b"first", b"second", b"1"]],
            b"*2\r\n$5\r\nfirst\r\n$5\r\nfront\r\n",
        );
        expect(
            &mut one,
            &[&[b"BLPOP", b"empty", b"0.015"], &[b"PING"]],
            b"*-1\r\n+PONG\r\n",
        );
        hello(&mut two, RespVersion::Resp3);
        expect(&mut two, &[&[b"BRPOP", b"empty", b"0.015"]], b"_\r\n");
        send(&mut one, &[&[b"PING"], &[b"BLPOP", b"drop", b"0"]]);
        read(&mut one, b"+PONG\r\n");
        drop(one);
        // The disconnect must remove the first waiter instead of stealing the next item.
        // Give the reactor time to observe EOF independently of the writer.
        std::thread::sleep(Duration::from_millis(35));
        expect(&mut producer, &[&[b"RPUSH", b"drop", b"c"]], b":1\r\n");
        expect(
            &mut two,
            &[&[b"BLPOP", b"drop", b"1"]],
            b"*2\r\n$4\r\ndrop\r\n$1\r\nc\r\n",
        );
        if mode == Some("write") {
            expect(&mut producer, &[&[b"NZSYNC"]], b"+OK\r\n");
        }
        drop((producer, two, server));
        if mode.is_some() {
            let reopened = Server::start_mode(path, mode);
            expect(
                &mut reopened.connect(),
                &[
                    &[b"SELECT", b"11"],
                    &[b"LLEN", b"k"],
                    &[b"LLEN", b"second"],
                    &[b"LLEN", b"drop"],
                ],
                b"+OK\r\n:0\r\n:1\r\n:0\r\n",
            );
        }
    }
}

#[test]
fn blocking_list_move_and_count_commit_as_a_unit() {
    use std::io::Write;
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let path = mode.map(|_| dir.0.as_path());
        let server = Server::start_mode(path, mode);
        let mut worker = server.connect();
        let mut producer = server.connect();
        let mut sink = server.connect();
        let read = |conn: &mut std::net::TcpStream, expected: &[u8]| {
            let mut actual = vec![0; expected.len()];
            conn.read_exact(&mut actual).unwrap();
            assert_eq!(&actual, expected);
        };
        expect(
            &mut worker,
            &[&[b"BLMOVE", b"none", b"out", b"LEFT", b"RIGHT", b"0.015"]],
            b"*-1\r\n",
        );
        expect(
            &mut worker,
            &[&[b"BLMPOP", b"0.015", b"1", b"none", b"LEFT"]],
            b"*-1\r\n",
        );
        hello(&mut worker, RespVersion::Resp3);
        expect(
            &mut worker,
            &[&[b"BRPOPLPUSH", b"none", b"out", b"0.015"]],
            b"_\r\n",
        );
        expect(
            &mut producer,
            &[&[b"RPUSH", b"src", b"a"], &[b"SET", b"wrong", b"string"]],
            b":1\r\n+OK\r\n",
        );
        expect(
            &mut worker,
            &[&[b"BRPOPLPUSH", b"src", b"wrong", b"1"]],
            b"-WRONGTYPE Operation against a key holding the wrong kind of value\r\n",
        );
        expect(
            &mut producer,
            &[&[b"LRANGE", b"src", b"0", b"-1"]],
            b"*1\r\n$1\r\na\r\n",
        );
        let expiration_started = std::time::Instant::now();
        expect(&mut producer, &[&[b"EXPIRE", b"src", b"60"]], b":1\r\n");
        expect(
            &mut producer,
            &[&[b"BLESS", b"SET", b"src", b"NO-EVICT"]],
            b":1\r\n",
        );
        expect(
            &mut worker,
            &[&[b"BLMOVE", b"src", b"src", b"LEFT", b"RIGHT", b"1"]],
            b"$1\r\na\r\n",
        );
        {
            producer
                .write_all(&super::frame(&[b"PTTL", b"src"]))
                .unwrap();
            let mut line = Vec::new();
            use std::io::BufRead;
            std::io::BufReader::new(&mut producer)
                .read_until(b'\n', &mut line)
                .unwrap();
            let ttl: i64 = std::str::from_utf8(&line[1..])
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            assert!(
                (1..=60000).contains(&ttl),
                "same-key BLMOVE lost its expiry: mode={mode:?}, ttl={ttl}, elapsed={:?}, raw={line:?}",
                expiration_started.elapsed()
            );
        }
        expect(
            &mut producer,
            &[&[b"BLESS", b"GET", b"src"]],
            b"*1\r\n$8\r\nNO-EVICT\r\n",
        );
        sink.write_all(&super::frame(&[b"BLPOP", b"dst", b"2"]))
            .unwrap();
        expect(
            &mut worker,
            &[&[b"BLMOVE", b"src", b"dst", b"RIGHT", b"LEFT", b"1"]],
            b"$1\r\na\r\n",
        );
        read(&mut sink, b"*2\r\n$3\r\ndst\r\n$1\r\na\r\n");
        worker
            .write_all(&super::frame(&[
                b"BLMPOP", b"2", b"2", b"nil", b"batch", b"RIGHT", b"COUNT", b"2",
            ]))
            .unwrap();
        expect(
            &mut producer,
            &[&[b"RPUSH", b"batch", b"x", b"y", b"z"]],
            b":3\r\n",
        );
        read(
            &mut worker,
            b"*2\r\n$5\r\nbatch\r\n*2\r\n$1\r\nz\r\n$1\r\ny\r\n",
        );
        expect(
            &mut worker,
            &[&[b"BRPOPLPUSH", b"batch", b"saved", b"1"]],
            b"$1\r\nx\r\n",
        );
        if mode == Some("write") {
            expect(&mut producer, &[&[b"NZSYNC"]], b"+OK\r\n");
        }
        drop((worker, producer, sink, server));
        if mode.is_some() {
            let reopened = Server::start_mode(path, mode);
            expect(
                &mut reopened.connect(),
                &[
                    &[b"LLEN", b"src"],
                    &[b"LLEN", b"batch"],
                    &[b"LLEN", b"dst"],
                    &[b"LRANGE", b"saved", b"0", b"-1"],
                ],
                b":0\r\n:0\r\n:0\r\n*1\r\n$1\r\nx\r\n",
            );
        }
    }
}

#[test]
fn stream_group_reads_multiple_keys_in_order_and_commits_all_or_none() {
    for v in [RespVersion::Resp2, RespVersion::Resp3] {
        for mode in [None, Some("write"), Some("sync")] {
            let dir = Directory::new();
            let path = mode.map(|_| dir.0.as_path());
            let server = Server::start_mode(path, mode);
            let mut c = server.connect();
            hello(&mut c, v);
            expect(
                &mut c,
                &[
                    &[b"SELECT", b"8"],
                    &[b"XGROUP", b"CREATE", b"a", b"g", b"0", b"MKSTREAM"],
                    &[b"XGROUP", b"CREATE", b"b", b"g", b"0", b"MKSTREAM"],
                    &[b"XADD", b"a", b"1-0", b"f", b"a"],
                    &[b"XADD", b"b", b"2-0", b"f", b"b"],
                    &[b"XADD", b"b", b"3-0", b"f", b"c"],
                ],
                b"+OK\r\n+OK\r\n+OK\r\n$3\r\n1-0\r\n$3\r\n2-0\r\n$3\r\n3-0\r\n",
            );
            let read = |c: &mut TcpStream, args: &[&[u8]]| {
                c.write_all(&frame(args)).unwrap();
                message(c, v)
            };
            // The first stream has unread data. Neither a missing later group
            // nor an invalid later ID may consume it before the reply fails.
            assert!(
                read(
                    &mut c,
                    &[
                        b"XREADGROUP",
                        b"GROUP",
                        b"g",
                        b"c",
                        b"STREAMS",
                        b"a",
                        b"missing",
                        b">",
                        b">"
                    ]
                )
                .starts_with(b"-NOGROUP ")
            );
            assert!(
                read(
                    &mut c,
                    &[
                        b"XREADGROUP",
                        b"GROUP",
                        b"g",
                        b"c",
                        b"STREAMS",
                        b"a",
                        b"b",
                        b">",
                        b"invalid-id"
                    ]
                )
                .starts_with(b"-ERR ")
            );
            let actual = read(
                &mut c,
                &[
                    b"XREADGROUP",
                    b"GROUP",
                    b"g",
                    b"c",
                    b"COUNT",
                    b"1",
                    b"STREAMS",
                    b"b",
                    b"a",
                    b">",
                    b">",
                ],
            );
            let outer = if v == RespVersion::Resp2 {
                b"*2\r\n".as_slice()
            } else {
                b"%2\r\n"
            };
            let entry = if v == RespVersion::Resp2 {
                b"*2\r\n".as_slice()
            } else {
                b""
            };
            let mut expected = outer.to_vec();
            expected.extend_from_slice(entry);
            expected.extend_from_slice(
                b"$1\r\nb\r\n*1\r\n*2\r\n$3\r\n2-0\r\n*2\r\n$1\r\nf\r\n$1\r\nb\r\n",
            );
            expected.extend_from_slice(entry);
            expected.extend_from_slice(
                b"$1\r\na\r\n*1\r\n*2\r\n$3\r\n1-0\r\n*2\r\n$1\r\nf\r\n$1\r\na\r\n",
            );
            assert_eq!(actual, expected);
            // A history request is returned even when empty; a ">" stream
            // with no new entries is omitted.
            let actual = read(
                &mut c,
                &[
                    b"XREADGROUP",
                    b"GROUP",
                    b"g",
                    b"other",
                    b"STREAMS",
                    b"a",
                    b"b",
                    b">",
                    b"0",
                ],
            );
            let expected: &[u8] = if v == RespVersion::Resp2 {
                b"*1\r\n*2\r\n$1\r\nb\r\n*0\r\n"
            } else {
                b"%1\r\n$1\r\nb\r\n*0\r\n"
            };
            assert_eq!(actual, expected);
            if mode == Some("write") {
                expect(&mut c, &[&[b"NZSYNC"]], b"+OK\r\n");
            }
            drop((c, server));
            if mode.is_some() {
                let reopened = Server::start_mode(path, mode);
                let mut c = reopened.connect();
                expect(
                    &mut c,
                    &[
                        &[b"SELECT", b"8"],
                        &[b"XACK", b"a", b"g", b"1-0"],
                        &[b"XACK", b"b", b"g", b"2-0"],
                        &[b"XACK", b"b", b"g", b"3-0"],
                    ],
                    b"+OK\r\n:1\r\n:1\r\n:0\r\n",
                );
            }
        }
    }
}

#[test]
fn blocked_stream_groups_wake_independently_and_reopen() {
    use std::time::Duration;
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let path = mode.map(|_| dir.0.as_path());
        let server = Server::start_mode(path, mode);
        let mut prod = server.connect();
        let mut one = server.connect();
        let mut two = server.connect();
        let mut isolated = server.connect();
        for conn in [&mut prod, &mut one, &mut two] {
            expect(conn, &[&[b"SELECT", b"5"]], b"+OK\r\n");
        }
        hello(&mut two, RespVersion::Resp3);
        expect(
            &mut prod,
            &[
                &[b"XGROUP", b"CREATE", b"s", b"g", b"0", b"MKSTREAM"],
                &[b"XGROUP", b"CREATE", b"s", b"h", b"0"],
                &[b"XGROUP", b"CREATE", b"other", b"g", b"0", b"MKSTREAM"],
            ],
            b"+OK\r\n+OK\r\n+OK\r\n",
        );
        expect(
            &mut isolated,
            &[&[b"XGROUP", b"CREATE", b"s", b"g", b"0", b"MKSTREAM"]],
            b"+OK\r\n",
        );
        let parked = [
            (b"g".as_slice(), &mut one, RespVersion::Resp2),
            (b"h".as_slice(), &mut two, RespVersion::Resp3),
            (b"g".as_slice(), &mut isolated, RespVersion::Resp2),
        ];
        for (group, c, proto) in parked {
            let first = frame(&[b"PING"]);
            let read = frame(&[
                b"XREADGROUP",
                b"GROUP",
                group,
                b"c",
                b"BLOCK",
                b"2000",
                b"STREAMS",
                b"s",
                b">",
            ]);
            c.write_all(&[first, read, frame(&[b"PING"])].concat())
                .unwrap();
            assert_eq!(message(c, proto), b"+PONG\r\n");
        }
        expect(
            &mut prod,
            &[&[b"PING"], &[b"XADD", b"s", b"1-0", b"f", b"x"]],
            b"+PONG\r\n$3\r\n1-0\r\n",
        );
        let data = b"$1\r\ns\r\n*1\r\n*2\r\n$3\r\n1-0\r\n*2\r\n$1\r\nf\r\n$1\r\nx\r\n";
        assert_eq!(
            message(&mut one, RespVersion::Resp2),
            [b"*1\r\n*2\r\n".as_slice(), data].concat()
        );
        assert_eq!(
            message(&mut two, RespVersion::Resp3),
            [b"%1\r\n".as_slice(), data].concat()
        );
        expect(&mut one, &[], b"+PONG\r\n");
        expect(&mut two, &[], b"+PONG\r\n");
        isolated
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let mut none = [0];
        let e = isolated.read(&mut none).unwrap_err();
        assert!(matches!(
            e.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ));
        drop(isolated);
        expect(
            &mut one,
            &[&[
                b"XREADGROUP",
                b"GROUP",
                b"g",
                b"next",
                b"BLOCK",
                b"20",
                b"STREAMS",
                b"s",
                b">",
            ]],
            b"*-1\r\n",
        );
        expect(
            &mut two,
            &[&[
                b"XREADGROUP",
                b"GROUP",
                b"h",
                b"next",
                b"BLOCK",
                b"20",
                b"STREAMS",
                b"s",
                b">",
            ]],
            b"_\r\n",
        );
        expect(
            &mut one,
            &[&[
                b"XREADGROUP",
                b"GROUP",
                b"g",
                b"next",
                b"BLOCK",
                b"0",
                b"STREAMS",
                b"other",
                b"0",
            ]],
            b"*1\r\n*2\r\n$5\r\nother\r\n*0\r\n",
        );
        one.write_all(
            &[
                frame(&[b"PING"]),
                frame(&[
                    b"XREADGROUP",
                    b"GROUP",
                    b"g",
                    b"c",
                    b"BLOCK",
                    b"0",
                    b"STREAMS",
                    b"other",
                    b">",
                ]),
            ]
            .concat(),
        )
        .unwrap();
        assert_eq!(message(&mut one, RespVersion::Resp2), b"+PONG\r\n");
        expect(
            &mut prod,
            &[&[b"XGROUP", b"DESTROY", b"other", b"g"]],
            b":1\r\n",
        );
        assert!(message(&mut one, RespVersion::Resp2).starts_with(b"-NOGROUP "));
        if mode == Some("write") {
            expect(&mut prod, &[&[b"NZSYNC"]], b"+OK\r\n");
        }
        drop((one, two, prod, server));
        if mode.is_some() {
            let server = Server::start_mode(path, mode);
            expect(
                &mut server.connect(),
                &[
                    &[b"SELECT", b"5"],
                    &[b"XACK", b"s", b"g", b"1-0"],
                    &[b"XACK", b"s", b"h", b"1-0"],
                ],
                b"+OK\r\n:1\r\n:1\r\n",
            );
        }
    }
}

#[test]
fn stream_autoclaim_resumes_cursor_and_retires_deleted_ids() {
    for v in [RespVersion::Resp2, RespVersion::Resp3] {
        let dir = Directory::new();
        let server = Server::start_mode(Some(&dir.0), Some("sync"));
        let mut c = server.connect();
        hello(&mut c, v);
        expect(
            &mut c,
            &[
                &[b"XGROUP", b"CREATE", b"s", b"g", b"0", b"MKSTREAM"],
                &[b"XADD", b"s", b"1-0", b"f", b"a"],
                &[b"XADD", b"s", b"2-0", b"f", b"b"],
                &[b"XADD", b"s", b"4-0", b"f", b"c"],
            ],
            b"+OK\r\n$3\r\n1-0\r\n$3\r\n2-0\r\n$3\r\n4-0\r\n",
        );
        c.write_all(&frame(&[
            b"XREADGROUP",
            b"GROUP",
            b"g",
            b"old",
            b"STREAMS",
            b"s",
            b">",
        ]))
        .unwrap();
        assert!(message(&mut c, v).windows(3).any(|w| w == b"4-0"));
        expect(
            &mut c,
            &[
                &[b"XDEL", b"s", b"2-0"],
                &[b"XAUTOCLAIM", b"s", b"g", b"new", b"0", b"0-0", b"COUNT", b"1", b"JUSTID"],
                &[b"XAUTOCLAIM", b"s", b"g", b"new", b"0", b"2-0", b"COUNT", b"1"],
                &[b"XAUTOCLAIM", b"s", b"g", b"new", b"0", b"4-0", b"COUNT", b"1"],
            ],
            b":1\r\n*3\r\n$3\r\n2-0\r\n*1\r\n$3\r\n1-0\r\n*0\r\n*3\r\n$3\r\n4-0\r\n*0\r\n*1\r\n$3\r\n2-0\r\n*3\r\n$3\r\n0-0\r\n*1\r\n*2\r\n$3\r\n4-0\r\n*2\r\n$1\r\nf\r\n$1\r\nc\r\n*0\r\n",
        );
        drop((c, server));
        let reopened = Server::start_mode(Some(&dir.0), Some("sync"));
        let mut c = reopened.connect();
        expect(
            &mut c,
            &[&[b"XPENDING", b"s", b"g"], &[b"XACK", b"s", b"g", b"2-0"]],
            b"*4\r\n:2\r\n$3\r\n1-0\r\n$3\r\n4-0\r\n*1\r\n*2\r\n$3\r\nnew\r\n$1\r\n2\r\n:0\r\n",
        );
    }
}

#[test]
fn canonical_commands_do_not_bypass_multi_or_resp2_subscribed_mode() {
    let server = Server::start(None);
    let mut c = server.connect();
    let mut other = server.connect();
    expect(
        &mut c,
        &[
            &[b"SET", b"k", b"old"],
            &[b"SUBSCRIBE", b"chan"],
            &[b"GET", b"k"],
            &[b"UNSUBSCRIBE", b"chan"],
        ],
        b"+OK\r\n*3\r\n$9\r\nsubscribe\r\n$4\r\nchan\r\n:1\r\n-ERR Can't execute 'get': only (P|S)SUBSCRIBE / (P|S)UNSUBSCRIBE / PING / QUIT / RESET are allowed in this context\r\n*3\r\n$11\r\nunsubscribe\r\n$4\r\nchan\r\n:0\r\n",
    );
    expect(
        &mut c,
        &[
            &[b"WATCH", b"k"],
            &[b"GET", b"k"],
            &[b"MULTI"],
            &[b"MSET", b"a", b"A", b"b", b"B"],
            &[b"MGET", b"a", b"b"],
            &[b"SET", b"k", b"new"],
            &[b"GET", b"k"],
        ],
        b"+OK\r\n$3\r\nold\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n",
    );
    expect(
        &mut other,
        &[&[b"GET", b"k"], &[b"GET", b"a"]],
        b"$3\r\nold\r\n$-1\r\n",
    );
    expect(
        &mut c,
        &[&[b"EXEC"], &[b"GET", b"k"]],
        b"*4\r\n+OK\r\n*2\r\n$1\r\nA\r\n$1\r\nB\r\n+OK\r\n$3\r\nnew\r\n$3\r\nnew\r\n",
    );
}

#[test]
fn blocked_stream_observes_committed_key_invalidation_and_deadlines() {
    use std::time::Duration;
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let server = Server::start_mode(mode.map(|_| dir.0.as_path()), mode);
        let mut read = server.connect();
        let mut write = server.connect();
        // A PONG ahead of the blocking frame proves this connection has
        // reached the command. Registration then rechecks under store guards,
        // so the following edit cannot fall between the check and the wait.
        let park = |read: &mut TcpStream, key: &[u8]| {
            read.write_all(
                &[
                    frame(&[b"PING"]),
                    frame(&[
                        b"XREADGROUP",
                        b"GROUP",
                        b"g",
                        b"c",
                        b"BLOCK",
                        b"0",
                        b"STREAMS",
                        key,
                        b">",
                    ]),
                ]
                .concat(),
            )
            .unwrap();
            assert_eq!(message(read, RespVersion::Resp2), b"+PONG\r\n");
        };
        for key in [
            b"del".as_slice(),
            b"multi",
            b"pipe",
            b"replace",
            b"expiry",
            b"cancel",
        ] {
            expect(
                &mut write,
                &[&[b"XGROUP", b"CREATE", key, b"g", b"0", b"MKSTREAM"]],
                b"+OK\r\n",
            );
        }
        park(&mut read, b"del");
        expect(&mut write, &[&[b"DEL", b"del"]], b":1\r\n");
        assert!(message(&mut read, RespVersion::Resp2).starts_with(b"-NOGROUP "));
        park(&mut read, b"multi");
        expect(
            &mut write,
            &[&[b"MULTI"], &[b"DEL", b"multi"], &[b"EXEC"]],
            b"+OK\r\n+QUEUED\r\n*1\r\n:1\r\n",
        );
        assert!(message(&mut read, RespVersion::Resp2).starts_with(b"-NOGROUP "));
        park(&mut read, b"pipe");
        expect(
            &mut write,
            &[
                &[b"SET", b"a", b"first"],
                &[b"DEL", b"pipe"],
                &[b"SET", b"b", b"last"],
            ],
            b"+OK\r\n:1\r\n+OK\r\n",
        );
        assert!(message(&mut read, RespVersion::Resp2).starts_with(b"-NOGROUP "));
        park(&mut read, b"replace");
        expect(&mut write, &[&[b"SET", b"replace", b"string"]], b"+OK\r\n");
        assert!(message(&mut read, RespVersion::Resp2).starts_with(b"-WRONGTYPE "));
        park(&mut read, b"expiry");
        expect(&mut write, &[&[b"PEXPIRE", b"expiry", b"50"]], b":1\r\n");
        assert!(message(&mut read, RespVersion::Resp2).starts_with(b"-NOGROUP "));
        park(&mut read, b"cancel");
        expect(
            &mut write,
            &[&[b"PEXPIRE", b"cancel", b"200"], &[b"PERSIST", b"cancel"]],
            b":1\r\n:1\r\n",
        );
        read.set_read_timeout(Some(Duration::from_millis(230)))
            .unwrap();
        let e = read.read(&mut [0u8; 1]).unwrap_err();
        assert!(matches!(
            e.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ));
        read.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        expect(
            &mut write,
            &[&[b"XADD", b"cancel", b"1-0", b"f", b"v"]],
            b"$3\r\n1-0\r\n",
        );
        assert!(message(&mut read, RespVersion::Resp2).starts_with(b"*1\r\n"));
    }
}

#[test]
fn exec_collections_publish_atomically_and_wake_the_list_waiter() {
    use std::time::Duration;
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let path = mode.map(|_| dir.0.as_path());
        let server = Server::start_mode(path, mode);
        let mut waiter = server.connect();
        let mut tx = server.connect();
        let mut view = server.connect();
        for c in [&mut waiter, &mut tx, &mut view] {
            expect(c, &[&[b"SELECT", b"4"]], b"+OK\r\n");
        }
        waiter
            .write_all(&[frame(&[b"PING"]), frame(&[b"BLPOP", b"ready", b"0"])].concat())
            .unwrap();
        assert_eq!(message(&mut waiter, RespVersion::Resp2), b"+PONG\r\n");

        expect(
            &mut tx,
            &[
                &[b"WATCH", b"guard"],
                &[b"MULTI"],
                &[b"RPUSH", b"ready", b"aborted"],
            ],
            b"+OK\r\n+OK\r\n+QUEUED\r\n",
        );
        expect(&mut view, &[&[b"SET", b"guard", b"changed"]], b"+OK\r\n");
        expect(&mut tx, &[&[b"EXEC"]], b"*-1\r\n");

        expect(
            &mut tx,
            &[
                &[b"MULTI"],
                &[b"LPUSH",b"ready",b"v"],
                &[b"HSET",b"hash",b"f",b"h"],
                &[b"HGET",b"hash",b"f"],
                &[b"GET",b"hash"],
                &[b"SADD",b"set",b"s"],
                &[b"ZADD",b"zset",b"1",b"z"],
                &[b"XGROUP",b"CREATE",b"stream",b"g",b"0",b"MKSTREAM"],
                &[b"XADD",b"stream",b"1-0",b"f",b"x"],
                &[b"SETBIT",b"bits",b"0",b"1"],
            ],
            b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n",
        );
        expect(
            &mut view,
            &[&[
                b"EXISTS", b"ready", b"hash", b"set", b"zset", b"stream", b"bits",
            ]],
            b":0\r\n",
        );
        waiter
            .set_read_timeout(Some(Duration::from_millis(25)))
            .unwrap();
        let e = waiter.read(&mut [0u8; 1]).unwrap_err();
        assert!(matches!(
            e.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        ));
        waiter
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();

        expect(
            &mut tx,
            &[&[b"EXEC"]],
            b"*9\r\n:1\r\n:1\r\n$1\r\nh\r\n-WRONGTYPE Operation against a key holding the wrong kind of value\r\n:1\r\n:1\r\n+OK\r\n$3\r\n1-0\r\n:0\r\n",
        );
        assert_eq!(
            message(&mut waiter, RespVersion::Resp2),
            b"*2\r\n$5\r\nready\r\n$1\r\nv\r\n"
        );
        if mode == Some("write") {
            expect(&mut view, &[&[b"NZSYNC"]], b"+OK\r\n");
        }
        drop((waiter, tx, view, server));
        if mode.is_some() {
            let reopened = Server::start_mode(path, mode);
            expect(
                &mut reopened.connect(),
                &[
                    &[b"SELECT", b"4"],
                    &[b"LLEN", b"ready"],
                    &[b"HGET", b"hash", b"f"],
                    &[b"SISMEMBER", b"set", b"s"],
                    &[b"ZSCORE", b"zset", b"z"],
                    &[b"XLEN", b"stream"],
                    &[b"GETBIT", b"bits", b"0"],
                ],
                b"+OK\r\n:0\r\n$1\r\nh\r\n:1\r\n$1\r\n1\r\n:1\r\n:1\r\n",
            );
        }
    }
}

#[test]
fn blocking_list_exec_never_parks_and_only_applies_successful_subcommands() {
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let path = mode.map(|_| dir.0.as_path());
        let server = Server::start_mode(path, mode);
        let mut conn = server.connect();
        let mut other = server.connect();
        // Indefinite timeout still returns immediately inside EXEC. Null bulk
        // for moves differs from the null array of an ordinary parked timeout.
        expect(&mut conn, &[
            &[b"MULTI"], &[b"BLPOP", b"empty", b"0"], &[b"BRPOP", b"empty", b"0"],
            &[b"BLMPOP", b"0", b"1", b"empty", b"LEFT"],
            &[b"BLMOVE", b"empty", b"dst", b"RIGHT", b"LEFT", b"0"],
            &[b"BRPOPLPUSH", b"empty", b"dst", b"0"], &[b"EXEC"], &[b"PING"],
        ], b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*5\r\n*-1\r\n*-1\r\n*-1\r\n$-1\r\n$-1\r\n+PONG\r\n");
        hello(&mut conn, RespVersion::Resp3);
        expect(
            &mut conn,
            &[
                &[b"MULTI"],
                &[b"BLPOP", b"empty", b"0"],
                &[b"BLMOVE", b"empty", b"dst", b"RIGHT", b"LEFT", b"0"],
                &[b"EXEC"],
            ],
            b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n_\r\n_\r\n",
        );
        expect(&mut conn, &[
            &[b"SET", b"bad", b"s"], &[b"MULTI"],
            &[b"RPUSH", b"src", b"a", b"b", b"c"],
            &[b"BLMOVE", b"src", b"bad", b"RIGHT", b"LEFT", b"0"],
            &[b"BRPOPLPUSH", b"src", b"dst", b"0"],
            &[b"BLMPOP", b"0", b"3", b"empty", b"src", b"dst", b"RIGHT", b"COUNT", b"2"],
            &[b"LRANGE", b"dst", b"0", b"-1"], &[b"EXEC"],
        ], b"+OK\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*5\r\n:3\r\n-WRONGTYPE Operation against a key holding the wrong kind of value\r\n$1\r\nc\r\n*2\r\n$3\r\nsrc\r\n*2\r\n$1\r\nb\r\n$1\r\na\r\n*1\r\n$1\r\nc\r\n");
        expect(
            &mut conn,
            &[
                &[b"WATCH", b"gate"],
                &[b"MULTI"],
                &[b"BLMOVE", b"dst", b"abort", b"LEFT", b"LEFT", b"0"],
            ],
            b"+OK\r\n+OK\r\n+QUEUED\r\n",
        );
        expect(&mut other, &[&[b"SET", b"gate", b"changed"]], b"+OK\r\n");
        expect(
            &mut conn,
            &[&[b"EXEC"], &[b"LLEN", b"dst"], &[b"LLEN", b"abort"]],
            b"_\r\n:1\r\n:0\r\n",
        );
        // This queue value alone must not wake the parked client. The cross-key
        // move must notify after commit, even without a queued push to "park".
        other.write_all(&frame(&[b"BLPOP", b"park", b"2"])).unwrap();
        expect(
            &mut conn,
            &[
                &[b"RPUSH", b"wake-src", b"v"],
                &[b"MULTI"],
                &[b"BLMOVE", b"wake-src", b"park", b"LEFT", b"RIGHT", b"0"],
                &[b"BLPOP", b"park", b"invalid-timeout"],
                &[b"PING"],
            ],
            b":1\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n",
        );
        expect(
            &mut conn,
            &[&[b"EXEC"]],
            b"*3\r\n$1\r\nv\r\n-ERR timeout is not a float or out of range\r\n+PONG\r\n",
        );
        assert_eq!(
            message(&mut other, RespVersion::Resp2),
            b"*2\r\n$4\r\npark\r\n$1\r\nv\r\n",
            "move never notified"
        );
        if mode == Some("write") {
            expect(&mut conn, &[&[b"NZSYNC"]], b"+OK\r\n");
        }
        drop((conn, other, server));
        if mode.is_some() {
            let reopened = Server::start_mode(path, mode);
            expect(
                &mut reopened.connect(),
                &[
                    &[b"LLEN", b"src"],
                    &[b"LRANGE", b"dst", b"0", b"-1"],
                    &[b"LLEN", b"abort"],
                ],
                b":0\r\n*1\r\n$1\r\nc\r\n:0\r\n",
            );
        }
    }
}

#[test]
fn stream_info_and_group_setid_share_the_durable_stream_state() {
    fn field<'a, 'b>(map: &'b Frame<'a>, name: &[u8]) -> &'b Frame<'a> {
        match map {
            Frame::Map(pairs) => pairs
                .iter()
                .find_map(|(k, v)| (*k == Frame::Bulk(name)).then_some(v))
                .unwrap(),
            Frame::Array(items) => items
                .as_chunks::<2>()
                .0
                .iter()
                .find_map(|[k, v]| (*k == Frame::Bulk(name)).then_some(v))
                .unwrap(),
            _ => panic!("expected field map, got {map:?}"),
        }
    }
    for v in [RespVersion::Resp2, RespVersion::Resp3] {
        let directory = Directory::new();
        {
            let server = Server::start_mode(Some(&directory.0), Some("sync"));
            let mut c = server.connect();
            hello(&mut c, v);
            expect(
                &mut c,
                &[
                    &[b"XADD", b"s", b"1-0", b"f", b"a"],
                    &[b"XADD", b"s", b"2-0", b"f", b"b"],
                    &[b"XADD", b"s", b"3-0", b"f", b"c"],
                    &[b"XGROUP", b"CREATE", b"s", b"g", b"0"],
                ],
                b"$3\r\n1-0\r\n$3\r\n2-0\r\n$3\r\n3-0\r\n+OK\r\n",
            );
            c.write_all(&frame(&[
                b"XREADGROUP",
                b"GROUP",
                b"g",
                b"c",
                b"COUNT",
                b"1",
                b"STREAMS",
                b"s",
                b">",
            ]))
            .unwrap();
            message(&mut c, v);
            expect(
                &mut c,
                &[
                    &[
                        b"XGROUP",
                        b"SETID",
                        b"s",
                        b"g",
                        b"2-0",
                        b"ENTRIESREAD",
                        b"2",
                    ],
                    &[b"XDEL", b"s", b"1-0"],
                    &[b"XGROUP", b"CREATECONSUMER", b"s", b"g", b"never"],
                ],
                b"+OK\r\n:1\r\n:1\r\n",
            );
        }
        let server = Server::start_mode(Some(&directory.0), Some("sync"));
        let mut c = server.connect();
        hello(&mut c, v);
        c.write_all(&frame(&[b"XINFO", b"GROUPS", b"s"])).unwrap();
        let wire = message(&mut c, v);
        let (Frame::Array(groups), _) = decode(&wire, v, Limits::default()).unwrap().unwrap()
        else {
            panic!("missing groups");
        };
        assert_eq!(
            field(&groups[0], b"last-delivered-id"),
            &Frame::Bulk(b"2-0")
        );
        assert_eq!(field(&groups[0], b"pending"), &Frame::Integer(1));
        assert_eq!(field(&groups[0], b"lag"), &Frame::Integer(1));
        c.write_all(&frame(&[b"XINFO", b"CONSUMERS", b"s", b"g"]))
            .unwrap();
        let wire = message(&mut c, v);
        let (Frame::Array(consumers), _) = decode(&wire, v, Limits::default()).unwrap().unwrap()
        else {
            panic!("missing consumers");
        };
        assert_eq!(field(&consumers[0], b"pending"), &Frame::Integer(1));
        assert_eq!(field(&consumers[1], b"inactive"), &Frame::Integer(-1));
        c.write_all(&frame(&[
            b"XINFO", b"STREAM", b"s", b"FULL", b"COUNT", b"1",
        ]))
        .unwrap();
        let wire = message(&mut c, v);
        let (stream, _) = decode(&wire, v, Limits::default()).unwrap().unwrap();
        assert_eq!(field(&stream, b"entries-added"), &Frame::Integer(3));
        assert_eq!(
            field(&stream, b"max-deleted-entry-id"),
            &Frame::Bulk(b"1-0")
        );
        assert_eq!(
            field(&stream, b"recorded-first-entry-id"),
            &Frame::Bulk(b"2-0")
        );
        assert!(matches!(field(&stream, b"entries"), Frame::Array(entries) if entries.len() == 1));
        assert!(matches!(field(&stream, b"groups"), Frame::Array(groups) if groups.len() == 1));
    }
}

#[test]
fn claim_options_commit_owner_time_count_and_cursor_together() {
    let dir = Directory::new();
    let path = Some(dir.0.as_path());
    {
        let server = Server::start_mode(path, Some("sync"));
        let mut conn = server.connect();
        expect(
            &mut conn,
            &[
                &[b"XGROUP", b"CREATE", b"s", b"g", b"0", b"MKSTREAM"],
                &[b"XADD", b"s", b"1-0", b"f", b"a"],
                &[
                    b"XCLAIM",
                    b"s",
                    b"g",
                    b"bob",
                    b"99999999",
                    b"1-0",
                    b"FORCE",
                    b"TIME",
                    b"0",
                    b"RETRYCOUNT",
                    b"7",
                    b"LASTID",
                    b"1-0",
                    b"JUSTID",
                ],
                &[
                    b"XCLAIM", b"s", b"g", b"bob", b"0", b"1-0", b"IDLE", b"5000", b"JUSTID",
                ],
                &[
                    b"XCLAIM", b"s", b"g", b"bob", b"0", b"1-0", b"TIME", b"0", b"JUSTID",
                ],
            ],
            b"+OK\r\n$3\r\n1-0\r\n*1\r\n$3\r\n1-0\r\n*1\r\n$3\r\n1-0\r\n*1\r\n$3\r\n1-0\r\n",
        );
    }
    let server = Server::start_mode(path, Some("sync"));
    let mut conn = server.connect();
    expect(&mut conn, &[
        &[b"XCLAIM", b"s", b"g", b"bob", b"100000", b"1-0", b"JUSTID"],
        &[b"XCLAIM", b"s", b"g", b"eve", b"0", b"1-0", b"RETRYCOUNT", b"999", b"BOGUS"],
        &[b"XPENDING", b"s", b"g"],
        &[b"XREADGROUP", b"GROUP", b"g", b"bob", b"STREAMS", b"s", b">"],
    ], b"*1\r\n$3\r\n1-0\r\n-ERR syntax error\r\n*4\r\n:1\r\n$3\r\n1-0\r\n$3\r\n1-0\r\n*1\r\n*2\r\n$3\r\nbob\r\n$1\r\n1\r\n*-1\r\n");
}

#[test]
#[cfg(feature = "vector")]
fn exec_vector_reads_see_staged_writes_and_reopen() {
    let dir = Directory::new();
    let path = Some(dir.0.as_path());
    for (ver, inserted) in [
        (RespVersion::Resp2, ":1\r\n"),
        (RespVersion::Resp3, "#t\r\n"),
    ] {
        {
            let server = Server::start_mode(path, Some("sync"));
            let mut conn = server.connect();
            hello(&mut conn, ver);
            expect(&mut conn, &[
                &[b"DEL", b"v"],
                &[b"MULTI"],
                &[b"VADD", b"v", b"VALUES", b"2", b"1", b"0", b"m"],
                &[b"VDIM", b"v"],
                &[b"VSIM", b"v", b"VALUES", b"2", b"1", b"0"],
                &[b"EXEC"],
            ], format!(":{}\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n{inserted}:2\r\n*1\r\n$1\r\nm\r\n", i64::from(ver == RespVersion::Resp3)).as_bytes());
        }
        let server = Server::start_mode(path, Some("sync"));
        expect(&mut server.connect(), &[&[b"VCARD", b"v"]], b":1\r\n");
    }
}

#[test]
fn stream_ackdel_and_delete_policies_survive_atomic_reopen() {
    let dir = Directory::new();
    let path = Some(dir.0.as_path());
    {
        let server = Server::start_mode(path, Some("sync"));
        let mut c = server.connect();
        expect(&mut c, &[
            &[b"XGROUP", b"CREATE", b"s", b"g", b"0", b"MKSTREAM"],
            &[b"XGROUP", b"CREATE", b"s", b"h", b"0"],
            &[b"XADD", b"s", b"1-0", b"f", b"a"],
            &[b"XADD", b"s", b"2-0", b"f", b"b"],
            &[b"XCLAIM", b"s", b"g", b"c", b"0", b"1-0", b"2-0", b"FORCE", b"JUSTID"],
            &[b"MULTI"],
            &[b"XACKDEL", b"s", b"g", b"ACKED", b"IDS", b"1", b"1-0"],
            &[b"XDELEX", b"s", b"DELREF", b"IDS", b"2", b"2-0", b"2-0"],
            &[b"EXEC"],
        ], b"+OK\r\n+OK\r\n$3\r\n1-0\r\n$3\r\n2-0\r\n*2\r\n$3\r\n1-0\r\n$3\r\n2-0\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n*1\r\n:2\r\n*2\r\n:1\r\n:-1\r\n");
    }
    let server = Server::start_mode(path, Some("sync"));
    let mut c = server.connect();
    expect(
        &mut c,
        &[
            &[b"XLEN", b"s"],
            &[b"XACK", b"s", b"g", b"1-0", b"2-0"],
            &[b"XDELEX", b"s", b"ACKED", b"IDS", b"1", b"1-0"],
            &[b"XGROUP", b"SETID", b"s", b"g", b"$"],
            &[b"XGROUP", b"SETID", b"s", b"h", b"$"],
            &[b"XDELEX", b"s", b"ACKED", b"IDS", b"1", b"1-0"],
            &[b"XLEN", b"s"],
        ],
        b":1\r\n:0\r\n*1\r\n:2\r\n+OK\r\n+OK\r\n*1\r\n:1\r\n:0\r\n",
    );
}

#[test]
fn blmovem_exactly_preserves_fifo_among_eligible_waiters_and_reopens() {
    use std::io::Write;
    let dir = Directory::new();
    let path = Some(dir.0.as_path());
    {
        let server = Server::start_mode(path, Some("sync"));
        let mut exact = server.connect();
        let mut single = server.connect();
        let mut producer = server.connect();
        let read = |c: &mut std::net::TcpStream, expected: &[u8]| {
            let mut got = vec![0; expected.len()];
            c.read_exact(&mut got).unwrap();
            assert_eq!(got, expected);
        };
        expect(
            &mut producer,
            &[
                &[b"RPUSH", b"src", b"first"],
                &[b"MULTI"],
                &[
                    b"BLMOVEM", b"src", b"dest", b"LEFT", b"LEFT", b"0", b"EXACTLY", b"2", b"OBO",
                ],
                &[b"EXEC"],
                &[b"LLEN", b"src"],
                &[b"LLEN", b"dest"],
            ],
            b":1\r\n+OK\r\n+QUEUED\r\n*1\r\n*-1\r\n:1\r\n:0\r\n",
        );
        exact
            .write_all(&super::frame(&[
                b"BLMOVEM", b"src", b"dest", b"LEFT", b"LEFT", b"3", b"EXACTLY", b"2", b"OBO",
            ]))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        // A 2-element waiter must not prevent an eligible 1-element pop.
        expect(
            &mut single,
            &[&[b"BLPOP", b"src", b"0.5"]],
            b"*2\r\n$3\r\nsrc\r\n$5\r\nfirst\r\n",
        );
        expect(&mut producer, &[&[b"RPUSH", b"src", b"a", b"b"]], b":2\r\n");
        read(&mut exact, b"*2\r\n$1\r\nb\r\n$1\r\na\r\n");
    }
    let server = Server::start_mode(path, Some("sync"));
    expect(&mut server.connect(), &[
        &[b"LLEN", b"src"],
        &[b"LRANGE", b"dest", b"0", b"-1"],
        &[b"BLMOVEM", b"dest", b"dest", b"RIGHT", b"LEFT", b"1", b"COUNT", b"9", b"BULK"],
        &[b"LRANGE", b"dest", b"0", b"-1"],
    ], b":0\r\n*2\r\n$1\r\nb\r\n$1\r\na\r\n*2\r\n$1\r\nb\r\n$1\r\na\r\n*2\r\n$1\r\nb\r\n$1\r\na\r\n");
}

#[test]
fn standalone_list_moves_share_atomic_exec_semantics() {
    let dir = Directory::new();
    let path = Some(dir.0.as_path());
    {
        let server = Server::start_mode(path, Some("sync"));
        let mut c = server.connect();
        expect(&mut c, &[
            &[b"LMOVE", b"src", b"d", b"LEFT", b"LEFT"],
            &[b"LMOVEM", b"src", b"d", b"LEFT", b"LEFT"],
            &[b"RPUSH", b"src", b"a", b"b", b"c"],
            &[b"LMOVEM", b"src", b"d", b"RIGHT", b"LEFT", b"EXACTLY", b"4", b"BULK"],
            &[b"LMOVEM", b"src", b"d", b"RIGHT", b"LEFT", b"EXACTLY", b"2", b"BULK"],
            &[b"MULTI"],
            &[b"RPOPLPUSH", b"src", b"d"],
            &[b"LMOVE", b"d", b"d", b"RIGHT", b"LEFT"],
            &[b"EXEC"],
        ], b"$-1\r\n*-1\r\n:3\r\n*-1\r\n*2\r\n$1\r\nb\r\n$1\r\nc\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n$1\r\na\r\n$1\r\nc\r\n");
    }
    let server = Server::start_mode(path, Some("sync"));
    expect(
        &mut server.connect(),
        &[&[b"LLEN", b"src"], &[b"LRANGE", b"d", b"0", b"-1"]],
        b":0\r\n*3\r\n$1\r\nc\r\n$1\r\na\r\n$1\r\nb\r\n",
    );
}

#[test]
fn exec_deadlines_are_visible_watchable_and_durable() {
    for mode in [None, Some("write"), Some("sync")] {
        let dir = Directory::new();
        let path = mode.map(|_| dir.0.as_path());
        let server = Server::start_mode(path, mode);
        for v in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut tx = server.connect();
            let mut observer = server.connect();
            hello(&mut tx, v);
            hello(&mut observer, v);
            expect(
                &mut tx,
                &[&[b"SET", b"a", b"old"], &[b"SET", b"b", b"old"]],
                b"+OK\r\n+OK\r\n",
            );
            expect(&mut observer, &[&[b"WATCH", b"a"]], b"+OK\r\n");
            for args in [
                &[b"MULTI".as_slice()][..],
                &[b"PEXPIRE", b"a", b"12345", b"NX"],
                &[b"PTTL", b"a"],
                &[b"PEXPIRE", b"a", b"12345", b"GT"],
                &[b"GETEX", b"a", b"PERSIST"],
                &[b"PERSIST", b"a"],
                &[b"EXPIREAT", b"a", b"2000000000"],
                &[b"PEXPIRETIME", b"a"],
                &[b"GETEX", b"b", b"PXAT", b"1"],
                &[b"EXISTS", b"b"],
                &[b"SET", b"b", b"new"],
                &[b"EXPIRE", b"b", b"0"],
                &[b"EXISTS", b"b"],
            ] {
                expect(
                    &mut tx,
                    &[args],
                    if args[0] == b"MULTI" {
                        b"+OK\r\n"
                    } else {
                        b"+QUEUED\r\n"
                    },
                );
            }
            expect(&mut tx, &[&[b"EXEC"]], b"*12\r\n:1\r\n:12345\r\n:0\r\n$3\r\nold\r\n:0\r\n:1\r\n:2000000000000\r\n$3\r\nold\r\n:0\r\n+OK\r\n:1\r\n:0\r\n");
            expect(
                &mut observer,
                &[&[b"MULTI"], &[b"PING"]],
                b"+OK\r\n+QUEUED\r\n",
            );
            expect(
                &mut observer,
                &[&[b"EXEC"]],
                if v == RespVersion::Resp2 {
                    b"*-1\r\n"
                } else {
                    b"_\r\n"
                },
            );
        }
        if mode == Some("write") {
            expect(&mut server.connect(), &[&[b"NZSYNC"]], b"+OK\r\n");
        }
        drop(server);
        if mode.is_some() {
            let reopened = Server::start_mode(path, mode);
            expect(
                &mut reopened.connect(),
                &[&[b"PEXPIRETIME", b"a"], &[b"GET", b"a"], &[b"EXISTS", b"b"]],
                b":2000000000000\r\n$3\r\nold\r\n:0\r\n",
            );
        }
    }
}

#[test]
fn selected_database_limits_and_cross_database_exec_are_connection_local_and_durable() {
    for count in [None, Some("23")] {
        let dir = Directory::new();
        let upper = count.unwrap_or("16").parse::<usize>().unwrap();
        let last = (upper - 1).to_string();
        let invalid = upper.to_string();
        let server = Server::with_databases(Some(&dir.0), Some("sync"), count);
        for ver in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut c = server.connect();
            hello(&mut c, ver);
            let setting = format!(
                "{}\r\n$9\r\ndatabases\r\n$2\r\n{upper}\r\n",
                if ver == RespVersion::Resp3 {
                    "%1"
                } else {
                    "*2"
                }
            );
            expect(
                &mut c,
                &[&[b"CONFIG", b"GET", b"D?TABA*"]],
                setting.as_bytes(),
            );
            expect(&mut c, &[
                &[b"MULTI"], &[b"SET", b"a", b"zero"], &[b"SELECT", last.as_bytes()],
                &[b"SET", b"a", b"last"], &[b"SELECT", invalid.as_bytes()], &[b"GET", b"a"],
                &[b"EXEC"], &[b"GET", b"a"], &[b"SELECT", b"0"], &[b"GET", b"a"],
            ], b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*5\r\n+OK\r\n+OK\r\n+OK\r\n-ERR DB index is out of range\r\n$4\r\nlast\r\n$4\r\nlast\r\n+OK\r\n$4\r\nzero\r\n");
            expect(
                &mut c,
                &[
                    &[b"WATCH", b"a"],
                    &[b"MULTI"],
                    &[b"SELECT", last.as_bytes()],
                ],
                b"+OK\r\n+OK\r\n+QUEUED\r\n",
            );
            expect(
                &mut server.connect(),
                &[&[b"SET", b"a", b"changed"]],
                b"+OK\r\n",
            );
            expect(
                &mut c,
                &[&[b"EXEC"]],
                if ver == RespVersion::Resp2 {
                    b"*-1\r\n"
                } else {
                    b"_\r\n"
                },
            );
            expect(&mut c, &[&[b"GET", b"a"]], b"$7\r\nchanged\r\n");
        }
        drop(server);
        let server = Server::with_databases(Some(&dir.0), Some("sync"), count);
        expect(
            &mut server.connect(),
            &[
                &[b"GET", b"a"],
                &[b"SELECT", last.as_bytes()],
                &[b"GET", b"a"],
            ],
            b"$7\r\nchanged\r\n+OK\r\n$4\r\nlast\r\n",
        );
    }
}

#[test]
#[cfg(feature = "replication")]
fn malformed_replication_commands_preserve_the_client_and_listener() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut client = server.connect();
        hello(&mut client, version);
        expect(&mut client,
            &[&[b"PSYNC"],&[b"PING"],&[b"PSYNC",b"?"],&[b"PTTL",b"missing"],&[b"SYNC",b"extra"],&[b"PING"]],
            b"-ERR wrong number of arguments for 'psync' command\r\n+PONG\r\n-ERR wrong number of arguments for 'psync' command\r\n:-2\r\n-ERR wrong number of arguments for 'sync' command\r\n+PONG\r\n");
        expect(&mut server.connect(), &[&[b"PING"]], b"+PONG\r\n");
    }
}
