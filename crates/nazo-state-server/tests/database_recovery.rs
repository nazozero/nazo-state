use nazo_state::{ByteStore, DurableStore, WriteStore};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::fs;

#[path = "support/directory.rs"]
mod directory;
use directory::Directory;

fn snapshot(runtime: &EmbeddedCommands<'_>) -> Vec<Vec<u8>> {
    let mut connection = runtime.connect(RespVersion::Resp2);
    let mut result = Vec::new();
    for database in [b"2".as_slice(), b"3"] {
        assert_eq!(
            connection.command(&[b"SELECT", database]).unwrap(),
            b"+OK\r\n"
        );
        for command in [
            &[b"GET".as_slice(), b"\xffbinary"][..],
            &[b"PEXPIRETIME", b"\xffbinary"],
            &[b"HMGET", b"hash", b"field", b"persistent"],
            &[
                b"HPEXPIRETIME",
                b"hash",
                b"FIELDS",
                b"2",
                b"field",
                b"persistent",
            ],
            &[b"LRANGE", b"list", b"0", b"-1"],
        ] {
            result.push(connection.command(command).unwrap());
        }
    }
    result
}

#[cfg(feature = "vector")]
#[test]
fn swap_long_vector_keys_preserves_both_small_and_grown_images() {
    let directory = Directory::new();
    let key = b"long-resident-vector-key";
    {
        let store = WriteStore::open_with_shards(&directory.0, 4).unwrap();
        let runtime = EmbeddedCommands::write(&store);
        let mut c = runtime.connect(RespVersion::Resp2);
        for (db, count) in [(b"2", 1), (b"3", 32)] {
            assert_eq!(c.command(&[b"SELECT", db]).unwrap(), b"+OK\r\n");
            for i in 0..count {
                let member = i.to_string();
                let cmd: &[&[u8]] = &[
                    b"VADD",
                    key,
                    b"VALUES",
                    b"2",
                    b"1",
                    b"0",
                    member.as_bytes(),
                    b"NOQUANT",
                ];
                assert_eq!(c.command(cmd).unwrap(), b":1\r\n");
            }
        }
        assert_eq!(c.command(&[b"SWAPDB", b"2", b"3"]).unwrap(), b"+OK\r\n");
        assert_eq!(c.command(&[b"VCARD", key]).unwrap(), b":1\r\n");
        store.durability_barrier().unwrap();
    }
    let store = WriteStore::open_with_shards(&directory.0, 4).unwrap();
    let runtime = EmbeddedCommands::write(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    assert_eq!(c.command(&[b"SELECT", b"2"]).unwrap(), b"+OK\r\n");
    assert_eq!(c.command(&[b"VCARD", key]).unwrap(), b":32\r\n");
    assert_eq!(c.command(&[b"VISMEMBER", key, b"31"]).unwrap(), b":1\r\n");
    assert_eq!(c.command(&[b"SELECT", b"3"]).unwrap(), b"+OK\r\n");
    assert_eq!(c.command(&[b"VCARD", key]).unwrap(), b":1\r\n");
}

#[test]
fn swap_commits_both_namespaces_and_expiration_metadata_in_one_recoverable_frame() {
    let directory = Directory::new();
    {
        let store = WriteStore::open_with_shards(&directory.0, 4).unwrap();
        let runtime = EmbeddedCommands::write(&store);
        let mut connection = runtime.connect(RespVersion::Resp2);
        for (database, value, expiration) in [
            (
                b"2".as_slice(),
                b"left".as_slice(),
                b"4102444800002".as_slice(),
            ),
            (b"3", b"right", b"4102444800003"),
        ] {
            for command in [
                &[b"SELECT".as_slice(), database][..],
                &[b"SET", b"\xffbinary", value, b"PXAT", expiration],
                &[b"HSET", b"hash", b"field", value, b"persistent", b"v"],
                &[
                    b"HPEXPIREAT",
                    b"hash",
                    expiration,
                    b"FIELDS",
                    b"1",
                    b"field",
                ],
                &[b"RPUSH", b"list", value],
            ] {
                let reply = connection.command(command).unwrap();
                assert_ne!(reply.first(), Some(&b'-'), "{reply:?}");
            }
        }
        store.durability_barrier().unwrap();
    }
    let wal = directory.0.join("state.wal");
    let before = fs::read(&wal).unwrap();
    let (previous, updated) = {
        let store = DurableStore::open_with_shards(&directory.0, 4).unwrap();
        let runtime = EmbeddedCommands::sync(&store);
        let previous = snapshot(&runtime);
        let mut connection = runtime.connect(RespVersion::Resp2);
        assert_eq!(connection.command(&[b"SELECT", b"15"]).unwrap(), b"+OK\r\n");
        assert_eq!(
            connection.command(&[b"SWAPDB", b"2", b"3"]).unwrap(),
            b"+OK\r\n"
        );
        let updated = snapshot(&runtime);
        assert_eq!(&updated[..5], &previous[5..]);
        assert_eq!(&updated[5..], &previous[..5]);
        (previous, updated)
    };
    let complete = fs::read(&wal).unwrap();
    assert!(complete.starts_with(&before));
    let cut = Directory::new();
    fs::create_dir_all(&cut.0).unwrap();
    for end in before.len()..=complete.len() {
        fs::write(cut.0.join("state.wal"), &complete[..end]).unwrap();
        let recovered = WriteStore::open_with_shards(&cut.0, 8).unwrap();
        let runtime = EmbeddedCommands::write(&recovered);
        assert_eq!(
            snapshot(&runtime),
            if end == complete.len() {
                &updated
            } else {
                &previous
            }
            .clone(),
            "torn database exchange at byte {end}",
        );
    }
}

#[test]
fn embedded_sparse_database_swap_and_watch_use_absolute_identifiers_inside_exec() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut watcher = runtime.connect(RespVersion::Resp2);
    let last = u64::MAX.to_string();
    assert_eq!(
        client.command(&[b"SELECT", last.as_bytes()]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        client.command(&[b"SET", b"key", b"sparse"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(watcher.command(&[b"WATCH", b"key"]).unwrap(), b"+OK\r\n");
    assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for command in [
        &[b"SWAPDB".as_slice(), b"0", last.as_bytes()][..],
        &[b"GET", b"key"],
        &[b"SELECT", b"0"],
        &[b"GET", b"key"],
    ] {
        assert_eq!(client.command(command).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(
        client.command(&[b"EXEC"]).unwrap(),
        b"*4\r\n+OK\r\n$-1\r\n+OK\r\n$6\r\nsparse\r\n",
    );
    assert_eq!(watcher.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(watcher.command(&[b"PING"]).unwrap(), b"+QUEUED\r\n");
    assert_eq!(watcher.command(&[b"EXEC"]).unwrap(), b"*-1\r\n");
    assert_eq!(watcher.command(&[b"WATCH", b"key"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        client.command(&[b"SWAPDB", b"0", b"0"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(watcher.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(watcher.command(&[b"PING"]).unwrap(), b"+QUEUED\r\n");
    assert_eq!(watcher.command(&[b"EXEC"]).unwrap(), b"*1\r\n+PONG\r\n");
}

#[test]
fn swapping_databases_does_not_count_internal_lookups_as_reads() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut run = |args: &[&[u8]]| client.command(args).unwrap().to_vec();
    assert_eq!(
        run(&[
            b"CONFIG",
            b"SET",
            b"maxmemory-policy",
            b"allkeys-lfu",
            b"lfu-log-factor",
            b"0",
            b"lfu-decay-time",
            b"0"
        ]),
        b"+OK\r\n"
    );
    for db in [b"0", b"1"] {
        assert_eq!(run(&[b"SELECT", db]), b"+OK\r\n");
        assert_eq!(run(&[b"SET", b"k", db]), b"+OK\r\n");
        run(&[b"GET", b"k"]);
    }
    let freq = run(&[b"OBJECT", b"FREQ", b"k"]);
    assert_eq!(freq, b":6\r\n");
    assert_eq!(run(&[b"SWAPDB", b"0", b"1"]), b"+OK\r\n");
    assert_eq!(run(&[b"OBJECT", b"FREQ", b"k"]), freq);
    assert_eq!(run(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(run(&[b"SWAPDB", b"0", b"1"]), b"+QUEUED\r\n");
    assert_eq!(run(&[b"EXEC"]), b"*1\r\n+OK\r\n");
    assert_eq!(run(&[b"OBJECT", b"FREQ", b"k"]), freq);
}
