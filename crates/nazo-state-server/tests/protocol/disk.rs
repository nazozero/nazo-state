use super::{Directory, Frame, Limits, RespVersion, Server, decode, expect, frame, message};
use nazo_state::{DecimalI64, DiskStore, TypedStore, native::Native};
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

impl Server {
    fn start_disk(path: &Path, cache_bytes: usize) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"));
        cmd.args(["127.0.0.1:0", "8"]).arg(path);
        if cache_bytes == 0 {
            cmd.arg("disk");
        } else {
            cmd.arg("tiered").arg(cache_bytes.to_string());
        }
        Self::spawn(cmd)
    }
}

#[test]
fn sync_writes_survive_kill_and_switch_between_disk_tiered_and_embedded() {
    let dir = Directory::new();
    {
        let db = TypedStore::<str, DecimalI64, _>::from_bytes(Arc::new(
            DiskStore::open(&dir.0).unwrap(),
        ));
        db.set("count", &DecimalI64(40)).unwrap();
    }
    for (cache, reply) in [(0, b":41\r\n"), (4096, b":42\r\n")] {
        let server = Server::start_disk(&dir.0, cache);
        let mut conn = server.connect();
        expect(
            &mut conn,
            &[
                &[b"CONFIG", b"GET", b"appendfsync"],
                &[b"CONFIG", b"GET", b"ack-after-write"],
            ],
            b"*2\r\n$11\r\nappendfsync\r\n$6\r\nalways\r\n*2\r\n$15\r\nack-after-write\r\n$3\r\nyes\r\n",
        );
        expect(&mut conn, &[&[b"INCR", b"count"]], reply);
        expect(
            &mut conn,
            &[
                &[b"SET", b"ttl", b"v", b"EX", b"600"],
                &[b"EXPIRE", b"ttl", b"800", b"NX"],
                &[b"EXPIRE", b"ttl", b"900", b"GT"],
                &[b"GETEX", b"ttl", b"PERSIST"],
                &[b"PTTL", b"ttl"],
                &[b"MSETNX", b"count", b"no", b"other", b"no"],
                &[b"GET", b"other"],
            ],
            b"+OK\r\n:0\r\n:1\r\n$1\r\nv\r\n:-1\r\n:0\r\n$-1\r\n",
        );
        if cache == 0 {
            expect(
                &mut conn,
                &[&[b"HSET", b"hash", b"field", b"value"]],
                b":1\r\n",
            );
        } else {
            expect(
                &mut conn,
                &[&[b"HGET", b"hash", b"field"]],
                b"$5\r\nvalue\r\n",
            );
        }
        expect(
            &mut conn,
            &[&[b"NZSYNC"], &[b"NZCHECKPOINT"], &[b"MEMORY", b"PURGE"]],
            b"+OK\r\n+OK\r\n+OK\r\n",
        );
        expect(
            &mut conn,
            &[&[b"MSET", b"a", b"discard", b"a", b"last", b"b", b"\xff\0"]],
            b"+OK\r\n",
        );
        // Server::drop kills the process without a graceful shutdown.
    }
    let db = Native::new(DiskStore::open(&dir.0).unwrap());
    assert_eq!(
        db.mget(&[b"count", b"a", b"b", b"other"]).unwrap(),
        [
            Some(b"42".to_vec()),
            Some(b"last".to_vec()),
            Some(vec![255, 0]),
            None
        ]
    );
    assert_eq!(db.hget(b"hash", b"field").unwrap(), Some(b"value".to_vec()));
}

