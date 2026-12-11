//! Exercise the service trait explicitly: `Memory::put` is a different, raw API.
use super::{Engine, Memory};
use crate::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
use nazo_state::{
    DatabaseId, KeyObserver, KeyPublication,
    native::{HashExpireCondition, Native, NativeBackend, catalog, encode_string},
};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Row = (Vec<u8>, Option<Instant>, bool);

fn row(store: &Memory, key: &[u8]) -> Row {
    <Memory as Engine>::entry(store, key, |entry| {
        let entry = entry.unwrap();
        (entry.value.to_vec(), entry.expires_at, entry.no_evict)
    })
    .unwrap()
}

fn logical_row(store: &Memory, database: u64, key: &[u8]) -> Row {
    DatabaseId(database).with_key(key, |physical| row(store, physical))
}

#[track_caller]
fn ask(client: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]], expected: &[u8]) {
    assert_eq!(client.command(args).unwrap(), expected, "{args:?}");
}

fn request(args: &[&[u8]]) -> Vec<u8> {
    let mut wire = format!("*{}\r\n", args.len()).into_bytes();
    for argument in args {
        wire.extend_from_slice(format!("${}\r\n", argument.len()).as_bytes());
        wire.extend_from_slice(argument);
        wire.extend_from_slice(b"\r\n");
    }
    wire
}

