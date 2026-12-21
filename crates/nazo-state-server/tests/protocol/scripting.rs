use super::{RespVersion, Server, frame, hello, message};
use std::{io::Write, net::TcpStream};

fn request(peer: &mut TcpStream, version: RespVersion, args: &[&[u8]]) -> Vec<u8> {
    peer.write_all(&frame(args)).unwrap();
    message(peer, version)
}

#[test]
fn scripting_resp_and_commit_prefix() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        assert_eq!(
            req(&[
                b"EVAL",
                b"redis.call('SET',KEYS[1],41); return redis.call('INCR',KEYS[1])",
                b"1",
                b"lua:key"
            ]),
            b":42\r\n"
        );
        assert_eq!(req(&[b"GET", b"lua:key"]), b"$2\r\n42\r\n");
        let r = req(&[
            b"EVAL",
            b"redis.call('SET',KEYS[1],ARGV[1]); error('after write')",
            b"1",
            b"lua:key",
            b"\0binary\xff",
        ]);
        assert_eq!(r.first(), Some(&b'-'), "{r:?}");
        assert_eq!(req(&[b"GET", b"lua:key"]), b"$8\r\n\0binary\xff\r\n");
        let r = req(&[
            b"EVAL_RO",
            b"return redis.call('DEL',KEYS[1])",
            b"1",
            b"lua:key",
        ]);
        assert_eq!(r.first(), Some(&b'-'), "{r:?}");
        let r = req(&[
            b"EVAL",
            b"return redis.call('DEL',ARGV[1])",
            b"0",
            b"lua:key",
        ]);
        assert_eq!(r.first(), Some(&b'-'), "{r:?}");
        assert_eq!(req(&[b"GET", b"lua:key"]), b"$8\r\n\0binary\xff\r\n");
        let r = req(&[b"EVAL", b"while true do end", b"0"]);
        assert_eq!(r.first(), Some(&b'-'), "{r:?}");
        assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
    }
}

#[test]
fn scripting_bounded_cache() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let response = req(&[b"SCRIPT", b"LOAD", b"return ARGV[1]"]);
    let digest = response
        .strip_prefix(b"$40\r\n")
        .and_then(|v| v.strip_suffix(b"\r\n"))
        .expect("SCRIPT LOAD digest");
    assert_eq!(req(&[b"SCRIPT", b"EXISTS", digest]), b"*1\r\n:1\r\n");
    assert_eq!(
        req(&[b"EVALSHA", digest, b"0", b"payload"]),
        b"$7\r\npayload\r\n"
    );
    assert_eq!(req(&[b"SCRIPT", b"FLUSH"]), b"+OK\r\n");
    assert!(req(&[b"EVALSHA", digest, b"0"]).starts_with(b"-NOSCRIPT "));
}

#[test]
fn scripting_embedded_sync_reopen_preserves_the_successful_prefix() {
    use super::Directory;
    use nazo_state::DurableStore;
    use nazo_state_server::EmbeddedCommands;

    let directory = Directory::new();
    {
        let store = DurableStore::open_with_shards(&directory.0, 4).unwrap();
        let commands = EmbeddedCommands::sync(&store);
        let mut session = commands.connect(RespVersion::Resp2);
        let reply = session
            .command(&[
                b"EVAL",
                b"redis.call('SET', KEYS[1], 'saved'); error('after write')",
                b"1",
                b"lua:durable",
            ])
            .unwrap();
        assert_eq!(reply.first(), Some(&b'-'), "{reply:?}");
    }
    let store = DurableStore::open_with_shards(&directory.0, 4).unwrap();
    assert_eq!(
        EmbeddedCommands::sync(&store)
            .connect(RespVersion::Resp2)
            .command(&[b"GET", b"lua:durable"])
            .unwrap(),
        b"$5\r\nsaved\r\n"
    );
}

#[test]
fn scripting_lua_51_version_and_numbers() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"EVAL", b"return _VERSION", b"0"]),
        b"$7\r\nLua 5.1\r\n"
    );
    assert_eq!(req(&[b"EVAL", b"return unpack({17})", b"0"]), b":17\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"return {2.9,-2.9,9007199254740992==9007199254740993 and 1 or 0}",
            b"0"
        ]),
        b"*3\r\n:2\r\n:-2\r\n:1\r\n"
    );
    assert!(req(&[b"SCRIPT", b"LOAD", b"return 5 // 2"]).starts_with(b"-ERR "));
    assert_eq!(
        req(&[
            b"EVAL",
            b"return {ARGV[1],string.len(ARGV[1])}",
            b"0",
            b"a\0\xff"
        ]),
        b"*2\r\n$3\r\na\0\xff\r\n:3\r\n"
    );
}

#[test]
fn scripting_client_resp_and_script_resp_are_independent() {
    let server = Server::start(None);
    let mut peer = server.connect();
    hello(&mut peer, RespVersion::Resp3);
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp3, args);
    assert_eq!(
        req(&[b"EVAL", b"return {true,false,'tail'}", b"0"]),
        b"*3\r\n:1\r\n_\r\n$4\r\ntail\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", b"redis.setresp(3); return {true,false}", b"0"]),
        b"*2\r\n#t\r\n#f\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", b"redis.setresp(3); return {map={answer=42}}", b"0"]),
        b"%1\r\n$6\r\nanswer\r\n:42\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", b"return {true,false}", b"0"]),
        b"*2\r\n:1\r\n_\r\n"
    );
}

#[test]
fn scripting_redis_reply_helpers_and_protected_error_tags() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"EVAL", b"return redis.status_reply('ready')", b"0"]),
        b"+ready\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", b"return redis.error_reply('ERR scripted')", b"0"]),
        b"-ERR scripted\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", b"return redis.sha1hex('abc')", b"0"]),
        b"$40\r\na9993e364706816aba3e25717850c26c9cd0d89d\r\n"
    );
    assert_eq!(req(&[b"LPUSH", b"lua:list", b"x"]), b":1\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"local e=redis.pcall('GET',KEYS[1]); return string.sub(e.err,1,9)",
            b"1",
            b"lua:list"
        ]),
        b"$9\r\nWRONGTYPE\r\n"
    );
}

#[test]
fn scripting_function_uses_whole_store_transaction_state() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let library = br#"#!lua name=scope
redis.register_function('prefix',function(keys)
    local v=redis.call('GET',keys[1])
    redis.call('SET',keys[2],v)
    return redis.error_reply('ERR after write')
end)
redis.register_function{function_name='read',flags={'no-writes'},
callback=function(keys) return redis.call('GET',keys[1]) end}
"#;
    assert_eq!(req(&[b"FUNCTION", b"LOAD", library]), b"$5\r\nscope\r\n");
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    let commands: &[&[&[u8]]] = &[
        &[b"SET", b"in", b"staged"],
        &[b"DBSIZE"],
        &[b"FCALL", b"prefix", b"2", b"in", b"out"],
        &[b"FCALL_RO", b"read", b"1", b"out"],
    ];
    for &args in commands {
        assert_eq!(req(args), b"+QUEUED\r\n");
    }
    assert_eq!(
        req(&[b"EXEC"]),
        b"*4\r\n+OK\r\n:1\r\n-ERR after write\r\n$6\r\nstaged\r\n"
    );
    assert_eq!(req(&[b"GET", b"out"]), b"$6\r\nstaged\r\n");
}

#[test]
fn scripting_cache_controls_share_exec_order_without_leaking_watch_abort() {
    let server = Server::start(None);
    let mut client = server.connect();
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut client, RespVersion::Resp2, args);
    let loaded = req(&[b"SCRIPT", b"LOAD", b"return 42"]);
    let id = loaded
        .strip_prefix(b"$40\r\n")
        .and_then(|rest| rest.strip_suffix(b"\r\n"))
        .expect("script digest");
    assert_eq!(req(&[b"WATCH", b"watched"]), b"+OK\r\n");
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(req(&[b"SCRIPT", b"FLUSH"]), b"+QUEUED\r\n");
    assert_eq!(
        request(
            &mut peer,
            RespVersion::Resp2,
            &[b"SET", b"watched", b"changed"]
        ),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"EXEC"]), b"*-1\r\n");
    assert_eq!(req(&[b"EVALSHA", id, b"0"]), b":42\r\n");

    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    let commands: &[&[&[u8]]] = &[
        &[b"DBSIZE"],
        &[b"SCRIPT", b"FLUSH", b"ASYNC"],
        &[b"SCRIPT", b"EXISTS", id],
        &[b"SCRIPT", b"LOAD", b"return 42"],
        &[b"EVALSHA", id, b"0"],
    ];
    for &args in commands {
        assert_eq!(req(args), b"+QUEUED\r\n");
    }
    let mut expected = b"*5\r\n:1\r\n+OK\r\n*1\r\n:0\r\n".to_vec();
    expected.extend(&loaded);
    expected.extend_from_slice(b":42\r\n");
    assert_eq!(req(&[b"EXEC"]), expected);
    assert_eq!(
        request(&mut peer, RespVersion::Resp2, &[b"EVALSHA", id, b"0"]),
        b":42\r\n"
    );
}

