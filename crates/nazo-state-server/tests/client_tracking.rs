use nazo_state::{ByteStore, DurableStore, WriteStore, native::NativeBackend};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

fn invalidate(key: &[u8]) -> Vec<u8> {
    let mut bytes = format!(">2\r\n$10\r\ninvalidate\r\n*1\r\n${}\r\n", key.len()).into_bytes();
    bytes.extend_from_slice(key);
    bytes.extend_from_slice(b"\r\n");
    bytes
}
fn exercise(runtime: &EmbeddedCommands<'_>) {
    let mut reader = runtime.connect(RespVersion::Resp3);
    let mut writer = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        reader.command(&[b"CLIENT", b"TRACKING", b"ON"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(reader.command(&[b"GET", b"cache"]).unwrap(), b"_\r\n");
    writer.command(&[b"SET", b"cache", b"initial"]).unwrap();
    assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"cache"));
    writer.command(&[b"SET", b"cache", b"initial"]).unwrap();
    assert!(reader.drain_pushes().unwrap().is_empty());

    reader.command(&[b"MULTI"]).unwrap();
    for args in [
        &[b"GET".as_slice(), b"cache"][..],
        &[b"SET", b"cache", b"changed"],
        &[b"GET", b"cache"],
    ] {
        assert_eq!(reader.command(args).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(
        reader.command(&[b"EXEC"]).unwrap(),
        b"*3\r\n$7\r\ninitial\r\n+OK\r\n$7\r\nchanged\r\n"
    );
    assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"cache"));
    writer.command(&[b"SET", b"cache", b"changed"]).unwrap();
    assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"cache"));

    reader
        .command(&[b"CLIENT", b"TRACKING", b"ON", b"NOLOOP"])
        .unwrap();
    #[cfg(feature = "lua")]
    {
        assert_eq!(reader.command(&[b"EVAL", b"redis.call('GET','cache'); redis.call('SET','cache','script'); return redis.call('GET','cache')", b"0"]).unwrap(), b"$6\r\nscript\r\n");
    }
    #[cfg(not(feature = "lua"))]
    {
        reader.command(&[b"MULTI"]).unwrap();
        for command in [
            &[b"GET".as_slice(), b"cache"][..],
            &[b"SET", b"cache", b"script"],
            &[b"GET", b"cache"],
        ] {
            assert_eq!(reader.command(command).unwrap(), b"+QUEUED\r\n");
        }
        assert_eq!(
            reader.command(&[b"EXEC"]).unwrap(),
            b"*3\r\n$7\r\nchanged\r\n+OK\r\n$6\r\nscript\r\n"
        );
    }
    assert!(reader.drain_pushes().unwrap().is_empty());
    writer.command(&[b"SET", b"cache", b"after"]).unwrap();
    assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"cache"));

    reader.command(&[b"GET", b"cache"]).unwrap();
    reader.command(&[b"WATCH", b"conflict"]).unwrap();
    writer.command(&[b"SET", b"conflict", b"changed"]).unwrap();
    reader.command(&[b"MULTI"]).unwrap();
    reader.command(&[b"SET", b"cache", b"aborted"]).unwrap();
    assert_eq!(reader.command(&[b"EXEC"]).unwrap(), b"_\r\n");
    assert!(reader.drain_pushes().unwrap().is_empty());
    writer.command(&[b"SET", b"cache", b"committed"]).unwrap();
    assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"cache"));

    reader.command(&[b"MULTI"]).unwrap();
    reader.command(&[b"FLUSHALL"]).unwrap();
    reader.command(&[b"GET", b"cache"]).unwrap();
    assert_eq!(reader.command(&[b"EXEC"]).unwrap(), b"*2\r\n+OK\r\n_\r\n");
    assert_eq!(
        reader.drain_pushes().unwrap(),
        b">2\r\n$10\r\ninvalidate\r\n_\r\n"
    );
    writer.command(&[b"SET", b"cache", b"saved"]).unwrap();
    assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"cache"));

    reader.command(&[b"CLIENT", b"TRACKING", b"OFF"]).unwrap();
    reader.command(&[b"MULTI"]).unwrap();
    reader
        .command(&[b"CLIENT", b"TRACKING", b"ON", b"OPTIN"])
        .unwrap();
    reader.command(&[b"CLIENT", b"CACHING", b"YES"]).unwrap();
    reader.command(&[b"GET", b"cache"]).unwrap();
    assert_eq!(
        reader.command(&[b"EXEC"]).unwrap(),
        b"*3\r\n+OK\r\n+OK\r\n$5\r\nsaved\r\n"
    );
    writer.command(&[b"SET", b"cache", b"saved"]).unwrap();
    assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"cache"));
    reader.command(&[b"GET", b"cache"]).unwrap();
    writer.command(&[b"SET", b"cache", b"saved"]).unwrap();
    assert!(reader.drain_pushes().unwrap().is_empty());

    reader.command(&[b"CLIENT", b"TRACKING", b"OFF"]).unwrap();
    reader.command(&[b"CLIENT", b"TRACKING", b"ON"]).unwrap();
    // Register the read in the same fixed-time transaction that sets the TTL.
    // Sync I/O may take longer than 80 ms before EXEC returns; it cannot make
    // the transaction's own GET miss the value or lose its tracking entry.
    assert_eq!(reader.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        reader
            .command(&[b"SET", b"expires", b"value", b"PX", b"80"])
            .unwrap(),
        b"+QUEUED\r\n"
    );
    assert_eq!(
        reader.command(&[b"GET", b"expires"]).unwrap(),
        b"+QUEUED\r\n"
    );
    assert_eq!(
        reader.command(&[b"EXEC"]).unwrap(),
        b"*2\r\n+OK\r\n$5\r\nvalue\r\n"
    );
    assert!(reader.drain_pushes().unwrap().is_empty());
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(reader.command(&[b"GET", b"expires"]).unwrap(), b"_\r\n");
    assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"expires"));
    assert_eq!(
        reader.command(&[b"MGET", b"expires", b"absent"]).unwrap(),
        b"*2\r\n_\r\n_\r\n"
    );
    assert!(reader.drain_pushes().unwrap().is_empty());
    writer.command(&[b"SET", b"expires", b"new"]).unwrap();
    assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"expires"));
}

