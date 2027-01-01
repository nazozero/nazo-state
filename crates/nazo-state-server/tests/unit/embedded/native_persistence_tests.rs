use super::*;
use std::path::{Path, PathBuf};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("nazo-embedded-native-{}", crate::identity::new()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn ask(client: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]], expected: &[u8]) {
    assert_eq!(client.command(args).unwrap(), expected, "{args:?}");
}
fn check_controls(runtime: &EmbeddedCommands<'_>, directory: &Path, version: RespVersion) {
    let mut client = runtime.connect(version);
    ask(
        &mut client,
        &[
            b"CONFIG",
            b"SET",
            b"dir",
            directory.as_os_str().as_encoded_bytes(),
        ],
        b"+OK\r\n",
    );
    ask(
        &mut client,
        &[b"CONFIG", b"SET", b"appendonly", b"no"],
        b"+OK\r\n",
    );
    let mut unsupported = crate::persistence::AOF_UNSUPPORTED.as_bytes().to_vec();
    unsupported.extend_from_slice(b"\r\n");
    for command in [
        &[b"BGREWRITEAOF".as_slice()][..],
        &[b"WAITAOF", b"0", b"0", b"0"],
        &[b"WAITAOF", b"1", b"0", b"1"],
    ] {
        ask(&mut client, command, &unsupported);
        #[cfg(feature = "replication")]
        assert!(!runtime.waiters.primary.active());
    }
    for (name, value) in [
        (b"appendonly".as_slice(), b"yes".as_slice()),
        (b"appendfsync", b"always"),
        (b"aof-load-truncated", b"no"),
        (b"aof-load-corrupt-tail-max-size", b"4096"),
        (b"aof-rewrite-incremental-fsync", b"yes"),
        (b"no-appendfsync-on-rewrite", b"no"),
        (b"aof-use-rdb-preamble", b"yes"),
        (b"aof-timestamp-enabled", b"no"),
        (b"aof-disable-auto-gc", b"no"),
        (b"aof-rewrite-cpulist", b"0"),
        (b"aof_rewrite_cpulist", b"0"),
        (b"auto-aof-rewrite-percentage", b"100"),
        (b"auto-aof-rewrite-min-size", b"64mb"),
        (b"appendfilename", b"other.aof"),
        (b"appenddirname", b"other"),
    ] {
        let reply = client.command(&[b"CONFIG", b"SET", name, value]).unwrap();
        assert!(reply.starts_with(b"-ERR"));
        assert!(String::from_utf8_lossy(&reply).contains("Redis AOF persistence is not supported"));
        #[cfg(feature = "replication")]
        assert!(!runtime.waiters.primary.active());
    }
    let expected = match version {
        RespVersion::Resp2 => b"*2\r\n$10\r\nappendonly\r\n$2\r\nno\r\n".as_slice(),
        RespVersion::Resp3 => b"%1\r\n$10\r\nappendonly\r\n$2\r\nno\r\n".as_slice(),
    };
    ask(&mut client, &[b"CONFIG", b"GET", b"appendonly"], expected);
    ask(
        &mut client,
        &[b"CONFIG", b"GET", b"*aof*", b"*append*"],
        expected,
    );
    let before = client.command(&[b"CONFIG", b"GET", b"timeout"]).unwrap();
    let rejected = client
        .command(&[
            b"CONFIG",
            b"SET",
            b"timeout",
            b"7",
            b"auto-aof-rewrite-percentage",
            b"0",
        ])
        .unwrap();
    assert!(String::from_utf8_lossy(&rejected).contains("Redis AOF persistence is not supported"));
    ask(&mut client, &[b"CONFIG", b"GET", b"timeout"], &before);
    ask(&mut client, &[b"MULTI"], b"+OK\r\n");
    ask(
        &mut client,
        &[b"SET", b"native:exec", b"kept"],
        b"+QUEUED\r\n",
    );
    ask(
        &mut client,
        &[b"CONFIG", b"SET", b"appendonly", b"yes"],
        b"+QUEUED\r\n",
    );
    ask(&mut client, &[b"GET", b"native:exec"], b"+QUEUED\r\n");
    let reply = client.command(&[b"EXEC"]).unwrap();
    assert!(reply.starts_with(b"*3\r\n+OK\r\n-ERR"));
    assert!(reply.ends_with(b"$4\r\nkept\r\n"));
    ask(&mut client, &[b"WAIT", b"0", b"0"], b":0\r\n");
    #[cfg(feature = "replication")]
    assert!(!runtime.waiters.primary.active());
    assert!(std::fs::read_dir(directory).unwrap().next().is_none());
}