#[test]
fn scripting_function_reads_share_the_exec_owner() {
    let server = Server::start(None);
    let mut client = server.connect();
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut client, RespVersion::Resp2, args);
    let first = b"#!lua name=loop\nredis.register_function('tick',function() return 7 end)";
    let second = b"#!lua name=loop\nredis.register_function('tick',function() return 11 end)";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", first]), b"$4\r\nloop\r\n");
    for whole in [false, true] {
        assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
        if whole {
            assert_eq!(req(&[b"DBSIZE"]), b"+QUEUED\r\n");
        }
        assert_eq!(req(&[b"FUNCTION", b"DUMP"]), b"+QUEUED\r\n");
        assert_eq!(
            req(&[b"FUNCTION", b"LIST", b"LIBRARYNAME", b"absent"]),
            b"+QUEUED\r\n"
        );
        assert_eq!(req(&[b"FCALL", b"tick", b"0"]), b"+QUEUED\r\n");
        assert_eq!(
            request(
                &mut peer,
                RespVersion::Resp2,
                &[b"FUNCTION", b"LOAD", b"REPLACE", second]
            ),
            b"$4\r\nloop\r\n"
        );
        let dump = request(&mut peer, RespVersion::Resp2, &[b"FUNCTION", b"DUMP"]);
        let mut expected = if whole {
            b"*4\r\n:0\r\n".to_vec()
        } else {
            b"*3\r\n".to_vec()
        };
        expected.extend_from_slice(&dump);
        expected.extend_from_slice(b"*0\r\n:11\r\n");
        assert_eq!(req(&[b"EXEC"]), expected);
    }
}

#[test]
fn scripting_sorted_set_rank_and_score_ranges() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let key = b"lua:ordered";
        req(&[b"DEL", key]);
        assert_eq!(
            req(&[b"ZADD", key, b"1", b"a", b"2", b"b", b"2", b"c"]),
            b":3\r\n"
        );
        for (source, expected) in [
            (
                b"return redis.call('zrange', KEYS[1], 0, -1, 'WITHSCORES')".as_slice(),
                b"*6\r\n$1\r\na\r\n$1\r\n1\r\n$1\r\nb\r\n$1\r\n2\r\n$1\r\nc\r\n$1\r\n2\r\n".as_slice(),
            ),
            (
                b"redis.setresp(3); local r=redis.call('ZRANGE',KEYS[1],0,-1,'WITHSCORES'); return {#r,r[2][1],r[2][2].double}",
                b"*3\r\n:3\r\n$1\r\nb\r\n:2\r\n",
            ),
            (
                b"return redis.call('ZREVRANGE',KEYS[1],0,1)",
                b"*2\r\n$1\r\nc\r\n$1\r\nb\r\n",
            ),
            (
                b"return redis.call('ZRANGEBYSCORE',KEYS[1],'(1','+inf','LIMIT',1,1)",
                b"*1\r\n$1\r\nc\r\n",
            ),
            (
                b"return redis.call('ZREVRANGEBYSCORE',KEYS[1],'+inf','(1','LIMIT',0,1)",
                b"*1\r\n$1\r\nc\r\n",
            ),
            (
                b"return redis.call('ZCOUNT',KEYS[1],'(1',2)",
                b":2\r\n",
            ),
        ] {
            assert_eq!(req(&[b"EVAL_RO", source, b"1", key]), expected, "{source:?}");
        }
    }
}

#[test]
fn scripting_sorted_set_range_checks_reply_budget_and_key_scope() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let key = b"lua:budget";
    let members: Vec<_> = (0..128).map(|i| format!("member-{i:03}")).collect();
    let mut add = vec![b"ZADD".as_slice(), key];
    for member in &members {
        add.extend([b"1".as_slice(), member.as_bytes()]);
    }
    assert_eq!(req(&add), b":128\r\n");
    let assert_script_error = |source: &[u8], reply: &[u8]| {
        assert!(reply.starts_with(b"-"), "{source:?}: {reply:?}");
    };
    let all = b"return redis.call('ZRANGE',KEYS[1],0,-1)";
    let reply = req(&[b"EVAL_RO", all, b"1", key]);
    assert_script_error(all, &reply);
    assert!(
        reply
            .windows(b"exceeds budget".len())
            .any(|w| w == b"exceeds budget")
    );
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return #redis.call('ZRANGE',KEYS[1],0,126)",
            b"1",
            key,
        ]),
        b":127\r\n"
    );
    let undeclared = b"return redis.call('ZRANGE',ARGV[1],0,2)";
    let reply = req(&[b"EVAL_RO", undeclared, b"0", key]);
    assert_script_error(undeclared, &reply);
    assert!(
        reply
            .windows(b"undeclared key".len())
            .any(|w| w == b"undeclared key")
    );
    assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
}

#[test]
fn scripting_oversized_declared_key_is_a_reply_not_a_disconnect() {
    use super::Directory;

    let root = Directory::new();
    for mode in [None, Some("write"), Some("sync")] {
        let dir = root.0.join(mode.unwrap_or("memory"));
        let server = Server::start_mode(mode.map(|_| dir.as_path()), mode);
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut peer = server.connect();
            hello(&mut peer, version);
            let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
            let key = b"lua:large";
            let marker = b"lua:marker";
            let a = vec![b'a'; 540_000];
            let b = vec![b'b'; 540_000];
            req(&[b"DEL", key, marker]);
            assert_eq!(req(&[b"ZADD", key, b"1", &a, b"1", &b]), b":2\r\n");
            let script = b"redis.call('SET',KEYS[1],'executed'); return 9";
            let read = b"return 9";
            let library = b"#!lua name=admission\nredis.register_function('write',function(keys) redis.call('SET',keys[1],'executed'); return 9 end)\nredis.register_function{function_name='read',flags={'no-writes'},callback=function()return 9 end}";
            assert_eq!(
                req(&[b"FUNCTION", b"LOAD", b"REPLACE", library]),
                b"$9\r\nadmission\r\n"
            );
            let error = b"-ERR script key exceeds the configured value limit\r\n";
            for args in [
                [b"EVAL".as_slice(), script, b"2", marker, key].as_slice(),
                [b"EVAL_RO".as_slice(), read, b"2", marker, key].as_slice(),
                [b"FCALL".as_slice(), b"write", b"2", marker, key].as_slice(),
                [b"FCALL_RO".as_slice(), b"read", b"2", marker, key].as_slice(),
            ] {
                assert_eq!(req(args), error, "{mode:?}/{version:?}");
                assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
                assert_eq!(req(&[b"EXISTS", marker]), b":0\r\n");
                assert_eq!(req(&[b"ZCARD", key]), b":2\r\n");
            }
            assert_eq!(req(&[b"EVAL_RO", read, b"1", marker]), b":9\r\n");
            assert_eq!(req(&[b"FCALL_RO", b"read", b"1", marker]), b":9\r\n");
        }
    }
}

#[test]
fn scripting_collection_reads_respect_inner_resp_and_byte_budget() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        req(&[b"DEL", b"lua:h", b"lua:s", b"lua:l"]);
        assert_eq!(
            req(&[b"HSET", b"lua:h", b"a", b"42", b"b", b"43"]),
            b":2\r\n"
        );
        assert_eq!(req(&[b"SADD", b"lua:s", b"a", b"b"]), b":2\r\n");
        assert_eq!(req(&[b"RPUSH", b"lua:l", b"1", b"2", b"3"]), b":3\r\n");

        for (key, script, expected) in [
            (b"lua:h".as_slice(), b"local r=redis.call('HGETALL',KEYS[1]); return {#r,r[2]}".as_slice(),
                b"*2\r\n:4\r\n$2\r\n42\r\n".as_slice()),
            (b"lua:h", b"redis.setresp(3); local r=redis.call('HGETALL',KEYS[1]); return {r.map.a,r.map.b}",
                b"*2\r\n$2\r\n42\r\n$2\r\n43\r\n"),
            (b"lua:h", b"redis.setresp(3); local r=redis.call('HMGET',KEYS[1],'a','none','b'); return {r[1],type(r[2]),r[3]}",
                b"*3\r\n$2\r\n42\r\n$3\r\nnil\r\n$2\r\n43\r\n"),
            (b"lua:h", b"local r=redis.call('hkeys',KEYS[1]); if r[1]>r[2] then r[1],r[2]=r[2],r[1] end; return r",
                b"*2\r\n$1\r\na\r\n$1\r\nb\r\n"),
            (b"lua:h", b"local r=redis.call('hvals',KEYS[1]); if r[1]>r[2] then r[1],r[2]=r[2],r[1] end; return r",
                b"*2\r\n$2\r\n42\r\n$2\r\n43\r\n"),
            (b"lua:s", b"redis.setresp(3); local r=redis.call('SMEMBERS',KEYS[1]); return (r.set.a and r.set.b) and 1 or 0",
                b":1\r\n"),
            (b"lua:l", b"return redis.call('LRANGE',KEYS[1],-2,-1)",
                b"*2\r\n$1\r\n2\r\n$1\r\n3\r\n"),
            (b"lua:absent", b"return #redis.call('LRANGE',KEYS[1],0,-1)",
                b":0\r\n"),
            (b"lua:h", b"local r=redis.pcall('LRANGE',KEYS[1],0,-1); return type(r.err)=='string' and 1 or 0",
                b":1\r\n"),
        ] {
            assert_eq!(req(&[b"EVAL_RO",script,b"1",key]),expected,"{script:?}");
        }
        assert_eq!(
            req(&[b"HSET", b"lua:h", b"wide", &vec![b'x'; 540_000]]),
            b":1\r\n"
        );
        let one = b"return #redis.call('HMGET',KEYS[1],'wide')[1]";
        let two=b"local r=redis.pcall('HMGET',KEYS[1],'wide','wide'); return (r.err=='ERR script command reply exceeds budget' and redis.call('HLEN',KEYS[1])) or 0";
        assert_eq!(req(&[b"EVAL_RO", one, b"1", b"lua:h"]), b":540000\r\n");
        assert_eq!(req(&[b"EVAL_RO", two, b"1", b"lua:h"]), b":3\r\n");
        assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
    }
}

