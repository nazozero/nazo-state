use super::vector_capability::{contains_pair, request};
use super::{Frame, Limits, RespVersion, Server, decode, expect, hello};
use std::collections::BTreeSet;

#[test]
fn search_capability_inventory_matches_its_documented_module() {
    let documents: serde_json::Value =
        serde_json::from_str(include_str!("../../src/commands/documentation.json")).unwrap();
    let expected: BTreeSet<Vec<u8>> = documents
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, row)| row["module"] == "search")
        .map(|(name, _)| name.as_bytes().to_vec())
        .collect();
    assert_eq!(expected.len(), 125);
    // The captured module also documents its two Cluster-only commands.
    // Check their absence individually when only local Search is compiled.
    let enabled = |name: &[u8]| {
        cfg!(feature = "search")
            && (cfg!(feature = "cluster")
                || (name != b"search.clusterinfo" && name != b"search.clusterrefresh"))
    };
    let exposed: BTreeSet<Vec<u8>> = expected
        .iter()
        .filter(|name| enabled(name))
        .cloned()
        .collect();
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        let reply = request(
            &mut socket,
            version,
            &[b"COMMAND", b"LIST", b"FILTERBY", b"MODULE", b"search"],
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
        assert_eq!(actual, exposed);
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
            assert_eq!(matches!(&rows[0], Frame::Array(_)), enabled(name));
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
            assert_eq!(count, usize::from(enabled(name)));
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
                .any(|row| contains_pair(row, b"name", b"search")),
            cfg!(feature = "search")
        );
    }
}

#[cfg(feature = "search")]
#[test]
fn search_capability_keeps_hash_projection_and_atomic_command_scopes() {
    let server = Server::start(None);
    let mut socket = server.connect();
    expect(
        &mut socket,
        &[
            &[
                b"FT.CREATE",
                b"numbers",
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                b"doc:",
                b"SCHEMA",
                b"n",
                b"NUMERIC",
            ],
            &[b"MULTI"],
            &[b"HSET", b"doc:1", b"n", b"3"],
            &[b"FT.SEARCH", b"numbers", b"@n:[2 4]", b"NOCONTENT"],
            &[b"EXEC"],
            &[b"FT.SUGADD", b"suggestions", b"hello", b"1"],
            &[b"FT.SUGLEN", b"suggestions"],
        ],
        b"+OK\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n:1\r\n*2\r\n:1\r\n$5\r\ndoc:1\r\n:1\r\n:1\r\n",
    );
}

#[cfg(not(feature = "search"))]
#[test]
fn search_capability_absence_rejects_public_private_and_atomic_routes() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        expect(&mut socket, &[&[b"FLUSHDB"]], b"+OK\r\n");
        let commands: &[&[&[u8]]] = &[
            &[b"FT.CREATE", b"blocked", b"SCHEMA", b"n", b"NUMERIC"],
            &[b"FT.SEARCH", b"blocked", b"*"],
            &[b"FT.SUGADD", b"blocked", b"hello", b"1"],
            &[b"FT.CONFIG", b"GET", b"*"],
            &[b"SEARCH.CLUSTERINFO"],
            &[b"SEARCH.CLUSTERREFRESH"],
            &[b"_FT._LOCAL", b"blocked"],
            &[b"_FT._QUERY", b"blocked"],
        ];
        for command in commands {
            let reply = request(&mut socket, version, command);
            assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
            let unavailable = reply;
            expect(&mut socket, &[&[b"MULTI"]], b"+OK\r\n");
            let reply = request(&mut socket, version, command);
            assert_eq!(reply, unavailable);
            let reply = request(&mut socket, version, &[b"EXEC"]);
            assert!(reply.starts_with(b"-EXECABORT"), "{reply:?}");
        }
        // These operations do not need a query engine when no catalog exists.
        expect(
            &mut socket,
            &[
                &[b"HSET", b"ordinary", b"field", b"value"],
                &[b"HGET", b"ordinary", b"field"],
                &[b"COPY", b"ordinary", b"copy"],
                &[b"RENAME", b"copy", b"renamed"],
                &[b"HGET", b"renamed", b"field"],
                &[b"EXISTS", b"blocked"],
            ],
            b":1\r\n$5\r\nvalue\r\n:1\r\n+OK\r\n$5\r\nvalue\r\n:0\r\n",
        );
        // Respect an independently absent Lua capability in combined builds.
        let eval = request(&mut socket, version, &[b"COMMAND", b"INFO", b"EVAL"]);
        let Frame::Array(rows) = decode(&eval, version, Limits::default())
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
                    b"return redis.call('FT.SEARCH','blocked','*')",
                    b"0",
                ],
            );
            assert!(reply.starts_with(b"-ERR"), "{reply:?}");
            assert!(String::from_utf8_lossy(&reply).contains("Unknown Redis command"));
        }
    }
}

#[cfg(feature = "search")]
#[test]
fn legacy_search_public_metadata_and_exec_errors_match_redis() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        let mut req = |args: &[&[u8]]| request(&mut socket, version, args);
        let info = req(&[b"COMMAND", b"INFO", b"FT.GET", b"FT.MGET", b"FT.DEL"]);
        let Frame::Array(rows) = decode(&info, version, Limits::default())
            .unwrap()
            .unwrap()
            .0
        else {
            panic!("invalid legacy command metadata");
        };
        for row in rows {
            let Frame::Array(fields) = row else {
                panic!("invalid command row")
            };
            assert_eq!(fields[1], Frame::Integer(-1));
        }
        for sub in [b"GETKEYS".as_slice(), b"GETKEYSANDFLAGS"] {
            for command in [b"FT.GET".as_slice(), b"FT.DEL"] {
                assert_eq!(
                    req(&[b"COMMAND", sub, command]),
                    b"-ERR Invalid arguments specified for command\r\n"
                );
                assert_eq!(
                    req(&[b"COMMAND", sub, command, b"idx"]),
                    b"-ERR Invalid arguments specified for command\r\n"
                );
            }
            assert_eq!(
                req(&[b"COMMAND", sub, b"FT.MGET", b"idx", b"one", b"two"]),
                b"-ERR The command has no key arguments\r\n"
            );
        }
        assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
        assert_eq!(req(&[b"FT.GET"]), b"+QUEUED\r\n");
        assert_eq!(req(&[b"FT.MGET", b"idx"]), b"+QUEUED\r\n");
        assert_eq!(req(&[b"FT.SYNADD"]), b"+QUEUED\r\n");
        assert_eq!(req(&[b"EXEC"]), b"*3\r\n-ERR wrong number of arguments for 'FT.GET' command\r\n-ERR wrong number of arguments for 'FT.MGET' command\r\n-No longer supported, use FT.SYNUPDATE\r\n");
        assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
    }
}
