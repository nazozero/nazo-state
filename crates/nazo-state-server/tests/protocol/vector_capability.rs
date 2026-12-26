#[cfg(any(feature = "search", not(feature = "vector")))]
use super::expect;
use super::{Frame, Limits, RespVersion, Server, decode, frame, hello, message};
use std::{collections::BTreeSet, io::Write, net::TcpStream};

pub(super) fn request(socket: &mut TcpStream, version: RespVersion, args: &[&[u8]]) -> Vec<u8> {
    socket.write_all(&frame(args)).unwrap();
    message(socket, version)
}

pub(super) fn contains_pair(value: &Frame<'_>, name: &[u8], expected: &[u8]) -> bool {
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

#[test]
fn vector_capability_discovery_matches_compiled_commands_and_configuration() {
    let source: serde_json::Value =
        serde_json::from_str(include_str!("../../src/commands/documentation.json")).unwrap();
    let catalog: serde_json::Value =
        serde_json::from_str(include_str!("../../src/commands/catalog.json")).unwrap();
    let registered: BTreeSet<Vec<u8>> = source
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, document)| document["module"] == "vectorset")
        .map(|(name, _)| {
            catalog[name.as_str()][0]
                .as_str()
                .unwrap()
                .as_bytes()
                .to_vec()
        })
        .collect();
    assert!(!registered.is_empty());
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        let reply = request(
            &mut socket,
            version,
            &[b"COMMAND", b"LIST", b"FILTERBY", b"MODULE", b"vectorset"],
        );
        let response = decode(&reply, version, Limits::default())
            .unwrap()
            .unwrap()
            .0;
        let Frame::Array(names) = response else {
            panic!("COMMAND LIST must be an array: {response:?}");
        };
        let names: BTreeSet<Vec<u8>> = names
            .into_iter()
            .map(|name| match name {
                Frame::Bulk(name) => name.to_vec(),
                other => panic!("unexpected command name: {other:?}"),
            })
            .collect();
        if cfg!(feature = "vector") {
            assert_eq!(names, registered);
        } else {
            assert!(names.is_empty());
        }
        for name in &registered {
            let reply = request(&mut socket, version, &[b"COMMAND", b"INFO", name]);
            let response = decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0;
            let Frame::Array(rows) = response else {
                panic!("COMMAND INFO must be an array: {response:?}");
            };
            assert_eq!(rows.len(), 1);
            assert_eq!(
                matches!(&rows[0], Frame::Array(_)),
                cfg!(feature = "vector")
            );
            if !cfg!(feature = "vector") {
                assert!(matches!(
                    rows[0],
                    Frame::Null | Frame::NullBulk | Frame::NullArray
                ));
            }
        }
        let reply = request(&mut socket, version, &[b"COMMAND", b"DOCS", b"VADD"]);
        let response = decode(&reply, version, Limits::default())
            .unwrap()
            .unwrap()
            .0;
        let count = match response {
            Frame::Array(rows) => rows.len() / 2,
            Frame::Map(rows) => rows.len(),
            other => panic!("unexpected COMMAND DOCS: {other:?}"),
        };
        assert_eq!(count, usize::from(cfg!(feature = "vector")));

        let reply = request(&mut socket, version, &[b"MODULE", b"LIST"]);
        let response = decode(&reply, version, Limits::default())
            .unwrap()
            .unwrap()
            .0;
        let Frame::Array(modules) = response else {
            panic!("MODULE LIST must be an array: {response:?}");
        };
        assert_eq!(
            modules
                .iter()
                .any(|row| contains_pair(row, b"name", b"vectorset")),
            cfg!(feature = "vector")
        );
        let other_modules: &[&[u8]] = &[
            #[cfg(feature = "json")]
            b"ReJSON".as_slice(),
            #[cfg(feature = "search")]
            b"search",
            #[cfg(feature = "probabilistic")]
            b"bf",
            #[cfg(feature = "timeseries")]
            b"timeseries",
        ];
        for &name in other_modules {
            assert!(modules.iter().any(|row| contains_pair(row, b"name", name)));
        }
        let reply = request(
            &mut socket,
            version,
            &[b"CONFIG", b"GET", b"vset-force-single-threaded-execution"],
        );
        let response = decode(&reply, version, Limits::default())
            .unwrap()
            .unwrap()
            .0;
        assert_eq!(
            contains_pair(&response, b"vset-force-single-threaded-execution", b"no"),
            cfg!(feature = "vector")
        );
    }
}

#[test]
#[cfg(feature = "search")]
fn vector_capability_keeps_search_vector_indexes_available() {
    let server = Server::start(None);
    let mut socket = server.connect();
    let coordinates = b"\x00\x00\x80\x3f\x00\x00\x00\x00";
    expect(
        &mut socket,
        &[
            &[
                b"FT.CREATE",
                b"vectors",
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                b"doc:",
                b"SCHEMA",
                b"v",
                b"VECTOR",
                b"HNSW",
                b"6",
                b"TYPE",
                b"FLOAT32",
                b"DIM",
                b"2",
                b"DISTANCE_METRIC",
                b"L2",
            ],
            &[b"HSET", b"doc:1", b"v", coordinates],
            &[
                b"FT.SEARCH",
                b"vectors",
                b"*=>[KNN 1 @v $query]",
                b"NOCONTENT",
                b"PARAMS",
                b"2",
                b"query",
                coordinates,
                b"DIALECT",
                b"2",
            ],
        ],
        b"+OK\r\n:1\r\n*2\r\n:1\r\n$5\r\ndoc:1\r\n",
    );
}

#[cfg(not(feature = "vector"))]
#[test]
fn vector_capability_absence_rejects_direct_transaction_entry() {
    let server = Server::start(None);
    let mut socket = server.connect();
    let add: &[&[u8]] = &[b"VADD", b"blocked", b"VALUES", b"2", b"1", b"0", b"m"];
    let reply = request(&mut socket, RespVersion::Resp2, add);
    assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
    let unavailable = reply;
    expect(&mut socket, &[&[b"MULTI"]], b"+OK\r\n");
    let reply = request(&mut socket, RespVersion::Resp2, add);
    assert_eq!(reply, unavailable);
    let reply = request(&mut socket, RespVersion::Resp2, &[b"EXEC"]);
    assert!(reply.starts_with(b"-EXECABORT"), "{reply:?}");
    let reply = request(
        &mut socket,
        RespVersion::Resp2,
        &[
            b"EVAL",
            b"return redis.call('VADD', KEYS[1], 'VALUES', 2, 1, 0, 'm')",
            b"1",
            b"blocked",
        ],
    );
    assert!(reply.starts_with(b"-ERR"), "{reply:?}");

    let expected = if cfg!(feature = "lua") {
        b"-ERR Unknown Redis command called from script".as_slice()
    } else {
        b"-ERR unknown command 'EVAL'"
    };
    assert!(reply.starts_with(expected), "{reply:?}");

    let reply = request(
        &mut socket,
        RespVersion::Resp2,
        &[
            b"CONFIG",
            b"SET",
            b"vset-force-single-threaded-execution",
            b"yes",
        ],
    );
    assert!(reply.starts_with(b"-ERR"), "{reply:?}");
    expect(
        &mut socket,
        &[
            &[b"EXISTS", b"blocked"],
            &[b"SET", b"ordinary", b"ok"],
            &[b"GET", b"ordinary"],
        ],
        b":0\r\n+OK\r\n$2\r\nok\r\n",
    );
}