#[test]
fn scripting_collections_share_function_and_exec_reply_boundaries() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let key = b"lua:many-fields";
    let fields: Vec<_> = (0..64).map(|i| format!("field:{i}")).collect();
    let mut write = vec![b"HSET".as_slice(), key];
    for field in &fields {
        write.extend([field.as_bytes(), b"x"]);
    }
    assert_eq!(req(&write), b":64\r\n");
    let library = b"#!lua name=aggregates\nredis.register_function{function_name='size_report',flags={'no-writes'},callback=function(keys) redis.setresp(3); local r=redis.pcall('HGETALL',keys[1]); if r.err then return r.err=='ERR script command reply exceeds budget' and -1 or -2 end; return r.map['field:0'] end}";
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", library]),
        b"$10\r\naggregates\r\n"
    );
    assert_eq!(req(&[b"FCALL_RO", b"size_report", b"1", key]), b":-1\r\n");
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(req(&[b"HDEL", key, b"field:63"]), b"+QUEUED\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"size_report", b"1", key]),
        b"+QUEUED\r\n"
    );
    assert_eq!(req(&[b"EXEC"]), b"*2\r\n:1\r\n$1\r\nx\r\n");
}

#[test]
fn scripting_legacy_table_functions_match_lua_51() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        for (script, expected) in [
            (b"local t={1,2}; table.insert(t,5,9); return {t[1],t[2],t[5],table.maxn(t)}".as_slice(), b"*4\r\n:1\r\n:2\r\n:9\r\n:5\r\n".as_slice()),
            (b"local t={1,2}; table.insert(t,0,9); return {t[0],type(t[1]),t[2],t[3]}", b"*4\r\n:9\r\n$3\r\nnil\r\n:1\r\n:2\r\n"),
            (b"local t={1,2}; table.insert(t,1.9,9); return t", b"*3\r\n:9\r\n:1\r\n:2\r\n"),
            (b"local t={1,2}; table.insert(t,'3',9); return {table.getn(t),table.remove(t),select('#',table.remove(t,17))}", b"*3\r\n:3\r\n:9\r\n:0\r\n"),
            (b"local s=table.concat({'a'..string.char(0),12},'|'); return {#s,s}", b"*2\r\n:5\r\n$5\r\na\0|12\r\n"),
            (b"return table.concat({'a','b'},',',3,2)", b"$0\r\n\r\n"),
            (b"return table.concat({[0]='a',[1]='b',[2]='c'},'-',0,2)", b"$5\r\na-b-c\r\n"),
            (b"local t={1,2}; local ok=pcall(table.setn,t,7); return {ok and 1 or 0,table.getn(t),table.maxn({[-1]='x',[3.5]='y'})*2}", b"*3\r\n:0\r\n:2\r\n:7\r\n"),
        ] {
            assert_eq!(req(&[b"EVAL_RO",script,b"0"]),expected,"{script:?}");
        }
        let body = b"local t={1,2}; local ok=pcall(table.insert,t,-100000,7); return {ok and 1 or 0,t[1],t[2]}";
        assert_eq!(req(&[b"EVAL_RO", body, b"0"]), b"*3\r\n:0\r\n:1\r\n:2\r\n");
        let body=b"local ok=pcall(table.concat,{ARGV[1],ARGV[1]}); return {ok and 1 or 0,table.concat({'a','b'},'-')}";
        let huge = vec![b'n'; 150_000];
        assert_eq!(
            req(&[b"EVAL_RO", body, b"0", &huge]),
            b"*2\r\n:0\r\n$3\r\na-b\r\n"
        );
        let registration = b"#!lua name=invalid\nlocal join=table.concat; redis.register_function('invalid',function() return join({'x'}) end)";
        assert!(req(&[b"FUNCTION", b"LOAD", registration]).starts_with(b"-ERR "));
        let library=b"#!lua name=sequence\nredis.register_function{function_name='join',flags={'no-writes'},callback=function(keys,args) local t={args[1]}; table.insert(t,'end'); return table.concat(t,':') end}\nredis.register_function{function_name='joined_len',flags={'no-writes'},callback=function(keys,args) return #table.concat({args[1]}) end}";
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", library]),
            b"$8\r\nsequence\r\n"
        );
        assert_eq!(
            req(&[b"FCALL_RO", b"join", b"0", b"begin"]),
            b"$9\r\nbegin:end\r\n"
        );
        for _ in 0..2 {
            assert_eq!(
                req(&[b"FCALL_RO", b"joined_len", b"0", &huge]),
                b":150000\r\n"
            );
        }
    }
}

#[test]
fn scripting_table_sort_and_traversal_match_lua_51() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        for (script, expected) in [
            (b"local t={6,3,3,1,8,-1,2,9,7}; table.sort(t); return t".as_slice(), b"*9\r\n:-1\r\n:1\r\n:2\r\n:3\r\n:3\r\n:6\r\n:7\r\n:8\r\n:9\r\n".as_slice()),
            (b"local t={'bb','a','cc','aa','b'}; table.sort(t,function(a,b) return a>b end); return t", b"*5\r\n$2\r\ncc\r\n$2\r\nbb\r\n$1\r\nb\r\n$2\r\naa\r\n$1\r\na\r\n"),
            (b"local t={string.char(65,0,66),string.char(65,0,65),'A'}; table.sort(t); return t", b"*3\r\n$1\r\nA\r\n$3\r\nA\0A\r\n$3\r\nA\0B\r\n"),
            (b"return {select('#',table.sort({})),select('#',table.sort({7})),pcall(table.sort,{},'bad') and 1 or 0}", b"*3\r\n:0\r\n:0\r\n:0\r\n"),
            (b"local ok=pcall(table.sort,{1,2,3,4,5,6,7},function()return true end); return ok and 1 or 0", b":0\r\n"),
            (b"local hits=0; local r=table.foreachi({4,5,6},function(i,v) hits=hits+v; if i==2 then return false end end); return {hits,r==false and 1 or 0}", b"*2\r\n:9\r\n:1\r\n"),
            (b"local r=table.foreach({chosen=7},function(k,v) return k..v end); return {r,select('#',table.foreach({},function()return 1 end))}", b"*2\r\n$7\r\nchosen7\r\n:0\r\n"),
            (b"local t={30,20,10}; local r=table.foreachi(t,function(i,v) if i==1 then t[2]=90 elseif i==2 then return v end end); return r", b":90\r\n"),
        ] {
            assert_eq!(req(&[b"EVAL_RO",script,b"0"]),expected,"{script:?}");
        }
        let script = b"local t={}; for i=1,513 do t[i]=i end; local ok=pcall(table.sort,t); return {ok and 1 or 0,t[1],t[513]}";
        assert_eq!(
            req(&[b"EVAL_RO", script, b"0"]),
            b"*3\r\n:0\r\n:1\r\n:513\r\n"
        );
        let script=b"local ok=pcall(table.sort,{ARGV[1],ARGV[2]}); return {ok and 1 or 0,table.concat({'x','y'})}";
        let mut left = vec![b'x'; 150_000];
        let mut right = left.clone();
        left[149_999] = b'z';
        right[149_999] = b'a';
        assert_eq!(
            req(&[b"EVAL_RO", script, b"0", &left, &right]),
            b"*2\r\n:1\r\n$2\r\nxy\r\n"
        );
        let script=b"local ok=pcall(table.sort,{ARGV[1],ARGV[2],ARGV[1]}); return {ok and 1 or 0,table.concat({'x','y'})}";
        assert_eq!(
            req(&[b"EVAL_RO", script, b"0", &left, &right]),
            b"*2\r\n:0\r\n$2\r\nxy\r\n"
        );
        let library=b"#!lua name=sorting\nredis.register_function{function_name='sorting',flags={'no-writes'},callback=function(keys,args) table.sort(args); local r={}; table.foreachi(args,function(i,v) r[i]=v end); return r end}";
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", library]),
            b"$7\r\nsorting\r\n"
        );
        assert_eq!(
            req(&[b"FCALL_RO", b"sorting", b"0", b"c", b"a", b"b"]),
            b"*3\r\n$1\r\na\r\n$1\r\nb\r\n$1\r\nc\r\n"
        );
    }
}

