use nazo_state::{ByteStore, DatabaseId, native::NativeBackend};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn engine_command_groups_keep_arity_errors_and_original_unknown_names() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        for command in "GET SET DIGEST DELEX ECHO STRLEN DEL UNLINK GETDEL EXISTS TOUCH \
            EXPIRETIME PEXPIRETIME TTL PTTL PERSIST EXPIRE PEXPIRE EXPIREAT PEXPIREAT \
            GETEX GETSET SETEX PSETEX INCR DECR INCRBY DECRBY MGET MSETEX MSETNX MSET \
            DUMP RESTORE RESTORE-ASKING"
            .split_whitespace()
        {
            let mixed: Vec<u8> = command
                .bytes()
                .enumerate()
                .map(|(i, byte)| {
                    if i % 2 == 0 {
                        byte.to_ascii_lowercase()
                    } else {
                        byte
                    }
                })
                .collect();
            let expected = format!(
                "-ERR wrong number of arguments for '{}' command\r\n",
                command.to_ascii_lowercase()
            );
            assert_eq!(
                client.command(&[&mixed]).unwrap(),
                expected.as_bytes(),
                "{command}"
            );
        }
        for command in [
            b"ThisCommandNameExceedsThirtyTwoBytes".as_slice(),
            b"BF.ThisCommandNameExceedsThirtyTwoBytes",
        ] {
            let response = client.command(&[command, b"key"]).unwrap();
            let expected = format!(
                "-ERR unknown command '{}', with args beginning with: 'key' \r\n",
                std::str::from_utf8(command).unwrap()
            );
            assert_eq!(response, expected.as_bytes());
        }
        assert_eq!(client.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    }
}

#[test]
fn conditional_set_get_emits_one_reply_per_command_even_in_exec() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let mut ask = |args: &[&[u8]]| client.command(args).unwrap();
        let invalid = &[b"SET".as_slice(), b"k", b"new", b"GET", b"IFDEQ", b"bad"];
        let missed = &[b"SET".as_slice(), b"k", b"new", b"GET", b"IFEQ", b"other"];
        let error = b"-ERR must be exactly 16 hexadecimal characters\r\n";
        let old = b"$3\r\nold\r\n";

        assert_eq!(ask(&[b"SET", b"k", b"old"]), b"+OK\r\n");
        assert_eq!(ask(invalid), error);
        assert_eq!(ask(missed), old);
        assert_eq!(ask(&[b"MULTI"]), b"+OK\r\n");
        assert_eq!(ask(invalid), b"+QUEUED\r\n");
        assert_eq!(ask(missed), b"+QUEUED\r\n");
        assert_eq!(ask(&[b"EXEC"]), [b"*2\r\n".as_slice(), error, old].concat());
        assert_eq!(ask(&[b"GET", b"k"]), old);
    }
}

#[test]
fn conditional_set_observes_live_and_emptied_collections_in_both_exec_paths() {
    for scoped in [false, true] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(RespVersion::Resp2);
        let mut ask = |args: &[&[u8]]| client.command(args).unwrap();
        for member in 0u32..128 {
            ask(&[b"SADD", b"s", &member.to_be_bytes()]);
        }
        assert_eq!(ask(&[b"PEXPIRE", b"s", b"60000"]), b":1\r\n");
        let deadline = ask(&[b"PEXPIRETIME", b"s"]);
        assert_eq!(ask(&[b"MULTI"]), b"+OK\r\n");
        if scoped {
            assert_eq!(ask(&[b"DBSIZE"]), b"+QUEUED\r\n");
        }
        for command in [
            "SADD s extra",
            "SET s ignored NX",
            "SET s ignored NX GET",
            "SET s ignored IFNE other",
            "SET s kept XX KEEPTTL",
            "SADD e item",
            "SREM e item",
            "SET e ignored XX",
            "SET e made IFNE other GET",
            "SET e ignored NX PXAT 1",
            "SET e gone IFEQ made GET PXAT 1",
            "EXISTS e",
        ] {
            let args: Vec<_> = command
                .split_ascii_whitespace()
                .map(str::as_bytes)
                .collect();
            assert_eq!(ask(&args), b"+QUEUED\r\n", "{command}");
        }
        let header = if scoped { "*13\r\n:1\r\n" } else { "*12\r\n" };
        let wrong_type = "-WRONGTYPE Operation against a key holding the wrong kind of value\r\n";
        let expected = format!(
            "{header}:1\r\n$-1\r\n{wrong_type}{wrong_type}+OK\r\n:1\r\n:1\r\n$-1\r\n$-1\r\n$-1\r\n$4\r\nmade\r\n:0\r\n"
        );
        assert_eq!(ask(&[b"EXEC"]), expected.as_bytes(), "scoped={scoped}");
        assert_eq!(ask(&[b"GET", b"s"]), b"$4\r\nkept\r\n");
        assert_eq!(ask(&[b"PEXPIRETIME", b"s"]), deadline);
        assert_eq!(ask(&[b"GET", b"e"]), b"$-1\r\n");
    }
}

