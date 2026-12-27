use super::*;
use crate::scripting::{cjson, vm::Script};
use omnilua::Value;

pub(in crate::scripting) fn execute_nested(
    store: &impl Engine,
    keys: &[&[u8]],
    read_only: bool,
    argv: &[Vec<u8>],
    inner: RespVersion,
) -> io::Result<Result<Vec<u8>, &'static str>> {
    let registry = interrupt::Registry::default();
    let turn = registry.begin(interrupt::Kind::Eval).unwrap();
    execute_nested_with(
        store,
        argv,
        ScriptExecution {
            keys,
            read_only,
            deny_oom: false,
            replica: ScriptReplica::default(),
            inner,
            turn: turn.token(),
            query: None,
        },
        |read, size| {
            let mut out = Vec::with_capacity(size);
            match read {
                ReadReply::Array(values) => resp::append_array(&mut out, values, size, inner),
                value => value.append(&mut out, inner),
            }
            out
        },
        |reply| match reply {
            replies::FunctionReply::Encoded(bytes) => bytes,
            replies::FunctionReply::Packed(data) => data.wire(),
            _ => unreachable!("test sink serializes scalar reads"),
        },
    )
}

#[test]
fn multi_set_admission_checks_every_key_but_not_values() {
    let db = crate::memory::Memory::new(2);
    for verb in [b"MSET".as_slice(), b"MSETNX"] {
        let argv: Vec<_> = [verb, b"a", b"not-a-key", b"b", b"second-value"]
            .into_iter()
            .map(<[u8]>::to_vec)
            .collect();
        let run = |keys: &[&[u8]], read_only| {
            execute_nested(&db, keys, read_only, &argv, RespVersion::Resp2).unwrap()
        };
        assert_eq!(
            run(&[b"a"], false),
            Err("script accessed an undeclared key")
        );
        assert_eq!(
            run(&[b"a", b"b"], true),
            Err("command is not allowed in this script")
        );
        assert!(run(&[b"a", b"b"], false).is_ok());
    }
}

#[test]
fn nested_admission_uses_catalog_keys_and_write_flags() {
    let db = crate::memory::Memory::new(2);
    let run = |args: &[&[u8]], keys: &[&[u8]], read_only| {
        let argv: Vec<_> = args.iter().map(|arg| arg.to_vec()).collect();
        execute_nested(&db, keys, read_only, &argv, RespVersion::Resp2).unwrap()
    };
    let binary_key = b"k\0\xff";
    let keys = [binary_key.as_slice()];
    assert_eq!(run(&[b"pInG"], &[], true).unwrap(), b"+PONG\r\n");
    assert_eq!(
        run(&[b"get"], &[], false),
        Err("ERR Wrong number of args calling Redis command from script")
    );
    assert_eq!(
        run(&[b"get", binary_key], &[], true),
        Err("script accessed an undeclared key")
    );
    assert_eq!(
        run(&[b"set", binary_key, b"v"], &keys, true),
        Err("command is not allowed in this script")
    );
    assert_eq!(
        run(&[b"set", binary_key, b"v"], &keys, false).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        run(&[b"mget", binary_key, b"other"], &keys, true),
        Err("script accessed an undeclared key")
    );
    assert_eq!(
        run(&[b"get", binary_key], &keys, true).unwrap(),
        b"$1\r\nv\r\n"
    );
}

#[test]
fn acl_probe_and_calls_share_a_single_host_budget() {
    let script = Script::compile(
        br"
            for i = 1, 255 do assert(redis.acl_check_cmd('PING')) end
            redis.call('PING')
            local ok = pcall(redis.acl_check_cmd, 'PING')
            assert(not ok)
            return 1
        ",
        &[],
        &[],
    )
    .unwrap();
    let mut executions = 0;
    let reply = script
        .run(
            cjson::Config::default(),
            |_, args, _| {
                assert_eq!(args.len(), 1);
                assert_eq!(args[0].as_slice(), b"PING");
                executions += 1;
                Ok(Value::Integer(1))
            },
            |value, inner| {
                let mut out = Vec::new();
                replies::write(&mut out, RespVersion::Resp2, inner, value)?;
                Ok(out)
            },
        )
        .unwrap();
    assert_eq!(reply, b":1\r\n");
    assert_eq!(executions, 1);
}