#[test]
fn scripting_string_patterns_match_lua_51() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        for (script, expected) in [
            (b"return {string.find('a12z','(%d+)')}".as_slice(), b"*3\r\n:2\r\n:3\r\n$2\r\n12\r\n".as_slice()),
            (b"return {('a.b.c'):find('.',1,true)}", b"*2\r\n:2\r\n:2\r\n"),
            (b"return {string.find('abc','',99)}", b"*2\r\n:4\r\n:3\r\n"),
            (b"return {string.find('abc','^b',2)}", b"*2\r\n:2\r\n:2\r\n"),
            (b"return {('x(a(b)c)y'):match('%b()')}", b"*1\r\n$7\r\n(a(b)c)\r\n"),
            (b"return {string.find('xx abc','%f[%a]()(abc)')}", b"*4\r\n:4\r\n:6\r\n:4\r\n$3\r\nabc\r\n"),
            (b"return {string.find('a2a3','%d',-2)}", b"*2\r\n:4\r\n:4\r\n"),
            (b"local z=string.char(0); return {('a'..z..'.'):find(z..'.')}", b"*2\r\n:2\r\n:3\r\n"),
            (b"local z=string.char(0); return ('9'..z..'x'):match('%d'..z..'x')", b"$1\r\n9\r\n"),
            (b"local z=string.char(0); return {('a'..z..'b'):find('%z')}", b"*2\r\n:2\r\n:2\r\n"),
            (b"return {select('#',string.find('abc','q')),pcall(string.match,'x','[') and 1 or 0}", b"*2\r\n:1\r\n:0\r\n"),
        ] {
            assert_eq!(req(&[b"EVAL_RO",script,b"0"]),expected,"{script:?}");
        }
        let budget = b"local ok=pcall(string.find,ARGV[1],ARGV[2],1,true); return {ok and 1 or 0,string.match('a1','%d')}";
        let haystack = vec![b'x'; 8000];
        let needle = vec![b'y'; 75];
        assert_eq!(
            req(&[b"EVAL_RO", budget, b"0", &haystack, &needle]),
            b"*2\r\n:0\r\n$1\r\n1\r\n"
        );
        let limit = b"local ok=pcall(string.match,ARGV[1],'%d'); return ok and 1 or 0";
        assert_eq!(req(&[b"EVAL_RO", limit, b"0", &haystack]), b":0\r\n");
        let library = b"#!lua name=patterns\nredis.register_function{function_name='bounded_match',flags={'no-writes'},callback=function(keys,args) return string.match(args[1],args[2]) end}";
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", library]),
            b"$8\r\npatterns\r\n"
        );
        for _ in 0..2 {
            assert_eq!(
                req(&[b"FCALL_RO", b"bounded_match", b"0", b"a12z", b"(%d+)"]),
                b"$2\r\n12\r\n"
            );
        }
    }
}

#[test]
fn scripting_collection_writes_keep_their_read_only_and_prefix_contracts() {
    use super::Directory;
    let directory = Directory::new();
    for mode in [None, Some("write"), Some("sync")] {
        let path = directory.0.join(mode.unwrap_or("memory"));
        let server = Server::start_mode(mode.map(|_| path.as_path()), mode);
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut peer = server.connect();
            hello(&mut peer, version);
            let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
            assert_eq!(req(&[b"SELECT", b"3"]), b"+OK\r\n");
            assert_eq!(req(&[b"DEL", b"lua:list", b"lua:set", b"lua:z"]), b":0\r\n");
            let source = b"local l=redis.call('LPUSH',KEYS[1],'a','b'); local r=redis.call('RPUSH',KEYS[1],'c'); local s=redis.call('SADD',KEYS[2],'x','x','y'); local d=redis.call('SREM',KEYS[2],'x'); local z=redis.call('ZADD',KEYS[3],1,'u',2,'v'); local e=redis.call('ZREM',KEYS[3],'u'); return {l,r,s,d,z,e}";
            let args = [
                b"EVAL".as_slice(),
                source,
                b"3",
                b"lua:list",
                b"lua:set",
                b"lua:z",
            ];
            assert_eq!(req(&args), b"*6\r\n:2\r\n:3\r\n:2\r\n:1\r\n:2\r\n:1\r\n");
            let ro=b"local r=redis.pcall('SADD',KEYS[1],'forbidden'); return (r.err and redis.call('SCARD',KEYS[1])) or 0";
            assert_eq!(req(&[b"EVAL_RO", ro, b"1", b"lua:set"]), b":1\r\n");
            let undeclared =
                b"local r=redis.pcall('ZADD',ARGV[1],4,'intruder'); return r.err and 1 or 0";
            assert_eq!(req(&[b"EVAL", undeclared, b"0", b"lua:z"]), b":1\r\n");
            assert_eq!(req(&[b"ZCARD", b"lua:z"]), b":1\r\n");
            assert_eq!(
                req(&[b"LRANGE", b"lua:list", b"0", b"-1"]),
                b"*3\r\n$1\r\nb\r\n$1\r\na\r\n$1\r\nc\r\n"
            );
            assert_eq!(req(&[b"DEL", b"lua:list", b"lua:set", b"lua:z"]), b":3\r\n");

            let mut waiter = server.connect();
            assert_eq!(
                request(&mut waiter, RespVersion::Resp2, &[b"SELECT", b"3"]),
                b"+OK\r\n"
            );
            waiter
                .write_all(&[frame(&[b"BLPOP", b"wake", b"2"]), frame(&[b"PING"])].concat())
                .unwrap();
            // Observe the parked request, not just a PONG before BLPOP.
            let started = std::time::Instant::now();
            loop {
                let info = req(&[b"CLIENT", b"LIST"]);
                if info.windows(b"flags=b".len()).any(|v| v == b"flags=b") {
                    break;
                }
                assert!(
                    started.elapsed() < std::time::Duration::from_secs(1),
                    "{info:?}"
                );
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let prefix = b"redis.call('RPUSH',KEYS[1],'saved'); error('after push')";
            assert!(req(&[b"EVAL", prefix, b"1", b"wake"]).starts_with(b"-ERR "));
            assert_eq!(
                message(&mut waiter, RespVersion::Resp2),
                b"*2\r\n$4\r\nwake\r\n$5\r\nsaved\r\n"
            );
            assert_eq!(message(&mut waiter, RespVersion::Resp2), b"+PONG\r\n");
        }
    }
}

#[test]
fn scripting_collection_writes_share_function_and_exec_staging() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let library = b"#!lua name=collections_write\nredis.register_function('push_one', function(k,a) return redis.call('RPUSH', k[1], a[1]) end)";
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", library]),
            b"$17\r\ncollections_write\r\n"
        );
        let key = b"lua:staged:list";
        req(&[b"DEL", key]);
        assert_eq!(req(&[b"FCALL", b"push_one", b"1", key, b"a"]), b":1\r\n");
        assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
        assert_eq!(
            req(&[b"FCALL", b"push_one", b"1", key, b"b"]),
            b"+QUEUED\r\n"
        );
        assert_eq!(
            req(&[
                b"EVAL",
                b"redis.call('RPUSH',KEYS[1],'c'); error('after push')",
                b"1",
                key,
            ]),
            b"+QUEUED\r\n"
        );
        assert_eq!(req(&[b"LRANGE", key, b"0", b"-1"]), b"+QUEUED\r\n");
        let reply = req(&[b"EXEC"]);
        assert!(reply.starts_with(b"*3\r\n:2\r\n-ERR "), "{reply:?}");
        assert!(
            reply.ends_with(b"*3\r\n$1\r\na\r\n$1\r\nb\r\n$1\r\nc\r\n"),
            "{reply:?}"
        );
        assert_eq!(
            req(&[b"LRANGE", key, b"0", b"-1"]),
            b"*3\r\n$1\r\na\r\n$1\r\nb\r\n$1\r\nc\r\n"
        );
    }
}

