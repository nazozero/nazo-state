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
fn inkeys_restricts_vector_candidates_before_top_k() {
    for algorithm in [b"FLAT".as_slice(), b"HNSW"] {
        let server = Server::start(None);
        let mut s = server.connect();
        let near = [0u8; 8];
        let far = [0u8, 0, 0, 64, 0, 0, 0, 0];
        expect_pipeline(
            &mut s,
            &[
                &[b"FT.CREATE", b"idx", b"PREFIX", b"1", b"d:", b"SCHEMA",
                    b"tag", b"TAG", b"v", b"VECTOR", algorithm, b"6", b"TYPE",
                    b"FLOAT32", b"DIM", b"2", b"DISTANCE_METRIC", b"L2"],
                &[b"HSET", b"d:near", b"tag", b"outside", b"v", &near],
                &[b"HSET", b"d:far", b"tag", b"inside", b"v", &far],
                &[b"FT.SEARCH", b"idx", b"*=>[KNN 1 @v $q]", b"INKEYS", b"1",
                    b"d:far", b"PARAMS", b"2", b"q", &near, b"NOCONTENT", b"DIALECT", b"2"],
                &[b"FT.SEARCH", b"idx", b"*=>[KNN 1 @v $q]", b"INKEYS", b"1",
                    b"d:missing", b"PARAMS", b"2", b"q", &near, b"NOCONTENT", b"DIALECT", b"2"],
                &[b"FT.SEARCH", b"idx", b"*", b"INKEYS", b"1", b"d:far", b"NOCONTENT"],
            ],
            b"+OK\r\n:2\r\n:2\r\n*2\r\n:1\r\n$5\r\nd:far\r\n*1\r\n:0\r\n*2\r\n:1\r\n$5\r\nd:far\r\n",
        );
    }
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
