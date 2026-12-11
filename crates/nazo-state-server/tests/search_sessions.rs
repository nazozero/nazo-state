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
    #[cfg(feature = "lua")]
    {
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
        #[cfg(feature = "lua")]
        {
            order(&mut connection, b"scoped", &[b"d:b"]);
            assert_eq!(connection.command(&[b"EXISTS", b"d:a"]).unwrap(), b":0\r\n");
            assert_eq!(
                connection.command(&[b"FT.GET", b"scoped", b"d:b"]).unwrap(),
                b"*4\r\n$5\r\nfield\r\n$5\r\nafter\r\n$9\r\nunindexed\r\n$5\r\nvalue\r\n"
            );
        }
        #[cfg(not(feature = "lua"))]
        {
            order(&mut connection, b"scoped", &[b"d:a"]);
            assert_eq!(
                connection.command(&[b"FT.GET", b"scoped", b"d:a"]).unwrap(),
                b"*2\r\n$5\r\nfield\r\n$5\r\nafter\r\n"
            );
        }
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn initial_scans_wait_for_exec_or_lua_to_finish() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    for in_lua in [
        false,
        #[cfg(feature = "lua")]
        true,
    ] {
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

#[test]
fn schema_edits_only_repair_load_failures_for_reindexed_documents() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    for source in [b"0".as_slice(), b"1"] {
        for (action, reindexed) in [
            (
                &[
                    b"FT.ALTER".as_slice(),
                    b"i",
                    b"SCHEMA",
                    b"ADD",
                    b"b",
                    b"TAG",
                ][..],
                source == b"0",
            ),
            (
                &[
                    b"FT.SYNUPDATE".as_slice(),
                    b"i",
                    b"g",
                    b"SKIPINITIALSCAN",
                    b"red",
                    b"blue",
                ][..],
                false,
            ),
            (
                &[b"FT.SYNUPDATE".as_slice(), b"i", b"g", b"red", b"blue"][..],
                source == b"0",
            ),
        ] {
            connection.command(&[b"SELECT", b"0"]).unwrap();
            connection.command(&[b"FLUSHALL"]).unwrap();
            connection
                .command(&[b"FT.CREATE", b"i", b"SCHEMA", b"a", b"TEXT"])
                .unwrap();
            connection.command(&[b"SELECT", source]).unwrap();
            connection
                .command(&[b"HSET", b"doc", b"a", b"red", b"b", b"x"])
                .unwrap();
            connection
                .command(&[b"SELECT", if source == b"0" { b"1" } else { b"0" }])
                .unwrap();
            let query = &[b"FT.SEARCH".as_slice(), b"i", b"*"];
            assert_eq!(connection.command(query).unwrap(), b"*1\r\n:0\r\n");
            connection.command(&[b"SELECT", source]).unwrap();
            assert_eq!(connection.command(query).unwrap(), b"*1\r\n:0\r\n");
            assert_eq!(connection.command(action).unwrap(), b"+OK\r\n");
            let response = connection.command(query).unwrap();
            if reindexed {
                assert!(response.starts_with(b"*3\r\n:1\r\n"));
            } else {
                assert_eq!(response, b"*1\r\n:0\r\n");
            }
            connection
                .command(&[b"HSET", b"doc", b"a", b"red"])
                .unwrap();
            assert!(
                connection
                    .command(query)
                    .unwrap()
                    .starts_with(b"*3\r\n:1\r\n")
            );
        }
    }
}

fn cursor(reply: &[u8]) -> String {
    use nazo_state_server::resp_codec::{Decoder, Frame, Limits};
    let (frame, size) = Decoder::default()
        .decode(reply, RespVersion::Resp2, Limits::default())
        .unwrap()
        .unwrap();
    assert_eq!(size, reply.len());
    let Frame::Array(page) = frame else {
        panic!("not a cursor page: {frame:?}")
    };
    let Frame::Integer(id) = page[1] else {
        panic!("missing cursor: {page:?}")
    };
    assert_ne!(id, 0);
    id.to_string()
}

fn cursor_setup(connection: &mut nazo_state_server::EmbeddedConnection<'_, '_>) {
    connection.command(&[b"FLUSHALL"]).unwrap();
    assert_eq!(
        connection
            .command(&[b"FT.CREATE", b"i", b"SCHEMA", b"n", b"NUMERIC"])
            .unwrap(),
        b"+OK\r\n"
    );
    for key in [b"1", b"2", b"3"] {
        connection.command(&[b"HSET", key, b"n", key]).unwrap();
    }
}

const CURSOR_START: &[&[u8]] = &[
    b"FT.AGGREGATE",
    b"i",
    b"*",
    b"LOAD",
    b"1",
    b"@n",
    b"SORTBY",
    b"2",
    b"@n",
    b"ASC",
    b"WITHCURSOR",
    b"COUNT",
    b"1",
];

fn scoped_command(
    connection: &mut nazo_state_server::EmbeddedConnection<'_, '_>,
    scope: &str,
    request: &[&[u8]],
) -> Vec<u8> {
    match scope {
        "exec" => {
            connection.command(&[b"MULTI"]).unwrap();
            assert_eq!(connection.command(request).unwrap(), b"+QUEUED\r\n");
            connection
                .command(&[b"EXEC"])
                .unwrap()
                .strip_prefix(b"*1\r\n")
                .unwrap()
                .to_vec()
        }
        "lua" => {
            let mut args = vec![b"EVAL".as_slice(), b"return redis.call(unpack(ARGV))", b"0"];
            args.extend_from_slice(request);
            connection.command(&args).unwrap()
        }
        _ => connection.command(request).unwrap(),
    }
}

#[test]
fn cursor_pages_cross_ordinary_exec_and_lua_boundaries() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    for (start, read) in [
        ("ordinary", "exec"),
        #[cfg(feature = "lua")]
        ("ordinary", "lua"),
        ("exec", "ordinary"),
        #[cfg(feature = "lua")]
        ("lua", "ordinary"),
    ] {
        cursor_setup(&mut connection);
        let id = cursor(&scoped_command(&mut connection, start, CURSOR_START));
        let read = scoped_command(
            &mut connection,
            read,
            &[b"FT.CURSOR", b"READ", b"i", id.as_bytes()],
        );
        assert_eq!(
            read,
            format!("*2\r\n*2\r\n:0\r\n*2\r\n$1\r\nn\r\n$1\r\n2\r\n:{id}\r\n").as_bytes()
        );
        let read = connection
            .command(&[b"FT.CURSOR", b"READ", b"i", id.as_bytes()])
            .unwrap();
        assert_eq!(
            read,
            format!("*2\r\n*2\r\n:0\r\n*2\r\n$1\r\nn\r\n$1\r\n3\r\n:{id}\r\n").as_bytes()
        );
    }
}

