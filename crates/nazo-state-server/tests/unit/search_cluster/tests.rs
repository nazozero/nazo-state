#[cfg(feature = "cluster")]
use super::*;
#[cfg(feature = "cluster")]
use crate::engine::PersistedView;
use crate::{EmbeddedCommands, EmbeddedConnection, resp, resp_codec::RespVersion};
use nazo_state::ByteStore;
#[cfg(feature = "cluster")]
use nazo_state::{DurableStore, WriteStore};
#[cfg(feature = "cluster")]
use std::sync::mpsc;

#[cfg(feature = "cluster")]
impl Outcome {
    pub(super) fn decode(raw: &[u8]) -> io::Result<Self> {
        let (frame, length) =
            crate::resp_codec::decode(raw, RespVersion::Resp2, transport::limits())
                .map_err(io::Error::other)?
                .ok_or_else(|| io::Error::other("invalid Search shard reply"))?;
        assert_eq!(length, raw.len());
        Self::from_frame(frame, raw)
    }
}

fn ask(client: &mut EmbeddedConnection<'_, '_>, command: &[&[u8]]) -> Vec<u8> {
    client.command(command).unwrap()
}

#[test]
fn standalone_search_keeps_native_catalog_without_cluster_services() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    for command in [b"SEARCH.CLUSTERINFO".as_slice(), b"SEARCH.CLUSTERREFRESH"] {
        #[cfg(feature = "cluster")]
        assert_eq!(
            ask(&mut client, &[command]),
            b"-ERR This instance has cluster support disabled\r\n"
        );
        #[cfg(not(feature = "cluster"))]
        {
            assert!(ask(&mut client, &[command]).starts_with(b"-ERR unknown command"));
            assert_eq!(
                ask(&mut client, &[b"COMMAND", b"INFO", command]),
                b"*1\r\n$-1\r\n"
            );
        }
    }
    let create = [
        b"FT.CREATE".as_slice(),
        b"idx",
        b"PREFIX",
        b"1",
        b"doc:",
        b"SCHEMA",
        b"body",
        b"TEXT",
    ];
    assert_eq!(ask(&mut client, &create), resp::OK);
    assert_eq!(
        ask(&mut client, &[b"HSET", b"doc:one", b"body", b"fruit"]),
        b":1\r\n"
    );
    let query = [b"FT.SEARCH".as_slice(), b"idx", b"fruit", b"NOCONTENT"];
    assert_eq!(ask(&mut client, &query), b"*2\r\n:1\r\n$7\r\ndoc:one\r\n");
    // Native expiration and index invalidation are local Search responsibilities.
    // They must remain live when the distributed owner is absent.
    assert_eq!(ask(&mut client, &[b"PEXPIRE", b"doc:one", b"0"]), b":1\r\n");
    assert_eq!(ask(&mut client, &query), b"*1\r\n:0\r\n");
    assert_eq!(ask(&mut client, &[b"FLUSHDB"]), resp::OK);
    assert!(ask(&mut client, &query).starts_with(b"-SEARCH_INDEX_NOT_FOUND "));
    assert_eq!(ask(&mut client, &create), resp::OK);
    assert_eq!(
        ask(&mut client, &[b"HSET", b"doc:two", b"body", b"fruit"]),
        b":1\r\n"
    );
    assert_eq!(ask(&mut client, &query), b"*2\r\n:1\r\n$7\r\ndoc:two\r\n");
}

#[test]
fn index_permissions_cover_prefixes_and_require_read_access() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut admin = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        ask(
            &mut admin,
            &[
                b"FT.CREATE",
                b"idx",
                b"PREFIX",
                b"1",
                b"doc:",
                b"SCHEMA",
                b"body",
                b"TEXT"
            ]
        ),
        resp::OK
    );
    assert_eq!(
        ask(
            &mut admin,
            &[b"ACL", b"SETUSER", b"reader", b"on", b"nopass", b"+@search"]
        ),
        resp::OK
    );
    let mut reader = runtime.connect(RespVersion::Resp2);
    assert_eq!(ask(&mut reader, &[b"AUTH", b"reader", b""]), resp::OK);
    for (pattern, permitted) in [
        (b"%R~doc:*".as_slice(), true),
        (b"%W~doc:*", false),
        (b"~doc:", false),
        (b"~doc:?*", false),
        (b"~doc:[a-z]*", false),
        (b"~d*", true),
        (b"~doc:*x", false),
        (b"~doc:\\*", false),
        (b"~*doc:*", true),
    ] {
        assert_eq!(
            ask(
                &mut admin,
                &[b"ACL", b"SETUSER", b"reader", b"resetkeys", pattern]
            ),
            resp::OK
        );
        let reply = ask(&mut reader, &[b"FT.SEARCH", b"idx", b"*", b"NOCONTENT"]);
        assert_eq!(
            reply,
            if permitted {
                b"*1\r\n:0\r\n".as_slice()
            } else {
                b"-NOPERM User does not have the required permissions to query the index\r\n"
            },
            "{pattern:?}"
        );
    }
    // CREATE only needs its command grant, even without access to its future
    // index domain. Later administrative access uses the index read grant.
    assert_eq!(
        ask(
            &mut admin,
            &[b"ACL", b"SETUSER", b"reader", b"resetkeys", b"%W~doc:*"]
        ),
        resp::OK
    );
    assert_eq!(
        ask(
            &mut reader,
            &[
                b"FT.CREATE",
                b"new",
                b"PREFIX",
                b"1",
                b"doc:",
                b"SCHEMA",
                b"body",
                b"TEXT"
            ]
        ),
        resp::OK
    );
    assert!(ask(&mut reader, &[b"FT.DROPINDEX", b"new", b"DD"]).starts_with(b"-NOPERM "));
    assert_eq!(
        ask(
            &mut admin,
            &[b"ACL", b"SETUSER", b"reader", b"resetkeys", b"%R~doc:*"]
        ),
        resp::OK
    );
    assert_eq!(
        ask(&mut reader, &[b"FT.DROPINDEX", b"new", b"DD"]),
        resp::OK
    );
    // Even an unrestricted ordinary connection cannot use an internal RPC.
    assert!(
        ask(
            &mut admin,
            &[b"_FT._LOCAL", b"default", b"FT.DROPINDEX", b"idx"]
        )
        .starts_with(b"-ERR unknown command")
    );
    assert_eq!(
        ask(&mut admin, &[b"FT.SEARCH", b"idx", b"*", b"NOCONTENT"]),
        b"*1\r\n:0\r\n"
    );
}

