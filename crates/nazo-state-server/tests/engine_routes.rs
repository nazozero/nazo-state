use nazo_state::ByteStore;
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
fn immediate_list_routes_remain_atomic_in_exec_and_lua() {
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
        #[cfg(feature = "lua")]
        {
            assert_eq!(
                client
                    .command(&[
                        b"EVAL",
                        b"return redis.call('LMOVE',KEYS[1],KEYS[2],'LEFT','RIGHT')",
                        b"2",
                        b"from",
                        b"to",
                    ])
                    .unwrap(),
                b"$1\r\na\r\n"
            );
        }
        #[cfg(not(feature = "lua"))]
        {
            assert_eq!(
                client
                    .command(&[b"LMOVE", b"from", b"to", b"LEFT", b"RIGHT"])
                    .unwrap(),
                b"$1\r\na\r\n"
            );
        }
        assert_eq!(
            client.command(&[b"LRANGE", b"to", b"0", b"-1"]).unwrap(),
            b"*2\r\n$1\r\nb\r\n$1\r\na\r\n"
        );
    }
}