#[test]
fn final_catalog_images_distinguish_recreate_flush_and_live_alter() {
    let store = ByteStore::new(4);
    let first = EmbeddedCommands::memory(&store);
    let second = EmbeddedCommands::memory(&store);
    let mut owner = first.connect(RespVersion::Resp2);
    let mut writer = second.connect(RespVersion::Resp2);
    for scope in [
        "exec",
        #[cfg(feature = "lua")]
        "lua",
    ] {
        for action in ["drop", "flush", "alter"] {
            cursor_setup(&mut owner);
            let id = cursor(&owner.command(CURSOR_START).unwrap());
            if action == "alter" {
                assert_eq!(
                    scoped_command(
                        &mut writer,
                        scope,
                        &[b"FT.ALTER", b"i", b"SCHEMA", b"ADD", b"t", b"TEXT"]
                    ),
                    b"+OK\r\n"
                );
            } else if scope == "exec" {
                writer.command(&[b"MULTI"]).unwrap();
                writer
                    .command(if action == "drop" {
                        &[b"FT.DROPINDEX", b"i"]
                    } else {
                        &[b"FLUSHDB"]
                    })
                    .unwrap();
                writer
                    .command(&[b"FT.CREATE", b"i", b"SCHEMA", b"n", b"NUMERIC"])
                    .unwrap();
                assert_eq!(writer.command(&[b"EXEC"]).unwrap(), b"*2\r\n+OK\r\n+OK\r\n");
            } else {
                let first = if action == "drop" {
                    "redis.call('FT.DROPINDEX','i')"
                } else {
                    "redis.call('FLUSHDB')"
                };
                let script =
                    format!("{first}; return redis.call('FT.CREATE','i','SCHEMA','n','NUMERIC')");
                assert_eq!(
                    writer.command(&[b"EVAL", script.as_bytes(), b"0"]).unwrap(),
                    b"+OK\r\n"
                );
            }
            let reply = owner
                .command(&[b"FT.CURSOR", b"READ", b"i", id.as_bytes()])
                .unwrap();
            let expected = match action {
                "drop" => {
                    "-SEARCH_INDEX_DROPPED_BG The index was dropped while the cursor was idle\r\n"
                        .to_owned()
                }
                "flush" => format!("-Cursor not found, id: {id}\r\n"),
                _ => format!("*2\r\n*2\r\n:0\r\n*2\r\n$1\r\nn\r\n$1\r\n2\r\n:{id}\r\n"),
            };
            assert_eq!(reply, expected.as_bytes(), "{scope}/{action}");
        }
    }
}