#[test]
fn unsupported_aof_controls_do_not_activate_history_for_any_native_mode() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let root = Directory::new();
        let files = root.0.join("interchange");
        std::fs::create_dir(&files).unwrap();
        let memory = ByteStore::new(4);
        check_controls(&EmbeddedCommands::memory(&memory), &files, version);
        let write = WriteStore::open(root.0.join("write")).unwrap();
        check_controls(&EmbeddedCommands::write(&write), &files, version);
        let sync = DurableStore::open(root.0.join("sync")).unwrap();
        check_controls(&EmbeddedCommands::sync(&sync), &files, version);
    }
}

#[test]
fn native_modes_restore_access_hints_in_commands_and_exec() {
    fn exercise(runtime: &EmbeddedCommands<'_>) {
        use crate::resp;
        let mut client = runtime.connect(RespVersion::Resp2);
        let payload = crate::rdb::dump(b"\x00\x01v".to_vec());
        let started = std::time::Instant::now();
        let idle = |reply: &[u8], age: u64| {
            let value = std::str::from_utf8(reply).unwrap();
            let seconds = value
                .strip_prefix(':')
                .unwrap()
                .trim_end()
                .parse::<u64>()
                .unwrap();
            assert!(
                (age..=age + started.elapsed().as_secs() + 1).contains(&seconds),
                "{value}"
            );
        };
        for policy in [b"allkeys-lru", b"allkeys-lrm"] {
            ask(
                &mut client,
                &[b"CONFIG", b"SET", b"maxmemory-policy", policy],
                resp::OK,
            );
            ask(
                &mut client,
                &[
                    b"RESTORE",
                    b"k",
                    b"0",
                    &payload,
                    b"REPLACE",
                    b"IDLETIME",
                    b"1",
                    b"IDLETIME",
                    b"3600",
                ],
                resp::OK,
            );
            let inspect: &[&[u8]] = &[b"OBJECT", b"IDLETIME", b"k"];
            idle(&client.command(inspect).unwrap(), 3600);
            ask(&mut client, &[b"MULTI"], resp::OK);
            ask(
                &mut client,
                &[
                    b"RESTORE-ASKING",
                    b"k",
                    b"0",
                    &payload,
                    b"REPLACE",
                    b"IDLETIME",
                    b"7200",
                ],
                b"+QUEUED\r\n",
            );
            ask(&mut client, inspect, b"+QUEUED\r\n");
            let reply = client.command(&[b"EXEC"]).unwrap();
            idle(reply.strip_prefix(b"*2\r\n+OK\r\n").unwrap(), 7200);
            idle(&client.command(inspect).unwrap(), 7200);
        }
        ask(
            &mut client,
            &[
                b"CONFIG",
                b"SET",
                b"maxmemory-policy",
                b"allkeys-lfu",
                b"lfu-decay-time",
                b"0",
                b"lfu-log-factor",
                b"0",
            ],
            resp::OK,
        );
        let inspect: &[&[u8]] = &[b"OBJECT", b"FREQ", b"k"];
        ask(
            &mut client,
            &[
                b"RESTORE", b"k", b"0", &payload, b"REPLACE", b"FREQ", b"1", b"FREQ", b"255",
            ],
            resp::OK,
        );
        ask(&mut client, inspect, b":255\r\n");
        ask(
            &mut client,
            &[
                b"RESTORE",
                b"k",
                b"0",
                &payload,
                b"REPLACE",
                b"FREQ",
                b"3",
                b"IDLETIME",
                b"1",
            ],
            b"-ERR syntax error\r\n",
        );
        ask(&mut client, inspect, b":255\r\n");
        ask(&mut client, &[b"MULTI"], resp::OK);
        ask(
            &mut client,
            &[b"RESTORE", b"k", b"0", &payload, b"REPLACE", b"FREQ", b"0"],
            b"+QUEUED\r\n",
        );
        ask(&mut client, inspect, b"+QUEUED\r\n");
        ask(&mut client, &[b"GET", b"k"], b"+QUEUED\r\n");
        ask(&mut client, inspect, b"+QUEUED\r\n");
        ask(
            &mut client,
            &[b"EXEC"],
            b"*4\r\n+OK\r\n:0\r\n$1\r\nv\r\n:1\r\n",
        );
        ask(&mut client, inspect, b":1\r\n");
    }

    let root = Directory::new();
    let memory = ByteStore::new(4);
    exercise(&EmbeddedCommands::memory(&memory));
    let write = WriteStore::open(root.0.join("write")).unwrap();
    exercise(&EmbeddedCommands::write(&write));
    let sync = DurableStore::open(root.0.join("sync")).unwrap();
    exercise(&EmbeddedCommands::sync(&sync));
}

