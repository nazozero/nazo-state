use super::{Directory, Server, expect};
use std::time::{Duration, Instant};

// Read one complete RESP frame per command. A shorter, incorrect reply must
// fail the byte assertion immediately instead of masquerading as a socket timeout.
fn expect_pipeline(stream: &mut std::net::TcpStream, commands: &[&[&[u8]]], expected: &[u8]) {
    use std::io::Write;
    let packet: Vec<_> = commands
        .iter()
        .flat_map(|args| super::frame(args))
        .collect();
    stream.write_all(&packet).unwrap();
    let mut actual = Vec::new();
    for _ in commands {
        actual.extend(super::message(
            stream,
            nazo_state_server::resp_codec::RespVersion::Resp2,
        ));
    }
    assert_eq!(actual, expected);
}

#[test]
fn sync_restores_schema_alias_and_sources_and_rebuilds_the_graph() {
    let disk = Directory::new();
    let server = Server::start_mode(Some(&disk.0), Some("sync"));
    let mut s = server.connect();
    let q = [0u8, 0, 128, 63, 0, 0, 0, 0];
    let nearest = &[
        b"FT.SEARCH".as_slice(),
        b"alias",
        b"*=>[KNN 1 @v $q]",
        b"PARAMS",
        b"2",
        b"q",
        &q,
        b"NOCONTENT",
        b"DIALECT",
        b"2",
    ];
    expect_pipeline(
        &mut s,
        &[
            &[b"HSET", b"d:one", b"v", &q, b"color", b"red"],
            &[
                b"FT.CREATE",
                b"idx",
                b"PREFIX",
                b"1",
                b"d:",
                b"SCHEMA",
                b"v",
                b"VECTOR",
                b"HNSW",
                b"6",
                b"DIM",
                b"2",
                b"TYPE",
                b"FLOAT32",
                b"DISTANCE_METRIC",
                b"L2",
            ],
            &[b"FT.ALIASADD", b"alias", b"idx"],
            &[b"FT.ALTER", b"idx", b"SCHEMA", b"ADD", b"color", b"TAG"],
            &[b"SET", b"\xffFT", b"visible"],
            &[b"DEL", b"\xffFT"],
            nearest,
        ],
        b":2\r\n+OK\r\n+OK\r\n+OK\r\n+OK\r\n:1\r\n*2\r\n:1\r\n$5\r\nd:one\r\n",
    );
    drop(s);
    drop(server);
    let server = Server::start_mode(Some(&disk.0), Some("sync"));
    let mut s = server.connect();
    expect_pipeline(
        &mut s,
        &[
            nearest,
            &[b"FT.TAGVALS", b"idx", b"color"],
            &[b"FT.DROPINDEX", b"alias"],
            &[b"FT._LIST"],
            &[b"HGET", b"d:one", b"color"],
        ],
        b"*2\r\n:1\r\n$5\r\nd:one\r\n*1\r\n$3\r\nred\r\n+OK\r\n*0\r\n$3\r\nred\r\n",
    );
}

