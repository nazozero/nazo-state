use super::vector_capability::{contains_pair, request};
use super::{Frame, Limits, RespVersion, Server, decode, expect, hello};
use std::collections::BTreeSet;

#[test]
fn probabilistic_capability_inventory_matches_its_documented_module() {
    let documents: serde_json::Value =
        serde_json::from_str(include_str!("../../src/commands/documentation.json")).unwrap();
    let expected: BTreeSet<Vec<u8>> = documents
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, row)| row["module"] == "bf")
        .map(|(name, _)| name.as_bytes().to_vec())
        .collect();
    assert_eq!(expected.len(), 52);
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        let reply = request(
            &mut socket,
            version,
            &[b"COMMAND", b"LIST", b"FILTERBY", b"MODULE", b"bf"],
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
            if cfg!(feature = "probabilistic") {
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
                cfg!(feature = "probabilistic")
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
            assert_eq!(count, usize::from(cfg!(feature = "probabilistic")));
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
            modules.iter().any(|row| contains_pair(row, b"name", b"bf")),
            cfg!(feature = "probabilistic")
        );
        let reply = request(
            &mut socket,
            version,
            &[b"TOPK._ADD_SEEDED", b"hidden", b"1", b"member"],
        );
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
    }
}

#[test]
fn probabilistic_capability_keeps_hyperloglog_sorted_merges_and_search_numeric_fields() {
    let server = Server::start(None);
    let mut socket = server.connect();
    expect(
        &mut socket,
        &[
            &[b"PFADD", b"hll", b"a", b"b", b"a"],
            &[b"PFCOUNT", b"hll"],
            &[b"ZADD", b"first", b"1", b"a"],
            &[b"ZADD", b"second", b"2", b"a"],
            &[b"MULTI"],
            &[b"ZUNIONSTORE", b"merged", b"2", b"first", b"second"],
            &[b"EXEC"],
            &[b"ZSCORE", b"merged", b"a"],
        ],
        b":1\r\n:2\r\n:1\r\n:1\r\n+OK\r\n+QUEUED\r\n*1\r\n:1\r\n$1\r\n3\r\n",
    );
    #[cfg(feature = "search")]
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
            &[b"HSET", b"doc:1", b"n", b"3"],
            &[b"FT.SEARCH", b"numbers", b"@n:[2 4]", b"NOCONTENT"],
        ],
        b"+OK\r\n:1\r\n*2\r\n:1\r\n$5\r\ndoc:1\r\n",
    );
}

#[cfg(not(feature = "probabilistic"))]
#[test]
fn probabilistic_capability_absence_rejects_each_family_and_execution_entry() {
    let server = Server::start(None);
    let mut socket = server.connect();
    let commands: &[&[&[u8]]] = &[
        &[b"BF.ADD", b"blocked", b"member"],
        &[b"CF.ADD", b"blocked", b"member"],
        &[b"CMS.INITBYDIM", b"blocked", b"16", b"3"],
        &[b"TOPK.RESERVE", b"blocked", b"3"],
        &[b"TDIGEST.CREATE", b"blocked"],
    ];
    for command in commands {
        let reply = request(&mut socket, RespVersion::Resp2, command);
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
        let unavailable = reply;
        expect(&mut socket, &[&[b"MULTI"]], b"+OK\r\n");
        let reply = request(&mut socket, RespVersion::Resp2, command);
        assert_eq!(reply, unavailable);
        let reply = request(&mut socket, RespVersion::Resp2, &[b"EXEC"]);
        assert!(reply.starts_with(b"-EXECABORT"), "{reply:?}");
        let mut script: Vec<&[u8]> = vec![b"EVAL", b"return redis.call(table.unpack(ARGV))", b"0"];
        script.extend_from_slice(command);
        let reply = request(&mut socket, RespVersion::Resp2, &script);
        assert!(reply.starts_with(b"-ERR"), "{reply:?}");

        let expected = if cfg!(feature = "lua") {
            b"-ERR Unknown Redis command called from script".as_slice()
        } else {
            b"-ERR unknown command 'EVAL'"
        };
        assert!(reply.starts_with(expected), "{reply:?}");
    }
    expect(
        &mut socket,
        &[&[b"EXISTS", b"blocked"], &[b"PING"]],
        b":0\r\n+PONG\r\n",
    );
}
