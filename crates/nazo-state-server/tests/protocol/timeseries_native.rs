use super::vector_capability::request;
use super::{Directory, Frame, Limits, RespVersion, Server, decode, hello};
use nazo_state::ByteStore;
use nazo_state_server::EmbeddedCommands;
use std::net::TcpStream;

fn configure(socket: &mut TcpStream, own: &[u8], a: &Server, b: Option<&Server>) {
    let address_a = format!("@{}", a.address);
    let address_b = b.map(|server| format!("@{}", server.address));
    let ranges = if b.is_some() { b"2".as_slice() } else { b"1" };
    let mut command = vec![
        b"TIMESERIES.CLUSTERSET".as_slice(),
        b"HASHFUNC",
        b"CRC16",
        b"NUMSLOTS",
        b"16384",
        b"MYID",
        own,
        b"RANGES",
        ranges,
        b"SHARD",
        b"a",
        b"ADDR",
        address_a.as_bytes(),
        b"MASTER",
    ];
    if let Some(address_b) = &address_b {
        command.extend([
            b"SHARD".as_slice(),
            b"b",
            b"ADDR",
            address_b.as_bytes(),
            b"MASTER",
        ]);
    }
    assert_eq!(request(socket, RespVersion::Resp2, &command), b"+OK\r\n");
}