#[test]
fn set_pipeline_keeps_binary_keys_in_their_database_and_invalidates_hot_values() {
    let dir = Directory::new();
    // This logical DB0 key has exactly the bytes of DB1's physical key.
    let binary = b"\xff\0\0\0\0\0\0\0\x01k";
    let server = Server::start_disk(&dir.0, 8192);
    let mut conn = server.connect();
    expect(
        &mut conn,
        &[
            &[b"SELECT", b"1"],
            &[b"SET", b"k", b"one"],
            &[b"SELECT", b"0"],
            &[b"SET", binary, b"old"],
            &[b"GET", binary],
        ],
        b"+OK\r\n+OK\r\n+OK\r\n+OK\r\n$3\r\nold\r\n",
    );
    expect(
        &mut conn,
        &[
            &[b"SET", binary, b"new"], &[b"SET", b"k", b"zero"], &[b"SET", b"other", b"\xff"],
            &[b"MGET", binary, b"k", b"other"], &[b"EXISTS", b"k", b"k", binary],
            &[b"DEL", b"k", b"k", binary], &[b"GET", binary],
            &[b"SELECT", b"1"], &[b"GET", b"k"],
        ],
        b"+OK\r\n+OK\r\n+OK\r\n*3\r\n$3\r\nnew\r\n$4\r\nzero\r\n$1\r\n\xff\r\n:3\r\n:2\r\n$-1\r\n+OK\r\n$3\r\none\r\n",
    );
}

#[test]
fn watch_survives_compaction_and_exec_commits_or_aborts_the_whole_batch() {
    for cache in [0, 4096] {
        let dir = Directory::new();
        let server = Server::start_disk(&dir.0, cache);
        let mut client = server.connect();
        let mut writer = server.connect();
        expect(
            &mut client,
            &[&[b"SET", b"k", b"1"], &[b"WATCH", b"k", b"missing"]],
            b"+OK\r\n+OK\r\n",
        );
        expect(&mut writer, &[&[b"NZCHECKPOINT"]], b"+OK\r\n");
        expect(
            &mut client,
            &[
                &[b"MULTI"],
                &[b"INCR", b"k"],
                &[b"GET", b"k"],
                &[b"SET", b"second", b"ok"],
                &[b"EXEC"],
            ],
            b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n:2\r\n$1\r\n2\r\n+OK\r\n",
        );
        // Even a key which has returned to its original state invalidates EXEC.
        expect(
            &mut client,
            &[
                &[b"WATCH", b"missing"],
                &[b"MULTI"],
                &[b"SET", b"k", b"leak"],
                &[b"DEL", b"second"],
            ],
            b"+OK\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n",
        );
        expect(
            &mut writer,
            &[&[b"SET", b"missing", b"temp"], &[b"DEL", b"missing"]],
            b"+OK\r\n:1\r\n",
        );
        expect(&mut client, &[&[b"EXEC"]], b"*-1\r\n");
        drop(server);
        let reopened = Server::start_disk(&dir.0, cache);
        expect(
            &mut reopened.connect(),
            &[&[b"MGET", b"k", b"second", b"missing"]],
            b"*3\r\n$1\r\n2\r\n$2\r\nok\r\n$-1\r\n",
        );
    }
}

#[cfg(feature = "replication")]
#[test]
fn rejected_replica_assignment_keeps_disk_writable() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 0);
    expect(
        &mut server.connect(),
        &[
            &[b"PSYNC", b"?", b"-1"],
            &[b"REPLICAOF", b"127.0.0.1", b"0"],
            &[b"SET", b"still", b"writable"],
        ],
        b"-ERR storage does not support replication\r\n-ERR replication transport unavailable\r\n+OK\r\n",
    );
}

#[test]
fn invalid_storage_options_never_admit_clients_or_create_data() {
    for args in [
        &["tiered"][..],
        &["tiered", "0"],
        &["tiered", "bad"],
        &["disk", "sync"],
        &["sync", "tiered", "1mb"],
        &["disk", "--appendonly", "no"],
        &["disk", "--appendfsync", "no"],
        &["tiered", "1mb", "--appendfsync", "everysec"],
        &["disk", "--ack-after-write", "no"],
        &["disk", "--maxmemory", "1024"],
        &["tiered", "1mb", "--maxmemory-policy", "allkeys-lru"],
        &["disk", "--dbfilename", "state.WAL"],
        &["disk", "--dbfilename", "DISK.tmp"],
        &["tiered", "1024", "--dbfilename", ".lock"],
    ] {
        let dir = Directory::new();
        let mut child = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"))
            .args(["127.0.0.1:0", "8"])
            .arg(&dir.0)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        if !line.is_empty() {
            let _ = child.kill();
        }
        assert!(
            !child.wait().unwrap().success() && line.is_empty(),
            "{args:?}"
        );
        assert!(!dir.0.join("state.wal").exists(), "{args:?}");
    }
}