#[test]
fn memory_put_trait_preserves_encoded_rows_deadlines_notifications_and_indexes() {
    let source = Memory::new(1);
    let template = Native::new(&source);
    template.hset(b"hash", b"f", b"oldtoken").unwrap();
    template.hset(b"replacement", b"f", b"newtoken").unwrap();
    template.hset(b"timed", b"f", b"value").unwrap();
    template
        .hfield_expire(
            b"timed",
            &[b"f"],
            Some(source.native_time_millis() + 3_600_000),
            HashExpireCondition::Always,
        )
        .unwrap();
    template.lpush(b"list", &[b"one", b"two"]).unwrap();
    let id = template.xadd(b"stream", b"*", &[(b"f", b"value")]).unwrap();
    template.xcfgset(b"stream", Some(3600), None).unwrap();
    template
        .xidmprecord(b"stream", b"producer", b"token", &id)
        .unwrap();
    let hash = source.get_owned(b"hash").unwrap();
    let timed = source.get_owned(b"timed").unwrap();
    let tracked = source.get_owned(b"stream").unwrap();
    assert!(nazo_state::native::has_subexpiry(&timed));
    assert!(nazo_state::native::has_subexpiry(&tracked));
    let values = [
        ("string", Vec::new()),
        ("string", b"ordinary".to_vec()),
        ("string", vec![b'x'; 4096]),
        ("string", encode_string(b"\xffh\0user bytes").into_owned()),
        ("hash", hash.clone()),
        ("hash", timed.clone()),
        ("list", source.get_owned(b"list").unwrap()),
        ("stream", tracked.clone()),
        // The native format remains representable when the JSON service is absent.
        ("ReJSON-RL", b"\xffj{\"f\":\"oldtoken\"}".to_vec()),
    ];
    for key in [b"key".as_slice(), b"long:service:physical:replacement:key"] {
        for (kind, value) in &values {
            let store = Memory::new(2);
            let native = Native::new(&store);
            let deadline = Instant::now() + Duration::from_secs(3600);
            <Memory as Engine>::put(&store, key, b"before", Some(deadline)).unwrap();
            native.set_no_evict(key, true).unwrap();
            // This first replacement has no listeners, so it also covers an unused runtime.
            <Memory as Engine>::put(&store, key, value, None).unwrap();
            assert_eq!(row(&store, key), (value.clone(), None, true));
            assert_eq!(native.key_type(key).unwrap(), *kind);

            let events = Arc::new(Mutex::new(Vec::new()));
            let recorded = events.clone();
            let observer: Arc<KeyObserver> = Arc::new(move |key, kind| {
                recorded.lock().unwrap().push((key.to_vec(), kind));
            });
            store.observe_keys(&observer);
            let watches = <Memory as Engine>::watch_keys(&store, &[key]).unwrap();
            // Equal bytes are still a publication, with the original WATCH/observer contract.
            <Memory as Engine>::put(&store, key, value, None).unwrap();
            assert!(!watches[0].unchanged_at(Instant::now()));
            assert_eq!(
                *events.lock().unwrap(),
                [(key.to_vec(), KeyPublication::Write)]
            );
            assert_eq!(row(&store, key), (value.clone(), None, true));

            <Memory as Engine>::put(&store, key, value, Some(deadline)).unwrap();
            assert_eq!(row(&store, key), (value.clone(), Some(deadline), true));
            store
                .expire(key, Some(Instant::now() - Duration::from_secs(1)))
                .unwrap();
            <Memory as Engine>::put(&store, key, b"fresh", None).unwrap();
            assert_eq!(row(&store, key), (b"fresh".to_vec(), None, false));
        }
    }
    for value in [&timed, &tracked] {
        let store = Memory::new(1);
        let native = Native::new(&store);
        <Memory as Engine>::put(&store, b"alarm", value, None).unwrap();
        assert_eq!(row(&store, b"alarm").0, *value);
        // Real maintenance installs a future alarm; replacing it must retire that alarm.
        assert_eq!(native.sweep_expired_fields(8).unwrap(), 1);
        assert_eq!(native.sweep_expired_fields(8).unwrap(), 0);
        <Memory as Engine>::put(&store, b"alarm", b"plain", None).unwrap();
        assert_eq!(native.sweep_expired_fields(8).unwrap(), 1);
        assert_eq!(native.sweep_expired_fields(8).unwrap(), 0);
        assert_eq!(native.get(b"alarm").unwrap(), Some(b"plain".to_vec()));
    }

    #[cfg(feature = "search")]
    {
        active_search_replacements(
            &hash,
            &source.get_owned(b"replacement").unwrap(),
            b"HASH",
            b"f",
        );
        #[cfg(feature = "json")]
        active_search_replacements(
            b"\xffj{\"f\":\"oldtoken\"}",
            b"\xffj{\"f\":\"newtoken\"}",
            b"JSON",
            b"$.f",
        );
    }
    #[cfg(not(feature = "search"))]
    {
        let store = Memory::new(2);
        let deadline = Instant::now() + Duration::from_secs(3600);
        <Memory as Engine>::put(&store, b"doc", &hash, Some(deadline)).unwrap();
        Native::new(&store).set_no_evict(b"doc", true).unwrap();
        // Valid, empty persisted catalog: core Search can parse this under feature union.
        // Service Search is still absent and must retain its conservative admission.
        store.put(catalog::SEARCH, b"[[],[],[]]", None).unwrap();
        let before = row(&store, b"doc");
        let watches = <Memory as Engine>::watch_keys(&store, &[b"doc"]).unwrap();
        for at in [None, Some(deadline)] {
            let error = <Memory as Engine>::put(&store, b"doc", b"denied", at).unwrap_err();
            assert!(catalog::missing_search(&error), "{error}");
            assert_eq!(row(&store, b"doc"), before);
            assert!(watches[0].unchanged_at(Instant::now()));
            assert_eq!(store.get_owned(catalog::SEARCH).unwrap(), b"[[],[],[]]");
        }
    }
}