#[test]
fn lazy_expiration_invalidates_projected_documents_without_a_source_write() {
    let server = Server::start(None);
    let mut s = server.connect();
    let lookup = &[b"FT.SEARCH".as_slice(), b"i", b"@tag:{car}", b"NOCONTENT"];
    expect(
        &mut s,
        &[
            &[b"FT.CREATE", b"i", b"SCHEMA", b"tag", b"TAG"],
            &[b"HSET", b"doc", b"tag", b"car"],
            &[b"PEXPIRE", b"doc", b"200"],
            lookup,
        ],
        b"+OK\r\n:1\r\n:1\r\n*2\r\n:1\r\n$3\r\ndoc\r\n",
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        use std::io::Write;
        s.write_all(&super::frame(lookup)).unwrap();
        let reply = super::message(&mut s, nazo_state_server::resp_codec::RespVersion::Resp2);
        if reply == b"*1\r\n:0\r\n" {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn quantizer_calibration_survives_source_deletion_and_sync_reopen() {
    use std::io::Write;
    let disk = Directory::new();
    let server = Server::start_mode(Some(&disk.0), Some("sync"));
    let mut socket = server.connect();
    expect(
        &mut socket,
        &[&[
            b"FT.CREATE",
            b"i",
            b"SCHEMA",
            b"v",
            b"VECTOR",
            b"HNSW",
            b"10",
            b"DIM",
            b"3",
            b"TYPE",
            b"FLOAT32",
            b"DISTANCE_METRIC",
            b"L2",
            b"COMPRESSION",
            b"SQ8",
            b"TRAINING_THRESHOLD",
            b"3",
        ]],
        b"+OK\r\n",
    );
    for (id, coords) in [
        (b"a", [0.3f32, -0.8, 0.7]),
        (b"b", [1.3f32, 0.2, -0.2]),
        (b"c", [-1.7f32, 0.8, 0.5]),
    ] {
        let coords = coords
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        expect(&mut socket, &[&[b"HSET", id, b"v", &coords]], b":1\r\n");
    }
    let q = [0.5f32, -0.4, 0.1]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    let search = &[
        b"FT.SEARCH".as_slice(),
        b"i",
        b"*=>[KNN 1 @v $q AS d]",
        b"PARAMS",
        b"2",
        b"q",
        &q,
        b"RETURN",
        b"1",
        b"d",
        b"DIALECT",
        b"2",
    ];
    socket.write_all(&super::frame(search)).unwrap();
    super::message(
        &mut socket,
        nazo_state_server::resp_codec::RespVersion::Resp2,
    );
    expect(&mut socket, &[&[b"DEL", b"b", b"c"]], b":2\r\n");
    socket.write_all(&super::frame(search)).unwrap();
    let expected = super::message(
        &mut socket,
        nazo_state_server::resp_codec::RespVersion::Resp2,
    );
    drop(socket);
    drop(server);
    let server = Server::start_mode(Some(&disk.0), Some("sync"));
    expect(&mut server.connect(), &[search], &expected);
}

#[test]
fn search_budget_follows_config_and_releases_failed_and_dropped_indexes() {
    use super::{RespVersion, vector_capability::request};
    let server = Server::start(None);
    let mut socket = server.connect();
    let mut send = |args: &[&[u8]]| request(&mut socket, RespVersion::Resp2, args);
    let used = |reply: Vec<u8>| -> usize {
        std::str::from_utf8(&reply)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("used_memory:"))
            .unwrap()
            .parse()
            .unwrap()
    };
    let row = [0u8; 1024];
    for i in 0..64 {
        assert_eq!(
            send(&[b"HSET", format!("d:{i}").as_bytes(), b"v", &row]),
            b":1\r\n"
        );
    }
    let create = |name: &'static [u8]| {
        [
            b"FT.CREATE".as_slice(),
            name,
            b"PREFIX",
            b"1",
            b"d:",
            b"SCHEMA",
            b"v",
            b"VECTOR",
            b"FLAT",
            b"6",
            b"TYPE",
            b"FLOAT32",
            b"DIM",
            b"256",
            b"DISTANCE_METRIC",
            b"L2",
        ]
    };
    let before = used(send(&[b"INFO", b"memory"]));
    assert_eq!(send(&create(b"first")), b"+OK\r\n");
    let one = used(send(&[b"INFO", b"memory"]));
    // The source HASH is already charged. FLAT stores one tiled FP32 copy.
    let decoded = 64 * 256 * size_of::<f32>();
    assert!(one > before + decoded);
    assert!(one < before + decoded + 64 * row.len());
    let limit = (one + decoded).to_string();
    assert_eq!(
        send(&[b"CONFIG", b"SET", b"maxmemory", limit.as_bytes()]),
        b"+OK\r\n"
    );
    assert_eq!(
        send(&create(b"second")),
        b"-ERR search index exceeds memory budget\r\n"
    );
    let failed = used(send(&[b"INFO", b"memory"]));
    assert!(failed < one + decoded);
    assert_eq!(send(&[b"CONFIG", b"SET", b"maxmemory", b"0"]), b"+OK\r\n");
    assert_eq!(
        send(&[b"FT.SEARCH", b"second", b"*", b"LIMIT", b"0", b"0"]),
        b"*1\r\n:64\r\n"
    );
    let two = used(send(&[b"INFO", b"memory"]));
    assert!(two > failed + decoded);
    assert_eq!(send(&[b"FT.DROPINDEX", b"second"]), b"+OK\r\n");
    assert!(used(send(&[b"INFO", b"memory"])) < two - decoded);
    assert_eq!(
        send(&[b"FT.SEARCH", b"first", b"*", b"LIMIT", b"0", b"0"]),
        b"*1\r\n:64\r\n"
    );
}

#[test]
fn hnsw_search_window_defaults_and_explicit_override() {
    use super::{RespVersion, vector_capability::request};
    let server = Server::start(None);
    let mut s = server.connect();
    for (name, expected) in [("implicit", 256), ("explicit", 10)] {
        let mut args: Vec<&[u8]> = vec![
            b"FT.CREATE",
            name.as_bytes(),
            b"SCHEMA",
            b"v",
            b"VECTOR",
            b"HNSW",
            b"6",
            b"TYPE",
            b"FLOAT32",
            b"DIM",
            b"1",
            b"DISTANCE_METRIC",
            b"L2",
        ];
        if name == "explicit" {
            args[6] = b"8";
            args.extend([b"EF_RUNTIME".as_slice(), b"10"]);
        }
        assert_eq!(request(&mut s, RespVersion::Resp2, &args), b"+OK\r\n");
        let reply = request(&mut s, RespVersion::Resp2, &[b"FT.INFO", name.as_bytes()]);
        let expected = format!("+ef_runtime\r\n:{expected}\r\n");
        assert!(
            reply
                .windows(expected.len())
                .any(|w| w == expected.as_bytes()),
            "{reply:?}"
        );
    }
}

#[test]
fn graph_field_keeps_filters_and_replacements_across_reload() {
    use super::{RespVersion, vector_capability::request};
    let dir = Directory::new();
    let query = 0f32.to_le_bytes();
    let nearest = &[
        b"FT.SEARCH".as_slice(),
        b"idx",
        b"@flag:{yes}=>[KNN 1 @v $q]",
        b"NOCONTENT",
        b"PARAMS",
        b"2",
        b"q",
        &query,
        b"DIALECT",
        b"2",
    ];
    {
        let server = Server::start_mode(Some(&dir.0), Some("sync"));
        let mut s = server.connect();
        let mut send = |args: &[&[u8]]| request(&mut s, RespVersion::Resp2, args);
        assert_eq!(
            send(&[
                b"FT.CREATE",
                b"idx",
                b"PREFIX",
                b"1",
                b"d:",
                b"SCHEMA",
                b"v",
                b"VECTOR",
                b"HNSW",
                b"8",
                b"TYPE",
                b"FLOAT32",
                b"DIM",
                b"1",
                b"DISTANCE_METRIC",
                b"L2",
                b"EF_CONSTRUCTION",
                b"16",
                b"flag",
                b"TAG"
            ]),
            b"+OK\r\n"
        );
        for i in 0..160 {
            if i == 48 || i == 116 {
                // Exercise the same posting list before and during promotion.
                assert_eq!(send(nearest), b"*2\r\n:1\r\n$4\r\nd:40\r\n");
            }
            let flag = if (40..48).contains(&i) {
                b"yes".as_slice()
            } else {
                b"no"
            };
            assert_eq!(
                send(&[
                    b"HSET",
                    format!("d:{i}").as_bytes(),
                    b"v",
                    &(i as f32).to_le_bytes(),
                    b"flag",
                    flag
                ]),
                b":2\r\n"
            );
        }
        let result = send(&[
            b"FT.SEARCH",
            b"idx",
            b"@flag:{yes}",
            b"SORTBY",
            b"flag",
            b"LIMIT",
            b"0",
            b"1",
            b"RETURN",
            b"2",
            b"flag",
            b"v",
        ]);
        assert!(
            result.windows(8).any(|bytes| bytes == b"$3\r\nyes\r"),
            "{result:?}"
        );
        assert!((40..48).any(|i| {
            result
                .windows(4)
                .any(|bytes| bytes == (i as f32).to_le_bytes())
        }));
        // The nearest eligible document lies outside the initial search window.
        assert_eq!(send(nearest), b"*2\r\n:1\r\n$4\r\nd:40\r\n");
        assert_eq!(send(&[b"DEL", b"d:40"]), b":1\r\n");
        assert_eq!(send(&[b"HSET", b"d:47", b"v", &query]), b":0\r\n");
        assert_eq!(send(nearest), b"*2\r\n:1\r\n$4\r\nd:47\r\n");
    }
    let server = Server::start_mode(Some(&dir.0), Some("sync"));
    expect_pipeline(
        &mut server.connect(),
        &[nearest],
        b"*2\r\n:1\r\n$4\r\nd:47\r\n",
    );
}

#[test]
fn shared_queries_observe_committed_changes_aliases_and_drop() {
    let server = Server::start(None);
    let mut writer = server.connect();
    let mut reader = server.connect();
    let search = &[b"FT.SEARCH".as_slice(), b"a", b"@tag:{yes}", b"NOCONTENT"];
    let hit = b"*2\r\n:1\r\n$1\r\nd\r\n";
    let empty = b"*1\r\n:0\r\n";
    expect_pipeline(
        &mut writer,
        &[
            &[b"FT.CREATE", b"i", b"SCHEMA", b"tag", b"TAG"],
            &[b"FT.ALIASADD", b"a", b"i"],
            &[b"HSET", b"d", b"tag", b"yes"],
        ],
        b"+OK\r\n+OK\r\n:1\r\n",
    );
    expect_pipeline(&mut reader, &[search], hit);
    expect_pipeline(&mut writer, &[search], hit);
    expect_pipeline(
        &mut writer,
        &[
            &[b"MULTI"],
            &[b"HSET", b"d", b"tag", b"no"],
            search,
            &[b"EXEC"],
        ],
        b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n:0\r\n*1\r\n:0\r\n",
    );
    expect_pipeline(&mut reader, &[search], empty);
    expect_pipeline(&mut writer, &[&[b"HSET", b"d", b"tag", b"yes"]], b":0\r\n");
    expect_pipeline(&mut reader, &[search], hit);
    expect_pipeline(&mut writer, &[&[b"FT.DROPINDEX", b"i"]], b"+OK\r\n");
    expect_pipeline(&mut reader, &[&[b"FT._LIST"]], b"*0\r\n");
}

#[test]
fn hash_vector_posting_tracks_staged_changes_moves_and_reopen() {
    use super::{RespVersion, vector_capability::request};
    let dir = Directory::new();
    let zero = [0; 64];
    let far = [1f32.to_le_bytes(); 16].concat();
    let nearest = &[
        b"FT.SEARCH".as_slice(),
        b"idx",
        b"*=>[KNN 1 @v $q]",
        b"NOCONTENT",
        b"PARAMS",
        b"2",
        b"q",
        &zero,
        b"DIALECT",
        b"2",
    ];
    {
        let server = Server::start_mode(Some(&dir.0), Some("sync"));
        let mut s = server.connect();
        let mut send = |a: &[&[u8]]| request(&mut s, RespVersion::Resp2, a);
        assert_eq!(send(&[b"HSET", b"d:a", b"blob", &zero]), b":1\r\n");
        assert_eq!(
            send(&[
                b"FT.CREATE",
                b"idx",
                b"PREFIX",
                b"1",
                b"d:",
                b"SCHEMA",
                b"blob",
                b"AS",
                b"v",
                b"VECTOR",
                b"HNSW",
                b"6",
                b"TYPE",
                b"FLOAT32",
                b"DIM",
                b"16",
                b"DISTANCE_METRIC",
                b"L2"
            ]),
            b"+OK\r\n"
        );
        assert_eq!(send(&[b"HSET", b"d:b", b"blob", &far]), b":1\r\n");
        assert_eq!(send(nearest), b"*2\r\n:1\r\n$3\r\nd:a\r\n");
        assert_eq!(send(&[b"MULTI"]), b"+OK\r\n");
        assert_eq!(send(&[b"HSET", b"d:a", b"blob", &far]), b"+QUEUED\r\n");
        assert_eq!(send(&[b"HSET", b"d:b", b"blob", &zero]), b"+QUEUED\r\n");
        assert_eq!(send(nearest), b"+QUEUED\r\n");
        assert_eq!(
            send(&[b"EXEC"]),
            b"*3\r\n:0\r\n:0\r\n*2\r\n:1\r\n$3\r\nd:b\r\n"
        );
        assert_eq!(send(nearest), b"*2\r\n:1\r\n$3\r\nd:b\r\n");
        assert_eq!(send(&[b"RENAME", b"d:b", b"d:c"]), b"+OK\r\n");
        assert_eq!(send(nearest), b"*2\r\n:1\r\n$3\r\nd:c\r\n");
        let result = send(&[b"FT.SEARCH", b"idx", b"*", b"RETURN", b"1", b"v"]);
        assert!(result.windows(64).any(|w| w == far));
        assert!(result.windows(64).any(|w| w == zero));
        let groups = send(&[b"FT.AGGREGATE", b"idx", b"*", b"GROUPBY", b"1", b"@v"]);
        assert!(groups.windows(64).any(|w| w == far), "{groups:?}");
        assert!(groups.windows(64).any(|w| w == zero));
        // A field deadline needs a captured column even for vector-only HASHes.
        assert_eq!(
            send(&[b"HPEXPIRE", b"d:a", b"600000", b"FIELDS", b"1", b"blob"]),
            b"*1\r\n:1\r\n"
        );
        assert_eq!(send(nearest), b"*2\r\n:1\r\n$3\r\nd:c\r\n");
        assert_eq!(send(&[b"NZCHECKPOINT"]), b"+OK\r\n");
    }
    let server = Server::start_mode(Some(&dir.0), Some("sync"));
    let mut s = server.connect();
    expect_pipeline(
        &mut s,
        &[
            nearest,
            &[b"FT.DROPINDEX", b"idx", b"DD"],
            &[b"EXISTS", b"d:a", b"d:c"],
        ],
        b"*2\r\n:1\r\n$3\r\nd:c\r\n+OK\r\n:0\r\n",
    );
}

#[test]
fn tag_pages_keep_rank_counts_and_document_order() {
    use super::{RespVersion, vector_capability::request};
    let server = Server::start(None);
    let mut socket = server.connect();
    let mut send = |args: &[&[u8]]| request(&mut socket, RespVersion::Resp2, args);
    assert_eq!(
        send(&[
            b"FT.CREATE",
            b"ix",
            b"ON",
            b"HASH",
            b"SCORE_FIELD",
            b"weight",
            b"SCHEMA",
            b"t",
            b"TAG"
        ]),
        b"+OK\r\n"
    );
    for key in [b"z", b"b", b"a"] {
        assert_eq!(send(&[b"HSET", key, b"t", b"x,X"]), b":1\r\n");
    }
    let mut page = |offset: &[u8], size: &[u8], dialect: &[u8]| {
        send(&[
            b"FT.SEARCH",
            b"ix",
            b"@t:{x}",
            b"NOCONTENT",
            b"LIMIT",
            offset,
            size,
            b"DIALECT",
            dialect,
        ])
    };
    assert_eq!(page(b"1", b"1", b"2"), b"*2\r\n:3\r\n$1\r\nb\r\n");
    assert_eq!(page(b"1", b"1", b"4"), b"*2\r\n:1\r\n$1\r\nb\r\n");
    assert_eq!(page(b"0", b"0", b"2"), b"*1\r\n:3\r\n");
    assert_eq!(page(b"3", b"1", b"2"), b"*1\r\n:3\r\n");
    assert_eq!(
        send(&[
            b"FT.SEARCH",
            b"ix",
            b"@t:{x}",
            b"NOCONTENT",
            b"INKEYS",
            b"1",
            b"a",
            b"LIMIT",
            b"0",
            b"1"
        ]),
        b"*2\r\n:1\r\n$1\r\na\r\n"
    );
    assert_eq!(send(&[b"HSET", b"z", b"weight", b"0.1"]), b":1\r\n");
    assert_eq!(
        send(&[
            b"FT.SEARCH",
            b"ix",
            b"@t:{x}",
            b"NOCONTENT",
            b"LIMIT",
            b"0",
            b"1",
            b"DIALECT",
            b"2"
        ]),
        b"*2\r\n:3\r\n$1\r\nb\r\n"
    );
    assert_eq!(send(&[b"DEL", b"z"]), b":1\r\n");
    assert_eq!(
        send(&[
            b"FT.SEARCH",
            b"ix",
            b"@t:{x}",
            b"NOCONTENT",
            b"LIMIT",
            b"1",
            b"1"
        ]),
        b"*2\r\n:2\r\n$1\r\na\r\n"
    );
}