#[test]
fn authenticated_pipeline_uses_the_same_admission_and_scan_as_other_modes() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 1024);
    expect(
        &mut server.connect(),
        &[&[b"CONFIG", b"SET", b"requirepass", b"test-only"]],
        b"+OK\r\n",
    );
    let mut client = server.connect();
    expect(
        &mut client,
        &[&[b"SET", b"a", b"denied"], &[b"SET", b"b", b"denied"]],
        b"-NOAUTH Authentication required.\r\n-NOAUTH Authentication required.\r\n",
    );
    expect(
        &mut client,
        &[
            &[b"AUTH", b"test-only"],
            &[b"MSETNX", b"a", b"ok", b"b", b"ok"],
            &[
                b"SCAN", b"0", b"COUNT", b"64", b"MATCH", b"a", b"TYPE", b"string",
            ],
            &[b"DBSIZE"],
        ],
        b"+OK\r\n:1\r\n*2\r\n$1\r\n0\r\n*1\r\n$1\r\na\r\n:2\r\n",
    );
    expect(
        &mut client,
        &[
            &[b"HSET", b"h", b"f", b"v"],
            &[b"SCAN", b"0", b"COUNT", b"64", b"TYPE", b"hash"],
        ],
        b":1\r\n*2\r\n$1\r\n0\r\n*1\r\n$1\r\nh\r\n",
    );
}

#[test]
fn scan_keeps_its_hash_order_across_a_checkpoint() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 0);
    let mut conn = server.connect();
    let keys = (0..48)
        .map(|n| n.to_string().into_bytes())
        .collect::<BTreeSet<_>>();
    let mut set = vec![b"MSET".as_slice()];
    for key in &keys {
        set.extend([key.as_slice(), b"v"]);
    }
    expect(&mut conn, &[&set], b"+OK\r\n");
    let mut found = BTreeSet::new();
    let mut cursor = b"0".to_vec();
    for page in 0..128 {
        conn.write_all(&frame(&[b"SCAN", &cursor, b"COUNT", b"3"]))
            .unwrap();
        let wire = message(&mut conn, RespVersion::Resp2);
        let (Frame::Array(reply), _) = decode(&wire, RespVersion::Resp2, Limits::default())
            .unwrap()
            .unwrap()
        else {
            panic!("invalid SCAN response")
        };
        let [Frame::Bulk(next), Frame::Array(batch)] = reply.as_slice() else {
            panic!("invalid SCAN page")
        };
        for key in batch {
            let Frame::Bulk(key) = key else {
                panic!("invalid SCAN key")
            };
            found.insert(key.to_vec());
        }
        if *next == b"0" {
            assert!(page > 1);
            assert_eq!(found, keys);
            return;
        }
        cursor = next.to_vec();
        if page == 1 {
            expect(&mut conn, &[&[b"NZCHECKPOINT"]], b"+OK\r\n");
        }
    }
    panic!("SCAN did not terminate");
}

