use super::*;
use std::path::PathBuf;

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("nazo-argv-{}", crate::identity::new()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Copy, Debug)]
enum Input {
    Command,
    Request,
}
fn frame(argv: &[&[u8]]) -> Vec<u8> {
    let mut wire = format!("*{}\r\n", argv.len()).into_bytes();
    for arg in argv {
        wire.extend_from_slice(format!("${}\r\n", arg.len()).as_bytes());
        wire.extend_from_slice(arg);
        wire.extend_from_slice(b"\r\n");
    }
    wire
}
fn call(c: &mut EmbeddedConnection<'_, '_>, input: Input, argv: &[&[u8]]) -> Vec<u8> {
    match input {
        Input::Command => c.command(argv),
        Input::Request => c.request(&frame(argv)),
    }
    .unwrap()
}
fn ask(c: &mut EmbeddedConnection<'_, '_>, input: Input, argv: &[&[u8]], expected: &[u8]) {
    assert_eq!(call(c, input, argv), expected);
}
fn null(version: RespVersion) -> &'static [u8] {
    match version {
        RespVersion::Resp2 => b"$-1\r\n",
        RespVersion::Resp3 => b"_\r\n",
    }
}

// Each transport runs on a distinct store. Stateful commands therefore have
// independent expected replies, rather than executing twice on the same state.
fn cases(
    name: &str,
    exercise: fn(&EmbeddedCommands<'_>, RespVersion, Input),
    recovered: fn(&EmbeddedCommands<'_>, RespVersion, Input),
) {
    let root = Directory::new();
    for (v, version) in [RespVersion::Resp2, RespVersion::Resp3]
        .into_iter()
        .enumerate()
    {
        for (i, input) in [Input::Command, Input::Request].into_iter().enumerate() {
            let store = ByteStore::new(4);
            exercise(&EmbeddedCommands::memory(&store), version, input);
            recovered(&EmbeddedCommands::memory(&store), version, input);
            println!(
                "ARGV_CASE {name} Memory RESP{} {input:?} runtime-recreated",
                v + 2
            );
            let path = root.0.join(format!("write-{v}-{i}"));
            {
                let store = WriteStore::open_with_shards(&path, 4).unwrap();
                exercise(&EmbeddedCommands::write(&store), version, input);
                store.durability_barrier().unwrap();
            }
            {
                let store = WriteStore::open_with_shards(&path, 8).unwrap();
                recovered(&EmbeddedCommands::write(&store), version, input);
            }
            println!("ARGV_CASE {name} Write RESP{} {input:?} reopened", v + 2);
            let path = root.0.join(format!("sync-{v}-{i}"));
            {
                let store = DurableStore::open_with_shards(&path, 4).unwrap();
                exercise(&EmbeddedCommands::sync(&store), version, input);
            }
            {
                let store = DurableStore::open_with_shards(&path, 8).unwrap();
                recovered(&EmbeddedCommands::sync(&store), version, input);
            }
            println!("ARGV_CASE {name} Sync RESP{} {input:?} reopened", v + 2);
        }
    }
}

const VALUE: &[u8] = b"\0data\r\n\xff";
const BULK: &[u8] = b"$8\r\n\0data\r\n\xff\r\n";

fn binary(runtime: &EmbeddedCommands<'_>, version: RespVersion, input: Input) {
    let mut c = runtime.connect(version);
    ask(&mut c, input, &[b"SELECT", b"2"], b"+OK\r\n");
    let mut owned = VALUE.to_vec();
    ask(&mut c, input, &[b"sEt", b"k\0\r\n\xff", &owned], b"+OK\r\n");
    owned.fill(0xa5);
    drop(owned);
    ask(&mut c, input, &[b"GET", b"k\0\r\n\xff"], BULK);
    ask(&mut c, input, &[b"ECHO", VALUE], BULK);
    ask(&mut c, input, &[b"SET", b"", b""], b"+OK\r\n");
    ask(&mut c, input, &[b"GET", b""], b"$0\r\n\r\n");
    ask(
        &mut c,
        input,
        &[b"MSET", b"dup", b"first", b"dup", b"last"],
        b"+OK\r\n",
    );
    let mut expected = b"*3\r\n$4\r\nlast\r\n$0\r\n\r\n".to_vec();
    expected.extend_from_slice(null(version));
    ask(&mut c, input, &[b"MGET", b"dup", b"", b"absent"], &expected);
    ask(
        &mut c,
        input,
        &[b"RPUSH", b"list", b"a\0", b"", b"\xff"],
        b":3\r\n",
    );
    ask(
        &mut c,
        input,
        &[b"LRANGE", b"list", b"0", b"-1"],
        b"*3\r\n$2\r\na\0\r\n$0\r\n\r\n$1\r\n\xff\r\n",
    );
    ask(&mut c, input, &[b"INCR", b"counter"], b":1\r\n");
    ask(&mut c, input, &[b"SELECT", b"0"], b"+OK\r\n");
    ask(&mut c, input, &[b"GET", b"k\0\r\n\xff"], null(version));
}
fn binary_recovered(runtime: &EmbeddedCommands<'_>, version: RespVersion, input: Input) {
    let mut c = runtime.connect(version);
    ask(&mut c, input, &[b"GET", b"counter"], null(version));
    ask(&mut c, input, &[b"SELECT", b"2"], b"+OK\r\n");
    ask(&mut c, input, &[b"GET", b"k\0\r\n\xff"], BULK);
    ask(&mut c, input, &[b"GET", b""], b"$0\r\n\r\n");
    ask(&mut c, input, &[b"GET", b"dup"], b"$4\r\nlast\r\n");
    ask(&mut c, input, &[b"INCR", b"counter"], b":2\r\n");
    ask(&mut c, input, &[b"LLEN", b"list"], b":3\r\n");
}
#[test]
fn command_and_request_preserve_binary_empty_and_session_state() {
    cases("binary", binary, binary_recovered);
}

fn release_after_queue(c: &mut EmbeddedConnection<'_, '_>, input: Input, argv: &[&[u8]]) {
    let mut owned: Vec<Vec<u8>> = argv.iter().map(|word| word.to_vec()).collect();
    {
        let words: Vec<&[u8]> = owned.iter().map(Vec::as_slice).collect();
        ask(c, input, &words, b"+QUEUED\r\n");
    }
    for word in &mut owned {
        word.fill(0x5a);
        word.clear();
        word.shrink_to_fit();
    }
    drop(owned);
}
fn queued(runtime: &EmbeddedCommands<'_>, version: RespVersion, input: Input) {
    let mut c = runtime.connect(version);
    ask(&mut c, input, &[b"MULTI"], b"+OK\r\n");
    release_after_queue(&mut c, input, &[b"SET", b"queued\0", VALUE]);
    release_after_queue(&mut c, input, &[b"GET", b"queued\0"]);
    release_after_queue(&mut c, input, &[b"ECHO", b""]);
    let mut expected = b"*3\r\n+OK\r\n".to_vec();
    expected.extend_from_slice(BULK);
    expected.extend_from_slice(b"$0\r\n\r\n");
    ask(&mut c, input, &[b"EXEC"], &expected);
    ask(&mut c, input, &[b"GET", b"queued\0"], BULK);
}
fn queued_recovered(runtime: &EmbeddedCommands<'_>, version: RespVersion, input: Input) {
    ask(
        &mut runtime.connect(version),
        input,
        &[b"GET", b"queued\0"],
        BULK,
    );
}
#[test]
fn transaction_owns_arguments_after_the_caller_reuses_and_frees_buffers() {
    cases("queued", queued, queued_recovered);
}

#[cfg(feature = "lua")]
const SCRIPT: &[u8] = b"redis.call('SET',KEYS[1],ARGV[1]); local e=redis.pcall('INCR',KEYS[1]); if not e.err then error('expected integer rejection') end; return {redis.call('GET',KEYS[1]),redis.call('ECHO',ARGV[2])}";
#[cfg(feature = "lua")]
fn lua(runtime: &EmbeddedCommands<'_>, version: RespVersion, input: Input) {
    let mut c = runtime.connect(version);
    let mut expected = b"*2\r\n".to_vec();
    expected.extend_from_slice(BULK);
    expected.extend_from_slice(b"$0\r\n\r\n");
    let mut script = SCRIPT.to_vec();
    ask(
        &mut c,
        input,
        &[b"EVAL", &script, b"1", b"lua-direct", VALUE, b""],
        &expected,
    );
    script.fill(b'x');
    drop(script);
    ask(&mut c, input, &[b"MULTI"], b"+OK\r\n");
    release_after_queue(
        &mut c,
        input,
        &[b"EVAL", SCRIPT, b"1", b"lua-queued", VALUE, b""],
    );
    let mut transaction = b"*1\r\n".to_vec();
    transaction.extend_from_slice(&expected);
    ask(&mut c, input, &[b"EXEC"], &transaction);
}
#[cfg(feature = "lua")]
fn lua_recovered(runtime: &EmbeddedCommands<'_>, version: RespVersion, input: Input) {
    let mut c = runtime.connect(version);
    ask(&mut c, input, &[b"GET", b"lua-direct"], BULK);
    ask(&mut c, input, &[b"GET", b"lua-queued"], BULK);
}
#[cfg(feature = "lua")]
#[test]
fn lua_nested_calls_and_queued_scripts_preserve_owned_state() {
    cases("lua", lua, lua_recovered);
}

fn invalid(result: io::Result<Vec<u8>>, message: Option<&str>) {
    let error = result.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    if let Some(message) = message {
        assert_eq!(error.to_string(), message);
    }
}
const PING_ARITY: &[u8] = b"-ERR wrong number of arguments for 'ping' command\r\n";

#[test]
fn argument_count_and_closed_connection_error_order_are_preserved() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut c = runtime.connect(version);
        invalid(c.command(&[]), Some("invalid argument count"));
        let mut argv = vec![b"".as_slice(); crate::limits::MAX_COMMAND_ARGS];
        argv[0] = b"PING";
        assert_eq!(c.command(&argv).unwrap(), PING_ARITY);
        assert_eq!(c.request(&frame(&argv)).unwrap(), PING_ARITY);
        argv.push(b"");
        invalid(c.command(&argv), Some("invalid argument count"));
        invalid(c.request(&frame(&argv)), None);
        assert_eq!(c.command(&[b"QUIT"]).unwrap(), b"+OK\r\n");
        invalid(c.command(&[]), Some("invalid argument count"));
        invalid(c.command(&argv), Some("invalid argument count"));
        assert_eq!(
            c.command(&[b"PING"]).unwrap_err().kind(),
            io::ErrorKind::NotConnected
        );
    }
}

