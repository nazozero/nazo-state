//! The service capability owns document-index semantics independently of Cargo
//! feature unification and of the native storage/recovery representation.
use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

fn for_stores(mut run: impl FnMut(&EmbeddedCommands<'_>, &dyn Fn() -> Vec<u8>, RespVersion)) {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = ByteStore::new(4);
        run(
            &EmbeddedCommands::memory(&memory),
            &|| memory.read(b"\xffFT", |raw| raw.unwrap_or_default().to_vec()),
            version,
        );
        let directory = std::env::temp_dir().join(format!(
            "nazo-search-service-capability-{}-{version:?}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let write = nazo_state::WriteStore::open(directory.join("write")).unwrap();
        run(
            &EmbeddedCommands::write(&write),
            &|| {
                write
                    .read(b"\xffFT", |raw| raw.unwrap_or_default().to_vec())
                    .unwrap()
            },
            version,
        );
        let sync = nazo_state::DurableStore::open(directory.join("sync")).unwrap();
        run(
            &EmbeddedCommands::sync(&sync),
            &|| {
                sync.read(b"\xffFT", |raw| raw.unwrap_or_default().to_vec())
                    .unwrap()
            },
            version,
        );
        drop((write, sync));
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn search_capability_embedded_commands_and_requests_have_one_admission() {
    for_stores(|runtime, catalog, version| {
        let mut client = runtime.connect(version);
        let reply = client
            .command(&[
                b"FT.CREATE",
                b"idx",
                b"ON",
                b"HASH",
                b"SCHEMA",
                b"n",
                b"NUMERIC",
            ])
            .unwrap();
        if cfg!(feature = "search") {
            assert_eq!(reply, b"+OK\r\n");
            assert!(!catalog().is_empty());
            assert_eq!(
                client.command(&[b"HSET", b"doc", b"n", b"3"]).unwrap(),
                b":1\r\n"
            );
        } else {
            assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
            assert!(catalog().is_empty());
        }
        let suggestion = client
            .request(b"*4\r\n$9\r\nFT.SUGADD\r\n$4\r\ntrie\r\n$4\r\nword\r\n$1\r\n1\r\n")
            .unwrap();
        if cfg!(feature = "search") {
            assert_eq!(suggestion, b":1\r\n");
            assert_eq!(client.command(&[b"FT.SUGLEN", b"trie"]).unwrap(), b":1\r\n");
        } else {
            assert!(
                suggestion.starts_with(b"-ERR unknown command"),
                "{suggestion:?}"
            );
            assert_eq!(client.command(&[b"EXISTS", b"trie"]).unwrap(), b":0\r\n");
        }
        assert_eq!(client.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
        assert_eq!(
            client
                .command(&[b"SET", b"ordinary", b"old", b"EX", b"3600"])
                .unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(
            client
                .command(&[b"SET", b"ordinary", b"new", b"XX"])
                .unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(client.command(&[b"PTTL", b"ordinary"]).unwrap(), b":-1\r\n");
    });
}

#[cfg(not(feature = "search"))]
mod opaque {
    use super::*;
    use nazo_state::{Change, DatabaseId, TransactionEdit, native::NativeBackend};
    use std::time::{Duration, Instant};
    const CATALOG: &[u8] = b"future opaque index catalog must survive unchanged";

    fn seed(store: &impl NativeBackend) {
        let physical = |key: &[u8]| DatabaseId(0).with_key(key, <[u8]>::to_vec);
        let native = nazo_state::Keyspace::select(store, 0);
        native.hset(b"doc", b"f", b"before").unwrap();
        native.set(b"ordinary", b"original").unwrap();
        store
            .native_transaction(&[&physical(b"doc")], |_| {
                Ok((
                    vec![TransactionEdit::Metadata {
                        expires_at: Some(Instant::now() + Duration::from_secs(3600)),
                        no_evict: true,
                    }],
                    (),
                ))
            })
            .unwrap();
        store
            .native_transaction(&[b"\xffFT", &physical(b"trie")], |_| {
                Ok((
                    vec![
                        Change::set(CATALOG.to_vec()).into(),
                        Change::set(b"\xffqopaque suggestion bytes".to_vec()).into(),
                    ],
                    (),
                ))
            })
            .unwrap();
    }
    fn raw(store: &impl NativeBackend, logical: &[u8]) -> Vec<u8> {
        DatabaseId(0).with_key(logical, |physical| {
            store
                .native_read(physical, |raw| raw.unwrap().to_vec())
                .unwrap()
        })
    }
    fn row(store: &impl NativeBackend, logical: &[u8]) -> (Vec<u8>, Option<Instant>, bool) {
        DatabaseId(0).with_key(logical, |physical| {
            store
                .native_entry(physical, |row| {
                    let row = row.unwrap();
                    (row.value.to_vec(), row.expires_at, row.no_evict)
                })
                .unwrap()
        })
    }
    fn rejected(reply: &[u8]) {
        assert!(
            reply.starts_with(b"-ERR search capability required"),
            "{reply:?}"
        );
    }
    fn verify(runtime: &EmbeddedCommands<'_>, store: &impl NativeBackend, version: RespVersion) {
        let doc = raw(store, b"doc");
        let document_row = row(store, b"doc");
        let ordinary_row = row(store, b"ordinary");
        let trie = raw(store, b"trie");
        let mut client = runtime.connect(version);
        assert_eq!(
            client
                .command(&[b"ZADD", b"sorted-source", b"1", b"one"])
                .unwrap(),
            b":1\r\n"
        );
        for command in [
            &[b"HSET".as_slice(), b"doc", b"f", b"after"][..],
            &[b"HSET", b"new", b"f", b"after"],
            &[b"SET", b"doc", b"after"],
            &[b"DEL", b"doc"],
            &[b"MSET", b"ordinary", b"partial", b"doc", b"after"],
            &[b"MSETEX", b"1", b"doc", b"after", b"XX"],
            &[
                b"MSETEX",
                b"2",
                b"ordinary",
                b"partial",
                b"doc",
                b"after",
                b"PX",
                b"1000",
            ],
            &[b"BITOP", b"OR", b"doc", b"ordinary"],
            &[b"BITOP", b"OR", b"doc", b"absent-source"],
            &[b"ZRANGESTORE", b"doc", b"sorted-source", b"0", b"-1"],
            &[b"ZRANGESTORE", b"doc", b"absent-source", b"0", b"-1"],
            &[b"ZUNIONSTORE", b"doc", b"1", b"sorted-source"],
            &[b"ZINTERSTORE", b"doc", b"1", b"sorted-source"],
            &[b"ZDIFFSTORE", b"doc", b"1", b"sorted-source"],
            &[b"ZUNIONSTORE", b"doc", b"1", b"absent-source"],
            &[b"RENAME", b"doc", b"renamed"],
            &[b"COPY", b"doc", b"copied"],
            &[b"MOVE", b"doc", b"1"],
        ] {
            rejected(&client.command(command).unwrap());
            assert_eq!(client.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
            assert_eq!(row(store, b"doc"), document_row, "{command:?}");
            assert_eq!(row(store, b"ordinary"), ordinary_row, "{command:?}");
            assert_eq!(
                store
                    .native_read(b"\xffFT", |row| row.unwrap().to_vec())
                    .unwrap(),
                CATALOG
            );
        }
        assert_eq!(
            client.command(&[b"GET", b"ordinary"]).unwrap(),
            b"$8\r\noriginal\r\n"
        );
        assert_eq!(
            client
                .command(&[b"EXISTS", b"new", b"renamed", b"copied"])
                .unwrap(),
            b":0\r\n"
        );
        assert_eq!(
            client
                .command(&[b"HSETNX", b"doc", b"f", b"unused"])
                .unwrap(),
            b":0\r\n"
        );
        assert_eq!(
            client
                .command(&[b"MSETEX", b"1", b"doc", b"unused", b"NX"])
                .unwrap(),
            b":0\r\n"
        );
        assert_eq!(row(store, b"doc"), document_row);
        // An unsupported command publishes neither data nor WATCH events.
        let mut watched = runtime.connect(version);
        assert_eq!(watched.command(&[b"WATCH", b"doc"]).unwrap(), b"+OK\r\n");
        rejected(&client.command(&[b"HSET", b"doc", b"f", b"again"]).unwrap());
        watched.command(&[b"MULTI"]).unwrap();
        watched.command(&[b"PING"]).unwrap();
        assert_eq!(watched.command(&[b"EXEC"]).unwrap(), b"*1\r\n+PONG\r\n");
        // One failing command inside EXEC must not leak its earlier MSET row,
        // and must not abort the successful surrounding commands.
        client.command(&[b"MULTI"]).unwrap();
        for command in [
            &[b"SET".as_slice(), b"ordinary", b"prior"][..],
            &[b"MSET", b"ordinary", b"partial", b"doc", b"after"],
            &[b"COPY", b"doc", b"copied"],
            &[b"GET", b"ordinary"],
        ] {
            assert_eq!(client.command(command).unwrap(), b"+QUEUED\r\n");
        }
        let exec = client.command(&[b"EXEC"]).unwrap();
        assert!(
            exec.starts_with(b"*4\r\n+OK\r\n-ERR search capability required"),
            "{exec:?}"
        );
        assert!(exec.ends_with(b"$5\r\nprior\r\n"), "{exec:?}");
        assert_eq!(raw(store, b"doc"), doc);
        let lua = client.command(&[b"COMMAND", b"INFO", b"EVAL"]).unwrap();
        if lua.windows(4).any(|part| part == b"eval") {
            let script = b"redis.call('SET','ordinary','lua-before'); local e=redis.pcall('MSET','ordinary','partial','doc','after'); return {e.err,redis.call('GET','ordinary')}";
            let reply = client.command(&[b"EVAL", script, b"0"]).unwrap();
            assert!(
                reply
                    .windows(b"search capability required".len())
                    .any(|part| part == b"search capability required"),
                "{reply:?}"
            );
            assert!(reply.ends_with(b"$10\r\nlua-before\r\n"), "{reply:?}");
            assert_eq!(raw(store, b"doc"), doc);
        }
        // Generic key metadata and opaque module moves keep native bytes.
        assert_eq!(
            client.command(&[b"EXPIRE", b"doc", b"3600"]).unwrap(),
            b":1\r\n"
        );
        assert_eq!(
            client
                .command(&[b"RENAME", b"trie", b"moved-trie"])
                .unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(raw(store, b"moved-trie"), trie);
        // Suggestions have never supported COPY; reduced builds retain it.
        assert_eq!(
            client
                .command(&[b"COPY", b"moved-trie", b"trie-copy"])
                .unwrap(),
            b"-ERR not supported for this module key\r\n"
        );
        assert_eq!(raw(store, b"doc"), doc);
    }

    #[test]
    fn search_capability_opaque_catalog_keeps_staged_command_failures_atomic() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let store = ByteStore::new(4);
            seed(&store);
            let runtime = EmbeddedCommands::memory(&store);
            verify(&runtime, &store, version);
            let mut client = runtime.connect(version);
            assert_eq!(client.command(&[b"FLUSHDB"]).unwrap(), b"+OK\r\n");
            assert!(store.native_read(b"\xffFT", |raw| raw.is_none()).unwrap());
            assert_eq!(
                client
                    .command(&[b"HSET", b"fresh", b"f", b"after"])
                    .unwrap(),
                b":1\r\n"
            );
        }
    }

    #[test]
    fn search_capability_opaque_catalog_and_documents_survive_both_wal_modes() {
        macro_rules! one {
            ($sync:literal, $runtime:path, $version:expr) => {{
                let version = $version;
                const SYNC: bool = $sync;
                let directory = std::env::temp_dir().join(format!(
                    "nazo-opaque-search-service-{}-{SYNC}-{version:?}",
                    std::process::id()
                ));
                let _ = std::fs::remove_dir_all(&directory);
                {
                    let store = nazo_state::PersistentStore::<SYNC>::open(&directory).unwrap();
                    seed(&store);
                    store.checkpoint().unwrap();
                }
                {
                    let store = nazo_state::PersistentStore::<SYNC>::open(&directory).unwrap();
                    let runtime = $runtime(&store);
                    verify(&runtime, &store, version);
                    drop(runtime);
                    store.checkpoint().unwrap();
                }
                {
                    let store = nazo_state::PersistentStore::<SYNC>::open(&directory).unwrap();
                    assert_eq!(
                        store
                            .native_read(b"\xffFT", |row| row.unwrap().to_vec())
                            .unwrap(),
                        CATALOG
                    );
                    assert_eq!(
                        nazo_state::Keyspace::select(&store, 0)
                            .hget(b"doc", b"f")
                            .unwrap(),
                        Some(b"before".to_vec())
                    );
                    assert!(nazo_state::Keyspace::select(&store, 0).ttl(b"doc").unwrap() > 0);
                }
                std::fs::remove_dir_all(directory).unwrap();
            }};
        }
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            one!(false, EmbeddedCommands::write, version);
            one!(true, EmbeddedCommands::sync, version);
        }
    }
}