fn bulk_payload(frame: &[u8]) -> &[u8] {
    assert_eq!(frame[0], b'$');
    let end = frame.windows(2).position(|pair| pair == b"\r\n").unwrap();
    let length: usize = std::str::from_utf8(&frame[1..end])
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(&frame[end + 2 + length..], b"\r\n");
    &frame[end + 2..end + 2 + length]
}

#[test]
fn directly_routed_restore_and_controls_preserve_error_precedence() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        assert_eq!(
            client.command(&[b"SET", b"target", b"old"]).unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(
            client
                .command(&[b"rEsToRe", b"target", b"bad-ttl", b"bad-dump"])
                .unwrap(),
            b"-BUSYKEY Target key name already exists.\r\n"
        );
        assert_eq!(
            client
                .command(&[b"RESTORE", b"target", b"-1", b"bad-dump", b"REPLACE"])
                .unwrap(),
            b"-ERR Invalid TTL value, must be >= 0\r\n"
        );
        assert_eq!(
            client
                .command(&[b"RESTORE", b"target", b"bad-ttl", b"bad-dump", b"BADOPTION"])
                .unwrap(),
            b"-ERR syntax error\r\n"
        );
        assert_eq!(
            client.command(&[b"GET", b"target"]).unwrap(),
            b"$3\r\nold\r\n"
        );
        let dumped = client.command(&[b"dUmP", b"target"]).unwrap();
        assert_eq!(
            client
                .command(&[b"rEsToRe-AsKiNg", b"copy", b"0", bulk_payload(&dumped)])
                .unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(
            client.command(&[b"GET", b"copy"]).unwrap(),
            b"$3\r\nold\r\n"
        );
        for family in [
            b"MEMORY".as_slice(),
            b"OBJECT",
            b"SLOWLOG",
            b"LATENCY",
            b"HOTKEYS",
        ] {
            let expected = format!(
                "-ERR unknown subcommand 'UNKNOWN'. Try {} HELP.\r\n",
                std::str::from_utf8(family).unwrap()
            );
            assert_eq!(
                client.command(&[family, b"UNKNOWN"]).unwrap(),
                expected.as_bytes()
            );
        }
        assert!(
            client
                .command(&[b"MEMORY", b"USAGE", b"target"])
                .unwrap()
                .starts_with(b":")
        );
        assert!(
            client
                .command(&[b"SLOWLOG", b"LEN"])
                .unwrap()
                .starts_with(b":")
        );
    }
}

#[test]
fn exec_move_replaces_the_expired_row_in_the_selected_database() {
    let store = ByteStore::new(4);
    store.native_set_active_expiry(false);
    store.set(b"k", b"55");
    DatabaseId(1).with_key(b"k", |key| {
        store
            .put(key, b"old", Some(std::time::Instant::now()))
            .unwrap();
    });
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut ask = |args: &[&[u8]]| client.command(args).unwrap();
    assert_eq!(ask(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(ask(&[b"MOVE", b"k", b"1"]), b"+QUEUED\r\n");
    assert_eq!(ask(&[b"SELECT", b"1"]), b"+QUEUED\r\n");
    assert_eq!(ask(&[b"SET", b"k", b"1", b"NX"]), b"+QUEUED\r\n");
    assert_eq!(ask(&[b"INCR", b"k"]), b"+QUEUED\r\n");
    assert_eq!(ask(&[b"EXEC"]), b"*4\r\n:1\r\n+OK\r\n$-1\r\n:56\r\n");
    assert_eq!(ask(&[b"GET", b"k"]), b"$2\r\n56\r\n");
    assert_eq!(ask(&[b"SELECT", b"0"]), b"+OK\r\n");
    assert_eq!(ask(&[b"GET", b"k"]), b"$-1\r\n");
}

#[test]
fn immediate_list_routes_remain_atomic_in_exec() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        assert_eq!(
            client.command(&[b"RPUSH", b"from", b"a", b"b"]).unwrap(),
            b":2\r\n"
        );
        assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(
            client
                .command(&[b"lMoVe", b"from", b"to", b"RIGHT", b"LEFT"])
                .unwrap(),
            b"+QUEUED\r\n"
        );
        assert_eq!(client.command(&[b"EXEC"]).unwrap(), b"*1\r\n$1\r\nb\r\n");

        assert_eq!(
            client
                .command(&[b"LMOVE", b"from", b"to", b"LEFT", b"RIGHT"])
                .unwrap(),
            b"$1\r\na\r\n"
        );
        assert_eq!(
            client.command(&[b"LRANGE", b"to", b"0", b"-1"]).unwrap(),
            b"*2\r\n$1\r\nb\r\n$1\r\na\r\n"
        );
    }
}