#[test]
fn script_calls_use_native_reads_and_preserve_service_replies() {
    let db = crate::memory::Memory::new(2);
    for inner in [RespVersion::Resp2, RespVersion::Resp3] {
        let registry = interrupt::Registry::default();
        let turn = registry.begin(interrupt::Kind::Eval).unwrap();
        let cases: &[&[&[u8]]] = &[
            &[b"SET", b"a", b"1"],
            &[b"GET", b"a"],
            &[b"MGET", b"a", b"a"],
            &[b"SET", b"a", b"2", b"XX", b"GET"],
            &[b"GETSET", b"a", b"3"],
            &[b"INCR", b"a"],
            &[b"DECRBY", b"a", b"2"],
            &[b"EXPIRE", b"a", b"60"],
            &[b"PEXPIRETIME", b"a"],
            &[b"TTL", b"a"],
            &[b"PTTL", b"a"],
            &[b"GETEX", b"a", b"PERSIST"],
            &[b"GETEX", b"a"],
            &[b"SETEX", b"a", b"60", b"2"],
            &[b"PSETEX", b"b", b"60000", b"3"],
            &[b"PERSIST", b"b"],
            &[b"PING", b"hello"],
            &[b"ECHO", b"hello"],
            &[b"TIME"],
            &[b"TOUCH", b"a", b"b"],
            &[b"MSET", b"a", b"v", b"b", b"w"],
            &[b"DEL", b"a", b"b"],
            &[b"SETNX", b"a", b"word"],
            &[b"APPEND", b"a", b"!"],
            &[b"SETRANGE", b"a", b"1", b"x"],
            &[b"GETRANGE", b"a", b"0", b"-1"],
            &[b"TYPE", b"a"],
            &[b"GETDEL", b"a"],
            &[b"HSET", b"a", b"h", b"1"],
            &[b"HMSET", b"a", b"b", b"2"],
            &[b"HGETALL", b"a"],
            &[b"HKEYS", b"a"],
            &[b"HVALS", b"a"],
            &[b"HINCRBY", b"a", b"h", b"1"],
            &[b"HINCRBYFLOAT", b"a", b"h", b"0.5"],
            &[b"HSETNX", b"a", b"c", b"3"],
            &[b"HDEL", b"a", b"b"],
            &[b"DEL", b"a"],
            &[b"LPUSH", b"a", b"x", b"y"],
            &[b"RPUSHX", b"a", b"z"],
            &[b"LLEN", b"a"],
            &[b"LRANGE", b"a", b"0", b"-1"],
            &[b"LINDEX", b"a", b"0"],
            &[b"LPOP", b"a", b"1"],
            &[b"RPOP", b"a"],
            &[b"LSET", b"a", b"0", b"v"],
            &[b"LREM", b"a", b"1", b"v"],
            &[b"SADD", b"a", b"x", b"y"],
            &[b"SMEMBERS", b"a"],
            &[b"SISMEMBER", b"a", b"x"],
            &[b"SCARD", b"a"],
            &[b"SREM", b"a", b"x", b"y"],
            &[b"SETBIT", b"a", b"0", b"1"],
            &[b"GETBIT", b"a", b"0"],
            &[b"DEL", b"a"],
            &[b"ZADD", b"a", b"1.5", b"m"],
            &[b"ZSCORE", b"a", b"m"],
            &[b"ZMSCORE", b"a", b"m", b"missing"],
            &[b"ZRANK", b"a", b"m"],
            &[b"ZRANK", b"a", b"m", b"WITHSCORE"],
            &[b"ZREVRANK", b"a", b"missing"],
            &[b"ZCARD", b"a"],
            &[b"ZREM", b"a", b"m"],
            &[b"XADD", b"a", b"1-0", b"f", b"v"],
            &[b"XLEN", b"a"],
            &[b"XDEL", b"a", b"1-0"],
            &[b"DEL", b"a"],
        ];
        for args in cases {
            let argv = args.iter().map(|arg| arg.to_vec()).collect::<Vec<_>>();
            let wire = execute_nested_with(
                &db,
                &argv,
                ScriptExecution {
                    deny_oom: false,
                    replica: ScriptReplica::default(),
                    keys: &[b"a", b"b"],
                    read_only: false,
                    inner,
                    turn: turn.token(),
                    query: None,
                },
                |read, size| {
                    let mut bytes = Vec::new();
                    read.append(&mut bytes, inner);
                    assert_eq!(bytes.len(), size, "{args:?}");
                    (bytes, true, false)
                },
                |reply| match reply {
                    replies::FunctionReply::Packed(data) => (data.wire(), false, true),
                    replies::FunctionReply::Encoded(data) => (data, false, false),
                    _ => panic!("unexpected owned scalar for {args:?}"),
                },
            )
            .unwrap()
            .unwrap_or_else(|error| panic!("{args:?}: {error}"));
            let (reply, borrowed, packed) = wire;
            if matches!(args[0], b"GET" | b"MGET" | b"GETDEL") {
                assert!(borrowed, "{args:?} must borrow its result");
            }
            assert_eq!(
                packed,
                matches!(args[0], b"LRANGE" | b"SMEMBERS" | b"HGETALL"),
                "{args:?} must use the native visitor for flat aggregates"
            );
            assert!(!reply.is_empty(), "{args:?}");
            assert!(!reply.starts_with(b"-"), "{:?}: {:?}", args, reply);
        }
    }
}