#[test]
fn native_fanout_matches_embedded_queries_in_both_protocols_and_logical_databases() {
    let coordinator = Server::start(None);
    let peer = Server::start(None);
    let mut control = coordinator.connect();
    let mut remote = peer.connect();
    let store = ByteStore::new(4);
    let oracle = EmbeddedCommands::memory(&store);
    let mut expected = oracle.connect(RespVersion::Resp2);
    // The same logical key has different values in DB0 and DB7.
    for (database, value) in [(b"0".as_slice(), b"7".as_slice()), (b"7", b"42")] {
        assert_eq!(
            request(&mut control, RespVersion::Resp2, &[b"SELECT", database]),
            b"+OK\r\n"
        );
        assert_eq!(
            expected.command(&[b"SELECT", database]).unwrap(),
            b"+OK\r\n"
        );
        let command = [
            b"TS.ADD".as_slice(),
            b"local",
            b"1",
            value,
            b"LABELS",
            b"site",
            b"local",
            b"region",
            b"east",
        ];
        assert_eq!(
            request(&mut control, RespVersion::Resp2, &command),
            expected.command(&command).unwrap()
        );
    }
    // The automatic standalone topology must keep local execution available,
    // including when a build has no cluster owner to bind to the coordinator.
    let query = [
        b"TS.MGET".as_slice(),
        b"WITHLABELS",
        b"FILTER",
        b"site=local",
    ];
    assert_eq!(
        request(&mut control, RespVersion::Resp2, &query),
        expected.command(&query).unwrap()
    );
    configure(&mut control, b"a", &coordinator, None);
    for database in [b"0".as_slice(), b"7"] {
        request(&mut control, RespVersion::Resp2, &[b"SELECT", database]);
        expected.command(&[b"SELECT", database]).unwrap();
        let query = [
            b"TS.MGET".as_slice(),
            b"WITHLABELS",
            b"FILTER",
            b"site=local",
        ];
        assert_eq!(
            request(&mut control, RespVersion::Resp2, &query),
            expected.command(&query).unwrap()
        );
    }
    // Populate only the other shard, including an open bucket whose early
    // contributions have been physically removed from source retention.
    for database in [b"0".as_slice(), b"7"] {
        assert_eq!(
            request(&mut remote, RespVersion::Resp2, &[b"SELECT", database]),
            b"+OK\r\n"
        );
        expected.command(&[b"SELECT", database]).unwrap();
        let command = [
            b"TS.ADD".as_slice(),
            b"remote-db",
            b"3",
            database,
            b"LABELS",
            b"site",
            b"data",
        ];
        assert_eq!(
            request(&mut remote, RespVersion::Resp2, &command),
            expected.command(&command).unwrap()
        );
    }
    let t = 9_007_199_254_740_993u64.to_string();
    let mut seed = |command: &[&[u8]]| {
        let actual = request(&mut remote, RespVersion::Resp2, command);
        let expected = expected.command(command).unwrap();
        assert!(!expected.starts_with(b"-"), "{command:?}: {expected:?}");
        assert_eq!(actual, expected);
    };
    seed(&[
        b"TS.CREATE",
        b"source",
        b"ENCODING",
        b"UNCOMPRESSED",
        b"CHUNK_SIZE",
        b"48",
        b"RETENTION",
        b"1",
        b"LABELS",
        b"site",
        b"source",
        b"region",
        b"east",
    ]);
    for (destination, aggregate) in [
        (b"sum".as_slice(), b"sum".as_slice()),
        (b"average", b"avg"),
        (b"weighted", b"twa"),
    ] {
        seed(&[
            b"TS.CREATE",
            destination,
            b"LABELS",
            b"site",
            b"rollup",
            b"region",
            b"east",
        ]);
        seed(&[
            b"TS.CREATERULE",
            b"source",
            destination,
            b"AGGREGATION",
            aggregate,
            b"1000",
            t.as_bytes(),
        ]);
    }
    for (i, value) in [b"1".as_slice(), b"-0", b"3", b"nan", b"5", b"-1", b"7"]
        .into_iter()
        .enumerate()
    {
        let timestamp = (9_007_199_254_740_993u64 + i as u64 * 10).to_string();
        seed(&[b"TS.ADD", b"source", timestamp.as_bytes(), value]);
    }
    for i in 0..64 {
        let timestamp = i.to_string();
        let value = if i % 3 == 0 {
            "nan".to_owned()
        } else {
            i.to_string()
        };
        seed(&[
            b"TS.ADD",
            b"plain",
            timestamp.as_bytes(),
            value.as_bytes(),
            b"LABELS",
            b"site",
            b"plain",
            b"region",
            b"west",
        ]);
    }
    configure(&mut control, b"a", &coordinator, Some(&peer));
    configure(&mut remote, b"b", &coordinator, Some(&peer));
    let queries: Vec<Vec<&[u8]>> = vec![
        vec![b"TS.QUERYINDEX", b"site=(source,rollup,plain,local,data)"],
        vec![b"TS.QUERYLABELS", b"LABELS"],
        vec![b"TS.QUERYLABELS", b"VALUES", b"site"],
        vec![
            b"TS.MGET",
            b"LATEST",
            b"WITHLABELS",
            b"FILTER",
            b"site=rollup",
        ],
        vec![
            b"TS.MGET",
            b"LATEST",
            b"SELECTED_LABELS",
            b"missing",
            b"site",
            b"FILTER",
            b"site=rollup",
        ],
        vec![
            b"TS.MRANGE",
            b"-",
            b"+",
            b"LATEST",
            b"FILTER",
            b"site=rollup",
        ],
        vec![
            b"TS.MREVRANGE",
            b"-",
            b"+",
            b"LATEST",
            b"COUNT",
            b"1",
            b"FILTER",
            b"site=rollup",
        ],
        vec![
            b"TS.MRANGE",
            t.as_bytes(),
            b"+",
            b"LATEST",
            b"ALIGN",
            t.as_bytes(),
            b"AGGREGATION",
            b"sum,avg",
            b"4",
            b"COUNT",
            b"1",
            b"FILTER",
            b"site=rollup",
        ],
        vec![
            b"TS.MRANGE",
            b"-",
            b"+",
            b"AGGREGATION",
            b"min,countnan",
            b"1",
            b"COUNT",
            b"0",
            b"FILTER",
            b"site=plain",
        ],
        vec![
            b"TS.MRANGE",
            b"-",
            b"+",
            b"AGGREGATION",
            b"min,countnan",
            b"1",
            b"COUNT",
            b"3",
            b"FILTER",
            b"site=plain",
        ],
        vec![
            b"TS.MREVRANGE",
            b"-",
            b"+",
            b"AGGREGATION",
            b"min,countnan",
            b"1",
            b"COUNT",
            b"3",
            b"FILTER",
            b"site=plain",
        ],
        vec![
            b"TS.MRANGE",
            b"-",
            b"+",
            b"AGGREGATION",
            b"sum,avg",
            b"2",
            b"EMPTY",
            b"COUNT",
            b"3",
            b"FILTER",
            b"site=plain",
        ],
        vec![
            b"TS.MRANGE",
            b"-",
            b"+",
            b"LATEST",
            b"FILTER",
            b"site=rollup",
            b"GROUPBY",
            b"region",
            b"REDUCE",
            b"sum",
        ],
        vec![b"TS.MGET", b"WITHLABELS", b"FILTER", b"site=(local,data)"],
    ];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut client = coordinator.connect();
        hello(&mut client, version);
        let mut expected = oracle.connect(version);
        assert_eq!(
            request(&mut client, version, &[b"SELECT", b"7"]),
            b"+OK\r\n"
        );
        expected.command(&[b"SELECT", b"7"]).unwrap();
        for query in &queries {
            let actual = request(&mut client, version, query);
            let expected = expected.command(query).unwrap();
            assert!(
                !actual.starts_with(b"-"),
                "{query:?}: {}",
                String::from_utf8_lossy(&actual)
            );
            assert_eq!(actual, expected, "{query:?}");
        }
        request(&mut client, version, &[b"SELECT", b"0"]);
        expected.command(&[b"SELECT", b"0"]).unwrap();
        let query = [
            b"TS.MGET".as_slice(),
            b"WITHLABELS",
            b"FILTER",
            b"site=(local,data)",
        ];
        assert_eq!(
            request(&mut client, version, &query),
            expected.command(&query).unwrap()
        );
    }
    let info = request(&mut remote, RespVersion::Resp2, &[b"INFO", b"COMMANDSTATS"]);
    let (Frame::Bulk(info), _) = decode(&info, RespVersion::Resp2, Limits::default())
        .unwrap()
        .unwrap()
    else {
        panic!("invalid INFO")
    };
    assert!(!String::from_utf8_lossy(info).contains("cmdstat_eval"));
}

