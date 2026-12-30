use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn native_routes_preserve_transactions_and_subscribed_admission() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let mut other = runtime.connect(version);
        assert_eq!(
            client
                .command(&[b"hSeT", b"hash", b"field", b"old"])
                .unwrap(),
            b":1\r\n"
        );
        // A repeated verb can have a different spelling, arity, or target.
        assert!(
            client
                .command(&[b"HSET", b"hash", b"field"])
                .unwrap()
                .starts_with(b"-ERR wrong number")
        );
        assert_eq!(
            client
                .command(&[b"hset", b"other", b"field", b"value"])
                .unwrap(),
            b":1\r\n"
        );
        assert!(
            client
                .command(&[b"HSET\0", b"hash", b"field", b"bad"])
                .unwrap()
                .starts_with(b"-ERR unknown command")
        );
        assert_eq!(client.command(&[b"mUlTi"]).unwrap(), b"+OK\r\n");
        for command in [
            &[b"hSeT".as_slice(), b"hash", b"field", b"new"][..],
            &[b"hGeT", b"hash", b"field"],
            &[b"lPuSh", b"list", b"value"],
            &[b"rPoP", b"list"],
        ] {
            assert_eq!(client.command(command).unwrap(), b"+QUEUED\r\n");
        }
        assert_eq!(
            other.command(&[b"HGET", b"hash", b"field"]).unwrap(),
            b"$3\r\nold\r\n"
        );
        assert_eq!(
            client.command(&[b"eXeC"]).unwrap(),
            b"*4\r\n:0\r\n$3\r\nnew\r\n:1\r\n$5\r\nvalue\r\n"
        );
        assert_eq!(client.command(&[b"wAtCh", b"hash"]).unwrap(), b"+OK\r\n");
        other
            .command(&[b"HSET", b"hash", b"field", b"conflict"])
            .unwrap();
        assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(
            client
                .command(&[b"HSET", b"hash", b"field", b"discarded"])
                .unwrap(),
            b"+QUEUED\r\n"
        );
        assert_eq!(
            client.command(&[b"EXEC"]).unwrap(),
            if version == RespVersion::Resp2 {
                b"*-1\r\n".as_slice()
            } else {
                b"_\r\n"
            }
        );

        let subscribed = client.command(&[b"sUbScRiBe", b"events"]).unwrap();
        assert!(subscribed.ends_with(b"$6\r\nevents\r\n:1\r\n"));
        let read = client.command(&[b"hGeT", b"hash", b"field"]).unwrap();
        if version == RespVersion::Resp2 {
            assert!(read.starts_with(b"-ERR Can't execute 'hget':"));
            assert_eq!(
                client.command(&[b"pInG", b"payload"]).unwrap(),
                b"*2\r\n$4\r\npong\r\n$7\r\npayload\r\n"
            );
        } else {
            assert_eq!(read, b"$8\r\nconflict\r\n");
        }
        assert_eq!(client.command(&[b"rEsEt"]).unwrap(), b"+RESET\r\n");
        assert_eq!(
            client.command(&[b"hGeT", b"hash", b"field"]).unwrap(),
            b"$8\r\nconflict\r\n"
        );
    }
}

