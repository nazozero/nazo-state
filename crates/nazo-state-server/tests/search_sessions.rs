#![cfg(feature = "search")]

use nazo_state::{ByteStore, Keyspace};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[cfg(feature = "vector")]
#[test]
fn dropping_an_index_keeps_vector_sets_that_replaced_expired_documents() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let db = Keyspace::select(&store, 0);
    assert_eq!(
        client
            .command(&[b"FT.CREATE", b"idx", b"SCHEMA", b"t", b"TEXT"])
            .unwrap(),
        b"+OK\r\n"
    );
    for key in [b"native".as_slice(), b"resp", b"live"] {
        db.hset(key, b"t", b"red").unwrap();
    }
    order(&mut client, b"idx", &[b"native", b"resp", b"live"]);
    for key in [b"native".as_slice(), b"resp"] {
        assert!(store.expire(key, Some(std::time::Instant::now())).unwrap());
    }
    // Exercise both an expired physical row and an already reclaimed one.
    assert!(store.read(b"resp", |value| value.is_none()));
    assert!(db.vadd(b"native", b"m", &[1., 0.]).unwrap());
    assert_eq!(
        client
            .command(&[b"VADD", b"resp", b"VALUES", b"2", b"1", b"0", b"m"])
            .unwrap(),
        b":1\r\n"
    );
    // No intervening query can collect stale postings on behalf of DROPINDEX.
    assert_eq!(
        client.command(&[b"FT.DROPINDEX", b"idx", b"DD"]).unwrap(),
        b"+OK\r\n"
    );
    assert!(db.vismember(b"native", b"m").unwrap());
    assert!(db.vismember(b"resp", b"m").unwrap());
    assert!(!db.exists(b"live").unwrap());
}