#[cfg(feature = "lua")]
#[test]
fn native_modes_reopen_function_catalog_without_rdb() {
    fn exercise(runtime: &EmbeddedCommands<'_>, load: bool) {
        let mut client = runtime.connect(RespVersion::Resp3);
        if load {
            let library = br"#!lua name=emb
redis.register_function('mark',function(keys,args)
    redis.call('SET',keys[1],args[1])
    return redis.call('GET',keys[1])
end)";
            ask(
                &mut client,
                &[b"FUNCTION", b"LOAD", library],
                b"$3\r\nemb\r\n",
            );
        } else {
            ask(&mut client, &[b"GET", b"marker"], b"$5\r\nvalue\r\n");
        }
        ask(
            &mut client,
            &[b"FCALL", b"mark", b"1", b"marker", b"value"],
            b"$5\r\nvalue\r\n",
        );
    }
    let root = Directory::new();
    for load in [true, false] {
        let write = WriteStore::open(root.0.join("write")).unwrap();
        exercise(&EmbeddedCommands::write(&write), load);
        let sync = DurableStore::open(root.0.join("sync")).unwrap();
        exercise(&EmbeddedCommands::sync(&sync), load);
    }
}

#[cfg(feature = "vector")]
#[test]
fn vector_reads_count_once_without_writes_or_watch_invalidation() -> io::Result<()> {
    let exercise = |runtime: &EmbeddedCommands<'_>, wal: Option<PathBuf>| {
        let mut reader = runtime.connect(RespVersion::Resp2);
        let mut watcher = runtime.connect(RespVersion::Resp2);
        let mut send = |args: &[&[u8]], expected: &[u8]| ask(&mut reader, args, expected);
        send(
            &[
                b"CONFIG",
                b"SET",
                b"maxmemory-policy",
                b"allkeys-lfu",
                b"lfu-log-factor",
                b"0",
                b"lfu-decay-time",
                b"0",
            ],
            b"+OK\r\n",
        );
        send(
            &[b"VADD", b"v", b"VALUES", b"2", b"1", b"0", b"a"],
            b":1\r\n",
        );
        send(&[b"SET", b"s", b"value"], b"+OK\r\n");
        send(&[b"MULTI"], b"+OK\r\n");
        send(&[b"VCARD", b"missing"], b"+QUEUED\r\n");
        send(
            &[b"VADD", b"new", b"VALUES", b"2", b"1", b"0", b"a"],
            b"+QUEUED\r\n",
        );
        send(&[b"VSIM", b"new", b"ELE", b"a"], b"+QUEUED\r\n");
        send(&[b"EXEC"], b"*3\r\n:0\r\n:1\r\n*1\r\n$1\r\na\r\n");
        send(&[b"OBJECT", b"FREQ", b"new"], b":6\r\n");
        #[cfg(feature = "search")]
        {
            // A catalog query promotes the batch to a dynamic command scope.
            send(&[b"MULTI"], b"+OK\r\n");
            send(&[b"FT._LIST"], b"+QUEUED\r\n");
            send(
                &[b"VADD", b"other", b"VALUES", b"2", b"1", b"0", b"a"],
                b"+QUEUED\r\n",
            );
            send(&[b"VCARD", b"other"], b"+QUEUED\r\n");
            send(&[b"EXEC"], b"*3\r\n*0\r\n:1\r\n:1\r\n");
            send(&[b"OBJECT", b"FREQ", b"other"], b":6\r\n");
        }
        ask(&mut watcher, &[b"WATCH", b"v"], b"+OK\r\n");
        let wal_len = || {
            wal.as_ref()
                .map(|path| std::fs::metadata(path).unwrap().len())
        };
        let before = wal_len();
        #[cfg(feature = "replication")]
        let offset = runtime.waiters.primary.offset();
        let freq: &[&[u8]] = &[b"OBJECT", b"FREQ", b"v"];
        let search: &[&[u8]] = &[b"VSIM", b"v", b"ELE", b"a"];
        let malformed: &[&[u8]] = &[b"VSIM", b"v", b"ELE", b"a", b"FILTER", b"("];
        send(freq, b":5\r\n");
        send(
            &[b"VSIM", b"missing", b"ELE", b"a", b"FILTER", b"("],
            b"*0\r\n",
        );
        send(
            &[b"VSIM", b"s", b"ELE", b"a", b"FILTER", b"("],
            b"-WRONGTYPE Operation against a key holding the wrong kind of value\r\n",
        );
        send(&[b"OBJECT", b"FREQ", b"s"], b":6\r\n");
        send(search, b"*1\r\n$1\r\na\r\n");
        send(freq, b":6\r\n");
        send(malformed, b"-ERR syntax error in FILTER expression\r\n");
        send(freq, b":7\r\n");
        send(&[b"MULTI"], b"+OK\r\n");
        send(search, b"+QUEUED\r\n");
        send(malformed, b"+QUEUED\r\n");
        send(&[b"VCARD", b"v"], b"+QUEUED\r\n");
        send(&[b"VDIM", b"v"], b"+QUEUED\r\n");
        send(
            &[b"EXEC"],
            b"*4\r\n*1\r\n$1\r\na\r\n-ERR syntax error in FILTER expression\r\n:1\r\n:2\r\n",
        );
        send(freq, b":11\r\n");
        send(&[b"CLIENT", b"NO-TOUCH", b"ON"], b"+OK\r\n");
        send(&[b"MULTI"], b"+OK\r\n");
        send(search, b"+QUEUED\r\n");
        send(&[b"EXEC"], b"*1\r\n*1\r\n$1\r\na\r\n");
        send(freq, b":11\r\n");
        ask(&mut watcher, &[b"MULTI"], b"+OK\r\n");
        ask(&mut watcher, &[b"PING"], b"+QUEUED\r\n");
        ask(&mut watcher, &[b"EXEC"], b"*1\r\n+PONG\r\n");
        assert_eq!(wal_len(), before);
        #[cfg(feature = "replication")]
        assert_eq!(runtime.waiters.primary.offset(), offset);
    };
    let store = ByteStore::new(4);
    exercise(&EmbeddedCommands::memory(&store), None);
    let directory = Directory::new();
    let sync = DurableStore::open(&directory.0)?;
    let runtime = EmbeddedCommands::sync(&sync);
    #[cfg(feature = "replication")]
    runtime
        .waiters
        .primary
        .enable(&PersistedView::borrowed(&sync))?;
    exercise(&runtime, Some(directory.0.join("state.wal")));
    Ok(())
}
