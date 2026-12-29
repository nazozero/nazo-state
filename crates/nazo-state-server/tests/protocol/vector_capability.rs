#[cfg(any(feature = "search", not(feature = "vector")))]
use super::expect;
use super::{Frame, Limits, RespVersion, Server, contains_pair, decode, hello, request};
use std::collections::BTreeSet;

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
        super::assert_inventory(&mut socket, version, b"vectorset", &registered, |_| {
            cfg!(feature = "vector")
        });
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
