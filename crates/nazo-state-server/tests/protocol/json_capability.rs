use super::vector_capability::{contains_pair, request};
use super::{Frame, Limits, RespVersion, Server, decode, expect, hello};
use std::collections::BTreeSet;

#[test]
fn json_capability_discovery_covers_every_documented_command() {
    let documents: serde_json::Value =
        serde_json::from_str(include_str!("../../src/commands/documentation.json")).unwrap();
    let expected: BTreeSet<Vec<u8>> = documents
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, row)| row["module"] == "ReJSON")
        .map(|(name, _)| name.as_bytes().to_vec())
        .collect();
    assert_eq!(expected.len(), 25);
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        let reply = request(
            &mut socket,
            version,
            &[b"COMMAND", b"LIST", b"FILTERBY", b"MODULE", b"ReJSON"],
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
            if cfg!(feature = "json") {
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
            assert_eq!(matches!(&rows[0], Frame::Array(_)), cfg!(feature = "json"));
            let reply = request(&mut socket, version, &[b"COMMAND", b"DOCS", name]);
            let count = match decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0
            {
                Frame::Map(rows) => rows.len(),
                Frame::Array(rows) => rows.len() / 2,
                other => panic!("invalid COMMAND DOCS: {other:?}"),
            };
            assert_eq!(count, usize::from(cfg!(feature = "json")));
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
                .any(|row| contains_pair(row, b"name", b"ReJSON")),
            cfg!(feature = "json")
        );
    }
}

#[cfg(not(feature = "json"))]
#[test]
fn json_capability_absence_rejects_direct_transaction_and_lua_routes() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        expect(
            &mut socket,
            &[&[b"FLUSHDB"], &[b"SET", b"ordinary", b"kept"]],
            b"+OK\r\n+OK\r\n",
        );
        let commands: &[&[&[u8]]] = &[
            &[b"jSoN.SeT", b"blocked", b"$", b"{\"n\":1}"],
            &[
                b"JSON.MSET",
                b"ordinary",
                b"$",
                b"1",
                b"blocked",
                b"$",
                b"2",
            ],
            &[b"JSON.GET", b"ordinary", b"$"],
            &[b"JSON.DEBUG", b"MEMORY", b"ordinary"],
        ];
        for command in commands {
            let reply = request(&mut socket, version, command);
            assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
            expect(
                &mut socket,
                &[&[b"MULTI"], &[b"SET", b"json-queued-never", b"never"]],
                b"+OK\r\n+QUEUED\r\n",
            );
            let reply = request(&mut socket, version, command);
            assert_eq!(reply, b"-ERR command not supported in MULTI\r\n");
            let reply = request(&mut socket, version, &[b"EXEC"]);
            assert!(reply.starts_with(b"-EXECABORT"), "{reply:?}");
            expect(
                &mut socket,
                &[&[b"EXISTS", b"json-queued-never"]],
                b":0\r\n",
            );
        }
        // Lua's cjson library is independent of RedisJSON. Combined builds may
        // also exclude Lua, so discover that capability before using its entry.
        let info = request(&mut socket, version, &[b"COMMAND", b"INFO", b"EVAL"]);
        let Frame::Array(rows) = decode(&info, version, Limits::default())
            .unwrap()
            .unwrap()
            .0
        else {
            panic!("COMMAND INFO is not an array");
        };
        if matches!(rows.first(), Some(Frame::Array(_))) {
            let reply = request(
                &mut socket,
                version,
                &[
                    b"EVAL",
                    b"return redis.call('JSON.SET','blocked','$','1')",
                    b"0",
                ],
            );
            assert!(reply.starts_with(b"-ERR"), "{reply:?}");
            assert!(String::from_utf8_lossy(&reply).contains("Unknown Redis command"));
            let reply = request(
                &mut socket,
                version,
                &[b"EVAL", b"return cjson.encode({answer=42})", b"0"],
            );
            assert_eq!(reply, b"$13\r\n{\"answer\":42}\r\n");
        }
        expect(
            &mut socket,
            &[&[b"GET", b"ordinary"], &[b"EXISTS", b"blocked"], &[b"PING"]],
            b"$4\r\nkept\r\n:0\r\n+PONG\r\n",
        );
    }
}

#[cfg(feature = "search")]
#[test]
fn json_capability_search_dependency_keeps_json_projection_in_exec() {
    const {
        assert!(
            cfg!(feature = "json"),
            "Search must also enable the service JSON entry points"
        )
    };
    let server = Server::start(None);
    let mut socket = server.connect();
    expect(&mut socket, &[
        &[b"FT.CREATE", b"json-index", b"ON", b"JSON", b"PREFIX", b"1", b"doc:", b"SCHEMA", b"$.n", b"AS", b"n", b"NUMERIC"],
        &[b"MULTI"],
        &[b"JSON.SET", b"doc:1", b"$", b"{\"n\":3}"],
        &[b"FT.SEARCH", b"json-index", b"@n:[2 4]", b"NOCONTENT"],
        &[b"JSON.GET", b"doc:1", b"$.n"],
        &[b"EXEC"],
    ], b"+OK\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n+OK\r\n*2\r\n:1\r\n$5\r\ndoc:1\r\n$3\r\n[3]\r\n");
}