#[test]
fn native_fanout_preserves_acknowledged_open_context_after_write_and_sync_reopen() {
    const T: u64 = 9_007_199_254_740_993;
    let coordinator = Server::start(None);
    let mut control = coordinator.connect();
    for mode in ["write", "sync"] {
        let mut previous_dumps = None;
        for (first, sum) in [(1, 28), (10, 37)] {
            let directory = Directory::new();
            let peer = Server::start_mode(Some(&directory.0), Some(mode));
            let mut remote = peer.connect();
            let store = ByteStore::new(4);
            let oracle = EmbeddedCommands::memory(&store);
            let mut expected = oracle.connect(RespVersion::Resp2);
            let mut seed = |command: &[&[u8]]| {
                let actual = request(&mut remote, RespVersion::Resp2, command);
                let expected = expected.command(command).unwrap();
                assert!(!expected.starts_with(b"-"), "{command:?}: {expected:?}");
                assert_eq!(actual, expected);
            };
            // DB0 must remain distinct from the persisted DB7 query context.
            seed(&[
                b"TS.ADD",
                b"sentinel",
                b"1",
                b"70",
                b"LABELS",
                b"site",
                b"rollup",
            ]);
            seed(&[b"SELECT", b"7"]);
            seed(&[
                b"TS.CREATE",
                b"source",
                b"ENCODING",
                b"UNCOMPRESSED",
                b"CHUNK_SIZE",
                b"48",
                b"RETENTION",
                b"1",
                b"LABELS",
                b"site",
                b"source",
            ]);
            seed(&[b"TS.CREATE", b"destination", b"LABELS", b"site", b"rollup"]);
            seed(&[
                b"TS.CREATERULE",
                b"source",
                b"destination",
                b"AGGREGATION",
                b"sum",
                b"1000",
                T.to_string().as_bytes(),
            ]);
            for i in 0..7 {
                let timestamp = (T + i * 10).to_string();
                let value = (if i == 0 { first } else { i + 1 }).to_string();
                seed(&[b"TS.ADD", b"source", timestamp.as_bytes(), value.as_bytes()]);
            }
            let latest = format!("*2\r\n:{T}\r\n+{sum}\r\n").into_bytes();
            assert_eq!(
                request(
                    &mut remote,
                    RespVersion::Resp2,
                    &[b"TS.GET", b"destination", b"LATEST"]
                ),
                latest
            );
            assert_eq!(
                request(
                    &mut remote,
                    RespVersion::Resp2,
                    &[b"TS.RANGE", b"destination", b"-", b"+"]
                ),
                b"*0\r\n"
            );
            let dumps = [b"source".as_slice(), b"destination"]
                .map(|key| request(&mut remote, RespVersion::Resp2, &[b"DUMP", key]));
            if let Some(previous) = &previous_dumps {
                assert_eq!(previous, &dumps, "retired first sample leaked into DUMP");
            }
            previous_dumps = Some(dumps.clone());
            // Every mutation above was acknowledged. This is process-reopen
            // coverage for Write/Sync, not a power-loss or fsync-fault proof.
            drop(remote);
            drop(peer);
            let peer = Server::start_mode(Some(&directory.0), Some(mode));
            let mut remote = peer.connect();
            assert_eq!(
                request(&mut remote, RespVersion::Resp2, &[b"SELECT", b"7"]),
                b"+OK\r\n"
            );
            assert_eq!(
                request(
                    &mut remote,
                    RespVersion::Resp2,
                    &[b"TS.GET", b"destination", b"LATEST"]
                ),
                latest,
                "{mode} lost its acknowledged open Context"
            );
            for (key, dump) in [b"source".as_slice(), b"destination"]
                .into_iter()
                .zip(dumps)
            {
                assert_eq!(
                    request(&mut remote, RespVersion::Resp2, &[b"DUMP", key]),
                    dump
                );
            }
            configure(&mut control, b"a", &coordinator, Some(&peer));
            let queries: &[&[&[u8]]] = &[
                &[b"TS.QUERYINDEX", b"site=rollup"],
                &[
                    b"TS.MGET",
                    b"LATEST",
                    b"WITHLABELS",
                    b"FILTER",
                    b"site=rollup",
                ],
                &[
                    b"TS.MRANGE",
                    b"-",
                    b"+",
                    b"LATEST",
                    b"FILTER",
                    b"site=rollup",
                ],
                &[
                    b"TS.MREVRANGE",
                    b"-",
                    b"+",
                    b"LATEST",
                    b"COUNT",
                    b"1",
                    b"FILTER",
                    b"site=rollup",
                ],
            ];
            for version in [RespVersion::Resp2, RespVersion::Resp3] {
                let mut client = coordinator.connect();
                hello(&mut client, version);
                let mut expected = oracle.connect(version);
                for database in [b"7".as_slice(), b"0"] {
                    assert_eq!(
                        request(&mut client, version, &[b"SELECT", database]),
                        b"+OK\r\n"
                    );
                    expected.command(&[b"SELECT", database]).unwrap();
                    for query in queries {
                        let actual = request(&mut client, version, query);
                        let expected = expected.command(query).unwrap();
                        assert_eq!(
                            actual, expected,
                            "{mode}, DB {database:?}, {version:?}, {query:?}"
                        );
                    }
                }
            }
            let info = request(&mut remote, RespVersion::Resp2, &[b"INFO", b"COMMANDSTATS"]);
            assert!(!String::from_utf8_lossy(&info).contains("cmdstat_eval"));
        }
    }
}