#[test]
fn embedded_tracking_replays_atomic_order_and_observes_native_host_writes() {
    let store = ByteStore::new(4);
    store.native_set_active_expiry(false);
    let runtime = EmbeddedCommands::memory(&store);
    exercise(&runtime);
    let mut client = runtime.connect(RespVersion::Resp3);
    client.command(&[b"CLIENT", b"TRACKING", b"ON"]).unwrap();
    client.command(&[b"GET", b"host"]).unwrap();
    store.insert(b"host", b"native");
    assert_eq!(client.drain_pushes().unwrap(), invalidate(b"host"));
}

#[test]
fn journaled_tracking_obeys_publication_and_is_not_recovered_as_client_state() {
    for sync in [false, true] {
        let path =
            std::env::temp_dir().join(format!("nazo-tracking-{}-{sync}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        if sync {
            let store = DurableStore::open_with_shards(&path, 4).unwrap();
            store.native_set_active_expiry(false);
            exercise(&EmbeddedCommands::sync(&store));
        } else {
            let store = WriteStore::open_with_shards(&path, 4).unwrap();
            store.native_set_active_expiry(false);
            exercise(&EmbeddedCommands::write(&store));
        }
        {
            let store = DurableStore::open_with_shards(&path, 8).unwrap();
            let runtime = EmbeddedCommands::sync(&store);
            let mut reader = runtime.connect(RespVersion::Resp3);
            assert_eq!(
                reader.command(&[b"GET", b"cache"]).unwrap(),
                b"$5\r\nsaved\r\n"
            );
            assert_eq!(
                reader.command(&[b"CLIENT", b"GETREDIR"]).unwrap(),
                b":-1\r\n"
            );
            assert!(reader.drain_pushes().unwrap().is_empty());
        }
        std::fs::remove_dir_all(path).unwrap();
    }
}