fn wire_size(argv: &[&[u8]]) -> usize {
    1 + argv.len().to_string().len()
        + 2
        + argv
            .iter()
            .map(|arg| 1 + arg.len().to_string().len() + 2 + arg.len() + 2)
            .sum::<usize>()
}
#[test]
fn payload_and_wire_limits_keep_their_distinct_exact_boundaries() {
    let bytes = vec![b'x'; crate::resp::MAX_BULK + 1];
    let padding = vec![b'y'; crate::resp::MAX_FRAME - crate::resp::MAX_BULK];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut c = runtime.connect(version);
        invalid(c.command(&[b"ECHO", &bytes]), Some("command too large"));
        let bulk = &bytes[..crate::resp::MAX_BULK];
        {
            let reply = c.command(&[b"ECHO", bulk]).unwrap();
            let header = format!("${}\r\n", bulk.len());
            assert!(reply.starts_with(header.as_bytes()));
            assert_eq!(&reply[header.len()..reply.len() - 2], bulk);
            assert!(reply.ends_with(b"\r\n"));
        }
        let payload_padding = crate::resp::MAX_FRAME - bulk.len() - b"PING".len();
        assert_eq!(
            c.command(&[b"PING", bulk, &padding[..payload_padding]])
                .unwrap(),
            PING_ARITY
        );
        invalid(
            c.command(&[b"PING", bulk, &padding[..payload_padding + 1]]),
            Some("command too large"),
        );
        invalid(
            c.request(&frame(&[b"PING", bulk, &padding[..payload_padding]])),
            None,
        );
        let mut wire_padding = payload_padding;
        loop {
            let length = wire_size(&[b"PING", bulk, &padding[..wire_padding]]);
            if length <= crate::resp::MAX_FRAME {
                assert_eq!(length, crate::resp::MAX_FRAME);
                break;
            }
            wire_padding -= length - crate::resp::MAX_FRAME;
        }
        assert_eq!(
            c.request(&frame(&[b"PING", bulk, &padding[..wire_padding]]))
                .unwrap(),
            PING_ARITY
        );
        invalid(
            c.request(&frame(&[b"PING", bulk, &padding[..wire_padding + 1]])),
            None,
        );
        assert_eq!(
            c.command(&[b"PING", bulk, &padding[..wire_padding + 1]])
                .unwrap(),
            PING_ARITY
        );
        assert_eq!(c.command(&[b"QUIT"]).unwrap(), b"+OK\r\n");
        invalid(c.command(&[b"ECHO", &bytes]), Some("command too large"));
    }
}