#[test]
fn unsupported_commands_do_not_publish_or_commit_queued_writes() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 1024);
    let mut client = server.connect();
    for command in [
        &[b"BLESS".as_slice(), b"SET", b"k", b"NO-EVICT"][..],
        &[b"object".as_slice(), b"idletime", b"k"][..],
        #[cfg(feature = "search")]
        &[b"ft.create".as_slice(), b"idx", b"SCHEMA", b"name", b"TEXT"][..],
        #[cfg(feature = "lua")]
        &[b"FUNCTION".as_slice(), b"FLUSH"][..],
        #[cfg(feature = "lua")]
        &[b"EVAL".as_slice(), b"return 1", b"0"][..],
    ] {
        expect(
            &mut client,
            &[command],
            b"-ERR command not supported by disk storage\r\n",
        );
        expect(
            &mut client,
            &[&[b"MULTI"], &[b"SET", b"k", b"leak"], command, &[b"EXEC"], &[b"GET", b"k"]],
            b"+OK\r\n+QUEUED\r\n-ERR command not supported by disk storage\r\n-EXECABORT Transaction discarded because of previous errors.\r\n$-1\r\n",
        );
    }
    drop(server);
    let store = DiskStore::open(&dir.0).unwrap();
    store
        .visit_live_rows(|_, _| panic!("unexpected durable catalog row"))
        .unwrap();
}

#[cfg(feature = "search")]
#[test]
fn suggestion_dictionary_commits_and_reopens_without_a_search_catalog() {
    let dir = Directory::new();
    {
        let server = Server::start_disk(&dir.0, 0);
        expect(
            &mut server.connect(),
            &[
                &[b"FT.SUGADD", b"dict", b"old", b"1"],
                &[b"MULTI"],
                &[b"ft.sugadd", b"dict", b"new", b"2", b"PAYLOAD", b"\0id"],
                &[b"FT.SUGDEL", b"dict", b"old"],
                &[b"FT.SUGLEN", b"dict"],
                &[b"EXEC"],
            ],
            b":1\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n:2\r\n:1\r\n:1\r\n",
        );
    }
    let reopened = Server::start_disk(&dir.0, 4096);
    expect(
        &mut reopened.connect(),
        &[
            &[b"FT.SUGLEN", b"dict"],
            &[b"FT.SUGGET", b"dict", b"ne", b"WITHPAYLOADS"],
        ],
        b":1\r\n*2\r\n$3\r\nnew\r\n$3\r\n\0id\r\n",
    );
}

#[test]
fn wide_migrate_checks_all_source_values_before_contacting_the_target() {
    use std::io::{Seek, SeekFrom};
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 0);
    let mut conn = server.connect();
    let target = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    target.set_nonblocking(true).unwrap();
    let port = target.local_addr().unwrap().port().to_string();
    let keys: Vec<_> = (0..=nazo_state::MAX_WRITE_KEYS)
        .map(|n| format!("key{n:04}"))
        .collect();
    let good = keys[0].as_bytes();
    let bad = keys.last().unwrap().as_bytes();
    let marker = b"corrupt-last-source";
    expect(
        &mut conn,
        &[&[b"SET", good, b"v"], &[b"SET", bad, marker]],
        b"+OK\r\n+OK\r\n",
    );
    let wal = dir.0.join("state.wal");
    let offset = std::fs::read(&wal)
        .unwrap()
        .windows(marker.len())
        .position(|bytes| bytes == marker)
        .unwrap();
    let mut file = std::fs::File::options().write(true).open(&wal).unwrap();
    file.seek(SeekFrom::Start(offset as u64)).unwrap();
    file.write_all(b"!").unwrap();
    let mut command: Vec<&[u8]> = vec![
        b"MIGRATE",
        b"127.0.0.1",
        port.as_bytes(),
        b"",
        b"0",
        b"100",
        b"KEYS",
    ];
    let first_missing = command.len() + 1;
    command.extend(keys.iter().map(String::as_bytes));
    expect(
        &mut conn,
        &[&command],
        b"-MISCONF storage operation failed\r\n",
    );
    // EXEC uses the staged lookup above 64 keys and resolves a declared
    // batch at the boundary. Neither path may export the readable subset.
    for count in [nazo_state::MAX_WRITE_KEYS + 1, nazo_state::MAX_WRITE_KEYS] {
        if count == nazo_state::MAX_WRITE_KEYS {
            command.remove(first_missing);
        }
        expect(
            &mut server.connect(),
            &[&[b"MULTI"], &command, &[b"EXEC"]],
            b"+OK\r\n+QUEUED\r\n-MISCONF storage operation failed\r\n",
        );
    }
    assert_eq!(
        target.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    expect(&mut server.connect(), &[&[b"GET", good]], b"$1\r\nv\r\n");
}