#[test]
fn reset_checks_arity_before_discarding_a_transaction_and_its_selected_database() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let bad_reset = b"-ERR wrong number of arguments for 'reset' command\r\n";
    assert_eq!(client.command(&[b"SELECT", b"37"]).unwrap(), b"+OK\r\n");
    assert_eq!(client.command(&[b"SET", b"k", b"v"]).unwrap(), b"+OK\r\n");
    assert_eq!(client.command(&[b"RESET", b"x"]).unwrap(), bad_reset);
    assert_eq!(client.command(&[b"GET", b"k"]).unwrap(), b"$1\r\nv\r\n");
    assert_eq!(client.command(&[b"RESET"]).unwrap(), b"+RESET\r\n");

    assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for cmd in [
        &[b"SELECT".as_slice(), b"37"][..],
        &[b"SELECT", b"-1"],
        &[b"GET", b"k"],
    ] {
        assert_eq!(client.command(cmd).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(client.command(&[b"rEsEt", b"x"]).unwrap(), bad_reset);
    assert_eq!(
        client.command(&[b"EXEC"]).unwrap(),
        b"*3\r\n+OK\r\n-ERR invalid DB index\r\n$1\r\nv\r\n"
    );
    assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(client.command(&[b"DEL", b"k"]).unwrap(), b"+QUEUED\r\n");
    assert_eq!(client.command(&[b"RESET"]).unwrap(), b"+RESET\r\n");
    assert_eq!(
        client.command(&[b"EXEC"]).unwrap(),
        b"-ERR EXEC without MULTI\r\n"
    );
    assert_eq!(client.command(&[b"GET", b"k"]).unwrap(), b"$-1\r\n");
    assert_eq!(client.command(&[b"SELECT", b"37"]).unwrap(), b"+OK\r\n");
    assert_eq!(client.command(&[b"GET", b"k"]).unwrap(), b"$1\r\nv\r\n");
}

#[test]
fn native_reads_keep_tracking_across_control_transitions() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut reader = runtime.connect(RespVersion::Resp3);
    let mut writer = runtime.connect(RespVersion::Resp2);
    writer
        .command(&[b"HSET", b"hash", b"field", b"old"])
        .unwrap();
    let invalidate = b">2\r\n$10\r\ninvalidate\r\n*1\r\n$4\r\nhash\r\n";
    for in_transaction in [false, true] {
        if in_transaction {
            assert_eq!(reader.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        }
        let enabled = reader.command(&[b"cLiEnT", b"tRaCkInG", b"oN"]).unwrap();
        let read = reader.command(&[b"hGeT", b"hash", b"field"]).unwrap();
        if in_transaction {
            assert_eq!(enabled, b"+QUEUED\r\n");
            assert_eq!(read, b"+QUEUED\r\n");
            assert_eq!(
                reader.command(&[b"EXEC"]).unwrap(),
                b"*2\r\n+OK\r\n$3\r\nnew\r\n"
            );
        } else {
            assert_eq!(enabled, b"+OK\r\n");
            assert_eq!(read, b"$3\r\nold\r\n");
        }
        writer
            .command(&[b"hSeT", b"hash", b"field", b"new"])
            .unwrap();
        assert_eq!(reader.drain_pushes().unwrap(), invalidate);
        assert_eq!(
            reader.command(&[b"HGET", b"hash", b"field"]).unwrap(),
            b"$3\r\nnew\r\n"
        );
        writer
            .command(&[b"HSET", b"hash", b"field", b"new"])
            .unwrap();
        assert_eq!(reader.drain_pushes().unwrap(), invalidate);
        assert_eq!(
            reader.command(&[b"CLIENT", b"TRACKING", b"OFF"]).unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(
            reader.command(&[b"hGeT", b"hash", b"field"]).unwrap(),
            b"$3\r\nnew\r\n"
        );
        writer
            .command(&[b"HSET", b"hash", b"field", b"new"])
            .unwrap();
        assert!(reader.drain_pushes().unwrap().is_empty());
    }
}

#[test]
fn wide_watch_deduplicates_only_within_the_selected_database() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut other = runtime.connect(RespVersion::Resp2);
    let keys: Vec<_> = (0..128).map(|i| format!("k{i}")).collect();
    let mut watch: Vec<&[u8]> = vec![b"WATCH", b"\xffkey"];
    watch.extend(keys.iter().chain(keys.iter().rev()).map(String::as_bytes));
    for conflict in [false, true] {
        for db in [b"1", b"0"] {
            assert_eq!(client.command(&[b"SELECT", db]).unwrap(), b"+OK\r\n");
            for _ in 0..2 {
                assert_eq!(client.command(&watch).unwrap(), b"+OK\r\n");
            }
        }
        if conflict {
            other.command(&[b"SET", b"\xffkey", b"value"]).unwrap();
        }
        client.command(&[b"MULTI"]).unwrap();
        client.command(&[b"GET", b"k1"]).unwrap();
        let reply = client.command(&[b"EXEC"]).unwrap();
        if conflict {
            assert_eq!(reply, b"*-1\r\n");
        } else {
            assert_eq!(reply, b"*1\r\n$-1\r\n");
        }
    }
}

#[test]
fn incremental_watch_preserves_first_token_after_interleaved_writes() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut other = runtime.connect(RespVersion::Resp2);
    for i in 0..1024 {
        assert_eq!(
            client
                .command(&[b"WATCH", format!("k{i}").as_bytes()])
                .unwrap(),
            b"+OK\r\n"
        );
    }
    other.command(&[b"SET", b"k0", b"value"]).unwrap();
    client.command(&[b"WATCH", b"k0", b"k1024", b"k0"]).unwrap();
    client.command(&[b"MULTI"]).unwrap();
    client.command(&[b"GET", b"k0"]).unwrap();
    assert_eq!(client.command(&[b"EXEC"]).unwrap(), b"*-1\r\n");
}