#[test]
fn inline_and_typed_requests_preserve_negotiated_protocol_semantics() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut c = runtime.connect(version);
        assert_eq!(
            c.request(b"ECHO \"a\\x00\\xff\"\r\n").unwrap(),
            b"$3\r\na\0\xff\r\n"
        );
        assert_eq!(
            c.command(&[b"ECHO", b"a\0\xff"]).unwrap(),
            b"$3\r\na\0\xff\r\n"
        );
        assert_eq!(c.request(b"SET inline \"\"\r\n").unwrap(), b"+OK\r\n");
        assert_eq!(c.command(&[b"GET", b"inline"]).unwrap(), b"$0\r\n\r\n");
        // Native command normalization accepts Bulk/Chunked arguments only,
        // even though the RESP3 value decoder can represent simple strings.
        invalid(c.request(b"*2\r\n+ECHO\r\n+typed\r\n"), None);
        invalid(c.request(b"*2\r\n$4\r\nECHO\r\n+typed\r\n"), None);
        assert_eq!(
            c.request(b"*2\r\n$4\r\nECHO\r\n$5\r\ntyped\r\n").unwrap(),
            b"$5\r\ntyped\r\n"
        );
        let typed = c.request(
            b"|0\r\n*?\r\n$4\r\nECHO\r\n|1\r\n+key\r\n#t\r\n$?\r\n;2\r\n\xff\0\r\n;1\r\nX\r\n;0\r\n.\r\n",
        );
        match version {
            RespVersion::Resp2 => invalid(typed, None),
            RespVersion::Resp3 => assert_eq!(typed.unwrap(), b"$3\r\n\xff\0X\r\n"),
        }
        let mut twice = frame(&[b"SET", b"partial", b"must-not-write"]);
        twice.extend(frame(&[b"PING"]));
        invalid(c.request(&twice), None);
        assert_eq!(c.command(&[b"GET", b"partial"]).unwrap(), null(version));
    }
}