#[test]
fn scripting_string_gmatch_preserves_lua_51_iteration() {
    let server = Server::start(None);
    let cases: &[(&[u8], &[u8])] = &[
        (b"local r={} for a,b in string.gmatch('a12b3','()(%d+)') do r[#r+1]=a; r[#r+1]=b end return r", b"*4\r\n:2\r\n$2\r\n12\r\n:5\r\n$1\r\n3\r\n"),
        (b"local r={} for p in string.gmatch('ab','()') do r[#r+1]=p end return r", b"*3\r\n:1\r\n:2\r\n:3\r\n"),
        (b"local r={} for v in string.gmatch('ab','a*') do r[#r+1]=v end return r", b"*3\r\n$1\r\na\r\n$0\r\n\r\n$0\r\n\r\n"),
        (b"local it=string.gmatch('a^b','^.'); return it()", b"$2\r\n^b\r\n"),
        (b"local r={} for v in string.gmatch('a\\000b','.') do r[#r+1]=v end return r", b"*3\r\n$1\r\na\r\n$1\r\n\x00\r\n$1\r\nb\r\n"),
        (b"local it=string.gmatch('abac','a\\000b'); return {it(),it()}", b"*2\r\n$1\r\na\r\n$1\r\na\r\n"),
        (b"local it=string.gmatch('12','%d',2); return it()", b"$1\r\n1\r\n"),
        (b"local it=string.gmatch('12','%d',false); return it()", b"$1\r\n1\r\n"),
        (b"return ('x12'):gmatch('%d+')()", b"$2\r\n12\r\n"),
        (b"local it=string.gmatch('abc','z'); return {select('#',it()),select('#',it())}", b"*2\r\n:0\r\n:0\r\n"),
        (b"local a=string.gmatch('12','%d'); local b=string.gmatch('34','%d'); return {a(),b(),a(),b()}", b"*4\r\n$1\r\n1\r\n$1\r\n3\r\n$1\r\n2\r\n$1\r\n4\r\n"),
        (b"local it=string.gmatch(123,2); return it()", b"$1\r\n2\r\n"),
        (b"local it=string.gmatch('x(a(b)c)y','(%b())'); return it()", b"$7\r\n(a(b)c)\r\n"),
        (b"local n=0 for _ in string.gmatch(string.rep('a',512),'.') do n=n+1 end return n", b":512\r\n"),
        (b"local it=string.gmatch('','()'); return {it(),select('#',it())}", b"*2\r\n:1\r\n:0\r\n"),
    ];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        for &(code, expected) in cases {
            assert_eq!(req(&[b"EVAL", code, b"0"]), expected, "{code:?}");
        }
        let library = b"#!lua name=pattern_iteration\nredis.register_function('all_digits',function(k,a) local r={} for v in string.gmatch(a[1],'%d+') do r[#r+1]=v end return r end)";
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", library]),
            b"$17\r\npattern_iteration\r\n"
        );
        assert_eq!(
            req(&[b"FCALL", b"all_digits", b"0", b"x12y3"]),
            b"*2\r\n$2\r\n12\r\n$1\r\n3\r\n"
        );
        for (code, message) in [
            (
                b"return string.gmatch(string.rep('a',513),'.')()".as_slice(),
                b"subject exceeds pattern byte limit".as_slice(),
            ),
            (
                b"return string.gmatch('a',string.rep('x',129))()",
                b"pattern exceeds byte limit",
            ),
            (
                b"local s,p=string.rep('a',512),string.rep('x',128); for i=1,8 do string.gmatch(s,p) end return 1",
                b"string pattern work budget exceeded",
            ),
        ] {
            let reply = req(&[b"EVAL", code, b"0"]);
            assert!(reply.starts_with(b"-ERR ") && reply.windows(message.len()).any(|w| w == message), "{reply:?}");
        }
        assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
    }
}

#[test]
fn scripting_string_gsub_preserves_lua_51_replacements() {
    let server = Server::start(None);
    let cases: &[(&[u8], &[u8])] = &[
        (b"return {string.gsub('ab','.', '%q')}", b"*2\r\n$2\r\nqq\r\n:2\r\n"),
        (b"return {string.gsub('ab','.', '%')}", b"*2\r\n$2\r\n\x00\x00\r\n:2\r\n"),
        (b"return {string.gsub('ab','(.)', '%%<%0:%1>')}", b"*2\r\n$12\r\n%<a:a>%<b:b>\r\n:2\r\n"),
        (b"return {string.gsub('x12z','(%a)(%d+)', '%2-%1')}", b"*2\r\n$5\r\n12-xz\r\n:1\r\n"),
        (b"local ok=pcall(string.gsub,'ab','(.)','%2'); return ok and 1 or 0", b":0\r\n"),
        (b"return {string.gsub('ab','.', '%1')}", b"*2\r\n$2\r\nab\r\n:2\r\n"),
        (b"return {string.gsub('ab','()', '%1')}", b"*2\r\n$5\r\n1a2b3\r\n:3\r\n"),
        (b"return {string.gsub('ab','.', function(c) if c=='a' then return false end end)}", b"*2\r\n$2\r\nab\r\n:2\r\n"),
        (b"return {string.gsub('ab','.', function(c) if c=='a' then return 12.5 else return 3 end end)}", b"*2\r\n$5\r\n12.53\r\n:2\r\n"),
        (b"return {string.gsub('a2b4','(.)(%d)',function(a,n) return n..a,'ignored' end)}", b"*2\r\n$4\r\n2a4b\r\n:2\r\n"),
        (b"local ok=pcall(string.gsub,'a','.',function() return true end); return ok and 1 or 0", b":0\r\n"),
        (b"return {string.gsub('ab','(.)',setmetatable({a='x'},{__index=function() return 'y' end}))}", b"*2\r\n$2\r\nxy\r\n:2\r\n"),
        (b"return {string.gsub('ab','()',{[1]='x',[3]='y'})}", b"*2\r\n$4\r\nxaby\r\n:3\r\n"),
        (b"return {string.gsub('ab','.', '?',1.8)}", b"*2\r\n$2\r\n?b\r\n:1\r\n"),
        (b"return {string.gsub('ab','.', '?','1')}", b"*2\r\n$2\r\n?b\r\n:1\r\n"),
        (b"return {string.gsub('ab','.', '?',-1)}", b"*2\r\n$2\r\nab\r\n:0\r\n"),
        (b"return {string.gsub('ab','^', '?')}", b"*2\r\n$3\r\n?ab\r\n:1\r\n"),
        (b"return {string.gsub('ab','a*', '?')}", b"*2\r\n$4\r\n??b?\r\n:3\r\n"),
        (b"return {string.gsub('a\\000b','.', '[%0]\\000')}", b"*2\r\n$12\r\n[a]\x00[\x00]\x00[b]\x00\r\n:3\r\n"),
        (b"return {string.gsub('aabc','a\\000b','?')}", b"*2\r\n$4\r\n??bc\r\n:2\r\n"),
        (b"return {string.gsub(123,2,45)}", b"*2\r\n$4\r\n1453\r\n:1\r\n"),
        (b"return {('fish 42'):gsub('%d+', '[%0]')}", b"*2\r\n$9\r\nfish [42]\r\n:1\r\n"),
        (b"return {string.gsub('abc','z','?')}", b"*2\r\n$3\r\nabc\r\n:0\r\n"),
    ];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        for &(code, expected) in cases {
            assert_eq!(req(&[b"EVAL", code, b"0"]), expected, "{code:?}");
        }
        let library = b"#!lua name=pattern_substitute\nredis.register_function('format_digits',function(k,a) return {string.gsub(a[1],'%d+',function(n) return '['..n..']' end)} end)";
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", library]),
            b"$18\r\npattern_substitute\r\n"
        );
        assert_eq!(
            req(&[b"FCALL", b"format_digits", b"0", b"x12y3"]),
            b"*2\r\n$9\r\nx[12]y[3]\r\n:2\r\n"
        );
        for (code, message) in [
            (
                b"return string.gsub('a','.',string.rep('x',1025))".as_slice(),
                b"replacement template exceeds byte limit".as_slice(),
            ),
            (
                b"return string.gsub(string.rep('a',512),'.',string.rep('x',512))",
                b"result exceeds substitution byte budget",
            ),
            (
                b"local x=string.rep('a',65536); return string.gsub('a','.',function() return x end)",
                b"result exceeds substitution byte budget",
            ),
            (
                b"local x=string.rep('a',4096); return string.gsub(string.rep('a',512),'.',{a=x})",
                b"result exceeds substitution byte budget",
            ),
        ] {
            let reply = req(&[b"EVAL", code, b"0"]);
            assert!(reply.starts_with(b"-ERR ") && reply.windows(message.len()).any(|w| w == message), "{reply:?}");
        }
        assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
    }
}