#[test]
fn paused_expiry_defers_tracking_notifications_until_resume() {
    let dir = Directory::new();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"));
    cmd.args(["127.0.0.1:0", "8"])
        .arg(&dir.0)
        .args(["disk", "--enable-debug-command", "yes"]);
    let server = Server::spawn(cmd);
    let mut reader = server.connect();
    let mut control = server.connect();
    super::hello(&mut reader, RespVersion::Resp3);
    expect(&mut reader, &[&[b"CLIENT", b"TRACKING", b"ON"]], b"+OK\r\n");
    for pause in [false, true] {
        expect(
            &mut control,
            &[&[b"SET", b"k", b"v", b"PX", b"350"]],
            b"+OK\r\n",
        );
        expect(&mut reader, &[&[b"GET", b"k"]], b"$1\r\nv\r\n");
        if pause {
            expect(
                &mut control,
                &[&[b"CLIENT", b"PAUSE", b"10000", b"WRITE"]],
                b"+OK\r\n",
            );
        } else {
            expect(
                &mut control,
                &[&[b"DEBUG", b"SET-ACTIVE-EXPIRE", b"0"]],
                b"+OK\r\n",
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(600));
        if pause {
            // Reads still see a logical miss but must not publish lazy expiry.
            expect(
                &mut control,
                &[&[b"GET", b"k"], &[b"WATCH", b"k"]],
                b"$-1\r\n+OK\r\n",
            );
        }
        // The file switch must retain the pending expiration for publication.
        expect(&mut control, &[&[b"NZCHECKPOINT"]], b"+OK\r\n");
        expect(&mut reader, &[&[b"PING"]], b"+PONG\r\n");
        if pause {
            expect(&mut control, &[&[b"CLIENT", b"UNPAUSE"]], b"+OK\r\n");
        } else {
            expect(
                &mut control,
                &[&[b"DEBUG", b"SET-ACTIVE-EXPIRE", b"1"]],
                b"+OK\r\n",
            );
        }
        assert_eq!(
            message(&mut reader, RespVersion::Resp3),
            b">2\r\n$10\r\ninvalidate\r\n*1\r\n$1\r\nk\r\n"
        );
        if pause {
            expect(
                &mut control,
                &[&[b"MULTI"], &[b"SET", b"k", b"forbidden"], &[b"EXEC"]],
                b"+OK\r\n+QUEUED\r\n*-1\r\n",
            );
        }
    }
}

#[test]
fn checkpoint_waits_for_completion_and_preserves_pipeline_reply_state() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 0);
    let mut conn = server.connect();
    expect(
        &mut conn,
        &[
            &[b"SET", b"k", b"first"],
            &[b"SET", b"k", b"last"],
            &[b"CLIENT", b"REPLY", b"SKIP"],
            &[b"nzcheckpoint"],
            &[b"PING"],
            &[b"NZCHECKPOINT"],
            &[b"GET", b"k"],
        ],
        b"+OK\r\n+OK\r\n+PONG\r\n+OK\r\n$4\r\nlast\r\n",
    );
    let wal = std::fs::read(dir.0.join("state.wal")).unwrap();
    assert!(!wal.windows(5).any(|v| v == b"first"));
    assert!(!dir.0.join("disk.tmp").exists());
}