#[cfg(feature = "search")]
fn active_search_replacements(first: &[u8], second: &[u8], kind: &[u8], field: &[u8]) {
    let store = Memory::new(4);
    <Memory as Engine>::put(&store, b"doc:key", first, None).unwrap();
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    ask(
        &mut client,
        &[
            b"FT.CREATE",
            b"index",
            b"ON",
            kind,
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            field,
            b"AS",
            b"f",
            b"TEXT",
        ],
        b"+OK\r\n",
    );
    ask(
        &mut client,
        &[b"FT.SEARCH", b"index", b"oldtoken", b"LIMIT", b"0", b"0"],
        b"*1\r\n:1\r\n",
    );
    Native::new(&store).set_no_evict(b"doc:key", true).unwrap();
    store
        .expire(b"doc:key", Some(Instant::now() + Duration::from_secs(3600)))
        .unwrap();
    <Memory as Engine>::put(&store, b"doc:key", second, None).unwrap();
    assert_eq!(row(&store, b"doc:key"), (second.to_vec(), None, true));
    ask(
        &mut client,
        &[b"FT.SEARCH", b"index", b"oldtoken", b"LIMIT", b"0", b"0"],
        b"*1\r\n:0\r\n",
    );
    ask(
        &mut client,
        &[b"FT.SEARCH", b"index", b"newtoken", b"LIMIT", b"0", b"0"],
        b"*1\r\n:1\r\n",
    );
    <Memory as Engine>::put(&store, b"doc:key", b"plain", None).unwrap();
    ask(
        &mut client,
        &[b"FT.SEARCH", b"index", b"newtoken", b"LIMIT", b"0", b"0"],
        b"*1\r\n:0\r\n",
    );
    let before = row(&store, b"doc:key");
    // Raw recovery can reveal damaged catalog bytes; the service must fail before publication.
    store
        .put(catalog::SEARCH, b"invalid catalog", None)
        .unwrap();
    let watches = <Memory as Engine>::watch_keys(&store, &[b"doc:key"]).unwrap();
    assert!(<Memory as Engine>::put(&store, b"doc:key", first, None).is_err());
    assert_eq!(row(&store, b"doc:key"), before);
    assert!(watches[0].unchanged_at(Instant::now()));
    assert_eq!(
        store.get_owned(catalog::SEARCH).unwrap(),
        b"invalid catalog"
    );
}