#[test]
fn scripting_list_pop_uses_ordinary_replies_in_staged_scopes() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let key = b"lua:pop";
        assert_eq!(req(&[b"RPUSH", key, b"a", b"b", b"c", b"d"]), b":4\r\n");
        assert_eq!(req(&[b"PEXPIREAT", key, b"4102444800000"]), b":1\r\n");
        assert_eq!(
            req(&[b"EVAL", b"return redis.call('LPOP',KEYS[1])", b"1", key]),
            b"$1\r\na\r\n"
        );
        let ro = b"local x=redis.pcall('RPOP',KEYS[1]); return x.err and redis.call('LLEN',KEYS[1]) or -1";
        assert_eq!(req(&[b"EVAL_RO", ro, b"1", key]), b":3\r\n");
        let undeclared = b"local x=redis.pcall('LPOP',ARGV[1]); return x.err and 1 or 0";
        assert_eq!(req(&[b"EVAL", undeclared, b"0", key]), b":1\r\n");
        let nils = b"local a=redis.call('RPOP',KEYS[1],1); redis.setresp(3); local b=redis.call('LPOP',KEYS[1]); return {a==false and 1 or 0,b==nil and 1 or 0}";
        assert_eq!(
            req(&[b"EVAL", nils, b"1", b"lua:missing"]),
            b"*2\r\n:1\r\n:1\r\n"
        );
        let library = b"#!lua name=list_pop\nredis.register_function('right_pop', function(k,a) return redis.call('RPOP',k[1],a[1]) end)";
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", library]),
            b"$8\r\nlist_pop\r\n"
        );
        assert_eq!(req(&[b"FCALL", b"right_pop", b"1", key, b"0"]), b"*0\r\n");
        assert_eq!(
            req(&[b"FCALL", b"right_pop", b"1", key, b"1"]),
            b"*1\r\n$1\r\nd\r\n"
        );
        assert_eq!(req(&[b"PEXPIRETIME", key]), b":4102444800000\r\n");
        assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
        assert_eq!(req(&[b"LPUSH", key, b"new"]), b"+QUEUED\r\n");
        assert_eq!(
            req(&[b"EVAL", b"return redis.call('LPOP',KEYS[1],900)", b"1", key]),
            b"+QUEUED\r\n"
        );
        assert_eq!(req(&[b"LLEN", key]), b"+QUEUED\r\n");
        assert_eq!(
            req(&[b"EXEC"]),
            b"*3\r\n:3\r\n*3\r\n$3\r\nnew\r\n$1\r\nb\r\n$1\r\nc\r\n:0\r\n"
        );
    }
}

#[test]
fn scripting_list_pop_rejects_count_before_consumption_and_keeps_sync_recovery() {
    use super::Directory;
    let dir = Directory::new();
    let key = b"lua:bounded:pop";
    {
        let server = Server::start_mode(Some(&dir.0), Some("sync"));
        let mut peer = server.connect();
        let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
        let mut seed = vec![b"RPUSH".as_slice(), key, b"left", b"middle", b"right"];
        seed.resize(132, b"x");
        assert_eq!(req(&seed), b":130\r\n");
        let denied = b"redis.call('SET',KEYS[2],'attempted'); local r=redis.pcall('LPOP',KEYS[1],128); return {r.err or 'consumed',redis.call('LLEN',KEYS[1]),redis.call('LINDEX',KEYS[1],0)}";
        assert_eq!(
            req(&[b"EVAL", denied, b"2", key, b"lua:prefix"]),
            b"*3\r\n$39\r\nERR script command reply exceeds budget\r\n:130\r\n$4\r\nleft\r\n"
        );
        assert_eq!(
            req(&[
                b"EVAL",
                b"return #redis.call('RPOP',KEYS[1],127)",
                b"1",
                key
            ]),
            b":127\r\n"
        );
    }
    let reopened = Server::start_mode(Some(&dir.0), Some("sync"));
    let mut peer = reopened.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"LRANGE", key, b"0", b"-1"]),
        b"*3\r\n$4\r\nleft\r\n$6\r\nmiddle\r\n$5\r\nright\r\n"
    );
    assert_eq!(req(&[b"GET", b"lua:prefix"]), b"$9\r\nattempted\r\n");
}

#[test]
fn scripting_list_edit_preserves_conditional_and_bounded_mutations() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let key = b"lua:list-edit";
        req(&[b"DEL", key]);
        assert_eq!(
            req(&[b"EVAL", b"return {redis.call('LPUSHX',KEYS[1],'x'),redis.call('RPUSHX',KEYS[1],'y'),redis.call('EXISTS',KEYS[1])}", b"1", key]),
            b"*3\r\n:0\r\n:0\r\n:0\r\n"
        );
        assert_eq!(req(&[b"RPUSH", key, b"a", b"b", b"b", b"c"]), b":4\r\n");
        assert_eq!(req(&[b"PEXPIREAT", key, b"4102444800000"]), b":1\r\n");
        let edit = b"local a=redis.call('LINSERT',KEYS[1],'AFTER','a','new'); local b=redis.call('LREM',KEYS[1],-1,'b'); redis.call('LSET',KEYS[1],-1,'tail'); redis.call('LTRIM',KEYS[1],1,-1); return {a,b,redis.call('LLEN',KEYS[1])}";
        assert_eq!(
            req(&[b"EVAL", edit, b"1", key]),
            b"*3\r\n:5\r\n:1\r\n:3\r\n"
        );
        assert_eq!(
            req(&[b"LRANGE", key, b"0", b"-1"]),
            b"*3\r\n$3\r\nnew\r\n$1\r\nb\r\n$4\r\ntail\r\n"
        );
        assert_eq!(req(&[b"PEXPIRETIME", key]), b":4102444800000\r\n");
        let ro = b"local r=redis.pcall('LTRIM',KEYS[1],0,0); return r.err and redis.call('LLEN',KEYS[1]) or 0";
        assert_eq!(req(&[b"EVAL_RO", ro, b"1", key]), b":3\r\n");
        let undeclared = b"local r=redis.pcall('LSET',ARGV[1],0,'bad'); return r.err and 1 or 0";
        assert_eq!(req(&[b"EVAL", undeclared, b"0", key]), b":1\r\n");
    }

    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let key = b"lua:list-edit-large";
    let mut seed = vec![b"RPUSH".as_slice(), key];
    seed.resize(129, b"x");
    for i in 1..=129 {
        assert_eq!(req(&seed), format!(":{}\r\n", 127 * i).as_bytes());
    }
    assert_eq!(req(&[b"RPUSH", key, b"x", b"x"]), b":16385\r\n");
    let check = b"local r=redis.pcall('LREM',KEYS[1],0,'x'); return {r.err or 'mutated',redis.call('LLEN',KEYS[1])}";
    assert_eq!(
        req(&[b"EVAL", check, b"1", key]),
        b"*2\r\n$40\r\nERR script list edit exceeds work budget\r\n:16385\r\n"
    );
    assert_eq!(req(&[b"LLEN", key]), b":16385\r\n");
    assert_eq!(req(&[b"LREM", key, b"0", b"x"]), b":16385\r\n");
}