#[cfg(feature = "cluster")]
fn apply_local(db: &impl Engine, waiters: &Waiters, command: &[&[u8]]) -> Outcome {
    let mut raw = Vec::new();
    crate::resp::command(&mut raw, command);
    let mut decoder = resp::Decoder::default();
    assert!(matches!(
        decoder.parse(&raw).unwrap(),
        Some(resp::Frame::Command(_))
    ));
    let _clock = crate::command_clock::CommandClock::enter();
    let mut out = Vec::new();
    local(db, 0, decoder.command(&raw), waiters, &mut out).unwrap();
    Outcome::decode(&out).unwrap()
}

#[cfg(feature = "cluster")]
fn directory_changes(db: &impl Engine) {
    let waiters = Waiters::default();
    for command in [
        &[
            b"FT.CREATE".as_slice(),
            b"idx",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"body",
            b"TEXT",
        ][..],
        &[b"FT.ALTER", b"idx", b"SCHEMA", b"ADD", b"extra", b"TEXT"],
        &[b"FT.SYNUPDATE", b"idx", b"fruit", b"apple", b"fruit"],
        &[b"FT.ALIASADD", b"alias", b"idx"],
    ] {
        assert_eq!(apply_local(db, &waiters, command).reply, resp::OK);
    }
    assert_eq!(
        apply_local(
            db,
            &waiters,
            &[b"FT.CREATE", b"idx", b"SCHEMA", b"bad", b"TEXT"]
        )
        .reply,
        b"-SEARCH_INDEX_EXISTS Index already exists\r\n"
    );
}
#[cfg(feature = "cluster")]
fn verify_directory(runtime: &EmbeddedCommands<'_>) {
    let mut client = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        ask(
            &mut client,
            &[b"HSET", b"doc:one", b"body", b"apple", b"extra", b"added"]
        ),
        b":2\r\n"
    );
    assert_eq!(
        ask(
            &mut client,
            &[b"FT.SEARCH", b"alias", b"fruit @extra:added", b"NOCONTENT"]
        ),
        b"*2\r\n:1\r\n$7\r\ndoc:one\r\n"
    );
    assert_eq!(
        ask(&mut client, &[b"FT.DROPINDEX", b"idx", b"DD"]),
        resp::OK
    );
    assert_eq!(ask(&mut client, &[b"EXISTS", b"doc:one"]), b":0\r\n");
}
#[test]
#[cfg(feature = "cluster")]
fn shard_directory_changes_reopen_from_native_wal() {
    let root =
        std::env::temp_dir().join(format!("nazo-search-directory-{}", crate::identity::new()));
    {
        let write = WriteStore::open(root.join("write")).unwrap();
        directory_changes(&PersistedView::<false>::borrowed(&write));
        let sync = DurableStore::open(root.join("sync")).unwrap();
        directory_changes(&PersistedView::<true>::borrowed(&sync));
    }
    {
        let write = WriteStore::open(root.join("write")).unwrap();
        verify_directory(&EmbeddedCommands::write(&write));
        let sync = DurableStore::open(root.join("sync")).unwrap();
        verify_directory(&EmbeddedCommands::sync(&sync));
    }
    for directory in ["write", "sync"] {
        let write = WriteStore::open(root.join(directory)).unwrap();
        let runtime = EmbeddedCommands::write(&write);
        let mut client = runtime.connect(RespVersion::Resp2);
        assert_eq!(ask(&mut client, &[b"EXISTS", b"doc:one"]), b":0\r\n");
        assert!(
            ask(&mut client, &[b"FT.SEARCH", b"alias", b"*", b"NOCONTENT"])
                .starts_with(b"-SEARCH_INDEX_NOT_FOUND ")
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(feature = "cluster")]
fn shard_reply_retains_error_and_exact_local_commit_offset() {
    let value = Outcome {
        reply: b"-SEARCH_INDEX_EXISTS Index already exists\r\n".to_vec(),
        offset: Some(731),
    };
    let mut raw = Vec::new();
    value.encode(&mut raw);
    let decoded = Outcome::decode(&raw).unwrap();
    assert_eq!(decoded.reply, value.reply);
    assert_eq!(decoded.offset, Some(731));
    let mut progress = Progress::default();
    progress.complete(decoded);
    let pending = Arc::new(Mutex::new(progress));
    let mut wait = Pending {
        reply: pending,
        deadline: Instant::now() + Duration::from_secs(1),
    };
    let mut out = Vec::new();
    assert!(wait.poll(&mut out));
    assert_eq!(out, value.reply);
    assert_eq!(wait.offset(), Some(731));
}

#[test]
#[cfg(feature = "cluster")]
fn timeout_retains_local_commit_while_remote_result_is_pending() {
    let progress = Arc::new(Mutex::new(Progress::default()));
    let (committed, receive_commit) = mpsc::sync_channel(0);
    let (finish_remote, receive_finish) = mpsc::sync_channel(0);
    std::thread::scope(|scope| {
        let worker_progress = progress.clone();
        scope.spawn(move || {
            let local = Outcome {
                reply: resp::OK.to_vec(),
                offset: Some(731),
            };
            let mut raw = Vec::new();
            local.encode(&mut raw);
            let decoded = Outcome::decode(&raw).unwrap();
            worker_progress
                .lock()
                .unwrap()
                .record_offset(decoded.offset);
            committed.send(()).unwrap();
            receive_finish.recv_timeout(Duration::from_secs(1)).unwrap();
            worker_progress
                .lock()
                .unwrap()
                .complete(Outcome::error(TIMEOUT));
        });
        receive_commit.recv_timeout(Duration::from_secs(1)).unwrap();
        let mut wait = Pending {
            reply: progress.clone(),
            deadline: Instant::now(),
        };
        let mut out = Vec::new();
        assert!(wait.poll(&mut out));
        assert_eq!(out, b"-SEARCH_TIMEOUT Timeout limit was reached\r\n");
        assert_eq!(wait.offset(), Some(731));
        finish_remote.send(()).unwrap();
    });
    // A later transport error has no offset of its own and cannot clear the
    // earlier acknowledged local commit observation.
    assert_eq!(progress.lock().unwrap().own_offset, Some(731));
    let mut unknown = Pending {
        reply: Arc::new(Mutex::new(Progress::default())),
        deadline: Instant::now(),
    };
    assert!(unknown.poll(&mut Vec::new()));
    assert_eq!(unknown.offset(), None);
}

#[test]
fn denied_commands_use_registered_module_and_core_names() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut admin = runtime.connect(version);
        assert_eq!(
            ask(
                &mut admin,
                &[
                    b"ACL", b"SETUSER", b"denied", b"on", b"nopass", b"~*", b"-@all"
                ]
            ),
            resp::OK
        );
        let mut caller = runtime.connect(version);
        assert_eq!(ask(&mut caller, &[b"AUTH", b"denied", b""]), resp::OK);
        for (command, name) in [
            (
                [
                    b"FT.ALTER".as_slice(),
                    b"idx",
                    b"SCHEMA",
                    b"ADD",
                    b"extra",
                    b"TEXT",
                ]
                .as_slice(),
                "FT.ALTER",
            ),
            (
                [
                    b"fT.aLtEr".as_slice(),
                    b"idx",
                    b"SCHEMA",
                    b"ADD",
                    b"extra",
                    b"TEXT",
                ]
                .as_slice(),
                "FT.ALTER",
            ),
            #[cfg(feature = "json")]
            ([b"JSON.GET".as_slice(), b"key"].as_slice(), "json.get"),
            #[cfg(feature = "json")]
            ([b"JsOn.GeT".as_slice(), b"key"].as_slice(), "json.get"),
            ([b"GET".as_slice(), b"key"].as_slice(), "get"),
            ([b"gEt".as_slice(), b"key"].as_slice(), "get"),
            ([b"SET".as_slice(), b"key", b"value"].as_slice(), "set"),
            ([b"sEt".as_slice(), b"key", b"value"].as_slice(), "set"),
            (
                [b"CONFIG".as_slice(), b"GET", b"timeout"].as_slice(),
                "config|get",
            ),
            (
                [b"CoNfIg".as_slice(), b"gEt", b"timeout"].as_slice(),
                "config|get",
            ),
        ] {
            assert_eq!(
                ask(&mut caller, command),
                format!("-NOPERM User denied has no permissions to run the '{name}' command\r\n")
                    .as_bytes()
            );
        }
        #[cfg(not(feature = "json"))]
        for name in [b"JSON.GET".as_slice(), b"JsOn.GeT"] {
            let reply = ask(&mut caller, &[name, b"key"]);
            assert!(
                reply.starts_with(b"-ERR unknown command"),
                "an absent JSON command must not acquire an ACL command identity: {reply:?}"
            );
        }
    }
}