#[test]
fn failed_checkpoint_discards_pipeline_suffix_and_allows_retry() {
    use std::io::Read;
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 0);
    let mut conn = server.connect();
    let temporary = dir.0.join("disk.tmp");
    std::fs::create_dir(&temporary).unwrap();
    expect(
        &mut conn,
        &[&[b"NZCHECKPOINT"], &[b"SET", b"suffix", b"forbidden"]],
        b"-MISCONF storage operation failed\r\n",
    );
    assert_eq!(conn.read(&mut [0]).unwrap(), 0);
    // A suppressed error must still close the connection and discard the write.
    for mode in [b"SKIP".as_slice(), b"OFF"] {
        let mut quiet = server.connect();
        expect(
            &mut quiet,
            &[
                &[b"CLIENT", b"REPLY", mode],
                &[b"NZCHECKPOINT"],
                &[b"SET", b"suffix", b"forbidden"],
            ],
            b"",
        );
        assert_eq!(quiet.read(&mut [0]).unwrap(), 0);
    }
    let mut retry = server.connect();
    retry.write_all(&frame(&[b"INFO", b"ERRORSTATS"])).unwrap();
    let stats = String::from_utf8(message(&mut retry, RespVersion::Resp2)).unwrap();
    assert!(stats.contains("errorstat_MISCONF:count=3\r\n"), "{stats}");
    std::fs::remove_dir(temporary).unwrap();
    expect(
        &mut retry,
        &[&[b"NZCHECKPOINT"], &[b"GET", b"suffix"]],
        b"+OK\r\n$-1\r\n",
    );
}

#[test]
fn tracked_transaction_reads_receive_invalidations_after_compaction() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 4096);
    let mut reader = server.connect();
    let mut writer = server.connect();
    super::hello(&mut reader, RespVersion::Resp3);
    expect(
        &mut reader,
        &[
            &[b"CLIENT", b"TRACKING", b"ON"],
            &[b"MULTI"],
            &[b"GET", b"cache"],
            &[b"EXEC"],
        ],
        b"+OK\r\n+OK\r\n+QUEUED\r\n*1\r\n_\r\n",
    );
    expect(
        &mut writer,
        &[
            &[b"NZCHECKPOINT"],
            &[b"MULTI"],
            &[b"SET", b"cache", b"new"],
            &[b"EXEC"],
        ],
        b"+OK\r\n+OK\r\n+QUEUED\r\n*1\r\n+OK\r\n",
    );
    assert_eq!(
        message(&mut reader, RespVersion::Resp3),
        b">2\r\n$10\r\ninvalidate\r\n*1\r\n$5\r\ncache\r\n"
    );
    expect(&mut reader, &[&[b"GET", b"cache"]], b"$3\r\nnew\r\n");
}

#[test]
fn config_cannot_enable_key_eviction_directly_or_inside_exec() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 4096);
    let mut client = server.connect();
    for queued in [false, true] {
        let set = &[b"CONFIG".as_slice(), b"SET", b"maxmemory", b"1024"];
        let prefix: &[u8] = if queued {
            expect(&mut client, &[&[b"MULTI"], set], b"+OK\r\n+QUEUED\r\n");
            client.write_all(&frame(&[b"EXEC"])).unwrap();
            b"*1\r\n-ERR CONFIG SET failed"
        } else {
            client.write_all(&frame(set)).unwrap();
            b"-ERR CONFIG SET failed"
        };
        let answer = message(&mut client, RespVersion::Resp2);
        assert!(answer.starts_with(prefix), "{answer:?}");
        expect(
            &mut client,
            &[&[b"CONFIG", b"GET", b"maxmemory"]],
            b"*2\r\n$9\r\nmaxmemory\r\n$1\r\n0\r\n",
        );
    }
}