#[test]
fn scripting_list_edit_conditional_push_wakes_after_committed_error_prefix() {
    let server = Server::start(None);
    let mut writer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut writer, RespVersion::Resp2, args);
    let key = b"lua:pushx-source";
    assert_eq!(req(&[b"RPUSH", key, b"first"]), b":1\r\n");
    let mut waiter = server.connect();
    waiter
        .write_all(
            &[
                frame(&[
                    b"BLMOVEM",
                    key,
                    b"lua:pushx-target",
                    b"LEFT",
                    b"LEFT",
                    b"2",
                    b"EXACTLY",
                    b"2",
                    b"OBO",
                ]),
                frame(&[b"PING"]),
            ]
            .concat(),
        )
        .unwrap();
    let start = std::time::Instant::now();
    loop {
        let info = req(&[b"CLIENT", b"LIST"]);
        if info.windows(b"flags=b".len()).any(|v| v == b"flags=b") {
            break;
        }
        assert!(
            start.elapsed() < std::time::Duration::from_secs(1),
            "{info:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let script = b"redis.call('RPUSHX',KEYS[1],'second'); error('after conditional push')";
    let reply = req(&[b"EVAL", script, b"1", key]);
    assert!(
        reply.starts_with(b"-ERR ")
            && reply
                .windows(b"after conditional push".len())
                .any(|w| w == b"after conditional push"),
        "{reply:?}"
    );
    assert_eq!(
        message(&mut waiter, RespVersion::Resp2),
        b"*2\r\n$6\r\nsecond\r\n$5\r\nfirst\r\n"
    );
    assert_eq!(message(&mut waiter, RespVersion::Resp2), b"+PONG\r\n");
    assert_eq!(req(&[b"LLEN", key]), b":0\r\n");
}

#[test]
fn scripting_numeric_edits_preserve_ttl_replies_and_failed_prefixes() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |a: &[&[u8]]| request(&mut peer, version, a);
        let (hash, text, scores, marker) = (b"lua:hash", b"lua:text", b"lua:scores", b"lua:prefix");
        req(&[b"DEL", hash, text, scores, marker]);
        assert_eq!(
            req(&[
                b"HSET",
                hash,
                b"i",
                b"5",
                b"f",
                b"1.25",
                b"big",
                b"9223372036854775807"
            ]),
            b":3\r\n"
        );
        assert_eq!(req(&[b"SET", text, b"1.25"]), b"+OK\r\n");
        assert_eq!(req(&[b"ZADD", scores, b"1.25", b"m"]), b":1\r\n");
        for key in [hash.as_slice(), text, scores] {
            assert_eq!(req(&[b"PEXPIREAT", key, b"4102444800000"]), b":1\r\n");
        }
        let edits = b"return {redis.call('HINCRBY',KEYS[1],'i',-2),redis.call('HINCRBYFLOAT',KEYS[1],'f','0.5'),redis.call('INCRBYFLOAT',KEYS[2],'0.5'),redis.call('ZINCRBY',KEYS[3],'0.5','m')}";
        assert_eq!(
            req(&[b"EVAL", edits, b"3", hash, text, scores]),
            b"*4\r\n:3\r\n$4\r\n1.75\r\n$4\r\n1.75\r\n$4\r\n1.75\r\n"
        );
        let types = b"redis.setresp(3);local a=redis.call('ZINCRBY',KEYS[1],'0.25','m');local b=redis.call('INCRBYFLOAT',KEYS[2],'0.25');local c=redis.call('HINCRBYFLOAT',KEYS[3],'f','0.25');return {type(a),type(b),type(c),tostring(a.double),b,c}";
        assert_eq!(
            req(&[b"EVAL", types, b"3", scores, text, hash]),
            b"*6\r\n$5\r\ntable\r\n$6\r\nstring\r\n$6\r\nstring\r\n$1\r\n2\r\n$1\r\n2\r\n$1\r\n2\r\n"
        );
        let overflow = b"redis.call('SET',KEYS[2],'kept'); local r=redis.pcall('HINCRBY',KEYS[1],'big',1); return {r.err and 1 or 0,redis.call('HGET',KEYS[1],'big'),redis.call('GET',KEYS[2])}";
        assert_eq!(
            req(&[b"EVAL", overflow, b"2", hash, marker]),
            b"*3\r\n:1\r\n$19\r\n9223372036854775807\r\n$4\r\nkept\r\n"
        );
        let ro = b"local r=redis.pcall('INCRBYFLOAT',KEYS[1],'.1'); return r.err and redis.call('GET',KEYS[1]) or 'changed'";
        assert_eq!(req(&[b"EVAL_RO", ro, b"1", text]), b"$1\r\n2\r\n");
        let undeclared =
            b"local r=redis.pcall('ZINCRBY',ARGV[1],'.1','m'); return r.err and 1 or 0";
        assert_eq!(req(&[b"EVAL", undeclared, b"0", scores]), b":1\r\n");
        let inf = b"local r=redis.pcall('INCRBYFLOAT',KEYS[1],'inf'); return r.err and redis.call('GET',KEYS[1]) or 'changed'";
        assert_eq!(req(&[b"EVAL", inf, b"1", text]), b"$1\r\n2\r\n");
        for key in [hash.as_slice(), text, scores] {
            assert_eq!(req(&[b"PEXPIRETIME", key]), b":4102444800000\r\n");
        }
    }
}

#[test]
fn scripting_string_range_writes_preserve_ttl_and_bound_growth() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let key = b"lua:range-write";
        let missing = b"lua:range-write-missing";
        req(&[b"DEL", key, missing]);
        assert_eq!(req(&[b"SET", key, b"a"]), b"+OK\r\n");
        assert_eq!(req(&[b"PEXPIREAT", key, b"4102444800000"]), b":1\r\n");
        let edit = b"return {redis.call('aPpEnD',KEYS[1],ARGV[1]),redis.call('SETRANGE',KEYS[1],4,'z'),redis.call('GET',KEYS[1])}";
        assert_eq!(
            req(&[b"EVAL", edit, b"1", key, b"\xff"]),
            b"*3\r\n:2\r\n:5\r\n$5\r\na\xff\0\0z\r\n"
        );
        assert_eq!(req(&[b"PEXPIRETIME", key]), b":4102444800000\r\n");
        let empty = b"return {redis.call('SETRANGE',KEYS[1],1073741824,''),redis.call('SETRANGE',KEYS[2],1073741824,''),redis.call('EXISTS',KEYS[2])}";
        assert_eq!(
            req(&[b"EVAL", empty, b"2", key, missing]),
            b"*3\r\n:5\r\n:0\r\n:0\r\n"
        );
        let guard = b"redis.call('APPEND',KEYS[1],'p');local big=redis.pcall('SETRANGE',KEYS[1],1048576,'x');local neg=redis.pcall('SETRANGE',KEYS[1],-1,'x');local huge=redis.pcall('SETRANGE',KEYS[2],1073741824,'x');return {big.err and 1 or 0,neg.err and 1 or 0,huge.err and 1 or 0,redis.call('STRLEN',KEYS[1]),redis.call('EXISTS',KEYS[2])}";
        assert_eq!(
            req(&[b"EVAL", guard, b"2", key, missing]),
            b"*5\r\n:1\r\n:1\r\n:1\r\n:6\r\n:0\r\n"
        );
        let ro = b"local r=redis.pcall('APPEND',KEYS[1],'bad');return r.err and redis.call('STRLEN',KEYS[1]) or 0";
        assert_eq!(req(&[b"EVAL_RO", ro, b"1", key]), b":6\r\n");
        let undeclared = b"local r=redis.pcall('APPEND',ARGV[1],'bad');return r.err and 1 or 0";
        assert_eq!(req(&[b"EVAL", undeclared, b"0", key]), b":1\r\n");
        let edge = b"local n=redis.call('SETRANGE',KEYS[1],1048575,'x');local r=redis.pcall('APPEND',KEYS[1],'y');return {n,r.err and 1 or 0,redis.call('STRLEN',KEYS[1])}";
        assert_eq!(
            req(&[b"EVAL", edge, b"1", key]),
            b"*3\r\n:1048576\r\n:1\r\n:1048576\r\n"
        );
        assert_eq!(req(&[b"GETRANGE", key, b"-2", b"-1"]), b"$2\r\n\0x\r\n");
        assert_eq!(req(&[b"PEXPIRETIME", key]), b":4102444800000\r\n");
    }
}

#[test]
fn scripting_function_catalog_changes_are_visible_in_exec_and_abort_with_watch() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        let mut other = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let catalog = b"#!lua name=catalog_test\nlocal n=0;redis.register_function('counter',function(keys,args) n=n+1;return n end)";
        let other_catalog = b"#!lua name=catalog_other\nredis.register_function('other',function(keys,args) return 9 end)";
        assert_eq!(req(&[b"FUNCTION", b"FLUSH", b"SYNC"]), b"+OK\r\n");
        assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
        for cmd in [
            [b"FUNCTION".as_slice(), b"LOAD", catalog],
            [b"FCALL", b"counter", b"0"],
            [b"FUNCTION", b"LOAD", other_catalog],
            [b"FCALL", b"counter", b"0"],
            [b"FCALL", b"other", b"0"],
            [b"FUNCTION", b"DELETE", b"catalog_other"],
            [b"FCALL", b"other", b"0"],
            [b"FCALL", b"counter", b"0"],
        ] {
            assert_eq!(req(&cmd), b"+QUEUED\r\n");
        }
        assert_eq!(
            req(&[b"EXEC"]),
            b"*8\r\n$12\r\ncatalog_test\r\n:1\r\n$13\r\ncatalog_other\r\n:2\r\n:9\r\n+OK\r\n-ERR Function not found\r\n:3\r\n"
        );
        assert_eq!(req(&[b"FCALL", b"counter", b"0"]), b":4\r\n");
        assert_eq!(req(&[b"WATCH", b"catalog-watch"]), b"+OK\r\n");
        assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
        assert_eq!(req(&[b"FUNCTION", b"FLUSH", b"ASYNC"]), b"+QUEUED\r\n");
        let value = if version == RespVersion::Resp2 {
            b"2"
        } else {
            b"3"
        };
        assert_eq!(
            request(
                &mut other,
                RespVersion::Resp2,
                &[b"SET", b"catalog-watch", value]
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            req(&[b"EXEC"]),
            if version == RespVersion::Resp2 {
                b"*-1\r\n".as_slice()
            } else {
                b"_\r\n"
            }
        );
        assert_eq!(req(&[b"FCALL", b"counter", b"0"]), b":5\r\n");
    }
}

