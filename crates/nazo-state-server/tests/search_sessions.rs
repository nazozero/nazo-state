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

fn staged_queries(runtime: &EmbeddedCommands<'_>) {
    let mut connection = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        connection
            .command(&[
                b"FT.CREATE",
                b"scoped",
                b"PREFIX",
                b"1",
                b"d:",
                b"SCHEMA",
                b"field",
                b"TEXT",
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    connection
        .command(&[b"HSET", b"d:a", b"field", b"before"])
        .unwrap();
    assert_eq!(connection.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for args in [
        &[b"HSET".as_slice(), b"d:a", b"field", b"after"][..],
        &[b"FT.SEARCH", b"scoped", b"before", b"NOCONTENT"],
        &[b"FT.SEARCH", b"scoped", b"after", b"NOCONTENT"],
        &[b"FT.GET", b"scoped", b"d:a"],
    ] {
        assert_eq!(connection.command(args).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(
        connection.command(&[b"EXEC"]).unwrap(),
        b"*4\r\n:0\r\n*1\r\n:0\r\n*2\r\n:1\r\n$3\r\nd:a\r\n*2\r\n$5\r\nfield\r\n$5\r\nafter\r\n"
    );
    let script = b"redis.call('HSET','d:b','field','after'); redis.call('FT.DEL','scoped','d:a'); return redis.call('FT.SEARCH','scoped','after','NOCONTENT')";
    assert_eq!(
        connection.command(&[b"EVAL", script, b"0"]).unwrap(),
        b"*2\r\n:1\r\n$3\r\nd:b\r\n"
    );
    order(&mut connection, b"scoped", &[b"d:b"]);
    connection.command(&[b"SELECT", b"2"]).unwrap();
    assert_eq!(
        connection
            .command(&[b"FT.SEARCH", b"scoped", b"*"])
            .unwrap(),
        b"*1\r\n:0\r\n"
    );
    connection.command(&[b"SELECT", b"0"]).unwrap();
    assert_eq!(
        connection.command(&[b"FT.GET", b"scoped", b"d:b"]).unwrap(),
        b"*2\r\n$5\r\nfield\r\n$5\r\nafter\r\n"
    );
    assert_eq!(
        connection
            .command(&[
                b"EVAL",
                b"return redis.call('FT.SEARCH','scoped','*')",
                b"0"
            ])
            .unwrap(),
        b"*1\r\n:0\r\n"
    );
    assert_eq!(connection.command(&[b"EVAL", b"redis.call('HSET','d:b','unindexed','value'); return redis.call('FT.SEARCH','scoped','*')", b"0"]).unwrap(),
        b"*1\r\n:0\r\n");
    assert_eq!(connection.command(&[b"EVAL", b"redis.call('HSET','d:b','field','after'); return redis.call('FT.GET','scoped','d:b')", b"0"]).unwrap(),
        b"*4\r\n$5\r\nfield\r\n$5\r\nafter\r\n$9\r\nunindexed\r\n$5\r\nvalue\r\n");
    assert_eq!(connection.command(&[b"FT.SEARCH", b"scoped", b"*"]).unwrap(),
        b"*3\r\n:1\r\n$3\r\nd:b\r\n*4\r\n$5\r\nfield\r\n$5\r\nafter\r\n$9\r\nunindexed\r\n$5\r\nvalue\r\n");
}

#[test]
fn exec_and_lua_search_share_staged_facts_and_failed_load_state() {
    let store = ByteStore::new(8);
    staged_queries(&EmbeddedCommands::memory(&store));
}

#[test]
fn scoped_search_source_and_posting_writes_recover_together() {
    let path = std::env::temp_dir().join(format!(
        "nazo-search-scoped-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let store = nazo_state::DurableStore::open_with_shards(&path, 8).unwrap();
        staged_queries(&EmbeddedCommands::sync(&store));
    }
    {
        let store = nazo_state::DurableStore::open_with_shards(&path, 16).unwrap();
        let runtime = EmbeddedCommands::sync(&store);
        let mut connection = runtime.connect(RespVersion::Resp2);
        order(&mut connection, b"scoped", &[b"d:b"]);
        assert_eq!(connection.command(&[b"EXISTS", b"d:a"]).unwrap(), b":0\r\n");
        assert_eq!(
            connection.command(&[b"FT.GET", b"scoped", b"d:b"]).unwrap(),
            b"*4\r\n$5\r\nfield\r\n$5\r\nafter\r\n$9\r\nunindexed\r\n$5\r\nvalue\r\n"
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn initial_scans_wait_for_exec_or_lua_to_finish() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    for in_lua in [false, true] {
        connection.command(&[b"FLUSHALL"]).unwrap();
        connection
            .command(&[b"HSET", b"existing", b"a", b"red"])
            .unwrap();
        let reply = if in_lua {
            connection.command(&[b"EVAL", b"redis.call('FT.CREATE','i','SCHEMA','a','TEXT'); local before=redis.call('FT.SEARCH','i','*','NOCONTENT'); redis.call('HSET','new','a','red'); return {before,redis.call('FT.SEARCH','i','*','NOCONTENT')}", b"0"]).unwrap()
        } else {
            connection.command(&[b"MULTI"]).unwrap();
            for args in [
                &[b"FT.CREATE".as_slice(), b"i", b"SCHEMA", b"a", b"TEXT"][..],
                &[b"FT.SEARCH", b"i", b"*", b"NOCONTENT"],
                &[b"HSET", b"new", b"a", b"red"],
                &[b"FT.SEARCH", b"i", b"*", b"NOCONTENT"],
            ] {
                assert_eq!(connection.command(args).unwrap(), b"+QUEUED\r\n");
            }
            connection.command(&[b"EXEC"]).unwrap()
        };
        if in_lua {
            assert_eq!(reply, b"*2\r\n*1\r\n:0\r\n*2\r\n:1\r\n$3\r\nnew\r\n");
        } else {
            assert_eq!(
                reply,
                b"*4\r\n+OK\r\n*1\r\n:0\r\n:1\r\n*2\r\n:1\r\n$3\r\nnew\r\n"
            );
        }
        assert_eq!(
            connection
                .command(&[b"FT.SEARCH", b"i", b"*", b"NOCONTENT", b"LIMIT", b"0", b"0"])
                .unwrap(),
            b"*1\r\n:2\r\n"
        );
    }
}