#[test]
fn expiring_filter_inputs_refresh_admission_before_query_and_drop() {
    use nazo_state::native::NativeBackend;

    let store = ByteStore::new(16);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    for (index, filter) in [
        (b"shown".as_slice(), b"@show == '1'".as_slice()),
        (b"hidden", b"!exists(@show)"),
        (b"cold", b"@show == '1'"),
    ] {
        assert_eq!(
            c.command(&[
                b"FT.CREATE",
                index,
                b"FILTER",
                filter,
                b"SCHEMA",
                b"t",
                b"TAG"
            ])
            .unwrap(),
            b"+OK\r\n"
        );
    }
    // The plain vector path keeps only a sequence and a reference to its
    // owner. Expiration can invalidate admission without a sequence change.
    assert_eq!(
        c.command(&[
            b"FT.CREATE",
            b"vectors",
            b"FILTER",
            b"@show == '1'",
            b"SCHEMA",
            b"v",
            b"VECTOR",
            b"FLAT",
            b"6",
            b"TYPE",
            b"FLOAT32",
            b"DIM",
            b"16",
            b"DISTANCE_METRIC",
            b"L2",
        ])
        .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        c.command(&[
            b"HSET", b"doc", b"t", b"blue", b"show", b"1", b"v", &[0; 64]
        ])
        .unwrap(),
        b":3\r\n"
    );
    order(&mut c, b"shown", &[b"doc"]);
    order(&mut c, b"hidden", &[]);
    assert_eq!(
        c.command(&[b"HPEXPIRE", b"doc", b"100", b"FIELDS", b"1", b"show"])
            .unwrap(),
        b"*1\r\n:1\r\n"
    );
    // The physical source and its postings can be on different shards.
    order(&mut c, b"vectors", &[b"doc"]);
    order(&mut c, b"shown", &[b"doc"]);
    order(&mut c, b"hidden", &[]);
    std::thread::sleep(std::time::Duration::from_millis(120));
    order(&mut c, b"shown", &[]);
    order(&mut c, b"vectors", &[]);
    order(&mut c, b"hidden", &[b"doc"]);
    store.native_sweep_subexpiry(16).unwrap();
    assert_eq!(
        c.command(&[b"FT.DROPINDEX", b"cold", b"DD"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        c.command(&[b"HGET", b"doc", b"t"]).unwrap(),
        b"$4\r\nblue\r\n"
    );
    order(&mut c, b"hidden", &[b"doc"]);
}

#[test]
fn expiring_text_drops_its_synonyms_but_keeps_live_expansions() {
    let store = ByteStore::new(16);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    for args in [
        &[
            b"FT.CREATE".as_slice(),
            b"idx",
            b"SCHEMA",
            b"a",
            b"TEXT",
            b"b",
            b"TEXT",
        ][..],
        &[b"FT.SYNUPDATE", b"idx", b"g1", b"red", b"blue"],
        &[b"FT.SYNUPDATE", b"idx", b"g2", b"six", b"seven"],
    ] {
        assert_eq!(c.command(args).unwrap(), b"+OK\r\n");
    }
    assert_eq!(
        c.command(&[b"HSET", b"doc", b"a", b"red", b"b", b"six"])
            .unwrap(),
        b":2\r\n"
    );
    assert_eq!(
        c.command(&[b"HPEXPIRE", b"doc", b"100", b"FIELDS", b"1", b"a"])
            .unwrap(),
        b"*1\r\n:1\r\n"
    );
    let mut query = |word: &[u8]| {
        c.command(&[b"FT.SEARCH", b"idx", word, b"NOCONTENT"])
            .unwrap()
    };
    let hit = b"*2\r\n:1\r\n$3\r\ndoc\r\n";
    assert_eq!(query(b"blue"), hit);
    assert_eq!(query(b"seven"), hit);
    std::thread::sleep(std::time::Duration::from_millis(120));
    assert_eq!(query(b"red"), b"*1\r\n:0\r\n");
    assert_eq!(query(b"blue"), b"*1\r\n:0\r\n");
    assert_eq!(query(b"seven"), hit);
}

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

#[test]
fn initial_scans_wait_for_exec_to_finish() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    {
        connection.command(&[b"FLUSHALL"]).unwrap();
        connection
            .command(&[b"HSET", b"existing", b"a", b"red"])
            .unwrap();
        let reply = {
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
        {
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

fn decode(reply: &[u8]) -> nazo_state_server::resp_codec::Frame<'_> {
    use nazo_state_server::resp_codec::{Decoder, Limits};
    let (frame, size) = Decoder::default()
        .decode(reply, RespVersion::Resp2, Limits::default())
        .unwrap()
        .unwrap();
    assert_eq!(size, reply.len());
    frame
}

fn cursor(reply: &[u8]) -> String {
    use nazo_state_server::resp_codec::Frame;
    let frame = decode(reply);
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

        _ => connection.command(request).unwrap(),
    }
}

#[test]
fn legacy_drop_arity_keeps_queue_and_execution_errors_distinct() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    for (verb, excess_name, needs_index) in [
        ("FT.DROP", "_FT.DROP", false),
        ("FT._DROPIFX", "_FT.DROP", false),
        ("FT.DROPINDEX", "_FT.DROPINDEX", true),
        ("FT._DROPINDEXIFX", "_FT.DROPINDEX", true),
    ] {
        let missing = [verb.as_bytes()];
        let excess = [verb.as_bytes(), b"idx", b"x", b"y"];
        for (args, error_name, queue_error) in [
            (missing.as_slice(), verb, needs_index),
            (excess.as_slice(), excess_name, false),
        ] {
            let error = format!("-ERR wrong number of arguments for '{error_name}' command\r\n");
            assert_eq!(client.command(args).unwrap(), error.as_bytes());
            assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
            if queue_error {
                assert_eq!(client.command(args).unwrap(), error.as_bytes());
                assert!(
                    client
                        .command(&[b"EXEC"])
                        .unwrap()
                        .starts_with(b"-EXECABORT")
                );
            } else {
                assert_eq!(client.command(args).unwrap(), b"+QUEUED\r\n");
                assert_eq!(
                    client.command(&[b"EXEC"]).unwrap(),
                    format!("*1\r\n{error}").as_bytes()
                );
            }
        }
    }
}

#[test]
fn aggregate_vector_columns_use_the_index_owner_but_load_uses_the_selected_database() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        c.command(&[
            b"FT.CREATE",
            b"idx",
            b"SCHEMA",
            b"raw",
            b"AS",
            b"v",
            b"VECTOR",
            b"FLAT",
            b"6",
            b"TYPE",
            b"FLOAT32",
            b"DIM",
            b"16",
            b"DISTANCE_METRIC",
            b"L2",
            b"team",
            b"AS",
            b"label",
            b"TAG",
            b"city",
            b"TAG",
            b"missing",
            b"TAG",
        ])
        .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        c.command(&[
            b"HSET", b"doc", b"raw", &[0; 64], b"team", b"blue", b"city", b"X"
        ])
        .unwrap(),
        b":3\r\n"
    );
    assert_eq!(c.command(&[b"SELECT", b"1"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        c.command(&[b"HSET", b"doc", b"team", b"other", b"city", b"Y"])
            .unwrap(),
        b":2\r\n"
    );
    // Both writes reach the index. Select the blue posting while DB 1
    // supplies different content for the same display key.
    let query = b"@label:{blue}";
    assert_eq!(
        c.command(&[
            b"FT.AGGREGATE",
            b"idx",
            query,
            b"GROUPBY",
            b"2",
            b"@label",
            b"@city"
        ])
        .unwrap(),
        b"*2\r\n:1\r\n*4\r\n$5\r\nlabel\r\n$4\r\nblue\r\n$4\r\ncity\r\n$1\r\nX\r\n"
    );
    assert_eq!(
        c.command(&[b"FT.AGGREGATE", b"idx", query, b"LOAD", b"1", b"@label"])
            .unwrap(),
        b"*2\r\n:1\r\n*2\r\n$5\r\nlabel\r\n$5\r\nother\r\n"
    );
}

#[test]
fn aggregate_load_all_uses_the_same_expression_names_with_or_without_a_cursor() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    cursor_setup(&mut client);
    for key in [b"1", b"2", b"3"] {
        client.command(&[b"HSET", key, b"extra", b"alpha"]).unwrap();
    }
    for cursor in [false, true] {
        for (load, field, ok) in [
            (b"*".as_slice(), b"@extra".as_slice(), false),
            (b"*", b"@n", true),
            (b"1", b"@extra", true),
        ] {
            for filter in [false, true] {
                let mut args: Vec<&[u8]> = vec![b"FT.AGGREGATE", b"i", b"*", b"LOAD", load];
                if load == b"1" {
                    args.push(field);
                }
                if filter {
                    args.extend_from_slice(&[b"FILTER", field]);
                } else {
                    args.extend_from_slice(&[b"APPLY", field, b"AS", b"y"]);
                }
                if cursor {
                    args.extend_from_slice(&[b"WITHCURSOR", b"COUNT", b"10"]);
                }
                let reply = client.command(&args).unwrap();
                if ok {
                    assert!(reply.starts_with(b"*"), "{reply:?}");
                } else {
                    assert_eq!(
                        reply,
                        b"-SEARCH_PROP_NOT_FOUND Property not loaded nor in pipeline: `extra`\r\n"
                    );
                }
            }
        }
    }
}

#[test]
fn aggregate_cursor_preserves_projection_order_aliases_and_missing_fields() {
    use nazo_state_server::resp_codec::Frame;

    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    cursor_setup(&mut client);
    for key in [b"1", b"2", b"3"] {
        client.command(&[b"HSET", key, b"raw", b"\0\xff"]).unwrap();
    }
    // Sorting materializes the input. All later stages resume on each page.
    let mut args: Vec<&[u8]> = vec![
        b"FT.AGGREGATE",
        b"i",
        b"*",
        b"SORTBY",
        b"2",
        b"@n",
        b"ASC",
        b"LOAD",
        b"7",
        b"@n",
        b"AS",
        b"alias",
        b"@raw",
        b"AS",
        b"alias",
        b"@missing",
        b"FILTER",
        b"!exists(@missing)",
        b"FILTER",
        b"@n > 1",
        b"APPLY",
        b"@n + 1",
        b"AS",
        b"score",
        b"LOAD",
        b"3",
        b"@n",
        b"AS",
        b"alias",
        b"LOAD",
        b"*",
        b"APPLY",
        b"@score + 1",
        b"AS",
        b"score",
    ];
    let reply = client.command(&args).unwrap();
    let Frame::Array(rows) = decode(&reply) else {
        panic!("expected aggregate rows, got {reply:?}");
    };
    let row = |n: &'static [u8], score: &'static [u8]| {
        Frame::Array(vec![
            Frame::Bulk(b"n"),
            Frame::Bulk(n),
            Frame::Bulk(b"alias"),
            Frame::Bulk(b"\0\xff"),
            Frame::Bulk(b"score"),
            Frame::Bulk(score),
            Frame::Bulk(b"raw"),
            Frame::Bulk(b"\0\xff"),
        ])
    };
    assert_eq!(rows, [Frame::Integer(2), row(b"2", b"4"), row(b"3", b"5")]);
    args.extend([b"WITHCURSOR".as_slice(), b"COUNT", b"1"]);
    let mut page = client.command(&args).unwrap();
    for (expected, total) in rows[1..].iter().zip([2, 0]) {
        let id = cursor(&page);
        let Frame::Array(parts) = decode(&page) else {
            unreachable!()
        };
        assert_eq!(
            parts[0],
            Frame::Array(vec![Frame::Integer(total), expected.clone()])
        );
        page = client
            .command(&[b"FT.CURSOR", b"READ", b"i", id.as_bytes()])
            .unwrap();
    }
    assert_eq!(page, b"*2\r\n*1\r\n:0\r\n:0\r\n");
}

#[test]
fn safeadd_preserves_custom_metadata_when_installing_an_internal_field() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        client
            .command(&[
                b"FT.CREATE",
                b"i",
                b"SCORE_FIELD",
                b"weight",
                b"PAYLOAD_FIELD",
                b"data",
                b"SCHEMA",
                b"n",
                b"NUMERIC",
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        client
            .command(&[
                b"FT.SAFEADD",
                b"i",
                b"d",
                b"0.75",
                b"PAYLOAD",
                b"internal",
                b"LANGUAGE",
                b"english",
                b"FIELDS",
                b"n",
                b"2",
                b"weight",
                b"0.5",
                b"data",
                b"custom",
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        client
            .command(&[
                b"FT.ADD", b"i", b"d", b"1", b"REPLACE", b"PARTIAL", b"IF", b"@n == 2", b"FIELDS",
                b"n", b"3",
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        client
            .command(&[
                b"FT.SEARCH",
                b"i",
                b"@n:[3 3]",
                b"WITHSCORES",
                b"SCORER",
                b"DOCSCORE",
                b"WITHPAYLOADS",
                b"NOCONTENT",
            ])
            .unwrap(),
        b"*4\r\n:1\r\n$1\r\nd\r\n$3\r\n0.5\r\n$6\r\ncustom\r\n"
    );
    assert_eq!(
        client
            .command(&[b"HMGET", b"d", b"__score", b"__payload", b"__language"])
            .unwrap(),
        b"*3\r\n$1\r\n1\r\n$8\r\ninternal\r\n$7\r\nenglish\r\n"
    );
}

#[test]
fn cursor_pages_cross_ordinary_exec_boundaries() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    for (start, read) in [("ordinary", "exec"), ("exec", "ordinary")] {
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
    {
        let scope = "exec";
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
            } else {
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
fn catalog_alias_update_preserves_cursors_until_the_index_is_recreated() {
    let store = ByteStore::new(4);
    {
        let runtime = EmbeddedCommands::memory(&store);
        cursor_setup(&mut runtime.connect(RespVersion::Resp2));
    }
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

#[test]
fn staged_hash_metadata_survives_mixed_reads_and_conditional_stores() {
    for index in [false, true] {
        let store = ByteStore::new(8);
        let db = EmbeddedCommands::memory(&store);
        let mut c = db.connect(RespVersion::Resp2);
        for i in 0u32..512 {
            assert_eq!(
                c.command(&[b"HSET", b"doc", &i.to_be_bytes(), b"0"])
                    .unwrap(),
                b":1\r\n"
            );
        }
        if index {
            assert_eq!(
                c.command(&[b"FT.CREATE", b"idx", b"SCHEMA", b"tag", b"TAG"])
                    .unwrap(),
                b"+OK\r\n"
            );
        }
        let mut run = |args: &[&[u8]]| c.command(args).unwrap();
        assert_eq!(run(&[b"WATCH", b"doc"]), b"+OK\r\n");
        assert_eq!(run(&[b"MULTI"]), b"+OK\r\n");
        for cmd in [
            &[b"EXISTS".as_slice(), b"doc", b"missing", b"doc"][..],
            &[b"HSET", b"doc", b"tag", b"red"],
            &[b"TYPE", b"doc"],
            &[b"PTTL", b"doc"],
            &[b"SET", b"doc", b"no", b"nx"],
            &[b"MGET", b"doc", b"missing"],
            &[b"HLEN", b"doc"],
            &[b"HSCAN", b"doc", b"512", b"COUNT", b"1"],
            &[b"HRANDFIELD", b"doc", b"0"],
        ] {
            assert_eq!(run(cmd), b"+QUEUED\r\n");
        }
        assert_eq!(
            run(&[b"EXEC"]),
            b"*9\r\n:2\r\n:1\r\n+hash\r\n:-1\r\n$-1\r\n*2\r\n$-1\r\n$-1\r\n:513\r\n*2\r\n$1\r\n0\r\n*2\r\n$3\r\ntag\r\n$3\r\nred\r\n*0\r\n"
        );
        if index {
            assert_eq!(
                run(&[b"FT.SEARCH", b"idx", b"@tag:{red}", b"NOCONTENT"]),
                b"*2\r\n:1\r\n$3\r\ndoc\r\n"
            );
        }
    }
}

#[test]
fn staged_scores_mix_with_indexed_fields_and_qualified_keys() {
    let store = ByteStore::new(8);
    let engine = EmbeddedCommands::memory(&store);
    let mut conn = engine.connect(RespVersion::Resp2);
    let mut q = |a: &[&[u8]]| conn.command(a).unwrap();
    assert_eq!(
        q(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"tag",
            b"TAG"
        ]),
        b"+OK\r\n"
    );
    for j in 0..256 {
        let key = j.to_string();
        assert_eq!(
            q(&[b"ZADD", b"z", key.as_bytes(), key.as_bytes()]),
            b":1\r\n"
        );
    }
    assert_eq!(q(&[b"WATCH", b"z"]), b"+OK\r\n");
    assert_eq!(q(&[b"MULTI"]), b"+OK\r\n");
    for command in [
        &[b"ZINCRBY".as_slice(), b"z", b"-6.5", b"6"][..],
        &[b"ZREM", b"z", b"1"],
        &[b"ZRANK", b"z", b"0"],
        &[b"ZMSCORE", b"z", b"6", b"1"],
        &[b"ZRANGE", b"z", b"0", b"2"],
        &[b"HSET", b"doc:a", b"tag", b"blue"],
        &[b"SELECT", b"2"],
        &[b"SET", b"z", b"other"],
        &[b"SELECT", b"0"],
        &[b"ZCARD", b"z"],
    ] {
        assert_eq!(q(command), b"+QUEUED\r\n");
    }
    assert_eq!(q(&[b"EXEC"]),b"*10\r\n$4\r\n-0.5\r\n:1\r\n:1\r\n*2\r\n$4\r\n-0.5\r\n$-1\r\n*3\r\n$1\r\n6\r\n$1\r\n0\r\n$1\r\n2\r\n:1\r\n+OK\r\n+OK\r\n+OK\r\n:255\r\n");
    assert_eq!(
        q(&[b"FT.SEARCH", b"idx", b"@tag:{blue}", b"NOCONTENT"]),
        b"*2\r\n:1\r\n$5\r\ndoc:a\r\n"
    );
}

#[test]
fn stream_transaction_reads_patched_pages_with_hash_and_db_switch() {
    let store = ByteStore::new(8);
    let engine = EmbeddedCommands::memory(&store);
    let mut conn = engine.connect(RespVersion::Resp2);
    let mut q = |a: &[&[u8]]| conn.command(a).unwrap();
    assert_eq!(
        q(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"tag",
            b"TAG"
        ]),
        b"+OK\r\n"
    );
    for j in 1..=300 {
        let key = format!("{j}-0");
        assert!(q(&[b"XADD", b"s", key.as_bytes(), b"n", b"v"]).starts_with(b"$"));
    }
    assert_eq!(q(&[b"WATCH", b"s"]), b"+OK\r\n");
    assert_eq!(q(&[b"MULTI"]), b"+OK\r\n");
    for a in [
        &[b"XDEL".as_slice(), b"s", b"100-0", b"200-0"][..],
        &[b"XADD", b"s", b"301-0", b"f", b"v"],
        &[b"XDEL", b"s", b"301-0", b"200-0"],
        &[b"XRANGE", b"s", b"100-0", b"100-0"],
        &[b"XREVRANGE", b"s", b"+", b"-", b"COUNT", b"1"],
        &[b"HSET", b"doc:a", b"tag", b"blue"],
        &[b"SELECT", b"2"],
        &[b"SET", b"s", b"outside"],
        &[b"SELECT", b"0"],
        &[b"XLEN", b"s"],
    ] {
        assert_eq!(q(a), b"+QUEUED\r\n");
    }
    let reply = q(&[b"EXEC"]);
    assert_eq!(
        String::from_utf8(reply).unwrap(),
        "*10\r\n:2\r\n$5\r\n301-0\r\n:1\r\n*0\r\n*1\r\n*2\r\n$5\r\n300-0\r\n*2\r\n$1\r\nn\r\n$1\r\nv\r\n:1\r\n+OK\r\n+OK\r\n+OK\r\n:298\r\n"
    );
    assert_eq!(q(&[b"XLEN", b"s"]), b":298\r\n");
    assert_eq!(
        q(&[b"FT.SEARCH", b"idx", b"@tag:{blue}", b"NOCONTENT"]),
        b"*2\r\n:1\r\n$5\r\ndoc:a\r\n"
    );
}

#[test]
fn normalized_scorers_handle_empty_and_zero_score_results_and_preserve_explanations() {
    let store = ByteStore::new(8);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        connection
            .command(&[
                b"FT.CREATE",
                b"i",
                b"SCORE",
                b"0",
                b"SCHEMA",
                b"title",
                b"TEXT"
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    let query = |scorer: &[u8], conn: &mut nazo_state_server::EmbeddedConnection<'_, '_>| {
        String::from_utf8(
            conn.command(&[
                b"FT.SEARCH",
                b"i",
                b"cat",
                b"NOCONTENT",
                b"WITHSCORES",
                b"EXPLAINSCORE",
                b"SCORER",
                scorer,
            ])
            .unwrap(),
        )
        .unwrap()
    };
    for scorer in [b"BM25STD.NORM", b"BM25STD.TANH"] {
        assert_eq!(query(scorer, &mut connection), "*1\r\n:0\r\n");
    }
    Keyspace::select(&store, 0)
        .hset(b"doc", b"title", b"cat")
        .unwrap();
    let base = query(b"BM25STD", &mut connection);
    let norm = query(b"bm25std.norm", &mut connection);
    let tanh = query(b"bm25std.tanh", &mut connection);
    let (prefix, tree) = base.split_once("+Final BM25 :").unwrap();
    assert!(prefix.contains("$1\r\n0\r\n"));
    let (_, children) = tree.split_once("\r\n").unwrap();
    assert_eq!(
        norm,
        format!(
            "{prefix}+Final BM25STD.NORM: 0.00 = Original Score: 0.00 / Max Score: 0.00\r\n{children}"
        )
    );
    assert!(tanh.starts_with(&format!("{prefix}+Final Normalized BM25 : tanh(")));
    assert!(tanh.ends_with(&format!("\r\n*1\r\n*2\r\n+Final BM25 :{tree}")));
    assert_eq!(
        connection
            .command(&[b"FT.CONFIG", b"SET", b"DEFAULT_SCORER", b"BM25STD.TANH"])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        connection
            .command(&[
                b"FT.SEARCH",
                b"i",
                b"cat",
                b"NOCONTENT",
                b"WITHSCORES",
                b"EXPLAINSCORE"
            ])
            .unwrap(),
        tanh.as_bytes()
    );
}

#[test]
fn an_unrepresentable_temporary_interval_cannot_expire_a_document() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    client.command(&[b"HSET", b"d:1", b"v", b"red"])?;
    let create = |seconds| {
        [
            b"FT.CREATE".as_slice(),
            b"idx",
            b"TEMPORARY",
            seconds,
            b"SCHEMA",
            b"v",
            b"TEXT",
        ]
    };
    assert!(
        client
            .command(&create(b"9223372036854776"))?
            .starts_with(b"-SEARCH_PARSE_ARGS")
    );
    assert_eq!(client.command(&create(b"3600"))?, b"+OK\r\n");
    assert_eq!(client.command(&[b"EXISTS", b"d:1"])?, b":1\r\n");
    Ok(())
}

#[test]
fn scope_transactions_delete_wide_key_lists_without_a_second_key_cap() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        client.command(&[
            b"FT.CREATE",
            b"i",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"d:",
            b"SCHEMA",
            b"v",
            b"TEXT"
        ])?,
        b"+OK\r\n"
    );
    client.command(&[b"HSET", b"d:1", b"v", b"red"])?;
    for verb in [b"DEL".as_slice(), b"UNLINK"] {
        assert_eq!(client.command(&[b"SADD", b"set", b"x"])?, b":1\r\n");
        client.command(&[b"MULTI"])?;
        assert_eq!(client.command(&[b"SADD", b"set", b"y"])?, b"+QUEUED\r\n");
        let mut args = vec![verb, b"set"];
        args.resize(66, b"dummy");
        assert_eq!(client.command(&args)?, b"+QUEUED\r\n");
        assert_eq!(client.command(&[b"HGET", b"d:1", b"v"])?, b"+QUEUED\r\n");
        assert_eq!(
            client.command(&[b"EXEC"])?,
            b"*3\r\n:1\r\n:1\r\n$3\r\nred\r\n"
        );
        assert_eq!(client.command(&[b"EXISTS", b"set"])?, b":0\r\n");
    }
    Ok(())
}