#[test]
fn native_local_read_sees_staged_rows_without_enabling_distributed_exec() {
    const T: u64 = 9_007_199_254_740_993;
    let server = Server::start(None);
    let peer = Server::start(None);
    let mut control = server.connect();
    configure(&mut control, b"a", &server, Some(&peer));
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut client = server.connect();
        hello(&mut client, version);
        assert_eq!(
            request(&mut client, version, &[b"SELECT", b"7"]),
            b"+OK\r\n"
        );
        request(&mut client, version, &[b"DEL", b"local-staged"]);
        let timestamp = T.to_string();
        assert_eq!(request(&mut client, version, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(
            request(
                &mut client,
                version,
                &[
                    b"TS.ADD",
                    b"local-staged",
                    timestamp.as_bytes(),
                    b"3",
                    b"LABELS",
                    b"site",
                    b"transaction",
                ],
            ),
            b"+QUEUED\r\n",
        );
        assert_eq!(
            request(
                &mut client,
                version,
                &[
                    b"TS._LOCAL",
                    b"1",
                    b"5000",
                    b"TS.MGET",
                    b"FILTER",
                    b"site=transaction",
                ],
            ),
            b"+QUEUED\r\n",
        );
        let wire = request(&mut client, version, &[b"EXEC"]);
        let Frame::Array(children) = decode(&wire, version, Limits::default())
            .unwrap()
            .unwrap()
            .0
        else {
            panic!("EXEC did not return its two ordered results");
        };
        assert_eq!(children.len(), 2);
        assert_eq!(children[0], Frame::Integer(i64::try_from(T).unwrap()));
        let Frame::Array(envelope) = &children[1] else {
            panic!("native local read did not execute in the staged scope");
        };
        assert_eq!(envelope.len(), 2);
        assert_eq!(envelope[0], Frame::Bulk(b"nazo-ts:1"));
        let Frame::Array(rows) = &envelope[1] else {
            panic!("missing native rows");
        };
        assert_eq!(rows.len(), 1);
        let Frame::Array(row) = &rows[0] else {
            panic!("missing native row");
        };
        assert_eq!(row.len(), 4);
        assert_eq!(row[0], Frame::Bulk(b"local-staged"));
        let Frame::Bulk(samples) = &row[2] else {
            panic!("missing exact sample bytes");
        };
        assert_eq!(samples.len(), 16);
        assert_eq!(u64::from_le_bytes(samples[..8].try_into().unwrap()), T);
        assert_eq!(
            u64::from_le_bytes(samples[8..].try_into().unwrap()),
            3f64.to_bits(),
        );

        assert_eq!(request(&mut client, version, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(
            request(
                &mut client,
                version,
                &[b"TS.MGET", b"FILTER", b"site=transaction"],
            ),
            b"+QUEUED\r\n",
        );
        let wire = request(&mut client, version, &[b"EXEC"]);
        let Frame::Array(children) = decode(&wire, version, Limits::default())
            .unwrap()
            .unwrap()
            .0
        else {
            panic!("missing distributed EXEC result");
        };
        assert_eq!(
            children,
            vec![Frame::Error(
                b"Can not run multi sharded command inside a multi exec, lua, or when blocking is not allowed",
            )],
        );

        assert_eq!(request(&mut client, version, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(
            request(&mut client, version, &[b"EXPIRE", b"local-staged", b"0"]),
            b"+QUEUED\r\n",
        );
        assert_eq!(
            request(
                &mut client,
                version,
                &[
                    b"TS._LOCAL",
                    b"1",
                    b"5000",
                    b"TS.MGET",
                    b"FILTER",
                    b"site=transaction",
                ],
            ),
            b"+QUEUED\r\n",
        );
        let wire = request(&mut client, version, &[b"EXEC"]);
        let value = decode(&wire, version, Limits::default())
            .unwrap()
            .unwrap()
            .0;
        assert_eq!(
            value,
            Frame::Array(vec![
                Frame::Integer(1),
                Frame::Array(vec![Frame::Bulk(b"nazo-ts:1"), Frame::Array(Vec::new())]),
            ]),
        );
        assert_eq!(
            request(&mut client, version, &[b"SELECT", b"0"]),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut client, version, &[b"TS.GET", b"local-staged"]),
            b"-ERR TSDB: the key does not exist\r\n",
        );
    }
}
