use super::*;
use std::path::Path;

fn observe(runtime: &EmbeddedCommands<'_>) -> Vec<Vec<u8>> {
    let mut c = runtime.connect(RespVersion::Resp2);
    let ttl = c.command(&[b"PTTL", b"l:key"]).unwrap();
    assert!(ttl.starts_with(b":"), "{ttl:?}");
    assert!(
        std::str::from_utf8(&ttl[1..ttl.len() - 2])
            .unwrap()
            .parse::<i64>()
            .unwrap()
            > 0
    );
    [
        &[b"LLEN".as_slice(), b"l:key"][..],
        &[b"LRANGE", b"l:key", b"0", b"3"],
        &[b"BLESS", b"GET", b"l:key"],
        &[b"LRANGE", b"l:replaced", b"0", b"-1"],
        #[cfg(feature = "search")]
        &[b"FT.SEARCH", b"idx", b"*", b"NOCONTENT"],
    ]
    .into_iter()
    .map(|args| c.command(args).unwrap())
    .collect()
}

fn exercise(
    runtime: &EmbeddedCommands<'_>,
    version: RespVersion,
    wal: Option<&Path>,
) -> Vec<Vec<u8>> {
    let mut c = runtime.connect(version);
    #[cfg(feature = "search")]
    assert_eq!(
        c.command(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"l:",
            b"SCHEMA",
            b"a",
            b"TEXT"
        ])
        .unwrap(),
        b"+OK\r\n"
    );
    let item = [b'a'; 32];
    let mut load: Vec<&[u8]> = vec![b"LPUSH", b"l:key"];
    load.extend(std::iter::repeat_n(item.as_slice(), 4096));
    assert_eq!(c.command(&load).unwrap(), b":4096\r\n");
    // First growth remains a complete image. Subsequent edits fit that actual
    // capacity; the workload changes values and is deliberately not a net no-op.
    c.command(&[b"LPUSH", b"l:key", &item]).unwrap();
    c.command(&[b"RPOP", b"l:key"]).unwrap();
    c.command(&[b"BLESS", b"SET", b"l:key", b"NO-EVICT"])
        .unwrap();
    let protection = c.command(&[b"BLESS", b"GET", b"l:key"]).unwrap();
    for lua in [false, true] {
        let before = wal.map(|path| std::fs::metadata(path).unwrap().len());
        if lua {
            #[cfg(feature = "lua")]
            assert_eq!(c.command(&[b"EVAL", b"for i=1,64 do redis.call('LPUSH','l:key','p'..i);redis.call('RPOP','l:key') end return redis.call('LLEN','l:key')", b"0"]).unwrap(), b":4096\r\n");
            #[cfg(not(feature = "lua"))]
            {
                // Establish the same list with an ordinary atomic EXEC when
                // Lua is absent; retain the shared redo-size/reopen checks.
                assert_eq!(c.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
                for index in 1..=64 {
                    let value = format!("p{index}");
                    assert_eq!(
                        c.command(&[b"LPUSH", b"l:key", value.as_bytes()]).unwrap(),
                        b"+QUEUED\r\n"
                    );
                    assert_eq!(c.command(&[b"RPOP", b"l:key"]).unwrap(), b"+QUEUED\r\n");
                }
                assert!(c.command(&[b"EXEC"]).unwrap().starts_with(b"*128\r\n"));
                assert_eq!(c.command(&[b"LLEN", b"l:key"]).unwrap(), b":4096\r\n");
            }
        } else {
            c.command(&[b"MULTI"]).unwrap();
            for _ in 0..64 {
                c.command(&[b"LPUSH", b"l:key", b"changed"]).unwrap();
                c.command(&[b"RPOP", b"l:key"]).unwrap();
            }
            assert!(c.command(&[b"EXEC"]).unwrap().starts_with(b"*128\r\n"));
        }
        if let Some(path) = wal {
            let bytes = std::fs::metadata(path).unwrap().len() - before.unwrap();
            assert!(bytes < 60_000, "scope wrote a complete large list: {bytes}");
        }
        assert_eq!(
            c.command(&[b"BLESS", b"GET", b"l:key"]).unwrap(),
            protection
        );
    }
    assert_eq!(
        c.command(&[b"LINDEX", b"l:key", b"0"]).unwrap(),
        b"$3\r\np64\r\n"
    );
    // Redis preserves successful preceding commands when a script reports an
    // application error; the core callback/WAL rejection tests cover rollback.
    #[cfg(feature = "lua")]
    {
        let reply = c
            .command(&[
                b"EVAL",
                b"redis.call('LPUSH','l:key','before-error');error('stop')",
                b"0",
            ])
            .unwrap();
        assert!(reply.starts_with(b"-"));
    }
    #[cfg(not(feature = "lua"))]
    assert_eq!(
        c.command(&[b"LPUSH", b"l:key", b"before-error"]).unwrap(),
        b":4097\r\n"
    );
    assert_eq!(c.command(&[b"LLEN", b"l:key"]).unwrap(), b":4097\r\n");
    // A metadata change following a patch must retain the resulting deadline
    // and protection even when its final publication needs a full image.
    #[cfg(feature = "lua")]
    assert_eq!(c.command(&[b"EVAL", b"redis.call('LPUSH','l:key','meta');redis.call('PEXPIRE','l:key',300000);redis.call('BLESS','CLEAR','l:key','NO-EVICT');return redis.call('LLEN','l:key')", b"0"]).unwrap(), b":4098\r\n");
    #[cfg(not(feature = "lua"))]
    {
        assert_eq!(c.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        for command in [
            &[b"LPUSH".as_slice(), b"l:key", b"meta"][..],
            &[b"PEXPIRE", b"l:key", b"300000"],
            &[b"BLESS", b"CLEAR", b"l:key", b"NO-EVICT"],
            &[b"LLEN", b"l:key"],
        ] {
            assert_eq!(c.command(command).unwrap(), b"+QUEUED\r\n");
        }
        assert_eq!(
            c.command(&[b"EXEC"]).unwrap(),
            b"*4\r\n:4098\r\n:1\r\n:1\r\n:4098\r\n"
        );
    }
    // An intervening complete replacement invalidates every earlier redo,
    // including when a later command recreates the same logical type.
    c.command(&[b"RPUSH", b"l:replaced", b"old"]).unwrap();
    #[cfg(feature = "lua")]
    c.command(&[b"EVAL", b"redis.call('LPUSH','l:replaced','first');redis.call('SET','l:replaced','string');redis.call('DEL','l:replaced');redis.call('LPUSH','l:replaced','final');return redis.call('LPUSH','l:replaced','new')", b"0"]).unwrap();
    #[cfg(not(feature = "lua"))]
    {
        assert_eq!(c.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        for command in [
            &[b"LPUSH".as_slice(), b"l:replaced", b"first"][..],
            &[b"SET", b"l:replaced", b"string"],
            &[b"DEL", b"l:replaced"],
            &[b"LPUSH", b"l:replaced", b"final"],
            &[b"LPUSH", b"l:replaced", b"new"],
        ] {
            assert_eq!(c.command(command).unwrap(), b"+QUEUED\r\n");
        }
        assert_eq!(
            c.command(&[b"EXEC"]).unwrap(),
            b"*5\r\n:2\r\n+OK\r\n:1\r\n:1\r\n:2\r\n"
        );
    }
    drop(c);
    observe(runtime)
}

#[test]
fn list_script_and_exec_commit_bounded_redo_without_losing_later_changes() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = ByteStore::new(4);
        exercise(&EmbeddedCommands::memory(&memory), version, None);
        let root = std::env::temp_dir().join(format!(
            "nazo-list-scope-{version:?}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let write_dir = root.join("write");
        let sync_dir = root.join("sync");
        let write = WriteStore::open_with_shards(&write_dir, 4).unwrap();
        let expected = exercise(
            &EmbeddedCommands::write(&write),
            version,
            Some(&write_dir.join("state.wal")),
        );
        drop(write);
        let write = WriteStore::open_with_shards(&write_dir, 4).unwrap();
        assert_eq!(observe(&EmbeddedCommands::write(&write)), expected);
        drop(write);
        drop(WriteStore::open_with_shards(&sync_dir, 4).unwrap());
        let sync = DurableStore::open_with_shards(&sync_dir, 4).unwrap();
        let expected = exercise(
            &EmbeddedCommands::sync(&sync),
            version,
            Some(&sync_dir.join("state.wal")),
        );
        drop(sync);
        let sync = DurableStore::open_with_shards(&sync_dir, 4).unwrap();
        assert_eq!(observe(&EmbeddedCommands::sync(&sync)), expected);
        drop(sync);
        std::fs::remove_dir_all(root).unwrap();
    }
}
