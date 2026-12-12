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
        &[b"BACKUP", b"START"],
        &[b"BACKUP", b"STATUS"],
        &[b"BACKUP", b"HELP"],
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
        (b"backupdirname", b"backup"),
        (b"backup-sealed-ttl", b"1"),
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
        &[b"CONFIG", b"GET", b"*aof*", b"*append*", b"backup*"],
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

#[cfg(feature = "lua")]
fn write_flags(runtime: &EmbeddedCommands<'_>) {
    let mut client = runtime.connect(RespVersion::Resp2);
    for name in [b"REPL_ALL".as_slice(), b"REPL_NONE", b"REPL_REPLICA"] {
        let script = format!(
            "redis.set_repl(redis.{}); return redis.call('SET',KEYS[1],ARGV[1])",
            String::from_utf8_lossy(name)
        );
        ask(
            &mut client,
            &[b"EVAL", script.as_bytes(), b"1", name, b"native"],
            b"+OK\r\n",
        );
    }
    let reply = client
        .command(&[
            b"EVAL",
            b"redis.set_repl(redis.REPL_AOF); return redis.call('SET',KEYS[1],'unexpected')",
            b"1",
            b"aof-only",
        ])
        .unwrap();
    assert!(reply.starts_with(b"-ERR"));
    assert!(String::from_utf8_lossy(&reply).contains("redis.REPL_AOF is not supported"));
    ask(&mut client, &[b"GET", b"aof-only"], b"$-1\r\n");
    #[cfg(feature = "replication")]
    assert!(!runtime.waiters.primary.active());
}
#[cfg(feature = "lua")]
fn read_flags(runtime: &EmbeddedCommands<'_>) {
    let mut client = runtime.connect(RespVersion::Resp2);
    for name in [b"REPL_ALL".as_slice(), b"REPL_NONE", b"REPL_REPLICA"] {
        ask(&mut client, &[b"GET", name], b"$6\r\nnative\r\n");
    }
    ask(&mut client, &[b"GET", b"aof-only"], b"$-1\r\n");
}

#[cfg(feature = "lua")]
#[test]
fn lua_network_propagation_flags_never_suppress_native_wal_recovery() {
    let root = Directory::new();
    let write_path = root.0.join("write");
    {
        let store = WriteStore::open(&write_path).unwrap();
        write_flags(&EmbeddedCommands::write(&store));
        store.durability_barrier().unwrap();
    }
    {
        let store = WriteStore::open(&write_path).unwrap();
        read_flags(&EmbeddedCommands::write(&store));
    }
    let sync_path = root.0.join("sync");
    {
        let store = DurableStore::open(&sync_path).unwrap();
        write_flags(&EmbeddedCommands::sync(&store));
    }
    {
        let store = DurableStore::open(&sync_path).unwrap();
        read_flags(&EmbeddedCommands::sync(&store));
    }
}
