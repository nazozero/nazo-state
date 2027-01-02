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

    {
        reader.command(&[b"MULTI"]).unwrap();
        for args in [
            &[b"GET".as_slice(), b"cache"][..],
            &[b"SET", b"cache", b"script"],
            &[b"GET", b"cache"],
        ] {
            assert_eq!(reader.command(args).unwrap(), b"+QUEUED\r\n");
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
fn tracked_core_and_native_reads_keep_the_binary_key_after_frame_reuse() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut reader = runtime.connect(RespVersion::Resp3);
    let mut writer = runtime.connect(RespVersion::Resp2);
    reader.command(&[b"CLIENT", b"TRACKING", b"ON"])?;
    writer.command(&[b"SET", b"k\0", b"one"])?;
    writer.command(&[b"HSET", b"h\0", b"f", b"two"])?;

    let mut frame = b"*3\r\n$4\r\nHGET\r\n$2\r\nh\0\r\n$1\r\nf\r\n".to_vec();
    assert_eq!(reader.request(&frame)?, b"$3\r\ntwo\r\n");
    frame.clear();
    frame.extend_from_slice(b"*2\r\n$3\r\nGET\r\n$2\r\nk\0\r\n");
    assert_eq!(reader.request(&frame)?, b"$3\r\none\r\n");
    frame.fill(0);

    writer.command(&[b"HSET", b"h\0", b"f", b"new"])?;
    assert_eq!(reader.drain_pushes()?, invalidate(b"h\0"));
    writer.command(&[b"SET", b"k\0", b"new"])?;
    assert_eq!(reader.drain_pushes()?, invalidate(b"k\0"));
    Ok(())
}

#[test]
fn fixed_and_scoped_exec_only_invalidate_written_rows() {
    for scoped in [false, true] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut reader = runtime.connect(RespVersion::Resp3);
        let mut writer = runtime.connect(RespVersion::Resp2);
        writer.command(&[b"SET", b"live", b"v"]).unwrap();
        reader.command(&[b"CLIENT", b"TRACKING", b"ON"]).unwrap();
        assert_eq!(
            reader.command(&[b"MGET", b"live", b"absent"]).unwrap(),
            b"*2\r\n$1\r\nv\r\n_\r\n"
        );
        for delete in [false, true] {
            reader.command(&[b"WATCH", b"live", b"absent"]).unwrap();
            writer.command(&[b"MULTI"]).unwrap();
            if scoped {
                // DBSIZE selects the dynamic key scope for the entire EXEC.
                writer.command(&[b"DBSIZE"]).unwrap();
            }
            writer
                .command(&[b"SET", b"live", b"ignored", b"NX"])
                .unwrap();
            let key: &[u8] = if delete { b"live" } else { b"absent" };
            writer.command(&[b"DEL", key, b"absent", key]).unwrap();
            writer.command(&[b"DEL", key, b"absent"]).unwrap();
            let reply = writer.command(&[b"EXEC"]).unwrap();
            let prefix = if scoped { "*4\r\n:1\r\n" } else { "*3\r\n" };
            assert_eq!(
                reply,
                format!("{prefix}$-1\r\n:{}\r\n:0\r\n", u8::from(delete)).as_bytes()
            );
            let pushes = reader.drain_pushes().unwrap();
            reader.command(&[b"MULTI"]).unwrap();
            reader.command(&[b"GET", b"live"]).unwrap();
            let watched = reader.command(&[b"EXEC"]).unwrap();
            if delete {
                assert_eq!(watched, b"_\r\n");
                assert_eq!(pushes, invalidate(b"live"));
            } else {
                assert_eq!(watched, b"*1\r\n$1\r\nv\r\n");
                assert!(pushes.is_empty());
            }
        }
        writer.command(&[b"SET", b"absent", b"new"]).unwrap();
        assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"absent"));
    }
}

#[cfg(feature = "json")]
#[test]
fn missing_json_write_open_invalidates_an_earlier_read_in_both_exec_paths() {
    for scoped in [false, true] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(RespVersion::Resp3);
        client.command(&[b"CLIENT", b"TRACKING", b"ON"]).unwrap();
        client.command(&[b"MULTI"]).unwrap();
        if scoped {
            client.command(&[b"DBSIZE"]).unwrap();
        }
        client.command(&[b"GET", b"missing"]).unwrap();
        // XX keeps the missing value but the JSON write-open invalidates observers.
        client
            .command(&[b"JSON.SET", b"missing", b"$", b"1", b"XX"])
            .unwrap();
        let expected: &[u8] = if scoped {
            b"*3\r\n:0\r\n_\r\n_\r\n"
        } else {
            b"*2\r\n_\r\n_\r\n"
        };
        assert_eq!(client.command(&[b"EXEC"]).unwrap(), expected);
        assert_eq!(
            client.drain_pushes().unwrap(),
            invalidate(b"missing"),
            "scoped={scoped}"
        );
        store.insert(b"missing", b"after");
        assert!(client.drain_pushes().unwrap().is_empty());
    }
}

#[test]
fn exec_transfer_replaces_an_expired_destination_and_invalidates_it_once() {
    for scoped in [false, true] {
        for op in [b"RENAME".as_slice(), b"RENAMENX", b"COPY"] {
            let store = ByteStore::new(4);
            store.native_set_active_expiry(false);
            store.set(b"src", b"fresh");
            // Keep a physical predecessor without sleeping or reading it first.
            store
                .put(b"dst", b"old", Some(std::time::Instant::now()))
                .unwrap();
            let runtime = EmbeddedCommands::memory(&store);
            let mut reader = runtime.connect(RespVersion::Resp3);
            let mut writer = runtime.connect(RespVersion::Resp2);
            assert_eq!(
                reader
                    .command(&[b"CLIENT", b"TRACKING", b"ON", b"BCAST", b"PREFIX", b"dst"])
                    .unwrap(),
                b"+OK\r\n"
            );
            writer.command(&[b"MULTI"]).unwrap();
            if scoped {
                writer.command(&[b"DBSIZE"]).unwrap();
            }
            writer.command(&[op, b"src", b"dst"]).unwrap();
            writer.command(&[b"GET", b"dst"]).unwrap();
            let header = if scoped { "*3\r\n:1\r\n" } else { "*2\r\n" };
            let status = if op == b"RENAME" { "+OK" } else { ":1" };
            assert_eq!(
                writer.command(&[b"EXEC"]).unwrap(),
                format!("{header}{status}\r\n$5\r\nfresh\r\n").as_bytes()
            );
            assert_eq!(reader.drain_pushes().unwrap(), invalidate(b"dst"));
            assert_eq!(
                writer.command(&[b"GET", b"dst"]).unwrap(),
                b"$5\r\nfresh\r\n"
            );
            assert_eq!(
                writer.command(&[b"EXISTS", b"src"]).unwrap(),
                if op == b"COPY" { b":1\r\n" } else { b":0\r\n" }
            );
        }
    }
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