#[test]
fn another_runtime_catalog_edit_preserves_live_document_failures() {
    let store = ByteStore::new(4);
    let first = EmbeddedCommands::memory(&store);
    let second = EmbeddedCommands::memory(&store);
    let mut reader = first.connect(RespVersion::Resp2);
    let mut writer = second.connect(RespVersion::Resp2);
    reader
        .command(&[b"FT.CREATE", b"i", b"SCHEMA", b"a", b"TEXT"])
        .unwrap();
    reader.command(&[b"HSET", b"doc", b"a", b"red"]).unwrap();
    reader.command(&[b"SELECT", b"1"]).unwrap();
    assert_eq!(
        reader.command(&[b"FT.SEARCH", b"i", b"*"]).unwrap(),
        b"*1\r\n:0\r\n"
    );
    reader.command(&[b"SELECT", b"0"]).unwrap();
    for edit in [
        &[b"FT.ALIASADD".as_slice(), b"alias", b"i"][..],
        &[
            b"FT.ALTER",
            b"i",
            b"SKIPINITIALSCAN",
            b"SCHEMA",
            b"ADD",
            b"b",
            b"TAG",
        ],
    ] {
        assert_eq!(writer.command(edit).unwrap(), b"+OK\r\n");
        assert_eq!(
            reader.command(&[b"FT.SEARCH", b"i", b"*"]).unwrap(),
            b"*1\r\n:0\r\n"
        );
    }
    writer.command(&[b"FT.DROPINDEX", b"i"]).unwrap();
    writer
        .command(&[b"FT.CREATE", b"i", b"SCHEMA", b"a", b"TEXT"])
        .unwrap();
    assert!(
        reader
            .command(&[b"FT.SEARCH", b"i", b"*"])
            .unwrap()
            .starts_with(b"*3\r\n:1\r\n")
    );
}

#[test]
fn legacy_catalog_upgrade_preserves_cursors_until_the_index_is_recreated() {
    let store = ByteStore::new(4);
    {
        let runtime = EmbeddedCommands::memory(&store);
        cursor_setup(&mut runtime.connect(RespVersion::Resp2));
    }
    // Reproduce the persisted three-element catalog before incarnation IDs.
    // Source rows and committed document IDs are retained unchanged.
    let mut image: serde_json::Value = store.read(b"\xffFT", |raw| {
        serde_json::from_slice(raw.unwrap()).unwrap()
    });
    image.as_array_mut().unwrap().truncate(3);
    for index in image[0].as_array_mut().unwrap() {
        index[1].as_object_mut().unwrap().remove("incarnation");
    }
    store.set(b"\xffFT", &serde_json::to_vec(&image).unwrap());
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    let id = cursor(&connection.command(CURSOR_START).unwrap());
    assert_eq!(
        connection
            .command(&[b"FT.ALIASADD", b"alias", b"i"])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        connection
            .command(&[b"FT.CURSOR", b"READ", b"alias", id.as_bytes()])
            .unwrap(),
        format!("*2\r\n*2\r\n:0\r\n*2\r\n$1\r\nn\r\n$1\r\n2\r\n:{id}\r\n").as_bytes()
    );
    connection.command(&[b"FT.DROPINDEX", b"i"]).unwrap();
    connection
        .command(&[b"FT.CREATE", b"i", b"SCHEMA", b"n", b"NUMERIC"])
        .unwrap();
    assert_eq!(
        connection
            .command(&[b"FT.CURSOR", b"READ", b"i", id.as_bytes()])
            .unwrap(),
        b"-SEARCH_INDEX_DROPPED_BG The index was dropped while the cursor was idle\r\n"
    );
}

#[test]
fn cursor_capacity_belongs_to_one_live_index_and_is_released_on_close() {
    for action in ["other", "recreate", "flush", "delete", "exhaust"] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut connection = runtime.connect(RespVersion::Resp2);
        cursor_setup(&mut connection);
        let mut id = String::new();
        for _ in 0..128 {
            id = cursor(&connection.command(CURSOR_START).unwrap());
        }
        assert_eq!(
            connection.command(CURSOR_START).unwrap(),
            b"-SEARCH_LIMIT_OVER INDEX_CURSOR_LIMIT of 128 has been reached for an index\r\n"
        );
        let mut start = CURSOR_START.to_vec();
        match action {
            "other" => {
                connection
                    .command(&[b"FT.CREATE", b"j", b"SCHEMA", b"n", b"NUMERIC"])
                    .unwrap();
                start[1] = b"j";
            }
            "recreate" => {
                connection.command(&[b"FT.DROPINDEX", b"i"]).unwrap();
                connection
                    .command(&[b"FT.CREATE", b"i", b"SCHEMA", b"n", b"NUMERIC"])
                    .unwrap();
            }
            "flush" => cursor_setup(&mut connection),
            "delete" => {
                connection
                    .command(&[b"FT.CURSOR", b"DEL", b"i", id.as_bytes()])
                    .unwrap();
            }
            _ => {
                connection
                    .command(&[b"FT.CURSOR", b"READ", b"i", id.as_bytes(), b"COUNT", b"10"])
                    .unwrap();
            }
        }
        cursor(&connection.command(&start).unwrap());
    }
}