#[test]
fn scripting_function_catalog_and_data_share_a_persistent_exec() {
    use super::Directory;
    for mode in ["write", "sync"] {
        let directory = Directory::new();
        let mut server = Server::start_mode(Some(&directory.0), Some(mode));
        let mut peer = server.connect();
        let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
        let source = b"#!lua name=atomic_catalog\nredis.register_function('catalog_write',function(k,a) return redis.call('SET',k[1],a[1]) end)";
        assert_eq!(req(&[b"SELECT", b"1"]), b"+OK\r\n");
        assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
        assert_eq!(req(&[b"FUNCTION", b"LOAD", source]), b"+QUEUED\r\n");
        assert_eq!(
            req(&[b"FCALL", b"catalog_write", b"1", b"marker", b"first"]),
            b"+QUEUED\r\n"
        );
        assert_eq!(req(&[b"FUNCTION", b"DELETE", b"missing"]), b"+QUEUED\r\n");
        assert_eq!(
            req(&[b"EXEC"]),
            b"*3\r\n$14\r\natomic_catalog\r\n+OK\r\n-ERR Library not found\r\n"
        );
        drop(peer);
        server.child.kill().unwrap();
        server.child.wait().unwrap();
        drop(server);
        let server = Server::start_mode(Some(&directory.0), Some(mode));
        let mut peer = server.connect();
        let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
        assert_eq!(req(&[b"GET", b"marker"]), b"$-1\r\n");
        assert_eq!(req(&[b"SELECT", b"1"]), b"+OK\r\n");
        assert_eq!(req(&[b"GET", b"marker"]), b"$5\r\nfirst\r\n");
        assert_eq!(
            req(&[b"FCALL", b"catalog_write", b"1", b"marker", b"second"]),
            b"+OK\r\n"
        );
        assert_eq!(req(&[b"GET", b"marker"]), b"$6\r\nsecond\r\n");
    }
}

#[cfg(feature = "replication")]
#[test]
fn scripting_standalone_primary_propagates_committed_prefix_to_replica() {
    let mut primary = Server::start(None);
    let replica = Server::start(None);
    let mut writer = primary.connect();
    let mut reader = replica.connect();
    let mut src = |a: &[&[u8]]| request(&mut writer, RespVersion::Resp2, a);
    let mut dst = |a: &[&[u8]]| request(&mut reader, RespVersion::Resp2, a);
    let port = primary.address.port().to_string();
    assert_eq!(src(&[b"SELECT", b"3"]), b"+OK\r\n");
    assert_eq!(dst(&[b"SELECT", b"3"]), b"+OK\r\n");
    assert_eq!(src(&[b"SET", b"seed", b"0"]), b"+OK\r\n");
    assert_eq!(
        dst(&[b"REPLICAOF", b"127.0.0.1", port.as_bytes()]),
        b"+OK\r\n"
    );
    let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while dst(&[b"GET", b"seed"]) != b"$1\r\n0\r\n" {
        assert!(std::time::Instant::now() < until, "replica did not sync");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let script = b"redis.call('SET',KEYS[1],ARGV[1]); redis.call('PEXPIREAT',KEYS[1],4102444800000); redis.call('HSET',KEYS[2],'f','v');error('prefix')";
    let error = src(&[b"EVAL", script, b"2", b"a", b"h", b"x\0\xff"]);
    assert!(error.windows(6).any(|w| w == b"prefix"), "{error:?}");
    assert_eq!(src(&[b"WAIT", b"1", b"3000"]), b":1\r\n");
    assert_eq!(dst(&[b"GET", b"a"]), b"$3\r\nx\0\xff\r\n");
    assert_eq!(dst(&[b"PEXPIRETIME", b"a"]), b":4102444800000\r\n");
    assert_eq!(dst(&[b"HGET", b"h", b"f"]), b"$1\r\nv\r\n");
    assert_eq!(dst(&[b"SELECT", b"0"]), b"+OK\r\n");
    assert_eq!(dst(&[b"GET", b"a"]), b"$-1\r\n");
    assert!(dst(&[b"EVAL", b"return 1", b"0"]).starts_with(b"-ERR scripting"));
    assert_eq!(dst(&[b"SELECT", b"3"]), b"+OK\r\n");
    let safe = b"local e=redis.pcall('SET',KEYS[1],'unallowed');return {e.err and 1 or 0,redis.call('GET',KEYS[1])}";
    assert_eq!(
        dst(&[b"EVAL_RO", safe, b"1", b"a"]),
        b"*2\r\n:1\r\n$3\r\nx\0\xff\r\n"
    );
    use sha1::{Digest, Sha1};
    let digest = format!("{:x}", Sha1::digest(safe));
    assert_eq!(
        dst(&[b"EVALSHA_RO", digest.as_bytes(), b"1", b"a"]),
        b"*2\r\n:1\r\n$3\r\nx\0\xff\r\n"
    );
    assert_eq!(src(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(src(&[b"SET", b"ordered", b"10"]), b"+QUEUED\r\n");
    assert_eq!(
        src(&[
            b"EVAL",
            b"return redis.call('INCR',KEYS[1])",
            b"1",
            b"ordered"
        ]),
        b"+QUEUED\r\n"
    );
    assert_eq!(src(&[b"INCR", b"ordered"]), b"+QUEUED\r\n");
    assert_eq!(src(&[b"EXEC"]), b"*3\r\n+OK\r\n:11\r\n:12\r\n");
    assert_eq!(src(&[b"WAIT", b"1", b"3000"]), b":1\r\n");
    assert_eq!(dst(&[b"GET", b"ordered"]), b"$2\r\n12\r\n");
    let library = b"#!lua name=replicated\nredis.register_function('bump',function(k) return redis.call('INCR',k[1]) end)\nredis.register_function{function_name='read',callback=function(k) return redis.call('GET',k[1]) end,flags={'no-writes'}}";
    assert_eq!(
        src(&[b"FUNCTION", b"LOAD", library]),
        b"$10\r\nreplicated\r\n"
    );
    assert_eq!(src(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(src(&[b"FCALL", b"bump", b"1", b"ordered"]), b"+QUEUED\r\n");
    assert_eq!(src(&[b"GET", b"ordered"]), b"+QUEUED\r\n");
    assert_eq!(src(&[b"EXEC"]), b"*2\r\n:13\r\n$2\r\n13\r\n");
    assert_eq!(src(&[b"WAIT", b"1", b"3000"]), b":1\r\n");
    assert_eq!(
        dst(&[b"FCALL_RO", b"read", b"1", b"ordered"]),
        b"$2\r\n13\r\n"
    );
    assert_eq!(
        dst(&[b"CONFIG", b"SET", b"replica-serve-stale-data", b"no"]),
        b"+OK\r\n"
    );
    primary.child.kill().unwrap();
    primary.child.wait().unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while !dst(&[b"INFO", b"replication"])
        .windows(b"master_link_status:down".len())
        .any(|part| part == b"master_link_status:down")
    {
        assert!(std::time::Instant::now() < until, "replica link still up");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(dst(&[b"EVAL_RO", b"return 1", b"0"]).starts_with(b"-MASTERDOWN"));
}

#[test]
fn scripting_loopback_debug_steps_and_respects_commit_mode() {
    use std::io::Read;
    let server = Server::start(None);
    let mut observer = server.connect();
    let version = RespVersion::Resp2;
    let program = b"local n = 4\nn = n + 2\nredis.call('SET',KEYS[1],n)\nreturn n";
    for (mode, key, stored) in [
        (
            b"YES".as_slice(),
            b"ldb:discard".as_slice(),
            b"$-1\r\n".as_slice(),
        ),
        (
            b"SYNC".as_slice(),
            b"ldb:sync".as_slice(),
            b"$1\r\n6\r\n".as_slice(),
        ),
    ] {
        let mut client = server.connect();
        assert_eq!(
            request(&mut client, version, &[b"SCRIPT", b"DEBUG", mode]),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut client, version, &[b"EVAL", program, b"1", key]),
            b"*2\r\n+* Stopped at 1, stop reason = step over\r\n+-> 1   local n = 4\r\n"
        );
        assert_eq!(
            request(&mut client, version, &[b"step"]),
            b"*2\r\n+* Stopped at 2, stop reason = step over\r\n+-> 2   n = n + 2\r\n"
        );
        assert_eq!(
            request(&mut client, version, &[b"print", b"n"]),
            b"*1\r\n+<value> 4\r\n"
        );
        assert_eq!(
            request(&mut client, version, &[b"continue"]),
            b"*1\r\n+<endsession>\r\n"
        );
        assert_eq!(message(&mut client, version), b":6\r\n");
        assert_eq!(client.read(&mut [0u8; 1]).unwrap(), 0);
        assert_eq!(request(&mut observer, version, &[b"GET", key]), stored);
    }
}