#[test]
fn memory_put_embedded_requests_keep_binary_namespaces_watch_and_service_capability() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = Memory::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut writer = runtime.connect(version);
        let mut watcher = runtime.connect(version);
        let nil: &[u8] = if version == RespVersion::Resp2 {
            b"*-1\r\n"
        } else {
            b"_\r\n"
        };
        for (database, select, value) in [
            (0, b"0".as_slice(), b"\xffh:zero\0".as_slice()),
            (7, b"7", b"\xffh:seven\0"),
        ] {
            ask(&mut writer, &[b"SELECT", select], b"+OK\r\n");
            ask(&mut watcher, &[b"SELECT", select], b"+OK\r\n");
            for key in [b"ordinary".as_slice(), b"\xffFT"] {
                ask(
                    &mut writer,
                    &[b"SET", key, b"before", b"PX", b"3600000"],
                    b"+OK\r\n",
                );
                nazo_state::Keyspace::select(&store, database)
                    .set_no_evict(key, true)
                    .unwrap();
                ask(&mut watcher, &[b"WATCH", key], b"+OK\r\n");
                ask(&mut watcher, &[b"MULTI"], b"+OK\r\n");
                ask(&mut watcher, &[b"PING"], b"+QUEUED\r\n");
                assert_eq!(
                    writer.request(&request(&[b"SET", key, value])).unwrap(),
                    b"+OK\r\n"
                );
                ask(&mut watcher, &[b"EXEC"], nil);
                let bulk = [format!("${}\r\n", value.len()).as_bytes(), value, b"\r\n"].concat();
                ask(&mut writer, &[b"GET", key], &bulk);
                assert_eq!(
                    logical_row(&store, database, key),
                    (encode_string(value).into_owned(), None, true)
                );
            }
        }
        assert!(store.get_owned(catalog::SEARCH).is_none());
        for key in [b"ordinary".as_slice(), b"\xffFT"] {
            assert_eq!(
                nazo_state::Keyspace::select(&store, 0).get(key).unwrap(),
                Some(b"\xffh:zero\0".to_vec())
            );
            assert_eq!(
                nazo_state::Keyspace::select(&store, 7).get(key).unwrap(),
                Some(b"\xffh:seven\0".to_vec())
            );
        }

        // Same logical document in two databases; the service capability is independent
        // of whether another dependency enabled native Search in this build.
        for select in [b"0".as_slice(), b"7"] {
            ask(&mut writer, &[b"SELECT", select], b"+OK\r\n");
            ask(
                &mut writer,
                &[b"HSET", b"doc:key", b"f", b"oldtoken"],
                b":1\r\n",
            );
        }
        #[cfg(feature = "search")]
        {
            // The shared Search catalog creates indexes in DB 0 only. DB 7
            // remains a separate, unindexed document with the same logical key.
            ask(&mut writer, &[b"SELECT", b"0"], b"+OK\r\n");
            ask(
                &mut writer,
                &[
                    b"FT.CREATE",
                    b"index",
                    b"ON",
                    b"HASH",
                    b"PREFIX",
                    b"1",
                    b"doc:",
                    b"SCHEMA",
                    b"f",
                    b"TEXT",
                ],
                b"+OK\r\n",
            );
        }
        #[cfg(not(feature = "search"))]
        store.put(catalog::SEARCH, b"[[],[],[]]", None).unwrap();
        let other_database = logical_row(&store, 7, b"doc:key");
        for (database, select) in [(0, b"0".as_slice()), (7, b"7")] {
            ask(&mut writer, &[b"SELECT", select], b"+OK\r\n");
            ask(&mut watcher, &[b"SELECT", select], b"+OK\r\n");
            #[cfg(feature = "search")]
            {
                // Use RESP2 for the query count only; the writer's SET/request path retains its version.
                let mut query = runtime.connect(RespVersion::Resp2);
                ask(&mut query, &[b"SELECT", select], b"+OK\r\n");
                ask(
                    &mut query,
                    &[b"FT.SEARCH", b"index", b"oldtoken", b"LIMIT", b"0", b"0"],
                    if database == 0 {
                        b"*1\r\n:1\r\n"
                    } else {
                        b"*1\r\n:0\r\n"
                    },
                );
            }
            ask(&mut watcher, &[b"WATCH", b"doc:key"], b"+OK\r\n");
            ask(&mut watcher, &[b"MULTI"], b"+OK\r\n");
            ask(&mut watcher, &[b"PING"], b"+QUEUED\r\n");
            let before = logical_row(&store, database, b"doc:key");
            let reply = writer
                .request(&request(&[b"SET", b"doc:key", b"\xffhplain"]))
                .unwrap();
            if cfg!(feature = "search") {
                assert_eq!(reply, b"+OK\r\n");
                ask(&mut watcher, &[b"EXEC"], nil);
                assert_eq!(
                    logical_row(&store, database, b"doc:key"),
                    (encode_string(b"\xffhplain").into_owned(), None, false)
                );
            } else {
                assert!(
                    reply.starts_with(b"-ERR search capability required"),
                    "{reply:?}"
                );
                ask(&mut watcher, &[b"EXEC"], b"*1\r\n+PONG\r\n");
                assert_eq!(logical_row(&store, database, b"doc:key"), before);
                assert_eq!(store.get_owned(catalog::SEARCH).unwrap(), b"[[],[],[]]");
            }
            #[cfg(feature = "search")]
            {
                let mut query = runtime.connect(RespVersion::Resp2);
                ask(&mut query, &[b"SELECT", select], b"+OK\r\n");
                ask(
                    &mut query,
                    &[b"FT.SEARCH", b"index", b"oldtoken", b"LIMIT", b"0", b"0"],
                    b"*1\r\n:0\r\n",
                );
            }
            if database == 0 {
                assert_eq!(logical_row(&store, 7, b"doc:key"), other_database);
            }
            ask(&mut writer, &[b"PING"], b"+PONG\r\n");
            assert_eq!(
                writer
                    .request(&request(&[b"SET", b"unrelated", b"alive"]))
                    .unwrap(),
                b"+OK\r\n"
            );
            ask(&mut writer, &[b"GET", b"unrelated"], b"$5\r\nalive\r\n");
        }
    }
}
