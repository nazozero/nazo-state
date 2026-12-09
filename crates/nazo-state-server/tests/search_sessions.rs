use nazo_state::{ByteStore, Keyspace};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn independent_sessions_share_atomic_catalog_updates_and_watch_source_mutations() {
    let store = ByteStore::new(8);
    let first = EmbeddedCommands::memory(&store);
    let second = EmbeddedCommands::memory(&store);
    std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            first
                .connect(RespVersion::Resp2)
                .command(&[b"FT.CREATE", b"a", b"SCHEMA", b"field", b"TAG"])
                .unwrap()
        });
        let b = scope.spawn(|| {
            second
                .connect(RespVersion::Resp2)
                .command(&[b"FT.CREATE", b"b", b"SCHEMA", b"field", b"TAG"])
                .unwrap()
        });
        assert_eq!(a.join().unwrap(), b"+OK\r\n");
        assert_eq!(b.join().unwrap(), b"+OK\r\n");
    });
    let mut a = first.connect(RespVersion::Resp2);
    let mut b = second.connect(RespVersion::Resp3);
    assert_eq!(a.command(&[b"FT._LIST"]).unwrap(), b"*2\r\n+a\r\n+b\r\n");
    assert_eq!(b.command(&[b"FT._LIST"]).unwrap(), b"~2\r\n+a\r\n+b\r\n");
    let query = &[b"FT.SEARCH".as_slice(), b"a", b"@field:{yes}", b"NOCONTENT"];
    assert_eq!(a.command(query).unwrap(), b"*1\r\n:0\r\n");
    let db = Keyspace::select(&store, 0);
    db.hset(b"key", b"field", b"yes").unwrap();
    assert_eq!(a.command(query).unwrap(), b"*2\r\n:1\r\n$3\r\nkey\r\n");
    assert_eq!(
        b.command(&[b"FT.ALIASADD", b"alias", b"a"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(a.command(&[b"FT.DROPINDEX", b"alias"]).unwrap(), b"+OK\r\n");
    assert_eq!(b.command(&[b"FT._LIST"]).unwrap(), b"~1\r\n+b\r\n");
}

fn order(
    connection: &mut nazo_state_server::EmbeddedConnection<'_, '_>,
    index: &[u8],
    expected: &[&[u8]],
) {
    let reply = connection
        .command(&[
            b"FT.SEARCH",
            index,
            b"*",
            b"NOCONTENT",
            b"SCORER",
            b"DOCSCORE",
        ])
        .unwrap();
    let mut bytes = format!("*{}\r\n:{}\r\n", expected.len() + 1, expected.len()).into_bytes();
    for name in expected {
        bytes.extend_from_slice(format!("${}\r\n", name.len()).as_bytes());
        bytes.extend_from_slice(name);
        bytes.extend_from_slice(b"\r\n");
    }
    assert_eq!(reply, bytes);
}

#[test]
fn native_hash_writes_and_sync_recovery_keep_each_index_document_order() {
    for checkpoint in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "nazo-search-order-{}-{}-{checkpoint}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        {
            let store = nazo_state::DurableStore::open_with_shards(&path, 8).unwrap();
            let runtime = EmbeddedCommands::sync(&store);
            let mut connection = runtime.connect(RespVersion::Resp2);
            for field in [b"a", b"b"] {
                assert_eq!(
                    connection
                        .command(&[
                            b"FT.CREATE",
                            field,
                            b"PREFIX",
                            b"1",
                            b"d:",
                            b"SCHEMA",
                            field,
                            b"TEXT"
                        ])
                        .unwrap(),
                    b"+OK\r\n"
                );
            }
            let native = Keyspace::select(&store, 0);
            for key in [b"d:1", b"d:2", b"d:3"] {
                native
                    .hset_multiple(key, &[(b"a", b"same"), (b"b", b"same")])
                    .unwrap();
            }
            native.hset(b"d:1", b"a", b"same").unwrap();
            native.hset(b"d:2", b"b", b"same").unwrap();
            native.hset(b"d:3", b"unindexed", b"same").unwrap();
            native.hset(b"d:3", b"unindexed", b"same").unwrap();
            order(&mut connection, b"a", &[b"d:2", b"d:3", b"d:1"]);
            order(&mut connection, b"b", &[b"d:1", b"d:3", b"d:2"]);
            let calls = std::cell::Cell::new(0);
            assert!(
                native
                    .htransform::<()>(b"d:2", b"a", |_| {
                        calls.set(calls.get() + 1);
                        Err(std::io::Error::other("rejected application edit"))
                    })
                    .is_err()
            );
            assert_eq!(calls.get(), 1);
            if checkpoint {
                store.checkpoint().unwrap();
            }
        }
        {
            let store = nazo_state::DurableStore::open_with_shards(&path, 32).unwrap();
            // The recovered store must observe the schema before a command
            // runtime has read or rebuilt an in-memory Search index.
            Keyspace::select(&store, 0)
                .hset(b"d:3", b"a", b"same")
                .unwrap();
            let runtime = EmbeddedCommands::sync(&store);
            let mut connection = runtime.connect(RespVersion::Resp2);
            order(&mut connection, b"a", &[b"d:2", b"d:1", b"d:3"]);
            order(&mut connection, b"b", &[b"d:1", b"d:3", b"d:2"]);
            assert_eq!(connection.command(&[b"DBSIZE"]).unwrap(), b":3\r\n");
            let sparse = Keyspace::select(&store, u64::MAX);
            sparse.set(b"\xffFD\0\0\0\0\0", b"user key").unwrap();
            assert_eq!(
                sparse.get(b"\xffFD\0\0\0\0\0").unwrap(),
                Some(b"user key".to_vec())
            );
        }
        std::fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn concurrent_native_writers_share_index_counters_without_lost_documents() {
    let store = ByteStore::new(16);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        connection
            .command(&[b"FT.CREATE", b"i", b"SCHEMA", b"field", b"TEXT"])
            .unwrap(),
        b"+OK\r\n"
    );
    std::thread::scope(|scope| {
        for worker in 0..8 {
            let store = &store;
            scope.spawn(move || {
                let native = Keyspace::select(store, 0);
                for item in 0..32 {
                    let key = format!("writer-{worker}-{item}");
                    native.hset(key.as_bytes(), b"field", b"match").unwrap();
                    native
                        .hset(key.as_bytes(), b"unindexed", b"ignored")
                        .unwrap();
                }
            });
        }
    });
    assert_eq!(
        connection
            .command(&[b"FT.SEARCH", b"i", b"*", b"LIMIT", b"0", b"0"])
            .unwrap(),
        b"*1\r\n:256\r\n"
    );
    let mut count = 0;
    store
        .visit_live_rows(|key, _| {
            count += usize::from(nazo_state::DatabaseId(0).logical_key(key).is_some());
            Ok(())
        })
        .unwrap();
    assert_eq!(count, 256);
}