#[test]
fn opaque_embedded_values_preserve_existence_and_string_type_errors() {
    let dir = Directory::new();
    {
        let store = Arc::new(DiskStore::open(&dir.0).unwrap());
        let typed = TypedStore::<str, Vec<u8>, _>::from_bytes(store);
        typed.set_owned("truncated", vec![0xff]).unwrap();
        typed.set_owned("unknown", vec![0xff, 0xfe, 1]).unwrap();
    }
    let server = Server::start_disk(&dir.0, 0);
    let mut client = server.connect();
    for key in [b"truncated".as_slice(), b"unknown"] {
        expect(
            &mut client,
            &[
                &[b"SETNX", key, b"no"],
                &[b"STRLEN", key],
                &[b"SET", key, b"no", b"NX"],
                &[b"DEL", key],
                &[b"SETNX", key, b"\xff"],
                &[b"STRLEN", key],
            ],
            b":0\r\n-WRONGTYPE Operation against a key holding the wrong kind of value\r\n$-1\r\n:1\r\n:1\r\n:1\r\n",
        );
    }
}

#[test]
fn wide_writes_preserve_binary_keys_and_count_each_deletion_once() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 4096);
    let mut client = server.connect();
    let keys: Vec<_> = (0..65u8).map(|i| [0xff, i]).collect();
    let mut pairs = vec![b"MSET".as_slice()];
    let mut remove = vec![b"DEL".as_slice()];
    for key in &keys {
        pairs.extend([key.as_slice(), b"v"]);
        remove.push(key);
    }
    pairs.extend([keys[0].as_slice(), b"\xffx"]);
    remove.push(&keys[0]);
    expect(
        &mut client,
        &[&[b"SET", &keys[0], b"zero"], &[b"SELECT", b"1"]],
        b"+OK\r\n+OK\r\n",
    );
    for command in [b"DEL".as_slice(), b"UNLINK"] {
        remove[0] = command;
        expect(
            &mut client,
            &[
                &pairs,
                &[b"STRLEN", &keys[0]],
                &[b"GET", &keys[0]],
                &remove,
                &remove,
                &[b"DBSIZE"],
            ],
            b"+OK\r\n:2\r\n$2\r\n\xffx\r\n:65\r\n:0\r\n:0\r\n",
        );
    }
    expect(
        &mut client,
        &[&[b"SELECT", b"0"], &[b"GET", &keys[0]]],
        b"+OK\r\n$4\r\nzero\r\n",
    );
}

#[test]
fn memory_probes_only_charge_cached_values_and_do_not_admit_cold_keys() {
    fn usage(client: &mut std::net::TcpStream) -> i64 {
        client
            .write_all(&frame(&[b"MEMORY", b"USAGE", b"k"]))
            .unwrap();
        let wire = message(client, RespVersion::Resp2);
        let (Frame::Integer(bytes), _) = decode(&wire, RespVersion::Resp2, Limits::default())
            .unwrap()
            .unwrap()
        else {
            panic!("invalid memory usage {wire:?}")
        };
        bytes
    }
    for cache in [0, 4096] {
        let dir = Directory::new();
        let server = Server::start_disk(&dir.0, cache);
        let mut client = server.connect();
        expect(
            &mut client,
            &[
                &[b"MEMORY", b"USAGE", b"missing"],
                &[b"OBJECT", b"ENCODING", b"missing"],
                &[b"SET", b"k", b"value"],
                &[b"HSET", b"h", b"a", b"b"],
                &[b"MEMORY", b"PURGE"],
            ],
            b"$-1\r\n$-1\r\n+OK\r\n:1\r\n+OK\r\n",
        );
        let cold = usage(&mut client);
        assert!(cold > 0);
        expect(
            &mut client,
            &[
                &[b"TYPE", b"k"],
                &[b"TYPE", b"h"],
                &[b"TYPE", b"missing"],
                &[b"STRLEN", b"k"],
                &[b"STRLEN", b"missing"],
                &[b"STRLEN", b"h"],
                &[b"SETNX", b"k", b"no"],
                &[b"SET", b"k", b"no", b"NX"],
                &[b"MSETNX", b"k", b"no", b"missing", b"no"],
                &[b"SET", b"k", b"value", b"XX"],
                &[b"EXISTS", b"missing"],
            ],
            b"+string\r\n+hash\r\n+none\r\n:5\r\n:0\r\n-WRONGTYPE Operation against a key holding the wrong kind of value\r\n:0\r\n$-1\r\n:0\r\n+OK\r\n:0\r\n",
        );
        assert_eq!(usage(&mut client), cold);
        expect(
            &mut client,
            &[&[b"MULTI"], &[b"memory", b"usage", b"k"], &[b"EXEC"]],
            b"+OK\r\n-ERR disk memory statistics and purge are unavailable inside MULTI\r\n-EXECABORT Transaction discarded because of previous errors.\r\n",
        );
        assert_eq!(usage(&mut client), cold);
        expect(
            &mut client,
            &[&[b"OBJECT", b"ENCODING", b"k"]],
            b"$4\r\ndisk\r\n",
        );
        assert_eq!(usage(&mut client), cold);
        expect(&mut client, &[&[b"GET", b"k"]], b"$5\r\nvalue\r\n");
        let hot = usage(&mut client);
        if cache > 0 {
            assert!(hot >= cold + 5);
        } else {
            assert_eq!(hot, cold);
        }
        expect(&mut client, &[&[b"MEMORY", b"PURGE"]], b"+OK\r\n");
        assert_eq!(usage(&mut client), cold);
        drop(server);
        let store = DiskStore::open_tiered(&dir.0, cache).unwrap();
        assert_eq!(store.key_memory(b"h").unwrap().unwrap().value_type, "hash");
        assert_eq!(
            store.key_memory(b"k").unwrap().unwrap().value_type,
            "string"
        );
        assert_eq!(store.cached_bytes(), 0);
    }
}

