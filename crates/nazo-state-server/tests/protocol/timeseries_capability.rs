use super::vector_capability::{contains_pair, request};
use super::{Frame, Limits, RespVersion, Server, decode, expect, hello};
use std::collections::BTreeSet;

#[test]
fn timeseries_capability_inventory_matches_its_documented_module() {
    let documents: serde_json::Value =
        serde_json::from_str(include_str!("../../src/commands/documentation.json")).unwrap();
    let expected: BTreeSet<Vec<u8>> = documents
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, row)| row["module"] == "timeseries")
        .map(|(name, _)| name.as_bytes().to_vec())
        .collect();
    assert_eq!(expected.len(), 23);
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        let reply = request(
            &mut socket,
            version,
            &[b"COMMAND", b"LIST", b"FILTERBY", b"MODULE", b"timeseries"],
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
                name.to_ascii_lowercase()
            })
            .collect();
        assert_eq!(
            actual,
            if cfg!(feature = "timeseries") {
                expected.clone()
            } else {
                BTreeSet::new()
            }
        );
        for name in &expected {
            let reply = request(&mut socket, version, &[b"COMMAND", b"INFO", name]);
            let Frame::Array(rows) = decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0
            else {
                panic!("COMMAND INFO is not an array");
            };
            assert_eq!(rows.len(), 1);
            assert_eq!(
                matches!(&rows[0], Frame::Array(_)),
                cfg!(feature = "timeseries")
            );
            let reply = request(&mut socket, version, &[b"COMMAND", b"DOCS", name]);
            let count = match decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0
            {
                Frame::Map(rows) => rows.len(),
                Frame::Array(rows) => rows.len() / 2,
                other => panic!("invalid command docs: {other:?}"),
            };
            assert_eq!(count, usize::from(cfg!(feature = "timeseries")));
        }
        let reply = request(&mut socket, version, &[b"MODULE", b"LIST"]);
        let Frame::Array(modules) = decode(&reply, version, Limits::default())
            .unwrap()
            .unwrap()
            .0
        else {
            panic!("MODULE LIST is not an array");
        };
        assert_eq!(
            modules
                .iter()
                .any(|row| contains_pair(row, b"name", b"timeseries")),
            cfg!(feature = "timeseries")
        );
        assert_eq!(
            modules
                .iter()
                .any(|row| contains_pair(row, b"name", b"search")),
            cfg!(feature = "search")
        );
        // XREAD shares its wait broker with TS.READ. Its route stays available.
        expect(
            &mut socket,
            &[
                &[b"XADD", b"ordinary-stream", b"1-0", b"field", b"value"],
                &[b"XREAD", b"STREAMS", b"ordinary-stream", b"0-0"],
            ],
            if version == RespVersion::Resp2 {
                b"$3\r\n1-0\r\n*1\r\n*2\r\n$15\r\nordinary-stream\r\n*1\r\n*2\r\n$3\r\n1-0\r\n*2\r\n$5\r\nfield\r\n$5\r\nvalue\r\n"
            } else {
                b"$3\r\n1-0\r\n%1\r\n$15\r\nordinary-stream\r\n*1\r\n*2\r\n$3\r\n1-0\r\n*2\r\n$5\r\nfield\r\n$5\r\nvalue\r\n"
            },
        );
        expect(&mut socket, &[&[b"DEL", b"ordinary-stream"]], b":1\r\n");
    }
}

#[cfg(feature = "timeseries")]
#[test]
fn timeseries_capability_keeps_compaction_atomic_in_multi() {
    let server = Server::start(None);
    let mut socket = server.connect();
    expect(&mut socket, &[
        &[b"TS.CREATE", b"source"], &[b"TS.CREATE", b"sum"],
        &[b"TS.CREATERULE", b"source", b"sum", b"AGGREGATION", b"SUM", b"10"],
        &[b"MULTI"], &[b"TS.ADD", b"source", b"1", b"2"],
        &[b"TS.ADD", b"source", b"2", b"4"], &[b"TS.ADD", b"source", b"11", b"6"],
        &[b"EXEC"], &[b"TS.RANGE", b"sum", b"-", b"+"],
    ], b"+OK\r\n+OK\r\n+OK\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n:1\r\n:2\r\n:11\r\n*1\r\n*2\r\n:0\r\n+6\r\n");
}

#[cfg(not(feature = "timeseries"))]
#[test]
fn timeseries_capability_absence_rejects_every_execution_entry() {
    let server = Server::start(None);
    let mut socket = server.connect();
    for command in [
        &[b"TS.CREATE".as_slice(), b"blocked"][..],
        &[b"TS.READ", b"blocked", b"-", b"BLOCK", b"1", b"1"],
        &[b"TS.QUERYINDEX", b"label=value"],
        &[b"TIMESERIES.REFRESHCLUSTER"],
    ] {
        let reply = request(&mut socket, RespVersion::Resp2, command);
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
    }
    expect(&mut socket, &[&[b"MULTI"]], b"+OK\r\n");
    let reply = request(&mut socket, RespVersion::Resp2, &[b"TS.CREATE", b"blocked"]);
    assert_eq!(reply, b"-ERR command not supported in MULTI\r\n");
    let reply = request(&mut socket, RespVersion::Resp2, &[b"EXEC"]);
    assert!(reply.starts_with(b"-EXECABORT"), "{reply:?}");
    let reply = request(
        &mut socket,
        RespVersion::Resp2,
        &[
            b"EVAL",
            b"return redis.call('TS.CREATE', KEYS[1])",
            b"1",
            b"blocked",
        ],
    );
    assert!(reply.starts_with(b"-ERR"), "{reply:?}");
    if cfg!(feature = "lua") {
        assert!(String::from_utf8_lossy(&reply).contains("Unknown Redis command"));
    } else {
        assert!(reply.starts_with(b"-ERR unknown command '"));
    }
    expect(
        &mut socket,
        &[&[b"EXISTS", b"blocked"], &[b"PING"]],
        b":0\r\n+PONG\r\n",
    );
}

#[cfg(not(feature = "timeseries"))]
#[test]
fn timeseries_disabled_private_peer_marker_is_terminal_directly_and_in_multi() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        let command = [
            b"TS._LOCAL".as_slice(),
            b"1",
            b"5000",
            b"TS.MGET",
            b"FILTER",
            b"site=remote",
        ];
        let disabled = b"-NAZOTS_DISABLED Time-series capability is unavailable in this build\r\n";
        assert_eq!(request(&mut socket, version, &command), disabled);
        assert_eq!(request(&mut socket, version, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(request(&mut socket, version, &command), disabled);
        assert_eq!(
            request(&mut socket, version, &[b"EXEC"]),
            b"-EXECABORT Transaction discarded because of previous errors.\r\n",
        );
        assert_eq!(request(&mut socket, version, &[b"PING"]), b"+PONG\r\n");
    }
}