#[test]
fn staged_cache_probes_abort_cleanly_and_leave_the_connection_usable() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 4096);
    let mut client = server.connect();
    for command in [
        &[b"MEMORY".as_slice(), b"STATS"][..],
        &[b"MEMORY", b"DOCTOR"],
        &[b"MEMORY", b"PURGE"],
        &[b"INFO", b"MEMORY"],
        &[b"INFO"],
    ] {
        expect(
            &mut client,
            &[&[b"MULTI"], &[b"SET", b"k", b"leak"], command, &[b"EXEC"], &[b"GET", b"k"]],
            b"+OK\r\n+QUEUED\r\n-ERR disk memory statistics and purge are unavailable inside MULTI\r\n-EXECABORT Transaction discarded because of previous errors.\r\n$-1\r\n",
        );
    }
}

#[test]
fn snapshot_filename_cannot_replace_live_disk_files() {
    let dir = Directory::new();
    let server = Server::start_disk(&dir.0, 0);
    let mut client = server.connect();
    expect(
        &mut client,
        &[
            &[
                b"CONFIG",
                b"SET",
                b"dir",
                dir.0.as_os_str().as_encoded_bytes(),
            ],
            &[b"SET", b"k", b"v"],
        ],
        b"+OK\r\n+OK\r\n",
    );
    for name in [b"state.wal".as_slice(), b"DiSk.TmP", b".LOCK"] {
        client
            .write_all(&frame(&[b"CONFIG", b"SET", b"dbfilename", name]))
            .unwrap();
        let reply = message(&mut client, RespVersion::Resp2);
        assert!(reply.starts_with(b"-ERR CONFIG SET failed"), "{reply:?}");
    }
    expect(
        &mut client,
        &[
            &[b"CONFIG", b"GET", b"dbfilename"],
            &[b"SAVE"],
            &[b"NZCHECKPOINT"],
        ],
        b"*2\r\n$10\r\ndbfilename\r\n$8\r\ndump.rdb\r\n+OK\r\n+OK\r\n",
    );
    assert!(dir.0.join("dump.rdb").is_file());
    drop(server);
    let db = Native::new(DiskStore::open(&dir.0).unwrap());
    assert_eq!(db.get(b"k").unwrap().as_deref(), Some(b"v".as_slice()));
}
