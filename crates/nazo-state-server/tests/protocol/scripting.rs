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
fn scripting_control_catalog_and_acl_share_exact_subcommand_identity() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut admin = server.connect();
        hello(&mut admin, version);
        for name in [b"script|kill".as_slice(), b"script|debug", b"function|kill"] {
            let info = request(&mut admin, version, &[b"COMMAND", b"INFO", name]);
            assert!(
                info.windows(name.len()).any(|part| part == name),
                "{info:?}"
            );
        }
        assert_eq!(
            request(
                &mut admin,
                version,
                &[
                    b"ACL",
                    b"SETUSER",
                    b"lua-control",
                    b"reset",
                    b"on",
                    b">test",
                    b"+script",
                    b"+function",
                    b"-script|kill",
                    b"-function|kill",
                    b"-script|debug"
                ]
            ),
            b"+OK\r\n"
        );
        let mut restricted = server.connect();
        hello(&mut restricted, version);
        assert_eq!(
            request(
                &mut restricted,
                version,
                &[b"AUTH", b"lua-control", b"test"]
            ),
            b"+OK\r\n"
        );
        for args in [
            &[b"SCRIPT".as_slice(), b"KILL"][..],
            &[b"FUNCTION".as_slice(), b"KILL"][..],
            &[b"SCRIPT".as_slice(), b"DEBUG", b"NO"][..],
        ] {
            let denied = request(&mut restricted, version, args);
            assert!(denied.starts_with(b"-NOPERM"), "{denied:?}");
        }
        assert_eq!(
            request(
                &mut admin,
                version,
                &[
                    b"ACL",
                    b"SETUSER",
                    b"lua-control",
                    b"reset",
                    b"on",
                    b">test",
                    b"+script|kill",
                    b"+function|kill",
                    b"+script|debug"
                ]
            ),
            b"+OK\r\n"
        );
        let mut permitted = server.connect();
        hello(&mut permitted, version);
        assert_eq!(
            request(&mut permitted, version, &[b"AUTH", b"lua-control", b"test"]),
            b"+OK\r\n"
        );
        for args in [
            &[b"SCRIPT".as_slice(), b"KILL"][..],
            &[b"FUNCTION".as_slice(), b"KILL"][..],
        ] {
            let idle = request(&mut permitted, version, args);
            assert!(idle.starts_with(b"-NOTBUSY"), "{idle:?}");
        }
        assert_eq!(
            request(&mut permitted, version, &[b"SCRIPT", b"DEBUG", b"NO"]),
            b"+OK\r\n"
        );
        let denied = request(&mut permitted, version, &[b"SCRIPT", b"LOAD", b"return 1"]);
        assert!(denied.starts_with(b"-NOPERM"), "{denied:?}");
    }
}

#[test]
fn scripting_direct_cache_isolation_across_args_flush_and_read_only() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        assert_eq!(req(&[b"SET", b"cache:a", b"A"]), b"+OK\r\n");
        assert_eq!(req(&[b"SET", b"cache:b", b"B"]), b"+OK\r\n");
        let source = b"return redis.call('GET',KEYS[1])";
        let loaded = req(&[b"SCRIPT", b"LOAD", source]);
        let id = &loaded[5..45];
        for _ in 0..20 {
            assert_eq!(req(&[b"EVALSHA", id, b"1", b"cache:a"]), b"$1\r\nA\r\n");
            assert_eq!(req(&[b"EVALSHA", id, b"1", b"cache:b"]), b"$1\r\nB\r\n");
        }
        assert_eq!(req(&[b"SCRIPT", b"FLUSH", b"SYNC"]), b"+OK\r\n");
        let missing = req(&[b"EVALSHA", id, b"1", b"cache:a"]);
        assert!(missing.starts_with(b"-NOSCRIPT"));
        assert_eq!(req(&[b"SCRIPT", b"LOAD", source]), loaded);
        assert_eq!(req(&[b"EVALSHA", id, b"1", b"cache:b"]), b"$1\r\nB\r\n");
        let write = b"return redis.call('SET',KEYS[1],ARGV[1])";
        assert_eq!(req(&[b"EVAL", write, b"1", b"cache:a", b"new"]), b"+OK\r\n");
        let denied = req(&[b"EVAL_RO", write, b"1", b"cache:a", b"bad"]);
        assert_eq!(denied.first(), Some(&b'-'));
        assert_eq!(req(&[b"GET", b"cache:a"]), b"$3\r\nnew\r\n");
    }
}

#[test]
fn scripting_os_clock_only_exposes_bounded_cpu_time() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let script = b"local a=os.clock(); local n=0; for i=1,100 do n=n+i end;local b=os.clock();return {type(a),b>=a and 1 or 0,type(rawget(os,'execute')),type(rawget(os,'time'))}";
        assert_eq!(
            req(&[b"EVAL", script, b"0"]),
            b"*4\r\n$6\r\nnumber\r\n:1\r\n$3\r\nnil\r\n$3\r\nnil\r\n"
        );
    }
}

#[test]
fn scripting_coroutines_share_native_dispatch_and_transaction_budget() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let yields = b"local c=coroutine.create(function(x) local y=coroutine.yield(x+1);return y+2 end);local a,b=coroutine.resume(c,3);local f,g=coroutine.resume(c,5);return {a and 1 or 0,b,f and 1 or 0,g,coroutine.status(c)}";
        assert_eq!(
            req(&[b"EVAL", yields, b"0"]),
            b"*5\r\n:1\r\n:4\r\n:1\r\n:7\r\n$4\r\ndead\r\n"
        );
        let command = b"local c=coroutine.create(function() return redis.call('SET',KEYS[1],'ok').ok end); local a,b=coroutine.resume(c);return {a and 1 or 0,b}";
        assert_eq!(
            req(&[b"EVAL", command, b"1", b"co:key"]),
            b"*2\r\n:1\r\n$2\r\nOK\r\n"
        );
        assert_eq!(req(&[b"GET", b"co:key"]), b"$2\r\nok\r\n");
        let wrapped =
            b"local f=coroutine.wrap(function() coroutine.yield(2);return 3 end);return {f(),f()}";
        assert_eq!(req(&[b"EVAL", wrapped, b"0"]), b"*2\r\n:2\r\n:3\r\n");
        let nested = b"local outer=coroutine.wrap(function() local inner=coroutine.wrap(function() return redis.call('GET',KEYS[1]) end);return inner() end);return outer()";
        assert_eq!(req(&[b"EVAL", nested, b"1", b"co:key"]), b"$2\r\nok\r\n");
        let readonly = b"local c=coroutine.create(function() return redis.call('SET',KEYS[1],'bad').ok end);local ok=coroutine.resume(c);return ok and 1 or 0";
        assert_eq!(req(&[b"EVAL_RO", readonly, b"1", b"co:key"]), b":0\r\n");
        assert_eq!(req(&[b"GET", b"co:key"]), b"$2\r\nok\r\n");
        let loop_body = b"local c=coroutine.create(function() while true do end end);coroutine.resume(c);return 9";
        let error = req(&[b"EVAL", loop_body, b"0"]);
        assert_eq!(error.first(), Some(&b'-'), "{error:?}");
        assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
        let library = b"#!lua name=co_lib\nredis.register_function{function_name='co_read',flags={'no-writes'},callback=function(keys) local f=coroutine.wrap(function() return redis.call('GET',keys[1]) end);return f() end}";
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", library]),
            b"$6\r\nco_lib\r\n"
        );
        assert_eq!(
            req(&[b"FCALL_RO", b"co_read", b"1", b"co:key"]),
            b"$2\r\nok\r\n"
        );
    }
}

#[test]
fn scripting_bounded_dynamic_loaders_share_database_and_sandbox() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        assert_eq!(
            req(&[
                b"EVAL",
                b"local f=assert(load('return 7'));return f()",
                b"0"
            ]),
            b":7\r\n"
        );
        assert_eq!(req(&[b"EVAL", b"local i=0;local f=assert(load(function() i=i+1;if i==1 then return 'return ' elseif i==2 then return '9' end end));return f()", b"0"]), b":9\r\n");
        assert_eq!(
            req(&[
                b"EVAL",
                b"local f,e=load('return +'); return {f==nil and 1 or 0,type(e)}",
                b"0"
            ]),
            b"*2\r\n:1\r\n$6\r\nstring\r\n"
        );
        assert_eq!(
            req(&[
                b"EVAL",
                b"local f=assert(load([[return redis.call('SET',KEYS[1],'ok').ok]]));return f()",
                b"1",
                b"load:key"
            ]),
            b"$2\r\nOK\r\n"
        );
        assert_eq!(req(&[b"GET", b"load:key"]), b"$2\r\nok\r\n");
        assert_eq!(
            req(&[
                b"EVAL",
                b"return assert(load('return x','guest','t',{x=42}))()",
                b"0"
            ]),
            b":42\r\n"
        );
        assert_eq!(
            req(&[
                b"EVAL",
                b"local f,e=load('return 1','guest','b');return {type(f),type(e)}",
                b"0"
            ]),
            b"*2\r\n$3\r\nnil\r\n$6\r\nstring\r\n"
        );
        let dump = b"local d=string.dump(function() return 33 end);local f,e=load(d);return {type(d),type(f),type(e)}";
        assert_eq!(
            req(&[b"EVAL", dump, b"0"]),
            b"*3\r\n$6\r\nstring\r\n$3\r\nnil\r\n$6\r\nstring\r\n"
        );
        let dump_reader = b"local d=string.dump(function() return 34 end);local i=0;local f,e=load(function() i=i+1; if i==1 then return string.sub(d,1,3) elseif i==2 then return string.sub(d,4) end end);return {type(f),type(e)}";
        assert_eq!(
            req(&[b"EVAL", dump_reader, b"0"]),
            b"*2\r\n$3\r\nnil\r\n$6\r\nstring\r\n"
        );
        let foreign_reader = b"local f,e=load(function() return string.char(27)..'foreign' end);return f==nil and 1 or 0";
        assert_eq!(req(&[b"EVAL", foreign_reader, b"0"]), b":1\r\n");
        assert_eq!(
            req(&[
                b"EVAL",
                b"local f,e=load(string.char(27)..'bad');return {f==nil and 1 or 0,type(e)}",
                b"0"
            ]),
            b"*2\r\n:1\r\n$6\r\nstring\r\n"
        );
        assert_eq!(
            req(&[
                b"EVAL",
                b"local f,e=load(string.rep(' ',32769));return f==nil and 1 or 0",
                b"0"
            ]),
            b":1\r\n"
        );
        let bad = req(&[
            b"EVAL_RO",
            b"local f=assert(load([[return redis.call('SET',KEYS[1],'bad')]]));return f()",
            b"1",
            b"load:key",
        ]);
        assert_eq!(bad.first(), Some(&b'-'));
        assert_eq!(req(&[b"GET", b"load:key"]), b"$2\r\nok\r\n");
        let no_host = b"return {type(rawget(_G,'dofile')),type(rawget(_G,'loadfile')),type(rawget(_G,'require')),type(rawget(_G,'io')),type(rawget(_G,'getfenv')),type(rawget(_G,'setfenv')),type(rawget(_G,'newproxy')),type(rawget(_G,'print'))}";
        assert_eq!(
            req(&[b"EVAL", no_host, b"0"]),
            b"*8\r\n$3\r\nnil\r\n$3\r\nnil\r\n$3\r\nnil\r\n$3\r\nnil\r\n$3\r\nnil\r\n$3\r\nnil\r\n$3\r\nnil\r\n$3\r\nnil\r\n"
        );
    }
}

#[test]
fn scripting_direct_call_does_not_change_general_library_environment() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        assert_eq!(req(&[b"SET", b"lazy:hit", b"hello"]), b"+OK\r\n");
        let direct = b"return redis.call('GET',KEYS[1])";
        let loaded = req(&[b"SCRIPT", b"LOAD", direct]);
        assert_eq!(&loaded[..5], b"$40\r\n");
        assert_eq!(
            req(&[b"EVALSHA", &loaded[5..45], b"1", b"lazy:hit"]),
            b"$5\r\nhello\r\n"
        );
        assert_eq!(
            req(&[b"EVAL", direct, b"1", b"lazy:hit"]),
            b"$5\r\nhello\r\n"
        );
        assert_eq!(
            req(&[
                b"EVAL",
                b"return redis.call('GET',KEYS[1]) or bit.band(7,3)",
                b"1",
                b"lazy:miss"
            ]),
            b":3\r\n"
        );
        let libraries =
            b"return {table.concat({'a','b'},'-'), string.match('abc123','%d+'), bit.band(7,3)}";
        assert_eq!(
            req(&[b"EVAL", libraries, b"0"]),
            b"*3\r\n$3\r\na-b\r\n$3\r\n123\r\n:3\r\n"
        );
        let error = req(&[
            b"EVAL",
            b"returnredis.call('GET',KEYS[1])",
            b"1",
            b"lazy:hit",
        ]);
        assert_eq!(error.first(), Some(&b'-'));
        let wrong_arity = req(&[b"EVAL", b"return redis.call('GET')", b"0"]);
        let reference = b"ERR Wrong number of args calling Redis command from script";
        assert!(
            wrong_arity
                .windows(reference.len())
                .any(|window| window == reference),
            "{wrong_arity:?}"
        );
        let protected = req(&[b"EVAL", b"return redis.pcall('GET').err", b"0"]);
        assert!(
            protected
                .windows(reference.len())
                .any(|window| window == reference),
            "{protected:?}"
        );
        assert_eq!(req(&[b"GET", b"lazy:hit"]), b"$5\r\nhello\r\n");
    }
}

#[test]
fn scripting_native_read_replies_preserve_binary_values_and_nulls() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let value = b"a\0\xff";
        assert_eq!(req(&[b"SET", b"lua:hit", value]), b"+OK\r\n");
        let src = br"
            local hit = redis.call('GET', KEYS[1])
            local r2 = redis.call('MGET', KEYS[1], KEYS[2], KEYS[1])
            redis.setresp(3)
            local r3 = redis.call('MGET', KEYS[1], KEYS[2], KEYS[1])
            return {hit, r2[1] == hit and r2[2] == false and r2[3] == hit and 1 or 0,
                         r3[1] == hit and r3[2] == nil and r3[3] == hit and 1 or 0}
        ";
        let expected = b"*3\r\n$3\r\na\0\xff\r\n:1\r\n:1\r\n";
        assert_eq!(
            req(&[b"EVAL_RO", src, b"2", b"lua:hit", b"lua:miss"]),
            expected
        );
        let library = [
            b"#!lua name=native_reads\nredis.register_function{function_name='native_reads',flags={'no-writes'},callback=function(KEYS)".as_slice(),
            src,
            b"end}",
        ].concat();
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", &library]),
            b"$12\r\nnative_reads\r\n"
        );
        assert_eq!(
            req(&[b"FCALL_RO", b"native_reads", b"2", b"lua:hit", b"lua:miss"]),
            expected
        );
    }
}

#[test]
fn scripting_core_scalars_preserve_status_null_and_integer_types() {
    let server = Server::start(None);
    let source = br"
        local k=KEYS[1]
        local pong=redis.call('PING').ok
        local ok=redis.call('sEt',k,ARGV[1]).ok
        local exists=redis.call('eXiStS',k,k,k,k,k,k,k,k,k,k)
        local deleted=redis.call('dEl',k)
        local missing2=redis.call('gEt',k)==false
        redis.setresp(3)
        local missing3=redis.call('gEt',k)==nil
        return {pong,ok,exists,deleted,missing2 and missing3 and 1 or 0}
    ";
    let library = [
        b"#!lua name=core_scalars\nredis.register_function('core_scalars',function(KEYS,ARGV)"
            .as_slice(),
        source,
        b"end)",
    ]
    .concat();
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let expected = b"*5\r\n$4\r\nPONG\r\n$2\r\nOK\r\n:10\r\n:1\r\n:1\r\n";
        assert_eq!(req(&[b"EVAL", source, b"1", b"scala", b"v"]), expected);
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", &library]),
            b"$12\r\ncore_scalars\r\n"
        );
        assert_eq!(
            req(&[b"FCALL", b"core_scalars", b"1", b"scala", b"v"]),
            expected
        );
        assert_eq!(req(&[b"EXISTS", b"scala"]), b":0\r\n");
    }
}

#[test]
fn scripting_stream_append_publishes_only_the_successful_prefix() {
    let server = Server::start(None);
    let mut writer = server.connect();
    let mut observer = server.connect();
    let ver = RespVersion::Resp2;
    let key = b"s:{script}";
    let marker = b"m:{script}";
    let source = br"
        local id=redis.call('XADD',KEYS[1],'1-0','field',ARGV[1])
        redis.call('SET',KEYS[2],id)
        error('after append')
    ";
    let reply = request(
        &mut writer,
        ver,
        &[b"EVAL", source, b"2", key, marker, b"a\0\xff"],
    );
    assert!(reply.starts_with(b"-"), "{reply:?}");
    assert_eq!(
        request(&mut observer, ver, &[b"GET", marker]),
        b"$3\r\n1-0\r\n"
    );
    let expected = b"*1\r\n*2\r\n$3\r\n1-0\r\n*2\r\n$5\r\nfield\r\n$3\r\na\0\xff\r\n";
    assert_eq!(
        request(&mut observer, ver, &[b"XRANGE", key, b"-", b"+"]),
        expected
    );
    for (verb, script, count, arg, error) in [
        (
            b"EVAL".as_slice(),
            b"return redis.call('XADD',ARGV[1],'2-0','field','bad')".as_slice(),
            b"0".as_slice(),
            key.as_slice(),
            b"undeclared".as_slice(),
        ),
        (
            b"EVAL_RO".as_slice(),
            b"return redis.call('XADD',KEYS[1],'2-0','field','bad')".as_slice(),
            b"1".as_slice(),
            key.as_slice(),
            b"not allowed".as_slice(),
        ),
    ] {
        let reply = request(&mut writer, ver, &[verb, script, count, arg]);
        assert!(
            reply.starts_with(b"-") && reply.windows(error.len()).any(|v| v == error),
            "{reply:?}"
        );
    }
    assert_eq!(
        request(&mut observer, ver, &[b"XRANGE", key, b"-", b"+"]),
        expected
    );
}

#[cfg(feature = "vector")]
#[test]
fn scripting_vector_metadata_reuses_declared_row_reads() {
    let server = Server::start(None);
    let source = br"
        local card=redis.call('VCARD',KEYS[1])
        local dim=redis.call('VDIM',KEYS[1])
        return {card,dim,redis.call('VCARD',KEYS[2])}
    ";
    let library = [
        b"#!lua name=vector_meta
redis.register_function{function_name='vector_meta',flags={'no-writes'},callback=function(KEYS)"
            .as_slice(),
        source,
        b"end}",
    ]
    .concat();
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let added = req(&[b"VADD", b"vectors", b"VALUES", b"2", b"1", b"0", b"member"]);
        assert!(
            matches!(
                added.as_slice(),
                b":1\r\n" | b":0\r\n" | b"#t\r\n" | b"#f\r\n"
            ),
            "{added:?}"
        );
        let expected = b"*3\r\n:1\r\n:2\r\n:0\r\n";
        assert_eq!(
            req(&[b"EVAL_RO", source, b"2", b"vectors", b"missing"]),
            expected
        );
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", &library]),
            b"$11\r\nvector_meta\r\n"
        );
        assert_eq!(
            req(&[b"FCALL_RO", b"vector_meta", b"2", b"vectors", b"missing"]),
            expected
        );
        let denied = req(&[
            b"EVAL_RO",
            b"return redis.call('VCARD',ARGV[1])",
            b"0",
            b"vectors",
        ]);
        assert!(
            denied.starts_with(b"-") && denied.windows(10).any(|word| word == b"undeclared"),
            "{denied:?}"
        );
    }
}

#[test]
fn scripting_hash_borrowed_reply_rejects_oversized_aggregate_without_affecting_tcp() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let big = vec![b'v'; 270_000];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let _ = req(&[b"HSET", b"hash", b"present", &big]);
        let script = br"
            local v=redis.pcall('HMGET',KEYS[1],'present','present','present','present')
            return {type(v.err),redis.call('HSTRLEN',KEYS[1],'present'),redis.call('HEXISTS',KEYS[1],'absent'),redis.call('HLEN',KEYS[1])}
        ";
        assert_eq!(
            req(&[b"EVAL_RO", script, b"1", b"hash"]),
            b"*4\r\n$6\r\nstring\r\n:270000\r\n:0\r\n:1\r\n"
        );
        let wire = req(&[
            b"HMGET", b"hash", b"present", b"present", b"present", b"present",
        ]);
        assert!(wire.starts_with(b"*4\r\n$270000\r\n"));
        assert_eq!(wire.len(), 4 + 4 * (9 + 270_000 + 2));
    }
}

#[cfg(feature = "probabilistic")]
#[test]
fn scripting_sketch_work_budget_does_not_limit_tcp() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let v = RespVersion::Resp2;
    let key = b"cms:deep";
    assert_eq!(
        request(&mut peer, v, &[b"CMS.INITBYDIM", key, b"3", b"500"]),
        b"+OK\r\n"
    );
    let mut args: Vec<&[u8]> = vec![b"CMS.QUERY", key];
    args.extend(std::iter::repeat_n(b"example".as_slice(), 40));
    let reply = request(&mut peer, v, &args);
    assert!(reply.starts_with(b"*40\r\n"), "{reply:?}");
    let script = br"
        local a={}
        for i=1,40 do a[i]='example' end
        local blocked=redis.pcall('CMS.QUERY',KEYS[1],table.unpack(a))
        local ok=redis.call('CMS.QUERY',KEYS[1],'example')
        return {type(blocked.err),ok[1]}
    ";
    let library = [
        b"#!lua name=sketch_budget\nredis.register_function{function_name='sketch_budget',flags={'no-writes'},callback=function(KEYS)".as_slice(),
        script, b"end}",
    ].concat();
    assert_eq!(
        request(&mut peer, v, &[b"FUNCTION", b"LOAD", &library]),
        b"$13\r\nsketch_budget\r\n"
    );
    for invocation in [
        [b"EVAL_RO".as_slice(), script, b"1", key],
        [b"FCALL_RO", b"sketch_budget", b"1", key],
    ] {
        assert_eq!(
            request(&mut peer, v, &invocation),
            b"*2\r\n$6\r\nstring\r\n:0\r\n"
        );
    }
    let large = vec![b'x'; 32 * 1024];
    let repeated_hash = br"
        local r=redis.pcall('CMS.QUERY',KEYS[1],ARGV[1])
        return type(r.err)
    ";
    assert_eq!(
        request(
            &mut peer,
            v,
            &[b"EVAL_RO", repeated_hash, b"1", key, &large]
        ),
        b"$6\r\nstring\r\n"
    );
}

#[cfg(feature = "json")]
#[test]
fn scripting_json_borrows_root_and_bounds_path_work_without_changing_tcp() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let key = b"plain-json";
    let doc = br#"{"x":3,"nested":{"x":4}}"#;
    let script = br"
        local root=redis.call('JSON.GET',KEYS[1])
        local path=redis.call('JSON.GET',KEYS[1],'$.x')
        local recursive=redis.call('JSON.GET',KEYS[1],'$..x')
        return {root,path,recursive}
    ";
    let library = [
        b"#!lua name=path_budget\nredis.register_function{function_name='path_budget',flags={'no-writes'},callback=function(KEYS)".as_slice(),
        script, b"end}",
    ].concat();
    for v in [RespVersion::Resp2, RespVersion::Resp3] {
        hello(&mut peer, v);
        let mut req = |args: &[&[u8]]| request(&mut peer, v, args);
        assert_eq!(req(&[b"JSON.SET", key, b"$", doc]), b"+OK\r\n");
        let mut expected = format!("*3\r\n${}\r\n", doc.len()).into_bytes();
        expected.extend_from_slice(doc);
        expected.extend_from_slice(b"\r\n$3\r\n[3]\r\n$5\r\n[3,4]\r\n");
        assert_eq!(req(&[b"EVAL_RO", script, b"1", key]), expected);
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", &library]),
            b"$11\r\npath_budget\r\n"
        );
        assert_eq!(req(&[b"FCALL_RO", b"path_budget", b"1", key]), expected);
        assert_eq!(req(&[b"JSON.GET", key, b"$..x"]), b"$5\r\n[3,4]\r\n");
        let large = serde_json::json!({"a": vec![0; 20_000]}).to_string();
        assert_eq!(req(&[b"JSON.SET", key, b"$", large.as_bytes()]), b"+OK\r\n");
        let refused = b"return redis.pcall('JSON.GET',KEYS[1],'$..missing').err";
        let error = req(&[b"EVAL_RO", refused, b"1", key]);
        assert!(
            error
                .windows(b"work budget".len())
                .any(|w| w == b"work budget"),
            "{error:?}"
        );
        assert_eq!(req(&[b"JSON.GET", key, b"$..missing"]), b"$2\r\n[]\r\n");
        let repeated = serde_json::json!({"x": "a".repeat(300_000)}).to_string();
        assert_eq!(
            req(&[b"JSON.SET", key, b"$", repeated.as_bytes()]),
            b"+OK\r\n"
        );
        let refused = br#"return redis.pcall('JSON.GET',KEYS[1],"$['x','x','x','x']").err"#;
        let error = req(&[b"EVAL_RO", refused, b"1", key]);
        assert!(
            error
                .windows(b"JSON output exceeds limit".len())
                .any(|w| w == b"JSON output exceeds limit"),
            "{error:?}"
        );
        assert!(req(&[b"JSON.GET", key, b"$['x','x','x','x']"]).len() > 1_000_000);
    }
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_timeseries_get_preserves_native_sample_and_protocol_shape() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let body = br"
        redis.setresp(tonumber(ARGV[1]))
        local row=redis.call('TS.GET',KEYS[1])
        if #row==0 then return {0} end
        if row[2].ok then return {row[1],row[2].ok} end
        return {row[1],tostring(row[2].double)}
    ";
    let library = [
        b"#!lua name=ts_sample\nredis.register_function{function_name='ts_sample',flags={'no-writes'},callback=function(KEYS,ARGV)".as_slice(),
        body,
        b"end}",
    ]
    .concat();
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        assert_eq!(req(&[b"DEL", b"series"])[0], b':');
        assert_eq!(req(&[b"TS.CREATE", b"series"]), b"+OK\r\n");
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", &library]),
            b"$9\r\nts_sample\r\n"
        );
        for inner in [b"2", b"3"] {
            assert_eq!(
                req(&[b"EVAL_RO", body, b"1", b"series", inner]),
                b"*1\r\n:0\r\n"
            );
        }
        assert_eq!(req(&[b"TS.ADD", b"series", b"1030", b"3.25"]), b":1030\r\n");
        for inner in [b"2", b"3"] {
            assert_eq!(
                req(&[b"EVAL_RO", body, b"1", b"series", inner]),
                b"*2\r\n:1030\r\n$4\r\n3.25\r\n"
            );
            assert_eq!(
                req(&[b"FCALL_RO", b"ts_sample", b"1", b"series", inner]),
                b"*2\r\n:1030\r\n$4\r\n3.25\r\n"
            );
        }
        assert!(
            req(&[b"EVAL_RO", b"return redis.call('TS.GET','series')", b"0"])
                .windows(b"undeclared key".len())
                .any(|part| part == b"undeclared key")
        );
    }
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_timeseries_latest_obeys_staged_compaction_source() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let raw = b"{ts}:raw";
    let rollup = b"{ts}:rollup";
    let version = RespVersion::Resp2;
    let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
    for key in [raw.as_slice(), rollup.as_slice()] {
        assert_eq!(req(&[b"TS.CREATE", key]), b"+OK\r\n");
    }
    assert_eq!(
        req(&[b"TS.CREATERULE", raw, rollup, b"AGGREGATION", b"sum", b"10"]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"TS.ADD", raw, b"1", b"3"]), b":1\r\n");
    assert_eq!(req(&[b"TS.ADD", raw, b"11", b"5"]), b":11\r\n");
    let latest = b"return redis.call('TS.GET',KEYS[#KEYS],'LATEST')";
    assert_eq!(
        req(&[b"EVAL_RO", latest, b"1", raw]),
        b"*2\r\n:11\r\n+5\r\n"
    );
    assert_eq!(
        req(&[b"EVAL_RO", latest, b"2", raw, rollup]),
        b"*2\r\n:10\r\n+5\r\n"
    );
    let undeclared = b"local r=redis.pcall('TS.GET',KEYS[1],'LATEST'); return r.err";
    let error = req(&[b"EVAL_RO", undeclared, b"1", rollup]);
    assert!(
        error
            .windows(b"undeclared key".len())
            .any(|w| w == b"undeclared key")
    );
    let delete = b"redis.call('DEL',KEYS[1]); return redis.call('TS.GET',KEYS[2],'LATEST')";
    assert_eq!(
        req(&[b"EVAL", delete, b"2", raw, rollup]),
        b"*2\r\n:0\r\n+3\r\n"
    );
    assert_eq!(req(&[b"TS.GET", rollup, b"LATEST"]), b"*2\r\n:0\r\n+3\r\n");
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_fixed_exec_keeps_each_invocations_implicit_reads_declared() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let raw = b"{ts}:source";
    let rollup = b"{ts}:rollup";
    let code = b"return redis.call('TS.GET',KEYS[1],'LATEST')";
    let library = b"#!lua name=latest_test\nredis.register_function{function_name='read_latest',flags={'no-writes'},callback=function(KEYS) return redis.call('TS.GET',KEYS[1],'LATEST') end}";
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", library]),
        b"$11\r\nlatest_test\r\n"
    );
    for database in [b"0", b"2"] {
        assert_eq!(req(&[b"SELECT", database]), b"+OK\r\n");
        assert_eq!(req(&[b"TS.CREATE", raw]), b"+OK\r\n");
        assert_eq!(req(&[b"TS.CREATE", rollup]), b"+OK\r\n");
        assert_eq!(
            req(&[b"TS.CREATERULE", raw, rollup, b"AGGREGATION", b"sum", b"10"]),
            b"+OK\r\n"
        );
        assert_eq!(req(&[b"TS.ADD", raw, b"11", b"5"]), b":11\r\n");
        for (verb, script) in [
            (b"EVAL_RO".as_slice(), code.as_slice()),
            (b"FCALL_RO".as_slice(), b"read_latest".as_slice()),
        ] {
            assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
            assert_eq!(req(&[b"TS.GET", raw]), b"+QUEUED\r\n");
            assert_eq!(req(&[verb, script, b"1", rollup]), b"+QUEUED\r\n");
            assert_eq!(req(&[verb, script, b"2", rollup, raw]), b"+QUEUED\r\n");
            let result = req(&[b"EXEC"]);
            assert!(
                result.starts_with(b"*3\r\n*2\r\n:11\r\n+5\r\n-"),
                "{result:?}"
            );
            assert!(
                result.windows(14).any(|w| w == b"undeclared key"),
                "{result:?}"
            );
            assert!(result.ends_with(b"*2\r\n:10\r\n+5\r\n"), "{result:?}");
        }
    }
}

#[cfg(feature = "search")]
#[test]
fn scripting_indexed_documents_publish_successful_prefix_on_error() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let key = b"doc:script";
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"doc-index",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"status",
            b"TAG"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"HSET", key, b"status", b"initial"]), b":1\r\n");
    let snippet = b"return redis.call('HGET',KEYS[1],'status')";
    assert_eq!(req(&[b"EVAL_RO", snippet, b"1", key]), b"$7\r\ninitial\r\n");

    let prefix = b"redis.call('HSET',KEYS[1],'status','kept'); return redis.call('GET',KEYS[1])";
    let failure = req(&[b"EVAL", prefix, b"1", key]);
    assert_eq!(failure[0], b'-');
    assert!(failure.windows(9).any(|part| part == b"WRONGTYPE"));
    assert_eq!(req(&[b"HGET", key, b"status"]), b"$4\r\nkept\r\n");
    assert_eq!(
        req(&[b"FT.SEARCH", b"doc-index", b"@status:{kept}", b"NOCONTENT"]),
        b"*2\r\n:1\r\n$10\r\ndoc:script\r\n"
    );
    assert_eq!(
        req(&[
            b"FT.SEARCH",
            b"doc-index",
            b"@status:{initial}",
            b"NOCONTENT"
        ]),
        b"*1\r\n:0\r\n"
    );
    let library = b"#!lua name=doc_test\nredis.register_function{function_name='doc_read',flags={'no-writes'},callback=function(KEYS) return redis.call('HGET',KEYS[1],'status') end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", library]), b"$8\r\ndoc_test\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"doc_read", b"1", key]),
        b"$4\r\nkept\r\n"
    );
    let readonly = b"return redis.call('HSET',KEYS[1],'status','forbidden')";
    assert_eq!(req(&[b"EVAL_RO", readonly, b"1", key])[0], b'-');
    assert_eq!(req(&[b"HGET", key, b"status"]), b"$4\r\nkept\r\n");
    assert_eq!(req(&[b"HSET", key, b"status", b"initial"]), b":0\r\n");
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(req(&[b"EVAL", prefix, b"1", key]), b"+QUEUED\r\n");
    assert_eq!(req(&[b"FCALL_RO", b"doc_read", b"1", key]), b"+QUEUED\r\n");
    assert_eq!(
        req(&[b"FT.SEARCH", b"doc-index", b"@status:{kept}", b"NOCONTENT"]),
        b"+QUEUED\r\n"
    );
    let result = req(&[b"EXEC"]);
    assert!(result.starts_with(b"*3\r\n-"), "{result:?}");
    assert!(
        result.windows(9).any(|part| part == b"WRONGTYPE"),
        "{result:?}"
    );
    assert!(
        result.ends_with(b"$4\r\nkept\r\n*2\r\n:1\r\n$10\r\ndoc:script\r\n"),
        "{result:?}"
    );
}

#[cfg(feature = "search")]
#[test]
fn scripting_search_observes_indexed_writes_in_the_same_scope() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let key = b"doc:same";
    let missing = b"return redis.call('FT.SEARCH','missing','*','NOCONTENT')";
    let response = req(&[b"EVAL_RO", missing, b"0"]);
    assert!(response.starts_with(b"-"), "{response:?}");
    assert!(
        response.windows(9).any(|w| w == b"not found"),
        "{response:?}"
    );
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(req(&[b"EVAL_RO", missing, b"0"]), b"+QUEUED\r\n");
    let response = req(&[b"EXEC"]);
    assert!(response.starts_with(b"*1\r\n-"), "{response:?}");
    assert!(
        response.windows(9).any(|w| w == b"not found"),
        "{response:?}"
    );
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"state",
            b"TAG"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"HSET", key, b"state", b"initial"]), b":1\r\n");
    let script = b"redis.call('HSET',KEYS[1],'state','kept'); return redis.call(ARGV[1],'idx','@state:{kept}','NOCONTENT')";
    let expected = b"*2\r\n:1\r\n$8\r\ndoc:same\r\n";
    assert_eq!(req(&[b"EVAL", script, b"1", key, b"FT.SEARCH"]), expected);
    assert_eq!(
        req(&[b"FT.SEARCH", b"idx", b"@state:{initial}", b"NOCONTENT"]),
        b"*1\r\n:0\r\n"
    );
    let query = b"return redis.call(ARGV[1],'idx','@state:{kept}','NOCONTENT')";
    assert_eq!(req(&[b"EVAL_RO", query, b"0", b"FT.SEARCH"]), expected);
    let library = b"#!lua name=doc_search\nredis.register_function{function_name='lookup_doc',flags={'no-writes'},callback=function(KEYS,ARGV) return redis.call(ARGV[1],'idx','@state:{kept}','NOCONTENT') end}";
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", library]),
        b"$10\r\ndoc_search\r\n"
    );
    assert_eq!(
        req(&[b"FCALL_RO", b"lookup_doc", b"0", b"FT.SEARCH"]),
        expected
    );
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(
        req(&[b"EVAL", script, b"1", key, b"FT.SEARCH"]),
        b"+QUEUED\r\n"
    );
    assert_eq!(
        req(&[b"FCALL_RO", b"lookup_doc", b"0", b"FT.SEARCH"]),
        b"+QUEUED\r\n"
    );
    let mut expected_exec = b"*2\r\n".to_vec();
    expected_exec.extend_from_slice(expected);
    expected_exec.extend_from_slice(expected);
    assert_eq!(req(&[b"EXEC"]), expected_exec);
}

#[cfg(feature = "json")]
#[test]
fn scripting_json_writes_use_the_native_staged_value_budget() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let script = b"return redis.call('JSON.SET',KEYS[1],'$',ARGV[1])";
    assert_eq!(
        req(&[b"EVAL", script, b"1", b"doc:one", br#"{"state":"old"}"#]),
        b"+OK\r\n"
    );
    #[cfg(feature = "search")]
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"doc_idx",
            b"ON",
            b"JSON",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"$.state",
            b"AS",
            b"state",
            b"TAG"
        ]),
        b"+OK\r\n"
    );
    let old = format!("{{\"state\":\"old\",\"a\":\"{}\"}}", "a".repeat(600_000));
    assert_eq!(
        req(&[b"JSON.SET", b"doc:one", b"$", old.as_bytes()]),
        b"+OK\r\n"
    );
    let new = format!("\"{}\"", "b".repeat(600_000));
    let prefix = b"redis.call('JSON.SET',KEYS[1],'$.state','\"new\"'); return redis.pcall('JSON.SET',KEYS[1],'$.b',ARGV[1]).err";
    let response = req(&[b"EVAL", prefix, b"1", b"doc:one", new.as_bytes()]);
    assert!(
        response
            .windows(b"value exceeds budget".len())
            .any(|w| w == b"value exceeds budget"),
        "{response:?}"
    );
    assert_eq!(
        req(&[b"JSON.GET", b"doc:one", b"$.state"]),
        b"$7\r\n[\"new\"]\r\n"
    );
    assert_eq!(req(&[b"JSON.GET", b"doc:one", b"$.b"]), b"$2\r\n[]\r\n");
    #[cfg(feature = "search")]
    {
        assert_eq!(
            req(&[b"FT.SEARCH", b"doc_idx", b"@state:{new}", b"NOCONTENT"]),
            b"*2\r\n:1\r\n$7\r\ndoc:one\r\n"
        );
        assert_eq!(
            req(&[b"FT.SEARCH", b"doc_idx", b"@state:{old}", b"NOCONTENT"]),
            b"*1\r\n:0\r\n"
        );
    }
}

#[cfg(feature = "json")]
#[test]
fn scripting_json_batch_rejects_oversize_without_partial_writes() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let old = format!("{{\"a\":\"{}\"}}", "a".repeat(600_000));
    assert_eq!(
        req(&[b"JSON.SET", b"doc:a", b"$", br#"{"n":1}"#]),
        b"+OK\r\n"
    );
    assert_eq!(
        req(&[b"JSON.SET", b"doc:b", b"$", old.as_bytes()]),
        b"+OK\r\n"
    );
    let new = format!("\"{}\"", "b".repeat(600_000));
    let command = b"return redis.pcall('JSON.MSET',KEYS[1],'$.n','2',KEYS[2],'$.b',ARGV[1]).err";
    let error = req(&[b"EVAL", command, b"2", b"doc:a", b"doc:b", new.as_bytes()]);
    assert!(
        error
            .windows(b"value exceeds budget".len())
            .any(|w| w == b"value exceeds budget"),
        "{error:?}"
    );
    assert_eq!(req(&[b"JSON.GET", b"doc:a", b"$.n"]), b"$3\r\n[1]\r\n");
    assert_eq!(req(&[b"JSON.GET", b"doc:b", b"$.b"]), b"$2\r\n[]\r\n");
    let mget = b"return redis.call('JSON.MGET',KEYS[1],KEYS[2],'$.n')";
    assert_eq!(
        req(&[b"EVAL_RO", mget, b"2", b"doc:a", b"doc:b"]),
        b"*2\r\n$3\r\n[1]\r\n$2\r\n[]\r\n"
    );
}

#[cfg(all(feature = "search", feature = "timeseries"))]
#[test]
fn scripting_indexed_scope_keeps_implicit_data_reads_declared() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"docs",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"state",
            b"TAG"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"HSET", b"doc:one", b"state", b"live"]), b":1\r\n");
    assert_eq!(req(&[b"TS.CREATE", b"raw"]), b"+OK\r\n");
    assert_eq!(req(&[b"TS.CREATE", b"rollup"]), b"+OK\r\n");
    assert_eq!(
        req(&[
            b"TS.CREATERULE",
            b"raw",
            b"rollup",
            b"AGGREGATION",
            b"sum",
            b"10"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"TS.ADD", b"raw", b"11", b"5"]), b":11\r\n");
    let code = b"return redis.call('TS.GET',KEYS[2],'LATEST')";
    let denied = req(&[b"EVAL_RO", code, b"2", b"doc:one", b"rollup"]);
    assert_eq!(denied[0], b'-');
    assert!(
        denied
            .windows(b"undeclared key".len())
            .any(|w| w == b"undeclared key")
    );
    assert_eq!(
        req(&[b"EVAL_RO", code, b"3", b"doc:one", b"rollup", b"raw"]),
        b"*2\r\n:10\r\n+5\r\n"
    );
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(req(&[b"TS.GET", b"raw"]), b"+QUEUED\r\n");
    assert_eq!(
        req(&[b"EVAL_RO", code, b"2", b"doc:one", b"rollup"]),
        b"+QUEUED\r\n"
    );
    assert_eq!(
        req(&[b"EVAL_RO", code, b"3", b"doc:one", b"rollup", b"raw"]),
        b"+QUEUED\r\n"
    );
    let result = req(&[b"EXEC"]);
    assert!(
        result.starts_with(b"*3\r\n*2\r\n:11\r\n+5\r\n-"),
        "{result:?}"
    );
    assert!(
        result.windows(14).any(|w| w == b"undeclared key"),
        "{result:?}"
    );
    assert!(result.ends_with(b"*2\r\n:10\r\n+5\r\n"), "{result:?}");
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
fn scripting_lua_55_version_and_numbers() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"EVAL", b"return _VERSION", b"0"]),
        b"$7\r\nLua 5.5\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", b"return table.unpack({17})", b"0"]),
        b":17\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return {2.9,-2.9,9007199254740992==9007199254740993 and 1 or 0}",
            b"0"
        ]),
        b"*3\r\n:2\r\n:-2\r\n:0\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return {5 // 2, 5 & 3, 1 << 4, type(loadstring), type(unpack)}",
            b"0"
        ]),
        b"*5\r\n:2\r\n:1\r\n:16\r\n$3\r\nnil\r\n$3\r\nnil\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", b"return math.type(9007199254740993)", b"0"]),
        b"$7\r\ninteger\r\n"
    );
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
fn scripting_lua_55_utf8_standard_library_is_bounded() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        assert_eq!(
            req(&[
                b"EVAL",
                b"return {utf8.offset(utf8.char(97,20320,98),2)}",
                b"0"
            ]),
            b"*2\r\n:2\r\n:4\r\n"
        );
        assert_eq!(req(&[b"EVAL", b"local t={} for p,c in utf8.codes(utf8.char(97,20320,98)) do t[#t+1]=p;t[#t+1]=c end return t", b"0"]), b"*6\r\n:1\r\n:97\r\n:2\r\n:20320\r\n:5\r\n:98\r\n");
        assert_eq!(
            req(&[
                b"EVAL",
                b"local ok=pcall(utf8.codepoint,string.rep('a',4097),1,4097);return ok and 1 or 0",
                b"0"
            ]),
            b":0\r\n"
        );
        assert_eq!(
            req(&[
                b"EVAL",
                b"return {utf8.len(utf8.char(97,20320,98)),type(utf8.charpattern)}",
                b"0"
            ]),
            b"*2\r\n:3\r\n$6\r\nstring\r\n"
        );
    }
}

#[test]
fn scripting_lua_55_binary_string_primitives_are_bounded() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let roundtrip = b"local data=string.pack('>I2s1',258,'a'..string.char(0)..'b');return {string.unpack('>I2s1',data)}";
    assert_eq!(
        req(&[b"EVAL", roundtrip, b"0"]),
        b"*3\r\n:258\r\n$3\r\na\0b\r\n:7\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", b"return string.packsize('c1000000')", b"0"]),
        b":1000000\r\n"
    );
    assert_eq!(req(&[b"EVAL", b"local a=pcall(string.pack,'c1000000','x');local b=pcall(string.unpack,'c1000000','x');return {a and 1 or 0,b and 1 or 0}", b"0"]), b"*2\r\n:0\r\n:0\r\n");
}

#[test]
fn scripting_lua_55_random_has_native_integer_range_and_isolated_seed() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let seeded = b"local a,b=math.randomseed(1,2);return {a,b,math.random(0),math.random(1,10),math.random(-10,10),math.random()==0.23904414453772493 and 1 or 0}";
    let expected = b"*6\r\n:1\r\n:2\r\n:8291693048688576641\r\n:9\r\n:5\r\n:1\r\n";
    assert_eq!(req(&[b"EVAL", seeded, b"0"]), expected);
    assert_eq!(
        req(&[b"EVAL", b"return {math.randomseed(77,88)}", b"0"]),
        b"*2\r\n:77\r\n:88\r\n"
    );
    assert_eq!(req(&[b"EVAL", seeded, b"0"]), expected);
    assert_eq!(req(&[b"EVAL", b"return {math.type(math.random(math.mininteger,math.maxinteger)),pcall(math.random,1.5) and 1 or 0,select('#',math.randomseed())}", b"0"]), b"*3\r\n$7\r\ninteger\r\n:0\r\n:2\r\n");
}

#[test]
fn scripting_lua_55_host_extensions_preserve_exact_integer_values() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let body=b"local n=9223372036854775807;return {cjson.encode(n),cjson.decode('9223372036854775807'),cmsgpack.unpack(cmsgpack.pack(n)),struct.unpack('>i8',struct.pack('>i8',n)),bit.tobit(n)}";
    assert_eq!(req(&[b"EVAL", body, b"0"]), b"*5\r\n$19\r\n9223372036854775807\r\n:9223372036854775807\r\n:9223372036854775807\r\n:9223372036854775807\r\n:-1\r\n");
    assert_eq!(req(&[b"EVAL", b"local ok=pcall(cmsgpack.unpack,string.char(207)..string.rep(string.char(255),8));return ok and 1 or 0", b"0"]), b":0\r\n");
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
fn scripting_declared_keys_are_lazy_and_actual_oversized_edits_are_bounded() {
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
            for args in [
                [b"EVAL".as_slice(), script, b"2", marker, key].as_slice(),
                [b"EVAL_RO".as_slice(), read, b"2", marker, key].as_slice(),
                [b"FCALL".as_slice(), b"write", b"2", marker, key].as_slice(),
                [b"FCALL_RO".as_slice(), b"read", b"2", marker, key].as_slice(),
            ] {
                assert_eq!(req(args), b":9\r\n", "{mode:?}/{version:?}");
                assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
                assert_eq!(req(&[b"ZCARD", key]), b":2\r\n");
            }
            assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
            assert_eq!(req(&[b"EVAL_RO", read, b"2", marker, key]), b"+QUEUED\r\n");
            assert_eq!(req(&[b"EXEC"]), b"*1\r\n:9\r\n");
            let attempt = b"redis.call('SET',KEYS[1],'prefix'); return redis.pcall('ZADD',KEYS[2],2,'never').err";
            let error = req(&[b"EVAL", attempt, b"2", marker, key]);
            assert!(
                error
                    .windows(b"script key exceeds the configured value limit".len())
                    .any(|w| w == b"script key exceeds the configured value limit"),
                "{error:?}"
            );
            assert_eq!(req(&[b"GET", marker]), b"$6\r\nprefix\r\n");
            assert_eq!(req(&[b"ZCARD", key]), b":2\r\n");
            assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
        }
    }
}

#[test]
fn scripting_large_raw_values_support_bounded_projections_without_full_value_copy() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let large = vec![0xff; 1_048_577];
        assert_eq!(req(&[b"SET", b"large", &large]), b"+OK\r\n");
        for (body, expected) in [
            (
                b"return redis.call('GETRANGE',KEYS[1],'0','0')".as_slice(),
                b"$1\r\n\xff\r\n".as_slice(),
            ),
            (
                b"return redis.call('SUBSTR',KEYS[1],'-2','-1')",
                b"$2\r\n\xff\xff\r\n",
            ),
            (b"return redis.call('STRLEN',KEYS[1])", b":1048577\r\n"),
            (b"return redis.call('EXISTS',KEYS[1])", b":1\r\n"),
            (b"return redis.call('GETBIT',KEYS[1],'8388608')", b":1\r\n"),
            (
                b"return redis.call('BITFIELD_RO',KEYS[1],'GET','u8','8388608')",
                b"*1\r\n:255\r\n",
            ),
            (b"return redis.call('BITCOUNT',KEYS[1],'0','0')", b":8\r\n"),
            (
                b"return redis.call('BITPOS',KEYS[1],'1','0','0')",
                b":0\r\n",
            ),
        ] {
            assert_eq!(
                req(&[b"EVAL_RO", body, b"1", b"large"]),
                expected,
                "{body:?}/{version:?}"
            );
        }
        for (body, expected) in [
            (
                b"return redis.pcall('GET',KEYS[1]).err".as_slice(),
                b"script key exceeds the configured value limit".as_slice(),
            ),
            (
                b"return redis.pcall('GETRANGE',KEYS[1],'0','-1').err",
                b"command reply exceeds budget",
            ),
            (
                b"return redis.pcall('SUBSTR',KEYS[1],'0','-1').err",
                b"command reply exceeds budget",
            ),
            (
                b"return redis.pcall('GETRANGE','outside',0,0).err",
                b"undeclared key",
            ),
            (
                b"return redis.pcall('BITCOUNT',KEYS[1]).err",
                b"bitmap scan exceeds work budget",
            ),
            (
                b"return redis.pcall('BITFIELD',KEYS[1],'SET','u8','0','1').err",
                b"script key exceeds the configured value limit",
            ),
        ] {
            let error = req(&[b"EVAL", body, b"1", b"large"]);
            assert!(
                error.windows(expected.len()).any(|w| w == expected),
                "{error:?}"
            );
        }
        assert_eq!(req(&[b"GETRANGE", b"large", b"0", b"0"]), b"$1\r\n\xff\r\n");
        assert_eq!(req(&[b"STRLEN", b"large"]), b":1048577\r\n");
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
        let two=b"local r=redis.pcall('HMGET',KEYS[1],'wide','wide'); return (r.err=='ERR command reply exceeds budget' and redis.call('HLEN',KEYS[1])) or 0";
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
    let library = b"#!lua name=aggregates\nredis.register_function{function_name='size_report',flags={'no-writes'},callback=function(keys) redis.setresp(3); local r=redis.pcall('HGETALL',keys[1]); if r.err then return r.err=='ERR command reply exceeds budget' and -1 or -2 end; return r.map['field:0'] end}";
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
fn scripting_table_functions_match_lua_55() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        for (script, expected) in [
            (b"local t={1,2}; return {pcall(table.insert,t,5,9) and 1 or 0,t[1],t[2]}".as_slice(), b"*3\r\n:0\r\n:1\r\n:2\r\n".as_slice()),
            (b"local t={1,2}; return {pcall(table.insert,t,0,9) and 1 or 0,t[1],t[2]}", b"*3\r\n:0\r\n:1\r\n:2\r\n"),
            (b"local t={1,2}; return {pcall(table.insert,t,1.9,9) and 1 or 0,t[1],t[2]}", b"*3\r\n:0\r\n:1\r\n:2\r\n"),
            (b"local t={1,2}; table.insert(t,'3',9); return {#t,table.remove(t),pcall(table.remove,t,17) and 1 or 0}", b"*3\r\n:3\r\n:9\r\n:0\r\n"),
            (b"local t=table.pack(1,nil,3,nil); return {t.n,select('#',table.unpack(t,1,t.n)),type(t[2]),t[3]}", b"*4\r\n:4\r\n:4\r\n$3\r\nnil\r\n:3\r\n"),
            (b"local t=table.create(8,2); table.move({4,5,6},1,3,1,t); table.move(t,1,2,2); return t", b"*3\r\n:4\r\n:4\r\n:5\r\n"),
            (b"local s=table.concat({'a'..string.char(0),12},'|'); return {#s,s}", b"*2\r\n:5\r\n$5\r\na\0|12\r\n"),
            (b"return table.concat({'a','b'},',',3,2)", b"$0\r\n\r\n"),
            (b"return table.concat({[0]='a',[1]='b',[2]='c'},'-',0,2)", b"$5\r\na-b-c\r\n"),
            (b"return {type(table.setn),type(table.getn),type(table.maxn),type(table.foreach),type(table.foreachi)}", b"*5\r\n$3\r\nnil\r\n$3\r\nnil\r\n$3\r\nnil\r\n$3\r\nnil\r\n$3\r\nnil\r\n"),
        ] {
            assert_eq!(req(&[b"EVAL_RO",script,b"0"]),expected,"{script:?}");
        }
        let bounded = b"local a=pcall(table.create,1000000000); local b=pcall(table.move,{},math.mininteger,math.maxinteger,1); local c=pcall(table.unpack,{},math.mininteger,math.maxinteger); return {a and 1 or 0,b and 1 or 0,c and 1 or 0}";
        assert_eq!(
            req(&[b"EVAL_RO", bounded, b"0"]),
            b"*3\r\n:0\r\n:0\r\n:0\r\n"
        );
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
fn scripting_table_sort_and_traversal_match_lua_55() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        for (script, expected) in [
            (b"local t={6,3,3,1,8,-1,2,9,7}; table.sort(t); return t".as_slice(), b"*9\r\n:-1\r\n:1\r\n:2\r\n:3\r\n:3\r\n:6\r\n:7\r\n:8\r\n:9\r\n".as_slice()),
            (b"local t={'bb','a','cc','aa','b'}; table.sort(t,function(a,b) return a>b end); return t", b"*5\r\n$2\r\ncc\r\n$2\r\nbb\r\n$1\r\nb\r\n$2\r\naa\r\n$1\r\na\r\n"),
            (b"local t={string.char(65,0,66),string.char(65,0,65),'A'}; table.sort(t); return t", b"*3\r\n$1\r\nA\r\n$3\r\nA\0A\r\n$3\r\nA\0B\r\n"),
            (b"return {select('#',table.sort({})),select('#',table.sort({7})),pcall(table.sort,{},'bad') and 1 or 0}", b"*3\r\n:0\r\n:0\r\n:1\r\n"),
            (b"local ok=pcall(table.sort,{1,2,3,4,5,6,7},function()return true end); return ok and 1 or 0", b":0\r\n"),
            (b"local hits,r=0,nil; for i,v in ipairs({4,5,6}) do hits=hits+v; if i==2 then r=false;break end end; return {hits,r==false and 1 or 0}", b"*2\r\n:9\r\n:1\r\n"),
            (b"local r; for k,v in pairs({chosen=7}) do r=k..v;break end; local n=0; for k,v in pairs({}) do n=n+1 end; return {r,n}", b"*2\r\n$7\r\nchosen7\r\n:0\r\n"),
            (b"local t={30,20,10}; for i,v in ipairs(t) do if i==1 then t[2]=90 elseif i==2 then return v end end", b":90\r\n"),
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
        let library=b"#!lua name=sorting\nredis.register_function{function_name='sorting',flags={'no-writes'},callback=function(keys,args) table.sort(args); local r={}; for i,v in ipairs(args) do r[i]=v end; return r end}";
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
fn scripting_string_patterns_match_lua_55() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        for (script, expected) in [
            (b"return {string.find('a12z','(%d+)')}".as_slice(), b"*3\r\n:2\r\n:3\r\n$2\r\n12\r\n".as_slice()),
            (b"return {('a.b.c'):find('.',1,true)}", b"*2\r\n:2\r\n:2\r\n"),
            (b"return {string.find('abc','',99)}", b"*0\r\n"),
            (b"return {string.find('abc','^b',2)}", b"*2\r\n:2\r\n:2\r\n"),
            (b"return {('x(a(b)c)y'):match('%b()')}", b"*1\r\n$7\r\n(a(b)c)\r\n"),
            (b"return {string.find('xx abc','%f[%a]()(abc)')}", b"*4\r\n:4\r\n:6\r\n:4\r\n$3\r\nabc\r\n"),
            (b"return {string.find('a2a3','%d',-2)}", b"*2\r\n:4\r\n:4\r\n"),
            (b"local z=string.char(0); return {('a'..z..'.'):find(z..'.')}", b"*2\r\n:2\r\n:3\r\n"),
            (b"local z=string.char(0); return ('9'..z..'x'):match('%d'..z..'x')", b"$3\r\n9\0x\r\n"),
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
fn scripting_string_gmatch_preserves_lua_55_iteration() {
    let server = Server::start(None);
    let cases: &[(&[u8], &[u8])] = &[
        (b"local r={} for a,b in string.gmatch('a12b3','()(%d+)') do r[#r+1]=a; r[#r+1]=b end return r", b"*4\r\n:2\r\n$2\r\n12\r\n:5\r\n$1\r\n3\r\n"),
        (b"local r={} for p in string.gmatch('ab','()') do r[#r+1]=p end return r", b"*3\r\n:1\r\n:2\r\n:3\r\n"),
        (b"local r={} for v in string.gmatch('ab','a*') do r[#r+1]=v end return r", b"*2\r\n$1\r\na\r\n$0\r\n\r\n"),
        (b"local it=string.gmatch('a^b','^.'); return it()", b"$2\r\n^b\r\n"),
        (b"local r={} for v in string.gmatch('a\\000b','.') do r[#r+1]=v end return r", b"*3\r\n$1\r\na\r\n$1\r\n\x00\r\n$1\r\nb\r\n"),
        (b"local it=string.gmatch('abac','a\\000b'); return {it(),it()}", b"*0\r\n"),
        (b"local it=string.gmatch('12','%d',2); return it()", b"$1\r\n2\r\n"),
        (b"return pcall(function() local it=string.gmatch('12','%d',false); return it() end) and 1 or 0", b":0\r\n"),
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
fn scripting_string_gsub_preserves_lua_55_replacements() {
    let server = Server::start(None);
    let cases: &[(&[u8], &[u8])] = &[
        (b"return pcall(function() return {string.gsub('ab','.', '%q')} end) and 1 or 0", b":0\r\n"),
        (b"return pcall(function() return {string.gsub('ab','.', '%')} end) and 1 or 0", b":0\r\n"),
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
        (b"return pcall(function() return {string.gsub('ab','.', '?',1.8)} end) and 1 or 0", b":0\r\n"),
        (b"return {string.gsub('ab','.', '?','1')}", b"*2\r\n$2\r\n?b\r\n:1\r\n"),
        (b"return {string.gsub('ab','.', '?',-1)}", b"*2\r\n$2\r\nab\r\n:0\r\n"),
        (b"return {string.gsub('ab','^', '?')}", b"*2\r\n$3\r\n?ab\r\n:1\r\n"),
        (b"return {string.gsub('ab','a*', '?')}", b"*2\r\n$3\r\n?b?\r\n:2\r\n"),
        (b"return {string.gsub('a\\000b','.', '[%0]\\000')}", b"*2\r\n$12\r\n[a]\x00[\x00]\x00[b]\x00\r\n:3\r\n"),
        (b"return {string.gsub('aabc','a\\000b','?')}", b"*2\r\n$4\r\naabc\r\n:0\r\n"),
        (b"return {string.gsub(123,2,45)}", b"*2\r\n$4\r\n1453\r\n:1\r\n"),
        (b"return {('fish 42'):gsub('%d+', '[%0]')}", b"*2\r\n$9\r\nfish [42]\r\n:1\r\n"),
        (b"return {string.gsub('abc','z','?')}", b"*2\r\n$3\r\nabc\r\n:0\r\n"),
        (b"return {string.gsub('abc','z','%')}", b"*2\r\n$3\r\nabc\r\n:0\r\n"),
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
            b"*3\r\n$32\r\nERR command reply exceeds budget\r\n:130\r\n$4\r\nleft\r\n"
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
            b"*6\r\n$5\r\ntable\r\n$6\r\nstring\r\n$6\r\nstring\r\n$3\r\n2.0\r\n$1\r\n2\r\n$1\r\n2\r\n"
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
    assert_eq!(dst(&[b"EVAL", b"return 1", b"0"]), b":1\r\n");
    assert!(
        dst(&[
            b"EVAL",
            b"return redis.call('SET',KEYS[1],'bad')",
            b"1",
            b"a"
        ])
        .starts_with(b"-READONLY ")
    );
    assert_eq!(dst(&[b"GET", b"a"]), b"$-1\r\n");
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

#[cfg(feature = "json")]
#[test]
fn scripting_json_pop_rejects_oversize_projection_before_commit() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let doc = serde_json::json!({"a": [vec![1; 129]]}).to_string();
    assert_eq!(
        req(&[b"JSON.SET", b"doc", b"$", doc.as_bytes()]),
        b"+OK\r\n"
    );
    let before = req(&[b"JSON.GET", b"doc"]);
    let script =
        b"redis.setresp(3); return redis.pcall('JSON.ARRPOP',KEYS[1],'FORMAT','EXPAND','$.a').err";
    let error = req(&[b"EVAL", script, b"1", b"doc"]);
    assert!(
        error
            .windows(b"command reply exceeds budget".len())
            .any(|w| w == b"command reply exceeds budget"),
        "{error:?}"
    );
    assert_eq!(req(&[b"JSON.GET", b"doc"]), before);
    // Ordinary service access keeps its existing projection policy.
    assert_eq!(req(&[b"JSON.ARRLEN", b"doc", b".a"]), b":1\r\n");
}

#[cfg(feature = "json")]
#[test]
fn scripting_json_read_bounds_keys_and_array_work_without_affecting_service() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let object: serde_json::Map<String, serde_json::Value> = (0..129)
        .map(|i| (i.to_string(), serde_json::json!(1)))
        .collect();
    let doc = serde_json::json!({"o": object, "a": vec![1; 16_385]}).to_string();
    assert_eq!(
        req(&[b"JSON.SET", b"doc", b"$", doc.as_bytes()]),
        b"+OK\r\n"
    );
    let keys = b"return redis.pcall('JSON.OBJKEYS',KEYS[1],'$.o').err";
    let error = req(&[b"EVAL", keys, b"1", b"doc"]);
    assert!(
        error
            .windows(b"command reply exceeds budget".len())
            .any(|w| w == b"command reply exceeds budget"),
        "{error:?}"
    );
    let index = b"return redis.pcall('JSON.ARRINDEX',KEYS[1],'$.a','2').err";
    let error = req(&[b"EVAL", index, b"1", b"doc"]);
    assert!(
        error
            .windows(b"script JSON array work exceeds budget".len())
            .any(|w| w == b"script JSON array work exceeds budget"),
        "{error:?}"
    );
    let service = req(&[b"JSON.OBJKEYS", b"doc", b".o"]);
    assert!(service.starts_with(b"*129\r\n"), "{service:?}");
    assert_eq!(req(&[b"JSON.ARRINDEX", b"doc", b".a", b"2"]), b":-1\r\n");
}

#[cfg(feature = "json")]
#[test]
fn scripting_json_format_streams_to_the_shared_reply_budget() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"JSON.SET", b"doc", b"$", br#"{"a":[1,2]}"#]),
        b"+OK\r\n"
    );
    let script =
        b"return redis.call('JSON.GET',KEYS[1],'INDENT','  ','NEWLINE','\\n','SPACE',' ','.')";
    let service = req(&[
        b"JSON.GET",
        b"doc",
        b"INDENT",
        b"  ",
        b"NEWLINE",
        b"\n",
        b"SPACE",
        b" ",
        b".",
    ]);
    assert_eq!(req(&[b"EVAL_RO", script, b"1", b"doc"]), service);
    let mut resp3 = server.connect();
    hello(&mut resp3, RespVersion::Resp3);
    let shallow = request(
        &mut resp3,
        RespVersion::Resp3,
        &[
            b"JSON.GET",
            b"doc",
            b"FORMAT",
            b"EXPAND1",
            b"INDENT",
            b"  ",
            b"NEWLINE",
            b"\n",
            b"SPACE",
            b" ",
            b"$.a",
        ],
    );
    let body = br"redis.setresp(3); return redis.call('JSON.GET',KEYS[1],'FORMAT','EXPAND1','INDENT','  ','NEWLINE','\n','SPACE',' ','$.a')";
    assert_eq!(req(&[b"EVAL_RO", body, b"1", b"doc"]), shallow);
    let doc = serde_json::json!({"a": vec![1; 1024]}).to_string();
    assert_eq!(
        req(&[b"JSON.SET", b"doc", b"$", doc.as_bytes()]),
        b"+OK\r\n"
    );
    let indent = " ".repeat(2_048);
    let script = b"return redis.pcall('JSON.GET',KEYS[1],'INDENT',ARGV[1],'NEWLINE','\\n','.').err";
    let error = req(&[b"EVAL_RO", script, b"1", b"doc", indent.as_bytes()]);
    assert!(
        error
            .windows(b"JSON output exceeds limit".len())
            .any(|w| w == b"JSON output exceeds limit"),
        "{error:?}"
    );
    assert!(
        req(&[
            b"JSON.GET",
            b"doc",
            b"INDENT",
            indent.as_bytes(),
            b"NEWLINE",
            b"\n",
            b"."
        ])
        .len()
            > 1_000_000
    );
    let body = br"redis.setresp(3); return redis.pcall('JSON.GET',KEYS[1],'FORMAT','EXPAND1','INDENT',ARGV[1],'NEWLINE','\n','$.a').err";
    let error = req(&[b"EVAL_RO", body, b"1", b"doc", indent.as_bytes()]);
    assert!(
        error
            .windows(b"JSON output exceeds limit".len())
            .any(|w| w == b"JSON output exceeds limit"),
        "{error:?}"
    );
}

#[cfg(feature = "json")]
#[test]
fn scripting_json_document_projection_keeps_native_reply_budget() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let doc = serde_json::json!({"a": vec![1; 129]}).to_string();
    assert_eq!(
        req(&[b"JSON.SET", b"doc", b"$", doc.as_bytes()]),
        b"+OK\r\n"
    );
    let body = b"redis.setresp(3); return redis.pcall(ARGV[1],KEYS[1],table.unpack(ARGV,2)).err";
    for args in [
        &[b"JSON.RESP".as_slice(), b"$.a"][..],
        &[b"JSON.GET".as_slice(), b"FORMAT", b"EXPAND", b"$.a"][..],
    ] {
        let mut cmd = vec![b"EVAL_RO".as_slice(), body, b"1", b"doc"];
        cmd.extend_from_slice(args);
        let error = req(&cmd);
        assert!(
            error
                .windows(b"command reply exceeds budget".len())
                .any(|w| w == b"command reply exceeds budget"),
            "{error:?}"
        );
    }
    assert_eq!(req(&[b"JSON.ARRLEN", b"doc", b".a"]), b":129\r\n");
    let body =
        b"redis.setresp(3); return redis.call('JSON.GET',KEYS[1],'FORMAT','EXPAND','$.a[0:2]')";
    assert_eq!(
        req(&[b"EVAL_RO", body, b"1", b"doc"]),
        b"*1\r\n*2\r\n:1\r\n:1\r\n"
    );
}

#[cfg(feature = "json")]
#[test]
fn scripting_json_dynamic_mutations_bound_work_and_clone_amplification() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let doc = br#"{"rows":[{"n":1},{"n":2},{"n":3}]}"#;
    assert_eq!(req(&[b"JSON.SET", b"a", b"$", doc]), b"+OK\r\n");
    assert_eq!(req(&[b"JSON.SET", b"b", b"$", doc]), b"+OK\r\n");
    let before = req(&[b"JSON.GET", b"a"]);
    let huge = format!("\"{}\"", "x".repeat(400_000));
    let set = b"return redis.pcall('JSON.SET',KEYS[1],'$.rows[*].n',ARGV[1]).err";
    let error = req(&[b"EVAL", set, b"1", b"a", huge.as_bytes()]);
    assert!(
        error
            .windows(b"value exceeds budget".len())
            .any(|w| w == b"value exceeds budget"),
        "{error:?}"
    );
    assert_eq!(req(&[b"JSON.GET", b"a"]), before);
    let batch = b"return redis.pcall('JSON.MSET',KEYS[1],'$.rows[*].n','7',KEYS[2],'$.rows[*].n',ARGV[1]).err";
    let error = req(&[b"EVAL", batch, b"2", b"a", b"b", huge.as_bytes()]);
    assert!(
        error
            .windows(b"value exceeds budget".len())
            .any(|w| w == b"value exceeds budget"),
        "{error:?}"
    );
    assert_eq!(req(&[b"JSON.GET", b"a"]), before);
    assert_eq!(req(&[b"JSON.GET", b"b"]), before);
    let large = serde_json::json!({"a": vec![0; 1000]}).to_string();
    assert_eq!(
        req(&[b"JSON.SET", b"a", b"$", large.as_bytes()]),
        b"+OK\r\n"
    );
    let del = b"return redis.pcall('JSON.DEL',KEYS[1],'$.a[0:100]').err";
    let error = req(&[b"EVAL", del, b"1", b"a"]);
    assert!(
        error
            .windows(b"JSON mutation exceeds work budget".len())
            .any(|w| w == b"JSON mutation exceeds work budget"),
        "{error:?}"
    );
    assert_eq!(req(&[b"JSON.ARRLEN", b"a", b".a"]), b":1000\r\n");
    assert_eq!(req(&[b"JSON.DEL", b"a", b"$.a[0:100]"]), b":100\r\n");
}

#[test]
fn scripting_hyperloglog_uses_shared_operations_and_bounds_merge_work() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let add = b"return redis.call('PFADD',KEYS[1],'a','b','a')";
    assert_eq!(req(&[b"EVAL", add, b"1", b"a"]), b":1\r\n");
    assert_eq!(req(&[b"EVAL", add, b"1", b"a"]), b":0\r\n");
    assert_eq!(req(&[b"PFADD", b"b", b"b", b"c"]), b":1\r\n");
    let merge = b"redis.call('PFMERGE',KEYS[1],KEYS[2]); return redis.call('PFCOUNT',KEYS[1])";
    assert_eq!(req(&[b"EVAL", merge, b"2", b"a", b"b"]), b":3\r\n");
    assert_eq!(req(&[b"PFCOUNT", b"a"]), b":3\r\n");
    let read_only = b"return redis.pcall('PFCOUNT',KEYS[1]).err";
    let error = req(&[b"EVAL_RO", read_only, b"1", b"a"]);
    assert!(
        error
            .windows(b"command is not allowed in this script".len())
            .any(|w| w == b"command is not allowed in this script"),
        "{error:?}"
    );
    let keys: Vec<_> = (0..64).map(|i| format!("hll:{i}").into_bytes()).collect();
    let body = b"redis.call('PFMERGE',table.unpack(KEYS)); return redis.call('PFCOUNT',KEYS[1])";
    let mut args = vec![b"EVAL".as_slice(), body, b"64"];
    args.extend(keys.iter().map(Vec::as_slice));
    assert_eq!(req(&args), b":0\r\n");
    assert_eq!(req(&[b"EXISTS", b"hll:0"]), b":1\r\n");
    let undeclared = b"return redis.pcall('PFMERGE',KEYS[1],'outside').err";
    let error = req(&[b"EVAL", undeclared, b"1", b"a"]);
    assert!(
        error
            .windows(b"undeclared key".len())
            .any(|w| w == b"undeclared key"),
        "{error:?}"
    );
    assert_eq!(req(&[b"PFCOUNT", b"a"]), b":3\r\n");
}

#[test]
fn scripting_bitfields_and_bitop_bound_work_before_staged_publication() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let body = b"return redis.call('BITFIELD',KEYS[1],'SET','u8','0','255','OVERFLOW','FAIL','INCRBY','u8','0','1','GET','u8','0')";
    assert_eq!(
        req(&[b"EVAL", body, b"1", b"a"]),
        b"*3\r\n:0\r\n$-1\r\n:255\r\n"
    );
    assert_eq!(req(&[b"GET", b"a"]), b"$1\r\n\xff\r\n");
    assert_eq!(req(&[b"SET", b"b", b"\x0f"]), b"+OK\r\n");
    let op = b"return redis.call('BITOP','AND',KEYS[1],KEYS[2],KEYS[3])";
    assert_eq!(req(&[b"EVAL", op, b"3", b"c", b"a", b"b"]), b":1\r\n");
    assert_eq!(req(&[b"GET", b"c"]), b"$1\r\n\x0f\r\n");
    // Existing script admission rejects oversized declared rows before the
    // nested command runs. Exercise the inner guard with admitted values.
    let large = vec![0xff; 600_000];
    assert_eq!(req(&[b"SET", b"left", &large]), b"+OK\r\n");
    assert_eq!(req(&[b"SET", b"right", &large]), b"+OK\r\n");
    let point = b"return redis.call('BITFIELD_RO',KEYS[1],'GET','u8','0')";
    assert_eq!(req(&[b"EVAL_RO", point, b"1", b"left"]), b"*1\r\n:255\r\n");
    let write = b"return redis.pcall('BITFIELD',KEYS[1],'SET','u8','8388608','1').err";
    let r = req(&[b"EVAL", write, b"1", b"left"]);
    assert!(
        r.windows(b"bitmap edit exceeds work budget".len())
            .any(|w| w == b"bitmap edit exceeds work budget"),
        "{r:?}"
    );
    assert_eq!(req(&[b"STRLEN", b"left"]), b":600000\r\n");
    let op = b"return redis.pcall('BITOP','OR',KEYS[1],KEYS[2],KEYS[3]).err";
    let r = req(&[b"EVAL", op, b"3", b"c", b"left", b"right"]);
    assert!(
        r.windows(b"bitmap operation exceeds work budget".len())
            .any(|w| w == b"bitmap operation exceeds work budget"),
        "{r:?}"
    );
    assert_eq!(req(&[b"GET", b"c"]), b"$1\r\n\x0f\r\n");
    assert_eq!(
        req(&[b"BITOP", b"OR", b"c", b"left", b"right"]),
        b":600000\r\n"
    );
    let selected = b"return redis.call('BITCOUNT',KEYS[1],'0','0')";
    assert_eq!(req(&[b"EVAL_RO", selected, b"1", b"left"]), b":8\r\n");
}

#[test]
fn scripting_hash_and_set_expiry_share_native_projections_before_publication() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let large = vec![b'x'; 600_000];
    assert_eq!(req(&[b"HSET", b"h", b"f", &large]), b":1\r\n");
    assert_eq!(
        req(&[b"HPEXPIREAT", b"h", b"4102444800000", b"FIELDS", b"1", b"f"]),
        b"*1\r\n:1\r\n"
    );
    let expiry_before = req(&[b"HPEXPIRETIME", b"h", b"FIELDS", b"1", b"f"]);
    let body = b"return redis.pcall('HGETEX',KEYS[1],'PERSIST','FIELDS','2','f','f').err";
    let error = req(&[b"EVAL", body, b"1", b"h"]);
    assert!(
        error
            .windows(b"command reply exceeds budget".len())
            .any(|w| w == b"command reply exceeds budget"),
        "{error:?}"
    );
    assert_eq!(
        req(&[b"HPEXPIRETIME", b"h", b"FIELDS", b"1", b"f"]),
        expiry_before
    );
    assert_eq!(req(&[b"HSTRLEN", b"h", b"f"]), b":600000\r\n");
    let body = b"return redis.call('HGETDEL',KEYS[1],'FIELDS','2','f','f')";
    let reply = req(&[b"EVAL", body, b"1", b"h"]);
    assert!(reply.starts_with(b"*2\r\n$600000\r\n") && reply.ends_with(b"\r\n$-1\r\n"));
    assert_eq!(req(&[b"HEXISTS", b"h", b"f"]), b":0\r\n");
    assert_eq!(req(&[b"SADD", b"s", b"a", b"b"]), b":2\r\n");
    let body = b"redis.call('SPEXPIREAT',KEYS[1],'4102444800000','MEMBERS','1','a'); return redis.call('SPEXPIRETIME',KEYS[1],'MEMBERS','2','a','b')";
    assert_eq!(
        req(&[b"EVAL", body, b"1", b"s"]),
        b"*2\r\n:4102444800000\r\n:-1\r\n"
    );
}

#[test]
fn scripting_list_positions_and_immediate_selections_use_shared_bounded_paths() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(req(&[b"RPUSH", b"l", b"a", b"b", b"a", b"a"]), b":4\r\n");
    let pos = b"return redis.call('LPOS',KEYS[1],'a','RANK','-1','COUNT','0')";
    assert_eq!(
        req(&[b"EVAL_RO", pos, b"1", b"l"]),
        b"*3\r\n:3\r\n:2\r\n:0\r\n"
    );
    let move_one = b"return redis.call('BLMOVE',KEYS[1],KEYS[2],'LEFT','RIGHT','0')";
    assert_eq!(
        req(&[b"EVAL", move_one, b"2", b"l", b"dst"]),
        b"$1\r\na\r\n"
    );
    let pop = b"return redis.call('BLMPOP','0','2',KEYS[1],KEYS[2],'LEFT','COUNT','3')";
    assert_eq!(
        req(&[b"EVAL", pop, b"2", b"missing", b"l"]),
        b"*2\r\n$1\r\nl\r\n*3\r\n$1\r\nb\r\n$1\r\na\r\n$1\r\na\r\n"
    );
    assert_eq!(req(&[b"EVAL", pop, b"2", b"missing", b"l"]), b"$-1\r\n");
    assert_eq!(
        req(&[b"ZADD", b"z", b"1", b"first", b"2", b"second"]),
        b":2\r\n"
    );
    let sorted = b"return redis.call('BZMPOP','0','1',KEYS[1],'MIN','COUNT','2')";
    assert_eq!(
        req(&[b"EVAL", sorted, b"1", b"z"]),
        b"*2\r\n$1\r\nz\r\n*2\r\n*2\r\n$5\r\nfirst\r\n$1\r\n1\r\n*2\r\n$6\r\nsecond\r\n$1\r\n2\r\n"
    );
    let mut args = vec![b"RPUSH".as_slice(), b"many"];
    args.extend(std::iter::repeat_n(b"x".as_slice(), 132));
    assert_eq!(req(&args), b":132\r\n");
    let too_many = b"return redis.pcall('LMPOP','1',KEYS[1],'LEFT','COUNT','200').err";
    let error = req(&[b"EVAL", too_many, b"1", b"many"]);
    assert!(
        error
            .windows(b"command reply exceeds budget".len())
            .any(|w| w == b"command reply exceeds budget"),
        "{error:?}"
    );
    assert_eq!(req(&[b"LLEN", b"many"]), b":132\r\n");
    let positions = b"return redis.pcall('LPOS',KEYS[1],'x','COUNT','0').err";
    let error = req(&[b"EVAL_RO", positions, b"1", b"many"]);
    assert!(
        error
            .windows(b"command reply exceeds budget".len())
            .any(|w| w == b"command reply exceeds budget"),
        "{error:?}"
    );
    let selected = b"return redis.call('LPOS',KEYS[1],'x','COUNT','0','MAXLEN','3')";
    assert_eq!(
        req(&[b"EVAL_RO", selected, b"1", b"many"]),
        b"*3\r\n:0\r\n:1\r\n:2\r\n"
    );
    assert!(
        req(&[b"LMPOP", b"1", b"many", b"LEFT", b"COUNT", b"200"])
            .starts_with(b"*2\r\n$4\r\nmany\r\n*132\r\n")
    );
    assert_eq!(req(&[b"LLEN", b"many"]), b":0\r\n");
}

#[test]
fn scripting_sorted_pop_move_and_remove_use_native_projected_replies() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"ZADD", b"z", b"1.5", b"a", b"2", b"b", b"3.25", b"c"]),
        b":3\r\n"
    );
    let pop = b"return redis.call('ZPOPMIN',KEYS[1],'2')";
    assert_eq!(
        req(&[b"EVAL", pop, b"1", b"z"]),
        b"*4\r\n$1\r\na\r\n$3\r\n1.5\r\n$1\r\nb\r\n$1\r\n2\r\n"
    );
    let mv = b"return redis.call('ZMOVE',KEYS[1],KEYS[2],'MAX','COUNT','2')";
    assert_eq!(
        req(&[b"EVAL", mv, b"2", b"z", b"dst"]),
        b"*1\r\n*2\r\n$1\r\nc\r\n$4\r\n3.25\r\n"
    );
    assert_eq!(req(&[b"ZCARD", b"z"]), b":0\r\n");
    let mut args = vec![b"ZADD".as_slice(), b"many"];
    let keys: Vec<_> = (0..100).map(|i| format!("m:{i}")).collect();
    for key in &keys {
        args.push(b"1");
        args.push(key.as_bytes());
    }
    assert_eq!(req(&args), b":100\r\n");
    let too_many = b"return redis.pcall('ZPOPMIN',KEYS[1],'100').err";
    let error = req(&[b"EVAL", too_many, b"1", b"many"]);
    assert!(
        error
            .windows(b"command reply exceeds budget".len())
            .any(|w| w == b"command reply exceeds budget"),
        "{error:?}"
    );
    assert_eq!(req(&[b"ZCARD", b"many"]), b":100\r\n");
    let too_many = b"return redis.pcall('ZMOVE',KEYS[1],KEYS[2],'MIN','COUNT','100').err";
    let error = req(&[b"EVAL", too_many, b"2", b"many", b"dst"]);
    assert!(
        error
            .windows(b"command reply exceeds budget".len())
            .any(|w| w == b"command reply exceeds budget"),
        "{error:?}"
    );
    assert_eq!(req(&[b"ZCARD", b"many"]), b":100\r\n");
    assert_eq!(req(&[b"ZCARD", b"dst"]), b":1\r\n");
    let remove = b"return redis.call('ZREMRANGEBYRANK',KEYS[1],'0','9')";
    assert_eq!(req(&[b"EVAL", remove, b"1", b"many"]), b":10\r\n");
    assert_eq!(req(&[b"ZCARD", b"many"]), b":90\r\n");
}

#[test]
fn scripting_tagged_double_uses_the_shared_redis_number_format() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"EVAL", b"return {double=1e-10}", b"0"]),
        b"$5\r\n1e-10\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", b"return {double=1e20}", b"0"]),
        b"$5\r\n1e+20\r\n"
    );
}

#[test]
fn scripting_msetex_reuses_atomic_native_counted_write() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let body = b"return redis.call('MSETEX','2',KEYS[1],ARGV[1],KEYS[2],ARGV[2],'NX','PX','60000')";
    assert_eq!(
        req(&[b"EVAL", body, b"2", b"a", b"b", b"x", b"y"]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[b"EVAL", body, b"2", b"a", b"b", b"z", b"w"]),
        b":0\r\n"
    );
    assert_eq!(req(&[b"MGET", b"a", b"b"]), b"*2\r\n$1\r\nx\r\n$1\r\ny\r\n");
    let denied = req(&[b"EVAL", body, b"1", b"a", b"x", b"y"]);
    assert_eq!(denied.first(), Some(&b'-'));
    let body = b"return redis.call('MSETEX','2',KEYS[1],ARGV[1],KEYS[2],ARGV[2],'XX','KEEPTTL')";
    assert_eq!(
        req(&[b"EVAL", body, b"2", b"a", b"b", b"z", b"w"]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"MGET", b"a", b"b"]), b"*2\r\n$1\r\nz\r\n$1\r\nw\r\n");
    assert_ne!(req(&[b"PTTL", b"a"]), b":-1\r\n");
}

#[test]
fn scripting_sorted_read_and_algebra_share_borrowed_projection() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"ZADD", b"z", b"1e-10", b"a", b"1e20", b"b"]),
        b":2\r\n"
    );
    assert_eq!(req(&[b"ZADD", b"d", b"3", b"a", b"2", b"c"]), b":2\r\n");
    let range = b"return redis.call('ZRANGE',KEYS[1],0,-1,'WITHSCORES')";
    let expected = b"*4\r\n$1\r\na\r\n$5\r\n1e-10\r\n$1\r\nb\r\n$5\r\n1e+20\r\n";
    assert_eq!(req(&[b"EVAL_RO", range, b"1", b"z"]), expected);
    let f = [b"#!lua name=score_projection\nredis.register_function{function_name='score_projection',flags={'no-writes'},callback=function(KEYS)".as_slice(), range, b"end}"].concat();
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", &f]),
        b"$16\r\nscore_projection\r\n"
    );
    assert_eq!(
        req(&[b"FCALL_RO", b"score_projection", b"1", b"z"]),
        expected
    );
    let store = b"return redis.call('ZINTERSTORE',KEYS[2],2,KEYS[1],KEYS[2])";
    assert_eq!(req(&[b"EVAL", store, b"2", b"z", b"d"]), b":1\r\n");
    assert_eq!(req(&[b"ZRANGE", b"d", b"0", b"-1"]), b"*1\r\n$1\r\na\r\n");
    let mut args = vec![b"ZADD".as_slice(), b"many"];
    let members: Vec<_> = (0..9_000).map(|i| format!("m:{i}")).collect();
    for member in &members {
        args.push(b"1");
        args.push(member.as_bytes());
    }
    assert_eq!(req(&args), b":9000\r\n");
    let over = b"return redis.pcall('ZUNIONSTORE',KEYS[2],2,KEYS[1],KEYS[1]).err";
    let reply = req(&[b"EVAL", over, b"2", b"many", b"d"]);
    assert!(
        reply
            .windows(b"work budget".len())
            .any(|w| w == b"work budget"),
        "{reply:?}"
    );
    assert_eq!(req(&[b"ZCARD", b"d"]), b":1\r\n");
}

#[test]
fn scripting_set_algebra_preserves_member_expiry_and_atomic_budget() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(req(&[b"SADD", b"a", b"x", b"y"]), b":2\r\n");
    assert_eq!(req(&[b"SADD", b"b", b"x", b"z"]), b":2\r\n");
    assert_eq!(
        req(&[
            b"SPEXPIREAT",
            b"a",
            b"4102444800000",
            b"MEMBERS",
            b"1",
            b"y"
        ]),
        b"*1\r\n:1\r\n"
    );
    let read = b"redis.setresp(3); local t=redis.call('SUNION',KEYS[1],KEYS[2]); return {t.set.x and 1 or 0,t.set.y and 1 or 0,t.set.z and 1 or 0}";
    let expected = b"*3\r\n:1\r\n:1\r\n:1\r\n";
    assert_eq!(req(&[b"EVAL_RO", read, b"2", b"a", b"b"]), expected);
    let f = [b"#!lua name=set_projection\nredis.register_function{function_name='set_projection',flags={'no-writes'},callback=function(KEYS)".as_slice(), read, b"end}"].concat();
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", &f]),
        b"$14\r\nset_projection\r\n"
    );
    assert_eq!(
        req(&[b"FCALL_RO", b"set_projection", b"2", b"a", b"b"]),
        expected
    );
    let store = b"return redis.call('SUNIONSTORE',KEYS[2],KEYS[1],KEYS[2])";
    assert_eq!(req(&[b"EVAL", store, b"2", b"a", b"b"]), b":3\r\n");
    assert_eq!(
        req(&[b"SPEXPIRETIME", b"b", b"MEMBERS", b"1", b"y"]),
        b"*1\r\n:4102444800000\r\n"
    );
    let mov = b"return redis.call('SMOVE',KEYS[1],KEYS[2],'y')";
    assert_eq!(req(&[b"EVAL", mov, b"2", b"a", b"b"]), b":1\r\n");
    assert_eq!(req(&[b"SISMEMBER", b"a", b"y"]), b":0\r\n");
    let mut args = vec![b"SADD".as_slice(), b"large"];
    let members: Vec<_> = (0..9_000).map(|i| format!("m:{i}")).collect();
    args.extend(members.iter().map(|m| m.as_bytes()));
    assert_eq!(req(&args), b":9000\r\n");
    let over = b"return redis.pcall('SUNIONSTORE',KEYS[2],KEYS[1],KEYS[1]).err";
    let reply = req(&[b"EVAL", over, b"2", b"large", b"b"]);
    assert!(
        reply
            .windows(b"work budget".len())
            .any(|w| w == b"work budget"),
        "{reply:?}"
    );
    assert_eq!(req(&[b"SCARD", b"b"]), b":3\r\n");
}

#[test]
fn scripting_counted_keys_reuse_native_msetex_validation() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let invalid = b"return redis.pcall('MSETEX','3',KEYS[1],'x',KEYS[2],'y')";
    assert_eq!(
        req(&[b"EVAL", invalid, b"2", b"a", b"b"]),
        b"-ERR wrong number of key-value pairs\r\n"
    );
    assert_eq!(
        req(&[
            b"COMMAND", b"GETKEYS", b"MSETEX", b"3", b"a", b"x", b"b", b"y"
        ]),
        b"-ERR Invalid arguments specified for command\r\n"
    );
    assert_eq!(req(&[b"EXISTS", b"a", b"b"]), b":0\r\n");
}

#[test]
fn scripting_sparse_arrays_project_selected_values_and_unsigned_indices() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"ARSET", b"array", b"9223372036854775808", b"hi"]),
        b":1\r\n"
    );
    let code = b"redis.setresp(3); local x=redis.call('ARLEN',KEYS[1]); return x.big_number";
    assert_eq!(
        req(&[b"EVAL_RO", code, b"1", b"array"]),
        b"$19\r\n9223372036854775809\r\n"
    );
    let code =
        b"return redis.call('ARGETRANGE',KEYS[1],'9223372036854775807','9223372036854775808')";
    assert_eq!(
        req(&[b"EVAL_RO", code, b"1", b"array"]),
        b"*2\r\n$-1\r\n$2\r\nhi\r\n"
    );
    let payload = vec![b'a'; 600_000];
    assert_eq!(
        req(&[b"ARSET", b"wide", b"0", &payload, &payload]),
        b":2\r\n"
    );
    let code = b"return redis.call('ARGET',KEYS[1],0):sub(1,2)";
    assert_eq!(req(&[b"EVAL_RO", code, b"1", b"wide"]), b"$2\r\naa\r\n");
    let code = b"return redis.pcall('ARMGET',KEYS[1],0,1).err";
    assert!(
        req(&[b"EVAL_RO", code, b"1", b"wide"])
            .windows(b"reply exceeds budget".len())
            .any(|w| w == b"reply exceeds budget")
    );
}

#[test]
fn scripting_array_queries_project_rows_info_and_bound_predicates() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"ARSET", b"arr", b"0", b"alpha", b"beta", b"alphabet"]),
        b":3\r\n"
    );
    let code = b"local x=redis.call('ARGREP',KEYS[1],'-','+','RE','^alpha','WITHVALUES'); return x";
    let expected = b"*2\r\n*2\r\n:0\r\n$5\r\nalpha\r\n*2\r\n:2\r\n$8\r\nalphabet\r\n";
    assert_eq!(req(&[b"EVAL_RO", code, b"1", b"arr"]), expected);
    let library = [b"#!lua name=arrayquery\nredis.register_function{function_name='arrayquery',flags={'no-writes'},callback=function(KEYS)".as_slice(), code, b"\nend}"].concat();
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", &library]),
        b"$10\r\narrayquery\r\n"
    );
    assert_eq!(req(&[b"FCALL_RO", b"arrayquery", b"1", b"arr"]), expected);
    let code = b"redis.setresp(3); local x=redis.call('ARINFO',KEYS[1]); return x.map.count";
    assert_eq!(req(&[b"EVAL_RO", code, b"1", b"arr"]), b":3\r\n");
    let code = b"return redis.call('ARSCAN',KEYS[1],2,0,'LIMIT',1)";
    assert_eq!(
        req(&[b"EVAL_RO", code, b"1", b"arr"]),
        b"*1\r\n*2\r\n:2\r\n$8\r\nalphabet\r\n"
    );
    let large = vec![b'a'; 600_000];
    assert_eq!(req(&[b"ARSET", b"wide", b"0", &large]), b":1\r\n");
    let code = b"return redis.pcall('ARGREP',KEYS[1],'-','+','MATCH',string.rep('z',100)).err";
    let error = req(&[b"EVAL_RO", code, b"1", b"wide"]);
    assert!(
        error
            .windows(b"work budget".len())
            .any(|w| w == b"work budget"),
        "{error:?}"
    );
    assert_eq!(req(&[b"ARCOUNT", b"wide"]), b":1\r\n");
}

#[test]
fn scripting_geo_points_share_single_native_view_and_direct_replies() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let add = b"return redis.call('GEOADD',KEYS[1],13.361389,38.115556,'Palermo',15.087269,37.502669,'Catania')";
    assert_eq!(req(&[b"EVAL", add, b"1", b"geo"]), b":2\r\n");
    let dist = b"return redis.call('GEODIST',KEYS[1],'Palermo','Catania','km')";
    assert_eq!(
        req(&[b"EVAL_RO", dist, b"1", b"geo"]),
        req(&[b"GEODIST", b"geo", b"Palermo", b"Catania", b"km"])
    );
    let pos = b"redis.setresp(3); local p=redis.call('GEOPOS',KEYS[1],'Palermo','missing'); return {p[1][1].double > 13 and 1 or 0,p[2]==nil and 1 or 0}";
    assert_eq!(req(&[b"EVAL_RO", pos, b"1", b"geo"]), b"*2\r\n:1\r\n:1\r\n");
    let f = [b"#!lua name=geopoint\nredis.register_function{function_name='geopoint',flags={'no-writes'},callback=function(KEYS)".as_slice(), pos, b"\nend}"].concat();
    assert_eq!(req(&[b"FUNCTION", b"LOAD", &f]), b"$8\r\ngeopoint\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"geopoint", b"1", b"geo"]),
        b"*2\r\n:1\r\n:1\r\n"
    );
}

#[test]
fn scripting_geo_search_uses_rank_windows_and_shared_store_transaction() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"GEOADD", b"geo", b"13.361389", b"38.115556", b"Palermo"]),
        b":1\r\n"
    );
    // Large indexed set, but the requested cell includes only one member.
    for batch in 0..3 {
        let members: Vec<_> = (0..100)
            .map(|i| format!("{:04}-{}", batch * 100 + i, "m".repeat(4096)).into_bytes())
            .collect();
        let mut args: Vec<&[u8]> = vec![b"GEOADD", b"geo"];
        for member in &members {
            args.extend([b"120".as_slice(), b"0", member]);
        }
        assert_eq!(req(&args), b":100\r\n");
    }
    let search = b"return redis.call('GEOSEARCH',KEYS[1],'FROMMEMBER','Palermo','BYRADIUS',1,'km','WITHDIST','WITHHASH','WITHCOORD')";
    assert_eq!(
        req(&[b"EVAL_RO", search, b"1", b"geo"]),
        req(&[
            b"GEOSEARCH",
            b"geo",
            b"FROMMEMBER",
            b"Palermo",
            b"BYRADIUS",
            b"1",
            b"km",
            b"WITHDIST",
            b"WITHHASH",
            b"WITHCOORD"
        ])
    );
    let function = [b"#!lua name=geosearch\nredis.register_function{function_name='geosearch',flags={'no-writes'},callback=function(KEYS)".as_slice(), search, b"\nend}"].concat();
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", &function]),
        b"$9\r\ngeosearch\r\n"
    );
    assert_eq!(
        req(&[b"FCALL_RO", b"geosearch", b"1", b"geo"]),
        req(&[b"EVAL_RO", search, b"1", b"geo"])
    );
    assert_eq!(
        req(&[b"GEOADD", b"small", b"13.361389", b"38.115556", b"Palermo"]),
        b":1\r\n"
    );
    let store = b"return redis.call('GEOSEARCHSTORE',KEYS[2],KEYS[1],'FROMMEMBER','Palermo','BYRADIUS',1,'km')";
    assert_eq!(req(&[b"EVAL", store, b"2", b"small", b"dest"]), b":1\r\n");
    assert_eq!(req(&[b"ZCARD", b"dest"]), b":1\r\n");
    let denied = b"return redis.call('GEOSEARCHSTORE','other',KEYS[1],'FROMMEMBER','Palermo','BYRADIUS',1,'km')";
    assert!(req(&[b"EVAL", denied, b"1", b"small"]).starts_with(b"-ERR"));
    assert_eq!(req(&[b"EXISTS", b"other"]), b":0\r\n");
}

#[cfg(feature = "probabilistic")]
#[test]
fn scripting_bloom_shares_native_update_and_bounds_creation() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let huge = b"return redis.pcall('BF.RESERVE',KEYS[1],0.001,10000000)";
    assert!(req(&[b"EVAL", huge, b"1", b"large"]).starts_with(b"-ERR sketch exceeds value budget"));
    assert_eq!(req(&[b"EXISTS", b"large"]), b":0\r\n");
    let add = b"redis.call('BF.RESERVE',KEYS[1],0.001,100); return redis.call('BF.MADD',KEYS[1],'a','b','a')";
    assert_eq!(
        req(&[b"EVAL", add, b"1", b"bf"]),
        b"*3\r\n:1\r\n:1\r\n:0\r\n"
    );
    let read = b"redis.setresp(3); local info=redis.call('BF.INFO',KEYS[1]); for k,v in pairs(info.map) do if k.ok=='Number of items inserted' then return v end end";
    assert_eq!(req(&[b"EVAL_RO", read, b"1", b"bf"]), b":2\r\n");
    let f = [b"#!lua name=bloom\nredis.register_function{function_name='bloominfo',flags={'no-writes'},callback=function(KEYS)".as_slice(), read, b"\nend}"].concat();
    assert_eq!(req(&[b"FUNCTION", b"LOAD", &f]), b"$5\r\nbloom\r\n");
    assert_eq!(req(&[b"FCALL_RO", b"bloominfo", b"1", b"bf"]), b":2\r\n");
    let full = b"redis.call('BF.RESERVE',KEYS[1],0.001,1,'NONSCALING'); return redis.call('BF.MADD',KEYS[1],'a','b','c')";
    let reply = req(&[b"EVAL", full, b"1", b"limited"]);
    assert!(reply.starts_with(b"*2\r\n:1\r\n-ERR "), "{reply:?}");
    assert_eq!(req(&[b"BF.CARD", b"limited"]), b":1\r\n");
}

#[cfg(feature = "probabilistic")]
#[test]
fn scripting_cuckoo_shares_native_updates_and_typed_insert_replies() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let huge = b"return redis.pcall('CF.RESERVE',KEYS[1],10000000)";
    assert_eq!(
        req(&[b"EVAL", huge, b"1", b"large"]),
        b"-ERR sketch exceeds value budget\r\n"
    );
    assert_eq!(req(&[b"EXISTS", b"large"]), b":0\r\n");
    let insert = b"redis.setresp(3); redis.call('CF.RESERVE',KEYS[1],100); local r=redis.call('CF.INSERTNX',KEYS[1],'ITEMS','a','b','a'); return {type(r[1])=='number' and r[1] or -1,r[2],r[3]}";
    assert_eq!(
        req(&[b"EVAL", insert, b"1", b"cf"]),
        b"*3\r\n:1\r\n:1\r\n:0\r\n"
    );
    let read = b"redis.setresp(3); local info=redis.call('CF.INFO',KEYS[1]); for k,v in pairs(info.map) do if k.ok=='Number of items inserted' then return v end end";
    assert_eq!(req(&[b"EVAL_RO", read, b"1", b"cf"]), b":2\r\n");
    let f = [b"#!lua name=cuckoo\nredis.register_function{function_name='cfinfo',flags={'no-writes'},callback=function(KEYS)".as_slice(), read, b"\nend}"].concat();
    assert_eq!(req(&[b"FUNCTION", b"LOAD", &f]), b"$6\r\ncuckoo\r\n");
    assert_eq!(req(&[b"FCALL_RO", b"cfinfo", b"1", b"cf"]), b":2\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('CF.DEL',KEYS[1],'a')",
            b"1",
            b"cf"
        ]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('CF.COMPACT',KEYS[1])",
            b"1",
            b"cf"
        ]),
        b"+OK\r\n"
    );
}

#[cfg(feature = "probabilistic")]
#[test]
fn scripting_cms_borrows_large_reads_and_bounds_atomic_merge() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"CMS.INITBYDIM", b"wide", b"200000", b"2"]),
        b"+OK\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('CMS.QUERY',KEYS[1],'x')",
            b"1",
            b"wide"
        ]),
        b"*1\r\n:0\r\n"
    );
    let huge = b"return redis.pcall('CMS.INITBYDIM',KEYS[1],200000,2)";
    assert_eq!(
        req(&[b"EVAL", huge, b"1", b"large"]),
        b"-ERR sketch exceeds value budget\r\n"
    );
    assert_eq!(req(&[b"EXISTS", b"large"]), b":0\r\n");
    // The exact encoded footprint is checked before allocating the counters.
    let at_limit = b"return redis.call('CMS.INITBYDIM',KEYS[1],1048550,1,'CELL_SIZE',1)";
    assert_eq!(req(&[b"EVAL", at_limit, b"1", b"cms-limit"]), b"+OK\r\n");
    let above_limit = b"return redis.pcall('CMS.INITBYDIM',KEYS[1],1048551,1,'CELL_SIZE',1)";
    assert_eq!(
        req(&[b"EVAL", above_limit, b"1", b"cms-too-large"]),
        b"-ERR sketch exceeds value budget\r\n"
    );
    assert_eq!(req(&[b"EXISTS", b"cms-too-large"]), b":0\r\n");
    let invalid_cell = b"return redis.pcall('CMS.INITBYDIM',KEYS[1],1048551,1,'CELL_SIZE',3).err";
    let invalid = req(&[b"EVAL", invalid_cell, b"1", b"cms-invalid"]);
    assert!(
        invalid
            .windows(b"CELL_SIZE must be 1, 2, 4 or 8".len())
            .any(|w| w == b"CELL_SIZE must be 1, 2, 4 or 8")
    );
    assert_eq!(req(&[b"EXISTS", b"cms-invalid"]), b":0\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.pcall('CMS.INCRBY',KEYS[1],'x','bad')",
            b"1",
            b"missing"
        ]),
        b"-CMS: key does not exist\r\n"
    );
    let create = b"redis.call('CMS.INITBYDIM',KEYS[1],20,3); return redis.call('CMS.INCRBY',KEYS[1],'a',5,'b',2)";
    for key in [b"src".as_slice(), b"dst"] {
        assert_eq!(req(&[b"EVAL", create, b"1", key]), b"*2\r\n:5\r\n:2\r\n");
    }
    let merge = b"return redis.call('CMS.MERGE',KEYS[1],2,KEYS[1],KEYS[2],'WEIGHTS',2,3)";
    assert_eq!(req(&[b"EVAL", merge, b"2", b"dst", b"src"]), b"+OK\r\n");
    assert_eq!(
        req(&[b"CMS.QUERY", b"dst", b"a", b"b"]),
        b"*2\r\n:25\r\n:10\r\n"
    );
    let denied = b"return redis.pcall('CMS.MERGE',KEYS[1],1,'src')";
    assert!(req(&[b"EVAL", denied, b"1", b"dst"]).starts_with(b"-"));
    assert_eq!(
        req(&[b"CMS.QUERY", b"dst", b"a", b"b"]),
        b"*2\r\n:25\r\n:10\r\n"
    );
}

#[cfg(feature = "probabilistic")]
#[test]
fn scripting_topk_uses_seeded_native_updates_and_direct_list_replies() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.pcall('TOPK.RESERVE',KEYS[1],10000000)",
            b"1",
            b"large"
        ]),
        b"-ERR sketch exceeds value budget\r\n"
    );
    assert_eq!(req(&[b"EXISTS", b"large"]), b":0\r\n");
    let seed = b"redis.call('TOPK.RESERVE',KEYS[1],3,100,3,0.9); redis.call('TOPK.INCRBY',KEYS[1],'alpha',5,'beta',2); return redis.call('TOPK.LIST',KEYS[1],'WITHCOUNT')";
    assert_eq!(
        req(&[b"EVAL", seed, b"1", b"top"]),
        b"*4\r\n$5\r\nalpha\r\n:5\r\n$4\r\nbeta\r\n:2\r\n"
    );
    let read=b"redis.setresp(3); local info=redis.call('TOPK.INFO',KEYS[1]); for k,v in pairs(info.map) do if k.ok=='decay' then return v.double>0.8 and 1 or 0 end end";
    assert_eq!(req(&[b"EVAL_RO", read, b"1", b"top"]), b":1\r\n");
    let f = [b"#!lua name=topk\nredis.register_function{function_name='topklist',flags={'no-writes'},callback=function(KEYS) return redis.call('TOPK.LIST',KEYS[1],'WITHCOUNT') end}".as_slice()].concat();
    assert_eq!(req(&[b"FUNCTION", b"LOAD", &f]), b"$4\r\ntopk\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"topklist", b"1", b"top"]),
        b"*4\r\n$5\r\nalpha\r\n:5\r\n$4\r\nbeta\r\n:2\r\n"
    );
}

#[cfg(feature = "probabilistic")]
#[test]
fn scripting_digest_reuses_compression_and_merge_with_direct_numbers() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let seed = b"redis.call('TDIGEST.CREATE',KEYS[1]); redis.call('TDIGEST.ADD',KEYS[1],1,2,3,4,5); return redis.call('TDIGEST.MIN',KEYS[1])";
    assert_eq!(req(&[b"EVAL", seed, b"1", b"digest"]), b"$1\r\n1\r\n");
    let read=b"redis.setresp(3); local r=redis.call('TDIGEST.QUANTILE',KEYS[1],0,1); return {r[1].double,r[2].double}";
    assert_eq!(
        req(&[b"EVAL_RO", read, b"1", b"digest"]),
        b"*2\r\n:1\r\n:5\r\n"
    );
    let f = b"#!lua name=digest\nredis.register_function{function_name='digestq',flags={'no-writes'},callback=function(KEYS) return redis.call('TDIGEST.QUANTILE',KEYS[1],0,1) end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$6\r\ndigest\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"digestq", b"1", b"digest"]),
        b"*2\r\n$1\r\n1\r\n$1\r\n5\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('TDIGEST.MERGE',KEYS[2],1,KEYS[1])",
            b"2",
            b"digest",
            b"dest"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"TDIGEST.MAX", b"dest"]), b"$1\r\n5\r\n");
}

#[cfg(feature = "probabilistic")]
#[test]
fn scripting_sketch_dump_and_load_borrow_chunks_and_share_native_state() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[b"BF.RESERVE", b"source", b"0.01", b"100"]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"BF.ADD", b"source", b"alpha"]), b":1\r\n");
    let script = b"local d=redis.call('BF.SCANDUMP',KEYS[1],0); redis.call('BF.LOADCHUNK',KEYS[2],d[1],d[2]); d=redis.call('BF.SCANDUMP',KEYS[1],d[1]); return redis.call('BF.LOADCHUNK',KEYS[2],d[1],d[2])";
    assert_eq!(
        req(&[b"EVAL", script, b"2", b"source", b"dest"]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"BF.EXISTS", b"dest", b"alpha"]), b":1\r\n");
    // A crafted header must not allocate the advertised large filter.
    assert_eq!(
        req(&[b"BF.RESERVE", b"wide", b"0.001", b"1000000"]),
        b"+OK\r\n"
    );
    let bounded = b"local d=redis.call('BF.SCANDUMP',KEYS[1],0); return redis.pcall('BF.LOADCHUNK',KEYS[2],d[1],d[2])";
    assert_eq!(
        req(&[b"EVAL", bounded, b"2", b"wide", b"blocked"]),
        b"-ERR sketch exceeds value budget\r\n"
    );
    assert_eq!(req(&[b"EXISTS", b"blocked"]), b":0\r\n");
}

#[cfg(feature = "vector")]
#[test]
fn scripting_vectors_share_native_mutation_and_projected_members() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let seed=b"redis.call('VADD',KEYS[1],'VALUES',2,1,0,'alpha','NOQUANT','SETATTR','{\"x\":1}'); return redis.call('VADD',KEYS[1],'VALUES',2,0,1,'beta','NOQUANT')";
    assert_eq!(req(&[b"EVAL", seed, b"1", b"vectors"]), b":1\r\n");
    let range = b"return redis.call('VRANGE',KEYS[1],'[alpha','+',1)";
    assert_eq!(
        req(&[b"EVAL_RO", range, b"1", b"vectors"]),
        b"*1\r\n$5\r\nalpha\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('VGETATTR',KEYS[1],'alpha')",
            b"1",
            b"vectors"
        ]),
        b"$7\r\n{\"x\":1}\r\n"
    );
    let func=b"#!lua name=vector\nredis.register_function{function_name='vectorsize',flags={'no-writes'},callback=function(KEYS) redis.setresp(3);local r=redis.call('VINFO',KEYS[1]);for k,v in pairs(r.map) do if k.ok=='size' then return v end end end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", func]), b"$6\r\nvector\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"vectorsize", b"1", b"vectors"]),
        b":2\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('VSETATTR',KEYS[1],'alpha','{\"x\":2}')",
            b"1",
            b"vectors"
        ]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('VREM',KEYS[1],'alpha')",
            b"1",
            b"vectors"
        ]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"VCARD", b"vectors"]), b":1\r\n");
}

#[cfg(feature = "vector")]
#[test]
fn scripting_vector_search_projects_borrowed_hits_and_enforces_work_budget() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[
            b"VADD",
            b"vec",
            b"VALUES",
            b"2",
            b"1",
            b"0",
            b"alpha",
            b"NOQUANT",
            b"SETATTR",
            b"{\"x\":1}"
        ]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[
            b"VADD", b"vec", b"VALUES", b"2", b"0", b"1", b"beta", b"NOQUANT"
        ]),
        b":1\r\n"
    );
    let q=b"redis.setresp(3);local r=redis.call('VSIM',KEYS[1],'VALUES',2,1,0,'TRUTH','WITHSCORES','WITHATTRIBS');return {r.map.alpha[1].double==1 and 1 or 0, r.map.alpha[2]}";
    assert_eq!(
        req(&[b"EVAL_RO", q, b"1", b"vec"]),
        b"*2\r\n:1\r\n$7\r\n{\"x\":1}\r\n"
    );
    let f=b"#!lua name=vsim\nredis.register_function{function_name='vecquery',flags={'no-writes'},callback=function(KEYS) return redis.call('VSIM',KEYS[1],'VALUES',2,1,0,'TRUTH','COUNT',1) end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$4\r\nvsim\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"vecquery", b"1", b"vec"]),
        b"*1\r\n$5\r\nalpha\r\n"
    );
    let filtered = b"return redis.call('VSIM',KEYS[1],'VALUES',2,1,0,'TRUTH','FILTER','.x == 1')";
    assert_eq!(
        req(&[b"EVAL_RO", filtered, b"1", b"vec"]),
        b"*1\r\n$5\r\nalpha\r\n"
    );
}

#[cfg(feature = "vector")]
#[test]
fn scripting_vector_random_shares_sampler_and_bounds_actual_count() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[
            b"VADD", b"vec", b"VALUES", b"2", b"1", b"0", b"alpha", b"NOQUANT"
        ]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('VRANDMEMBER',KEYS[1])",
            b"1",
            b"vec"
        ]),
        b"$5\r\nalpha\r\n"
    );
    let f = b"#!lua name=vrand\nredis.register_function{function_name='rand',flags={'no-writes'},callback=function(KEYS) return redis.call('VRANDMEMBER',KEYS[1],1000000) end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$5\r\nvrand\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"rand", b"1", b"vec"]),
        b"*1\r\n$5\r\nalpha\r\n"
    );
    let bad = req(&[
        b"EVAL_RO",
        b"return redis.call('VRANDMEMBER',KEYS[1],-1000000000)",
        b"1",
        b"vec",
    ]);
    assert!(
        bad.windows(b"command reply exceeds budget".len())
            .any(|w| w == b"command reply exceeds budget"),
        "{bad:?}"
    );
    assert_eq!(
        req(&[b"VRANDMEMBER", b"vec", b"-2"]),
        b"*2\r\n$5\r\nalpha\r\n$5\r\nalpha\r\n"
    );
}

#[cfg(feature = "vector")]
#[test]
fn scripting_vector_embedding_projects_values_raw_and_budget() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[
            b"VADD", b"vec", b"VALUES", b"2", b"1", b"0", b"alpha", b"NOQUANT"
        ]),
        b":1\r\n"
    );
    let values = b"return redis.call('VEMB',KEYS[1],'alpha')";
    assert_eq!(
        req(&[b"EVAL_RO", values, b"1", b"vec"]),
        b"*2\r\n$1\r\n1\r\n$1\r\n0\r\n"
    );
    let f = b"#!lua name=vemb\nredis.register_function{function_name='vraw',flags={'no-writes'},callback=function(KEYS) local r=redis.call('VEMB',KEYS[1],'alpha','RAW');return {r[1],#r[2],r[3]} end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$4\r\nvemb\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"vraw", b"1", b"vec"]),
        b"*3\r\n+f32\r\n:8\r\n$1\r\n1\r\n"
    );
    let large = [1f32; 256]
        .iter()
        .flat_map(|n| n.to_le_bytes())
        .collect::<Vec<_>>();
    assert_eq!(
        req(&[b"VADD", b"large", b"FP32", &large, b"alpha", b"NOQUANT"]),
        b":1\r\n"
    );
    let err = req(&[b"EVAL_RO", values, b"1", b"large"]);
    assert!(
        err.windows(b"command reply exceeds budget".len())
            .any(|w| w == b"command reply exceeds budget"),
        "{err:?}"
    );
    assert!(req(&[b"VEMB", b"large", b"alpha"]).starts_with(b"*256\r\n"));
}

#[cfg(feature = "vector")]
#[test]
fn scripting_vector_links_projects_native_layers_and_scores() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[
            b"VADD", b"vec", b"VALUES", b"2", b"1", b"0", b"alpha", b"NOQUANT"
        ]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[
            b"VADD", b"vec", b"VALUES", b"2", b"0", b"1", b"beta", b"NOQUANT"
        ]),
        b":1\r\n"
    );
    let left = b"local r=redis.call('VLINKS',KEYS[1],'alpha');return r[#r]";
    assert_eq!(
        req(&[b"EVAL_RO", left, b"1", b"vec"]),
        b"*1\r\n$4\r\nbeta\r\n"
    );
    let f=b"#!lua name=vlinks\nredis.register_function{function_name='links',flags={'no-writes'},callback=function(KEYS) redis.setresp(3);local r=redis.call('VLINKS',KEYS[1],'alpha','WITHSCORES');return r[#r].map.beta.double==0.5 and 1 or 0 end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$6\r\nvlinks\r\n");
    assert_eq!(req(&[b"FCALL_RO", b"links", b"1", b"vec"]), b":1\r\n");
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_timeseries_writes_share_compaction_transactions_and_scope() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let source = b"{ts}:raw";
    let dest = b"{ts}:agg";
    let setup=b"redis.call('TS.CREATE',KEYS[1]);redis.call('TS.CREATE',KEYS[2]);return redis.call('TS.CREATERULE',KEYS[1],KEYS[2],'AGGREGATION','sum',10)";
    assert_eq!(req(&[b"EVAL", setup, b"2", source, dest]), b"+OK\r\n");
    let add = b"return redis.call('TS.ADD',KEYS[1],1,3)";
    assert_eq!(req(&[b"EVAL", add, b"2", source, dest]), b":1\r\n");
    let incr = b"return redis.call('TS.INCRBY',KEYS[1],2,'TIMESTAMP',11)";
    assert_eq!(req(&[b"EVAL", incr, b"2", source, dest]), b":11\r\n");
    assert_eq!(req(&[b"TS.GET", dest]), b"*2\r\n:0\r\n+3\r\n");
    assert_eq!(req(&[b"TS.GET", dest, b"LATEST"]), b"*2\r\n:10\r\n+5\r\n");
    let denied = req(&[
        b"EVAL",
        b"return redis.call('TS.ADD',KEYS[1],21,9)",
        b"1",
        source,
    ]);
    assert!(
        denied
            .windows(b"undeclared key".len())
            .any(|w| w == b"undeclared key"),
        "{denied:?}"
    );
    assert_eq!(req(&[b"TS.GET", source]), b"*2\r\n:11\r\n+5\r\n");
    assert_eq!(req(&[b"TS.GET", dest, b"LATEST"]), b"*2\r\n:10\r\n+5\r\n");
    let del = b"return redis.call('TS.DEL',KEYS[1],1,1)";
    assert_eq!(req(&[b"EVAL", del, b"2", source, dest]), b":1\r\n");
    let remove = b"return redis.call('TS.DELETERULE',KEYS[1],KEYS[2])";
    assert_eq!(req(&[b"EVAL", remove, b"2", source, dest]), b"+OK\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('TS.ALTER',KEYS[1],'RETENTION',100)",
            b"1",
            source
        ]),
        b"+OK\r\n"
    );
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_timeseries_madd_projects_shared_integer_and_error_results() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(req(&[b"TS.CREATE", b"source"]), b"+OK\r\n");
    let code=b"local r=redis.call('TS.MADD',KEYS[1],1,3,KEYS[2],2,4,KEYS[1],3,5);return {r[1],r[2].err,r[3]}";
    assert_eq!(
        req(&[b"EVAL", code, b"2", b"source", b"absent"]),
        b"*3\r\n:1\r\n$35\r\nERR TSDB: the key is not a TSDB key\r\n:3\r\n"
    );
    assert_eq!(req(&[b"TS.GET", b"source"]), b"*2\r\n:3\r\n+5\r\n");
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_timeseries_ranges_and_immediate_reads_project_samples() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(req(&[b"TS.CREATE", b"series"]), b"+OK\r\n");
    for (t, v) in [(b"1".as_slice(), b"2".as_slice()), (b"11", b"4")] {
        assert_eq!(req(&[b"TS.ADD", b"series", t, v])[0], b':');
    }
    let range = b"return redis.call('TS.RANGE',KEYS[1],'-','+','AGGREGATION','sum,avg',10)";
    assert_eq!(
        req(&[b"EVAL_RO", range, b"1", b"series"]),
        b"*2\r\n*3\r\n:0\r\n+2\r\n+2\r\n*3\r\n:10\r\n+4\r\n+4\r\n"
    );
    let f=b"#!lua name=tsrange\nredis.register_function{function_name='tsread',flags={'no-writes'},callback=function(KEYS) redis.setresp(3);local rows=redis.call('TS.READ',KEYS[1],11,'BLOCK',1000,1); return {rows[1][1],rows[1][2].double==4 and 1 or 0} end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$7\r\ntsrange\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"tsread", b"1", b"series"]),
        b"*2\r\n:11\r\n:1\r\n"
    );
    let blocked = req(&[
        b"EVAL_RO",
        b"return redis.call('TS.READ',KEYS[1],100,'BLOCK',1000,1)",
        b"1",
        b"series",
    ]);
    assert!(
        blocked
            .windows(b"blocking TS.READ".len())
            .any(|w| w == b"blocking TS.READ"),
        "{blocked:?}"
    );
    assert_eq!(
        req(&[b"TS.ADD", b"series", b"100000000", b"3"]),
        b":100000000\r\n"
    );
    let err = req(&[
        b"EVAL_RO",
        b"return redis.call('TS.RANGE',KEYS[1],'-','+','AGGREGATION','sum',1,'EMPTY')",
        b"1",
        b"series",
    ]);
    assert!(
        err.windows(b"work exceeds budget".len())
            .any(|w| w == b"work exceeds budget"),
        "{err:?}"
    );
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('TS.RANGE',KEYS[1],'-','+','COUNT',1)",
            b"1",
            b"series"
        ]),
        b"*1\r\n*2\r\n:1\r\n+2\r\n"
    );
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_timeseries_nrange_aligns_declared_series_without_resp_bridge() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(req(&[b"TS.ADD", b"s", b"1", b"2"]), b":1\r\n");
    assert_eq!(req(&[b"TS.ADD", b"d", b"2", b"4"]), b":2\r\n");
    let range = b"return redis.call('TS.NRANGE',2,KEYS[1],KEYS[2],'-','+')";
    assert_eq!(
        req(&[b"EVAL_RO", range, b"2", b"s", b"d"]),
        b"*2\r\n*2\r\n:1\r\n*2\r\n+2\r\n+NaN\r\n*2\r\n:2\r\n*2\r\n+NaN\r\n+4\r\n"
    );
    let f=b"#!lua name=tsn\nredis.register_function{function_name='tsrev',flags={'no-writes'},callback=function(KEYS) redis.setresp(3);local r=redis.call('TS.NREVRANGE',2,KEYS[1],KEYS[2],'-','+','COUNT',1);return {r[1][1],r[1][2][2].double==4 and 1 or 0} end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$3\r\ntsn\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"tsrev", b"2", b"s", b"d"]),
        b"*2\r\n:2\r\n:1\r\n"
    );
    let result = req(&[
        b"EVAL_RO",
        b"return redis.call('TS.NRANGE',2,KEYS[1],'d','-','+')",
        b"1",
        b"s",
    ]);
    assert!(
        result
            .windows(b"undeclared key".len())
            .any(|w| w == b"undeclared key"),
        "{result:?}"
    );
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_timeseries_info_projects_native_metadata_and_scope() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(
        req(&[b"TS.CREATE", b"s", b"LABELS", b"sensor", b"x"]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"TS.CREATE", b"d"]), b"+OK\r\n");
    assert_eq!(
        req(&[b"TS.CREATERULE", b"s", b"d", b"AGGREGATION", b"sum", b"10"]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"TS.ADD", b"s", b"1", b"2"]), b":1\r\n");
    let script=b"local r=redis.call('TS.INFO',KEYS[1],'DEBUG');local p={};for i=1,#r,2 do p[r[i].ok]=r[i+1] end;return {p.totalSamples,p.firstTimestamp,p.labels[1][2],p.rules[1][1],p.Chunks[1][6]}";
    assert_eq!(
        req(&[b"EVAL_RO", script, b"2", b"s", b"d"]),
        b"*5\r\n:1\r\n:1\r\n$1\r\nx\r\n$1\r\nd\r\n:1\r\n"
    );
    let f=b"#!lua name=tsinfo\nredis.register_function{function_name='info',flags={'no-writes'},callback=function(KEYS) redis.setresp(3);local r=redis.call('TS.INFO',KEYS[1]);local p={};for k,v in pairs(r.map) do p[k.ok]=v end;return {p.totalSamples,p.labels.map.sensor,p.rules.map.d[2].ok} end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$6\r\ntsinfo\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"info", b"2", b"s", b"d"]),
        b"*3\r\n:1\r\n$1\r\nx\r\n$3\r\nSUM\r\n"
    );
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_timeseries_label_queries_use_database_scope_without_relaxing_declared_keys() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(
        req(&[
            b"TS.CREATE",
            b"s",
            b"LABELS",
            b"kind",
            b"x",
            b"region",
            b"a"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(
        req(&[
            b"TS.CREATE",
            b"d",
            b"LABELS",
            b"kind",
            b"x",
            b"region",
            b"b"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('TS.QUERYINDEX','kind=x')",
            b"0"
        ]),
        b"*2\r\n$1\r\nd\r\n$1\r\ns\r\n"
    );
    let code=b"redis.call('TS.ALTER',KEYS[1],'LABELS','kind','x','region','c');return redis.call('TS.QUERYLABELS','VALUES','region','FILTER','kind=x')";
    assert_eq!(
        req(&[b"EVAL", code, b"1", b"s"]),
        b"*2\r\n$1\r\nb\r\n$1\r\nc\r\n"
    );
    let denied = req(&[b"EVAL_RO", b"return redis.call('TS.GET','d')", b"0"]);
    assert!(
        denied
            .windows(b"undeclared key".len())
            .any(|w| w == b"undeclared key"),
        "{denied:?}"
    );
    let f=b"#!lua name=tsquery\nredis.register_function{function_name='tsidx',flags={'no-writes'},callback=function() redis.setresp(3);local r=redis.call('TS.QUERYINDEX','kind=x');return r.set.d and r.set.s and 1 or 0 end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$7\r\ntsquery\r\n");
    assert_eq!(req(&[b"FCALL_RO", b"tsidx", b"0"]), b":1\r\n");
}

#[cfg(feature = "timeseries")]
#[test]
fn scripting_timeseries_value_queries_project_whole_scope_and_grouped_samples() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(
        req(&[b"TS.ADD", b"s", b"1", b"2", b"LABELS", b"kind", b"x"]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[b"TS.ADD", b"d", b"1", b"4", b"LABELS", b"kind", b"x"]),
        b":1\r\n"
    );
    let script=b"local r=redis.call('TS.MGET','FILTER','kind=x');return {r[1][1],r[1][3][2],r[2][1],r[2][3][2]}";
    assert_eq!(
        req(&[b"EVAL_RO", script, b"0"]),
        b"*4\r\n$1\r\nd\r\n+4\r\n$1\r\ns\r\n+2\r\n"
    );
    let grouped=b"local r=redis.call('TS.MRANGE','-','+','FILTER','kind=x','GROUPBY','kind','REDUCE','SUM');return r[1][3][1]";
    assert_eq!(req(&[b"EVAL_RO", grouped, b"0"]), b"*2\r\n:1\r\n+6\r\n");
    let f=b"#!lua name=tsvalues\nredis.register_function{function_name='tslast',flags={'no-writes'},callback=function() redis.setresp(3);local r=redis.call('TS.MGET','WITHLABELS','FILTER','kind=x');return {r.map.d[1].map.kind,r.map.d[2][2].double==4 and 1 or 0} end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$8\r\ntsvalues\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"tslast", b"0"]),
        b"*2\r\n$1\r\nx\r\n:1\r\n"
    );
}

#[test]
fn scripting_stream_trim_ack_and_idempotency_share_native_mutation() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let first = format!("{now}-0");
    let second = format!("{now}-1");
    let first_reply = format!("${}\r\n{}\r\n", first.len(), first);
    let second_reply = format!("${}\r\n{}\r\n", second.len(), second);
    assert_eq!(
        req(&[b"XADD", b"s", first.as_bytes(), b"f", b"v"]),
        first_reply.as_bytes()
    );
    assert_eq!(
        req(&[b"XADD", b"s", second.as_bytes(), b"f", b"v"]),
        second_reply.as_bytes()
    );
    assert_eq!(req(&[b"XGROUP", b"CREATE", b"s", b"g", b"0"]), b"+OK\r\n");
    assert!(
        req(&[
            b"XREADGROUP",
            b"GROUP",
            b"g",
            b"c",
            b"COUNT",
            b"2",
            b"STREAMS",
            b"s",
            b">"
        ])
        .starts_with(b"*1\r\n")
    );
    let code=b"redis.call('XCFGSET',KEYS[1],'IDMP-DURATION',50);redis.call('XIDMPRECORD',KEYS[1],'p','tok',ARGV[1]);return redis.call('XACK',KEYS[1],'g',ARGV[1])";
    assert_eq!(
        req(&[b"EVAL", code, b"1", b"s", first.as_bytes()]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[b"XADD", b"s", b"IDMP", b"p", b"tok", b"*", b"f", b"v"]),
        first_reply.as_bytes()
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('XNACK',KEYS[1],'g','FAIL','IDS',1,ARGV[1])",
            b"1",
            b"s",
            second.as_bytes()
        ]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('XTRIM',KEYS[1],'MAXLEN',1)",
            b"1",
            b"s"
        ]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"XLEN", b"s"]), b":1\r\n");
}

#[test]
fn scripting_stream_group_lifecycle_and_delete_share_native_mutation() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    let setup = b"redis.call('XGROUP','CREATE',KEYS[1],'g','0','MKSTREAM');return redis.call('XGROUP','CREATECONSUMER',KEYS[1],'g','c')";
    assert_eq!(req(&[b"EVAL", setup, b"1", b"s"]), b":1\r\n");
    assert_eq!(req(&[b"XADD", b"s", b"1-0", b"f", b"v"]), b"$3\r\n1-0\r\n");
    assert_eq!(req(&[b"XADD", b"s", b"2-0", b"f", b"v"]), b"$3\r\n2-0\r\n");
    assert!(
        req(&[
            b"XREADGROUP",
            b"GROUP",
            b"g",
            b"c",
            b"COUNT",
            b"2",
            b"STREAMS",
            b"s",
            b">"
        ])
        .starts_with(b"*1\r\n")
    );
    let delete = b"redis.call('XGROUP','SETID',KEYS[1],'g','$');return redis.call('XACKDEL',KEYS[1],'g','DELREF','IDS',2,'1-0','9-0')";
    assert_eq!(req(&[b"EVAL", delete, b"1", b"s"]), b"*2\r\n:1\r\n:-1\r\n");
    let trim = b"redis.call('XSETID',KEYS[1],'9-0');return redis.call('XDELEX',KEYS[1],'DELREF','IDS',1,'2-0')";
    assert_eq!(req(&[b"EVAL", trim, b"1", b"s"]), b"*1\r\n:1\r\n");
    assert_eq!(req(&[b"XLEN", b"s"]), b":0\r\n");
    let cleanup = b"redis.call('XGROUP','DELCONSUMER',KEYS[1],'g','c');return redis.call('XGROUP','DESTROY',KEYS[1],'g')";
    assert_eq!(req(&[b"EVAL", cleanup, b"1", b"s"]), b":1\r\n");
    assert_eq!(req(&[b"XINFO", b"GROUPS", b"s"]), b"*0\r\n");
}

#[test]
fn scripting_stream_ranges_project_borrowed_fields_and_preserve_snapshot() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(
        req(&[b"XADD", b"s", b"1-0", b"f", b"\0", b"f", b"second"]),
        b"$3\r\n1-0\r\n"
    );
    assert_eq!(req(&[b"XADD", b"s", b"2-0", b"f", b"v"]), b"$3\r\n2-0\r\n");
    let ordinary = req(&[b"XRANGE", b"s", b"-", b"+"]);
    let code = b"local r=redis.call('XRANGE',KEYS[1],'-','+');redis.call('XTRIM',KEYS[1],'MAXLEN',1);return r";
    assert_eq!(req(&[b"EVAL", code, b"1", b"s"]), ordinary);
    let function = b"#!lua name=rangeproof\nredis.register_function{function_name='streamrange',flags={'no-writes'},callback=function(k) return redis.call('XREVRANGE',k[1],'+','-') end}";
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", function]),
        b"$10\r\nrangeproof\r\n"
    );
    let reversed = req(&[b"XREVRANGE", b"s", b"+", b"-"]);
    assert_eq!(req(&[b"FCALL_RO", b"streamrange", b"1", b"s"]), reversed);
}

#[test]
fn scripting_pending_summary_and_range_use_native_group_results() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"XADD", b"s", b"1-0", b"f", b"v"]), b"$3\r\n1-0\r\n");
    assert_eq!(req(&[b"XGROUP", b"CREATE", b"s", b"g", b"0"]), b"+OK\r\n");
    assert!(
        req(&[b"XREADGROUP", b"GROUP", b"g", b"c", b"STREAMS", b"s", b">"]).starts_with(b"*1\r\n")
    );
    let expected = req(&[b"XPENDING", b"s", b"g"]);
    let code = b"return redis.call('XPENDING',KEYS[1],'g')";
    assert_eq!(req(&[b"EVAL_RO", code, b"1", b"s"]), expected);
    let function=b"#!lua name=pendingproof\nredis.register_function{function_name='pendingrange',flags={'no-writes'},callback=function(k) local r=redis.call('XPENDING',k[1],'g','-','+',2);return {r[1][1],r[1][2],type(r[1][3]),r[1][4]} end}";
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", function]),
        b"$12\r\npendingproof\r\n"
    );
    assert_eq!(
        req(&[b"FCALL_RO", b"pendingrange", b"1", b"s"]),
        b"*4\r\n$3\r\n1-0\r\n$1\r\nc\r\n$6\r\nnumber\r\n:1\r\n"
    );
}

#[test]
fn scripting_xread_uses_same_multi_key_snapshot_and_never_waits() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"XADD", b"s", b"1-0", b"f", b"\0"]), b"$3\r\n1-0\r\n");
    assert_eq!(req(&[b"XADD", b"t", b"2-0", b"g", b"v"]), b"$3\r\n2-0\r\n");
    let ordinary = req(&[b"XREAD", b"COUNT", b"1", b"STREAMS", b"s", b"t", b"0", b"0"]);
    let code = b"return redis.call('XREAD','BLOCK',0,'COUNT',1,'STREAMS',KEYS[1],KEYS[2],'0','0')";
    assert_eq!(req(&[b"EVAL_RO", code, b"2", b"s", b"t"]), ordinary);
    let empty = b"return redis.call('XREAD','BLOCK',0,'STREAMS',KEYS[1],'$')";
    assert_eq!(req(&[b"EVAL_RO", empty, b"1", b"s"]), b"$-1\r\n");
    let map = b"redis.setresp(3);local r=redis.call('XREAD','STREAMS',KEYS[1],KEYS[2],'0','0');return {r.map.s[1][2][2],r.map.t[1][2][2]}";
    assert_eq!(
        req(&[b"EVAL_RO", map, b"2", b"s", b"t"]),
        b"*2\r\n$1\r\n\0\r\n$1\r\nv\r\n"
    );
}

#[test]
fn scripting_group_delivery_uses_native_transaction_and_never_waits() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    for (key, id) in [(b"s".as_slice(), b"1-0".as_slice()), (b"t", b"2-0")] {
        let mut expected = b"$3\r\n".to_vec();
        expected.extend_from_slice(id);
        expected.extend_from_slice(b"\r\n");
        assert_eq!(req(&[b"XADD", key, id, b"f", b"v"]), expected);
        assert_eq!(req(&[b"XGROUP", b"CREATE", key, b"g", b"0"]), b"+OK\r\n");
    }
    let code=b"local r=redis.call('XREADGROUP','GROUP','g','c','BLOCK',0,'STREAMS',KEYS[1],KEYS[2],'>','>');return {r[1][1],r[1][2][1][1],r[2][1],r[2][2][1][1]}";
    assert_eq!(
        req(&[b"EVAL", code, b"2", b"s", b"t"]),
        b"*4\r\n$1\r\ns\r\n$3\r\n1-0\r\n$1\r\nt\r\n$3\r\n2-0\r\n"
    );
    for key in [b"s", b"t"] {
        assert!(req(&[b"XPENDING", key, b"g"]).starts_with(b"*4\r\n:1\r\n"));
    }
    let empty = b"return redis.call('XREADGROUP','GROUP','g','c','BLOCK',0,'STREAMS',KEYS[1],'>')";
    assert_eq!(req(&[b"EVAL", empty, b"1", b"s"]), b"$-1\r\n");
    let function=b"#!lua name=groupread\nredis.register_function('group_history',function(k) redis.setresp(3);local r=redis.call('XREADGROUP','GROUP','g','c','STREAMS',k[1],'0');return r.map.s[1][2][2] end)";
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", function]),
        b"$9\r\ngroupread\r\n"
    );
    assert_eq!(
        req(&[b"FCALL", b"group_history", b"1", b"s"]),
        b"$1\r\nv\r\n"
    );
}

#[test]
fn scripting_stream_claims_project_rows_and_cursor_without_resp() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"XADD", b"s", b"1-0", b"f", b"\0"]), b"$3\r\n1-0\r\n");
    assert_eq!(req(&[b"XADD", b"s", b"2-0", b"g", b"v"]), b"$3\r\n2-0\r\n");
    assert_eq!(req(&[b"XGROUP", b"CREATE", b"s", b"g", b"0"]), b"+OK\r\n");
    assert!(
        req(&[b"XREADGROUP", b"GROUP", b"g", b"c", b"STREAMS", b"s", b">"]).starts_with(b"*1\r\n")
    );
    let first = b"return redis.call('XCLAIM',KEYS[1],'g','other',0,'1-0','JUSTID')";
    assert_eq!(req(&[b"EVAL", first, b"1", b"s"]), b"*1\r\n$3\r\n1-0\r\n");
    let function=b"#!lua name=claimproof\nredis.register_function('claim_auto',function(k) local r=redis.call('XAUTOCLAIM',k[1],'g','third',0,'0-0','COUNT',1);return {r[1],r[2][1][1],r[2][1][2][2],#r[3]} end)";
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", function]),
        b"$10\r\nclaimproof\r\n"
    );
    assert_eq!(
        req(&[b"FCALL", b"claim_auto", b"1", b"s"]),
        b"*4\r\n$3\r\n2-0\r\n$3\r\n1-0\r\n$1\r\n\0\r\n:0\r\n"
    );
}

#[test]
fn scripting_xinfo_uses_native_metadata_projection() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"XADD", b"s", b"1-0", b"f", b"\0"]), b"$3\r\n1-0\r\n");
    assert_eq!(req(&[b"XGROUP", b"CREATE", b"s", b"g", b"0"]), b"+OK\r\n");
    let ordinary = req(&[b"XINFO", b"GROUPS", b"s"]);
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('XINFO','GROUPS',KEYS[1])",
            b"1",
            b"s"
        ]),
        ordinary
    );
    let code=b"redis.setresp(3);local r=redis.call('XINFO','STREAM',KEYS[1]);return {r.map.length,r.map['first-entry'][2][2]}";
    assert_eq!(
        req(&[b"EVAL_RO", code, b"1", b"s"]),
        b"*2\r\n:1\r\n$1\r\n\0\r\n"
    );
    let f=b"#!lua name=infoproof\nredis.register_function{function_name='stream_full',flags={'no-writes'},callback=function(k) redis.setresp(3);local r=redis.call('XINFO','STREAM',k[1],'FULL','COUNT',1);return {r.map.groups[1].map.name,r.map.entries[1][1]} end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$9\r\ninfoproof\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"stream_full", b"1", b"s"]),
        b"*2\r\n$1\r\ng\r\n$3\r\n1-0\r\n"
    );
}

#[test]
fn scripting_conditional_strings_and_lcs_reuse_native_replies() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"SET", b"a", b"abc"]), b"+OK\r\n");
    assert_eq!(req(&[b"SET", b"b", b"ac"]), b"+OK\r\n");
    let digest = req(&[b"DIGEST", b"a"]);
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('DIGEST',KEYS[1])",
            b"1",
            b"a"
        ]),
        digest
    );
    let idx=b"redis.setresp(3);local r=redis.call('LCS',KEYS[1],KEYS[2],'IDX','WITHMATCHLEN');return {r.map.len,#r.map.matches}";
    assert_eq!(
        req(&[b"EVAL_RO", idx, b"2", b"a", b"b"]),
        b"*2\r\n:2\r\n:2\r\n"
    );
    let compare =
        b"local h=redis.call('DIGEST',KEYS[1]);return redis.call('DELEX',KEYS[1],'IFDEQ',h)";
    assert_eq!(req(&[b"EVAL", compare, b"1", b"a"]), b":1\r\n");
    let f=b"#!lua name=incrementproof\nredis.register_function('inc_value',function(k) redis.setresp(3);local r=redis.call('INCREX',k[1],'BYFLOAT',0.25);return {r[1].double==0.25 and 1 or 0,r[2].double==0.25 and 1 or 0} end)";
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", f]),
        b"$14\r\nincrementproof\r\n"
    );
    assert_eq!(
        req(&[b"FCALL", b"inc_value", b"1", b"n"]),
        b"*2\r\n:1\r\n:1\r\n"
    );
}

#[test]
fn scripting_bitrangeintarray_uses_native_bounded_offsets() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"SET", b"bits", b"\x81\x00\xff"]), b"+OK\r\n");
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('BITRANGEINTARRAY',KEYS[1],0,-1,'BIT','LIMIT',2)",
            b"1",
            b"bits"
        ]),
        b"*2\r\n:0\r\n:7\r\n"
    );
    assert_eq!(req(&[b"SET", b"bits", &[255; 32]]), b"+OK\r\n");
    let reply = req(&[
        b"EVAL_RO",
        b"local r=redis.pcall('BITRANGEINTARRAY',KEYS[1],0,-1);return r.err and 1 or 0",
        b"1",
        b"bits",
    ]);
    assert_eq!(reply, b":1\r\n");
    assert!(req(&[b"BITRANGEINTARRAY", b"bits", b"0", b"-1"]).starts_with(b"*256\r\n"));
}

#[test]
fn scripting_container_scan_reuses_native_cursor() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"HSET", b"h", b"a", b"x", b"b", b"y"]), b":2\r\n");
    let script = b"local cur='0';local n=0;repeat local p=redis.call('HSCAN',KEYS[1],cur,'COUNT',1);cur=p[1];n=n+#p[2] until cur=='0';return n";
    assert_eq!(req(&[b"EVAL_RO", script, b"1", b"h"]), b":4\r\n");
    let f = b"#!lua name=scanproof\nredis.register_function{function_name='setscan',flags={'no-writes'},callback=function(k) redis.setresp(3);local r=redis.call('SSCAN',k[1],0,'MATCH','a*');return {r[1],r[2]} end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$9\r\nscanproof\r\n");
    assert_eq!(req(&[b"SADD", b"s", b"abc", b"xyz"]), b":2\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"setscan", b"1", b"s"]),
        b"*2\r\n$1\r\n0\r\n*1\r\n$3\r\nabc\r\n"
    );
}

#[test]
fn scripting_spop_checks_reply_before_staged_removal() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"SADD", b"s", b"a"]), b":1\r\n");
    assert_eq!(
        req(&[b"EVAL", b"return redis.call('SPOP',KEYS[1])", b"1", b"s"]),
        b"$1\r\na\r\n"
    );
    for i in 0..150 {
        assert_eq!(req(&[b"SADD", b"s", i.to_string().as_bytes()]), b":1\r\n");
    }
    let script = b"local r=redis.pcall('SPOP',KEYS[1],150);return r.err and 1 or 0";
    assert_eq!(req(&[b"EVAL", script, b"1", b"s"]), b":1\r\n");
    assert_eq!(req(&[b"SCARD", b"s"]), b":150\r\n");
    assert_eq!(
        req(&[b"EVAL", b"return #redis.call('SPOP',KEYS[1],2)", b"1", b"s"]),
        b":2\r\n"
    );
    assert_eq!(req(&[b"SCARD", b"s"]), b":148\r\n");
    let function = b"#!lua name=setpop\nredis.register_function('take',function(k,a) local r=redis.pcall('SPOP',k[1],tonumber(a[1]));return r.err and 0 or #r end)";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", function]), b"$6\r\nsetpop\r\n");
    assert_eq!(req(&[b"FCALL", b"take", b"1", b"s", b"148"]), b":0\r\n");
    assert_eq!(req(&[b"SCARD", b"s"]), b":148\r\n");
    assert_eq!(req(&[b"FCALL", b"take", b"1", b"s", b"2"]), b":2\r\n");
    assert_eq!(req(&[b"SCARD", b"s"]), b":146\r\n");
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"local r=redis.pcall('SPOP',KEYS[1],146);return r.err and 0 or #r",
            b"1",
            b"s"
        ]),
        b"+QUEUED\r\n"
    );
    assert_eq!(req(&[b"EXEC"]), b"*1\r\n:0\r\n");
    assert_eq!(req(&[b"SCARD", b"s"]), b":146\r\n");
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(
        req(&[b"EVAL", b"return #redis.call('SPOP',KEYS[1],2)", b"1", b"s"]),
        b"+QUEUED\r\n"
    );
    assert_eq!(req(&[b"EXEC"]), b"*1\r\n:2\r\n");
    assert_eq!(req(&[b"SCARD", b"s"]), b":144\r\n");
    // Ordinary SPOP uses the resident path, without the script reply cap.
    assert_eq!(
        req(&[b"SPOP", b"s", b"144"]).split(|&b| b == b'\n').next(),
        Some(b"*144\r".as_slice())
    );
    assert_eq!(req(&[b"SCARD", b"s"]), b":0\r\n");
}

#[test]
fn scripting_random_members_use_native_reply_shapes() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"HSET", b"h", b"a", b"1"]), b":1\r\n");
    assert_eq!(req(&[b"ZADD", b"z", b"2", b"a"]), b":1\r\n");
    assert_eq!(req(&[b"SADD", b"s", b"a"]), b":1\r\n");
    let f = b"#!lua name=randomproof\nredis.register_function{function_name='random_hash',flags={'no-writes'},callback=function(k) redis.setresp(3);local r=redis.call('HRANDFIELD',k[1],1,'WITHVALUES');return r[1] end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$11\r\nrandomproof\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"random_hash", b"1", b"h"]),
        b"*2\r\n$1\r\na\r\n$1\r\n1\r\n"
    );
    assert_eq!(req(&[b"EVAL_RO", b"redis.setresp(3);local r=redis.call('ZRANDMEMBER',KEYS[1],1,'WITHSCORES');return {r[1][1],r[1][2].double==2 and 1 or 0}", b"1", b"z"]), b"*2\r\n$1\r\na\r\n:1\r\n");
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('SRANDMEMBER',KEYS[1],-2)",
            b"1",
            b"s"
        ]),
        b"*2\r\n$1\r\na\r\n$1\r\na\r\n"
    );
}

#[cfg(feature = "search")]
#[test]
fn scripting_suggestion_trie_reuses_native_query_and_updates() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    let script = b"return redis.call('FT.SUGADD',KEYS[1],'hello',4,'PAYLOAD',ARGV[1])";
    assert_eq!(req(&[b"EVAL", script, b"1", b"q", b"x\x00y"]), b":1\r\n");
    let f = b"#!lua name=sugproof\nredis.register_function{function_name='sugread',flags={'no-writes'},callback=function(k) redis.setresp(3);local r=redis.call('FT.SUGGET',k[1],'he','WITHSCORES','WITHPAYLOADS');return {r[1],r[2].double>0 and 1 or 0,r[3]} end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$8\r\nsugproof\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"sugread", b"1", b"q"]),
        b"*3\r\n$5\r\nhello\r\n:1\r\n$3\r\nx\x00y\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('FT.SUGDEL',KEYS[1],'hello')",
            b"1",
            b"q"
        ]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"FT.SUGLEN", b"q"]), b":0\r\n");
}

#[test]
fn scripting_sort_uses_declared_scope_and_native_indexed_commit() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"RPUSH", b"l", b"a", b"b"]), b":2\r\n");
    assert_eq!(req(&[b"SET", b"w_a", b"2"]), b"+OK\r\n");
    assert_eq!(req(&[b"SET", b"w_b", b"1"]), b"+OK\r\n");
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('SORT_RO',KEYS[1],'BY','w_*')",
            b"3",
            b"l",
            b"w_a",
            b"w_b"
        ]),
        b"*2\r\n$1\r\nb\r\n$1\r\na\r\n"
    );
    let script =
        b"local r=redis.pcall('SORT',KEYS[1],'BY','w_*','STORE',KEYS[2]);return r.err and 1 or 0";
    assert_eq!(
        req(&[b"EVAL", script, b"3", b"l", b"dst", b"w_a"]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"EXISTS", b"dst"]), b":0\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('SORT',KEYS[1],'BY','w_*','STORE',KEYS[2])",
            b"4",
            b"l",
            b"dst",
            b"w_a",
            b"w_b"
        ]),
        b":2\r\n"
    );
    assert_eq!(
        req(&[b"LRANGE", b"dst", b"0", b"-1"]),
        b"*2\r\n$1\r\nb\r\n$1\r\na\r\n"
    );
}

#[cfg(feature = "search")]
#[test]
fn scripting_aggregate_and_cursor_project_native_results() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"d:",
            b"SCHEMA",
            b"n",
            b"NUMERIC",
            b"SORTABLE"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"HSET", b"d:1", b"n", b"1"]), b":1\r\n");
    assert_eq!(req(&[b"HSET", b"d:2", b"n", b"2"]), b":1\r\n");
    let script = b"local r=redis.call('FT.AGGREGATE','idx','*','GROUPBY',0,'REDUCE','SUM',1,'@n','AS','total');return r[2][2]";
    assert_eq!(req(&[b"EVAL_RO", script, b"0"]), b"$1\r\n3\r\n");
    let f = b"#!lua name=aggproof\nredis.register_function{function_name='cursor_aggregate',flags={'no-writes'},callback=function(k) local r=redis.call('FT.AGGREGATE','idx','*','LOAD',1,'@n','SORTBY',2,'@n','ASC','WITHCURSOR','COUNT',1);local s=redis.call('FT.CURSOR','READ','idx',r[2]);return {r[1][2][2],s[1][2][2]} end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", f]), b"$8\r\naggproof\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"cursor_aggregate", b"0"]),
        b"*2\r\n$1\r\n1\r\n$1\r\n2\r\n"
    );
}

#[test]
fn scripting_dump_restore_and_publish_use_native_effects() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut sub = server.connect();
    assert_eq!(
        request(&mut sub, RespVersion::Resp2, &[b"SUBSCRIBE", b"events"]),
        b"*3\r\n$9\r\nsubscribe\r\n$6\r\nevents\r\n:1\r\n"
    );
    assert_eq!(
        request(&mut peer, RespVersion::Resp2, &[b"SET", b"a", b"x\x00y"]),
        b"+OK\r\n"
    );
    let script=b"local d=redis.call('DUMP',KEYS[1]);redis.call('RESTORE',KEYS[2],0,d);return redis.call('PUBLISH','events','done')";
    assert_eq!(
        request(
            &mut peer,
            RespVersion::Resp2,
            &[b"EVAL", script, b"2", b"a", b"b"]
        ),
        b":1\r\n"
    );
    assert_eq!(
        request(&mut peer, RespVersion::Resp2, &[b"GET", b"b"]),
        b"$3\r\nx\x00y\r\n"
    );
}

#[test]
fn scripting_transfer_uses_native_indexed_operations_in_selected_database() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"SELECT", b"1"]), b"+OK\r\n");
    assert_eq!(req(&[b"SET", b"a", b"value"]), b"+OK\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('COPY',KEYS[1],KEYS[2],'DB',1)",
            b"2",
            b"a",
            b"b"
        ]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('RENAMENX',KEYS[1],KEYS[2])",
            b"2",
            b"b",
            b"c"
        ]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"GET", b"c"]), b"$5\r\nvalue\r\n");
    assert_eq!(req(&[b"EXISTS", b"b"]), b":0\r\n");
    assert_eq!(req(&[b"SELECT", b"0"]), b"+OK\r\n");
    assert_eq!(req(&[b"EXISTS", b"a", b"b", b"c"]), b":0\r\n");
}

#[test]
fn scripting_keyspace_metadata_uses_global_scope_without_undeclared_value_access() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"SET", b"secret", b"hidden"]), b"+OK\r\n");
    assert_eq!(req(&[b"SELECT", b"1"]), b"+OK\r\n");
    assert_eq!(req(&[b"SET", b"a", b"x"]), b"+OK\r\n");
    assert_eq!(req(&[b"RPUSH", b"b", b"y"]), b":1\r\n");
    assert_eq!(
        req(&[b"EVAL_RO", b"return redis.call('DBSIZE')", b"0"]),
        b":2\r\n"
    );
    let code=b"local r=redis.call('KEYS','*');table.sort(r);local bad=redis.pcall('GET',r[1]);return {r,bad.err and 1 or 0}";
    assert_eq!(
        req(&[b"EVAL_RO", code, b"0"]),
        b"*2\r\n*2\r\n$1\r\na\r\n$1\r\nb\r\n:1\r\n"
    );
}

#[test]
fn scripting_shard_publication_is_not_a_storage_key() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut sub = server.connect();
    assert_eq!(
        request(&mut sub, RespVersion::Resp2, &[b"SSUBSCRIBE", b"channel"]),
        b"*3\r\n$10\r\nssubscribe\r\n$7\r\nchannel\r\n:1\r\n"
    );
    assert_eq!(
        request(
            &mut peer,
            RespVersion::Resp2,
            &[
                b"EVAL",
                b"return redis.call('SPUBLISH','channel','data')",
                b"0"
            ]
        ),
        b":1\r\n"
    );
}

#[cfg(feature = "search")]
#[test]
fn scripting_hybrid_projects_shared_fusion_rows() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"idx",
            b"PREFIX",
            b"1",
            b"d:",
            b"SCHEMA",
            b"body",
            b"TEXT",
            b"v",
            b"VECTOR",
            b"FLAT",
            b"6",
            b"TYPE",
            b"FLOAT32",
            b"DIM",
            b"2",
            b"DISTANCE_METRIC",
            b"L2"
        ]),
        b"+OK\r\n"
    );
    let vector = [0, 0, 128, 63, 0, 0, 0, 0];
    assert_eq!(
        req(&[b"HSET", b"d:1", b"body", b"red", b"v", &vector]),
        b":2\r\n"
    );
    let script=b"redis.setresp(3);local r=redis.call('FT.HYBRID','idx','SEARCH','red','VSIM','@v','$vec','PARAMS',2,'vec',ARGV[1]);for k,v in pairs(r.map) do if k.ok=='total_results' then return v end end";
    assert_eq!(req(&[b"EVAL_RO", script, b"0", &vector]), b":1\r\n");
}

#[cfg(feature = "search")]
#[test]
fn scripting_legacy_document_access_preserves_declarations() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"d:",
            b"SCHEMA",
            b"t",
            b"TAG"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"HSET", b"d:1", b"t", b"x"]), b":1\r\n");
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('FT.GET','idx',KEYS[1])",
            b"1",
            b"d:1"
        ]),
        b"*2\r\n$1\r\nt\r\n$1\r\nx\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"local r=redis.pcall('FT.MGET','idx','d:1');return r.err and 1 or 0",
            b"0"
        ]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"local r=redis.call('FT.MGET','idx',KEYS[1]);return r[1][2]",
            b"1",
            b"d:1"
        ]),
        b"$1\r\nx\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL_RO",
            b"local r=redis.pcall('FT.MGET','idx',KEYS[1],'d:2');return r.err and 1 or 0",
            b"1",
            b"d:1"
        ]),
        b":1\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('FT.DEL','idx',KEYS[1])",
            b"1",
            b"d:1"
        ]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"EXISTS", b"d:1"]), b":0\r\n");
}

#[cfg(feature = "search")]
#[test]
fn scripting_search_info_uses_native_diagnostic_projection() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let index = if version == RespVersion::Resp2 {
            b"info2".as_slice()
        } else {
            b"info3".as_slice()
        };
        let prefix = if version == RespVersion::Resp2 {
            b"info2:".as_slice()
        } else {
            b"info3:".as_slice()
        };
        let doc = [prefix, b"doc"].concat();
        assert_eq!(
            req(&[
                b"FT.CREATE",
                index,
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                prefix,
                b"SCHEMA",
                b"body",
                b"TEXT"
            ]),
            b"+OK\r\n"
        );
        assert_eq!(req(&[b"HSET", &doc, b"body", b"hello"]), b":1\r\n");
        let script = b"redis.setresp(tonumber(ARGV[2]));local r=redis.call('FT.INFO',ARGV[1]);if r.map then for k,v in pairs(r.map) do if k.ok=='num_docs' then return v end end else for i=1,#r,2 do if r[i].ok=='num_docs' then return r[i+1] end end end";
        let library = [b"#!lua name=info_test\nredis.register_function{function_name='read_info',flags={'no-writes'},callback=function(KEYS,ARGV) ".as_slice(), script, b" end}"].concat();
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", &library]),
            b"$9\r\ninfo_test\r\n"
        );
        for inner in [b"2".as_slice(), b"3"] {
            assert_eq!(req(&[b"EVAL_RO", script, b"0", index, inner]), b":1\r\n");
            assert_eq!(
                req(&[b"FCALL_RO", b"read_info", b"0", index, inner]),
                b":1\r\n"
            );
            assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
            assert_eq!(
                req(&[b"EVAL_RO", script, b"0", index, inner]),
                b"+QUEUED\r\n"
            );
            assert_eq!(
                req(&[b"FCALL_RO", b"read_info", b"0", index, inner]),
                b"+QUEUED\r\n"
            );
            assert_eq!(req(&[b"EXEC"]), b"*2\r\n:1\r\n:1\r\n");
        }
        assert_eq!(req(&[b"FT.DROPINDEX", index]), b"+OK\r\n");
    }
}

#[cfg(feature = "search")]
#[test]
fn scripting_profile_projects_shared_search_aggregate_and_hybrid() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let index = if version == RespVersion::Resp2 {
            b"prof2".as_slice()
        } else {
            b"prof3".as_slice()
        };
        let prefix = [index, b":"].concat();
        let doc = [prefix.as_slice(), b"doc"].concat();
        let vector = [0, 0, 128, 63, 0, 0, 0, 0];
        assert_eq!(
            req(&[
                b"FT.CREATE",
                index,
                b"PREFIX",
                b"1",
                &prefix,
                b"SCHEMA",
                b"body",
                b"TEXT",
                b"v",
                b"VECTOR",
                b"FLAT",
                b"6",
                b"TYPE",
                b"FLOAT32",
                b"DIM",
                b"2",
                b"DISTANCE_METRIC",
                b"L2"
            ]),
            b"+OK\r\n"
        );
        assert_eq!(
            req(&[b"HSET", &doc, b"body", b"hello", b"v", &vector]),
            b":2\r\n"
        );
        let script = b"redis.setresp(tonumber(ARGV[2]));local r=redis.call('FT.PROFILE',ARGV[1],table.unpack(ARGV,3));local found,profile;if r.map then for k,v in pairs(r.map) do if k.ok=='Results' then for rk,rv in pairs(v.map) do if rk.ok=='total_results' then found=rv end end elseif k.ok=='total_results' then found=v elseif k.ok=='Profile' then profile=v end end else if ARGV[3]=='HYBRID' then found=r[2];profile=r[9] else found=r[1][1];profile=r[2] end end;return {found,type(profile)=='table' and 1 or 0}";
        let library = [b"#!lua name=profile_test\nredis.register_function{function_name='read_profile',flags={'no-writes'},callback=function(KEYS,ARGV) ".as_slice(),script,b" end}"].concat();
        assert_eq!(
            req(&[b"FUNCTION", b"LOAD", b"REPLACE", &library]),
            b"$12\r\nprofile_test\r\n"
        );
        let search: &[&[u8]] = &[b"SEARCH", b"QUERY", b"hello", b"NOCONTENT"];
        let fields: &[&[u8]] = &[
            b"SEARCH", b"LIMITED", b"QUERY", b"hello", b"RETURN", b"1", b"body",
        ];
        let aggregate: &[&[u8]] = &[
            b"AGGREGATE",
            b"QUERY",
            b"hello",
            b"GROUPBY",
            b"0",
            b"REDUCE",
            b"COUNT",
            b"0",
            b"AS",
            b"count",
        ];
        let hybrid: &[&[u8]] = &[
            b"HYBRID", b"QUERY", b"SEARCH", b"hello", b"VSIM", b"@v", b"$vec", b"PARAMS", b"2",
            b"vec", &vector,
        ];
        assert_eq!(
            req(&[
                b"EVAL_RO",
                b"local r=redis.pcall('FT.PROFILE',ARGV[1],'SEARCH','QUERY','hello','LIMIT',0,129);return r.err and 1 or 0",
                b"0",
                index
            ]),
            b":1\r\n"
        );
        assert_eq!(
            req(&[b"FT.SEARCH", index, b"hello", b"NOCONTENT"])[0],
            if version == RespVersion::Resp2 {
                b'*'
            } else {
                b'%'
            }
        );
        for inner in [b"2".as_slice(), b"3"] {
            for args in [search, fields, aggregate, hybrid] {
                let mut eval = vec![b"EVAL_RO".as_slice(), script.as_slice(), b"0", index, inner];
                eval.extend_from_slice(args);
                let mut func = vec![b"FCALL_RO".as_slice(), b"read_profile", b"0", index, inner];
                func.extend_from_slice(args);
                let expected = b"*2\r\n:1\r\n:1\r\n";
                assert_eq!(req(&eval), expected, "{:?}", args);
                assert_eq!(req(&func), expected, "{:?}", args);
                assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
                assert_eq!(req(&eval), b"+QUEUED\r\n");
                assert_eq!(req(&func), b"+QUEUED\r\n");
                assert_eq!(
                    req(&[b"EXEC"]),
                    b"*2\r\n*2\r\n:1\r\n:1\r\n*2\r\n:1\r\n:1\r\n"
                );
            }
        }
    }
}

#[cfg(feature = "search")]
#[test]
fn scripting_decorated_search_and_profile_share_the_native_projection() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    // This test verifies result projection, not the wall-clock search deadline.
    // The service timeout can be disabled, but Lua retains its own work deadline.
    // Make deadlines explicit and rerun only timed-out read-only requests, never
    // an unexpected projection. Every required result still has to match.
    fn exact(mut run: impl FnMut() -> Vec<u8>, expected: &[u8]) {
        const TIMEOUT: &[u8] = b"Timeout limit was reached";
        for attempt in 0..3 {
            let result = run();
            if result == expected {
                return;
            }
            if attempt < 2 && result.windows(TIMEOUT.len()).any(|part| part == TIMEOUT) {
                eprintln!(
                    "search projection probe exceeded its Lua deadline, retrying read-only request"
                );
                continue;
            }
            assert_eq!(result, expected);
        }
    }
    assert_eq!(
        req(&[b"CONFIG", b"SET", b"search-timeout", b"0"]),
        b"+OK\r\n"
    );
    assert_eq!(
        req(&[b"CONFIG", b"SET", b"search-on-timeout", b"fail"]),
        b"+OK\r\n"
    );
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"decorated",
            b"PREFIX",
            b"1",
            b"d:",
            b"SCORE_FIELD",
            b"score",
            b"PAYLOAD_FIELD",
            b"data",
            b"SCHEMA",
            b"body",
            b"TEXT",
            b"rank",
            b"NUMERIC",
            b"SORTABLE"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(
        req(&[
            b"HSET", b"d:a", b"body", b"hello", b"rank", b"2", b"score", b"0.5", b"data",
            b"payload"
        ]),
        b":4\r\n"
    );
    let script=b"redis.setresp(tonumber(ARGV[1]));local function pick(t,k) for a,b in pairs(t.map) do if a.ok==k then return b end end end;local args={'decorated','hello','WITHSCORES','SCORER','DOCSCORE','WITHPAYLOADS','SORTBY','rank','ASC','WITHSORTKEYS','RETURN',2,'body','rank'};local r;if ARGV[2]=='P' then table.insert(args,2,'SEARCH');table.insert(args,3,'QUERY');r=redis.call('FT.PROFILE',table.unpack(args));r=r.map and pick(r,'Results') or r[1] else r=redis.call('FT.SEARCH',table.unpack(args)) end;if r.map then local row=pick(r,'results')[1];local f=pick(row,'extra_attributes').map;return {pick(r,'total_results'),pick(row,'score').double==0.5 and 1 or 0,pick(row,'payload'),pick(row,'sortkey'),f.body,f.rank} end;local f={};for i=1,#r[6],2 do f[r[6][i]]=r[6][i+1] end;return {r[1],r[3]=='0.5' and 1 or 0,r[4],r[5],f.body,f.rank}";
    let library=[b"#!lua name=decorated_profile\nredis.register_function{function_name='decorated_read',flags={'no-writes'},callback=function(KEYS,ARGV) ".as_slice(),script,b" end}"].concat();
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", b"REPLACE", &library]),
        b"$17\r\ndecorated_profile\r\n"
    );
    for inner in [b"2".as_slice(), b"3"] {
        for mode in [b"S".as_slice(), b"P"] {
            let eval = [b"EVAL_RO".as_slice(), script, b"0", inner, mode];
            let func = [b"FCALL_RO".as_slice(), b"decorated_read", b"0", inner, mode];
            let expected =
                b"*6\r\n:1\r\n:1\r\n$7\r\npayload\r\n$2\r\n#2\r\n$5\r\nhello\r\n$1\r\n2\r\n";
            exact(|| req(&eval), expected);
            exact(|| req(&func), expected);
            exact(
                || {
                    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
                    assert_eq!(req(&eval), b"+QUEUED\r\n");
                    assert_eq!(req(&func), b"+QUEUED\r\n");
                    req(&[b"EXEC"])
                },
                &[b"*2\r\n".as_slice(), expected, expected].concat(),
            );
        }
    }
}

#[cfg(all(feature = "search", feature = "json"))]
#[test]
fn scripting_expanded_profile_preserves_native_json_nulls_and_types() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"expanded",
            b"ON",
            b"JSON",
            b"PREFIX",
            b"1",
            b"j:",
            b"SCHEMA",
            b"$.body",
            b"AS",
            b"body",
            b"TEXT"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(
        req(&[
            b"JSON.SET",
            b"j:a",
            b"$",
            br#"{"body":"hello","values":[1,null,3]}"#
        ]),
        b"+OK\r\n"
    );
    let script=b"redis.setresp(3);local function pick(t,k) for a,b in pairs(t.map) do if a.ok==k then return b end end end;local r=redis.call('FT.PROFILE','expanded','SEARCH','QUERY','hello','RETURN',3,'$.values[*]','AS','values','FORMAT','EXPAND','DIALECT',3);local a=pick(pick(pick(r,'Results'),'results')[1],'extra_attributes').map.values;return {a[1],a[2]==nil and 1 or 0,a[3]}";
    assert_eq!(
        req(&[b"EVAL_RO", script, b"0"]),
        b"*3\r\n:1\r\n:1\r\n:3\r\n"
    );
}

#[test]
fn scripting_oom_uses_native_command_pressure_and_explicit_policy() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    assert_eq!(req(&[b"SET", b"oom:key", b"before"]), b"+OK\r\n");
    let library=b"#!lua name=oom_test\nredis.register_function('oom_plain',function(KEYS) return redis.call('SET',KEYS[1],'plain') end);redis.register_function{function_name='oom_allowed',flags={'allow-oom'},callback=function(KEYS) return redis.call('SET',KEYS[1],'allowed') end};redis.register_function{function_name='oom_reader',flags={'no-writes'},callback=function(KEYS) return redis.call('GET',KEYS[1]) end}";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", library]), b"$8\r\noom_test\r\n");
    let allowed = b"#!lua flags=allow-oom\nreturn redis.call('SET',KEYS[1],'allowed')";
    let hash = req(&[b"SCRIPT", b"LOAD", allowed]);
    assert!(hash.starts_with(b"$40\r\n"));
    let digest = &hash[5..45];
    let legacy = b"return redis.call('SET',KEYS[1],'legacy')";
    let declared = b"#!lua\nreturn redis.call('SET',KEYS[1],'declared')";
    assert_eq!(
        req(&[b"CONFIG", b"SET", b"maxmemory-policy", b"noeviction"]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"CONFIG", b"SET", b"maxmemory", b"1"]), b"+OK\r\n");
    assert!(req(&[b"SET", b"oom:key", b"bad"]).starts_with(b"-OOM "));
    assert!(req(&[b"EVAL", legacy, b"1", b"oom:key"]).starts_with(b"-OOM "));
    assert!(req(&[b"EVAL", declared, b"1", b"oom:key"]).starts_with(b"-OOM "));
    assert!(req(&[b"FCALL", b"oom_plain", b"1", b"oom:key"]).starts_with(b"-OOM "));
    assert_eq!(
        req(&[b"FCALL_RO", b"oom_reader", b"1", b"oom:key"]),
        b"$6\r\nbefore\r\n"
    );
    assert_eq!(req(&[b"EVAL_RO", b"return 7", b"0"]), b":7\r\n");
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert!(req(&[b"EVAL", declared, b"1", b"oom:key"]).starts_with(b"-OOM "));
    assert!(req(&[b"EXEC"]).starts_with(b"-EXECABORT "));
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(req(&[b"EVAL", legacy, b"1", b"oom:key"]), b"+QUEUED\r\n");
    assert!(req(&[b"EXEC"]).starts_with(b"*1\r\n-OOM "));
    assert_eq!(req(&[b"GET", b"oom:key"]), b"$6\r\nbefore\r\n");
    assert_eq!(req(&[b"EVALSHA", digest, b"1", b"oom:key"]), b"+OK\r\n");
    assert_eq!(req(&[b"GET", b"oom:key"]), b"$7\r\nallowed\r\n");
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(
        req(&[b"FCALL", b"oom_allowed", b"1", b"oom:key"]),
        b"+QUEUED\r\n"
    );
    assert_eq!(req(&[b"EXEC"]), b"*1\r\n+OK\r\n");
    // Once a legacy script has performed a non-growing write, retain the
    // already-started script's write semantics rather than stop mid-turn.
    assert_eq!(
        req(&[
            b"EVAL",
            b"redis.call('DEL',KEYS[1]);return redis.call('SET',KEYS[1],'after')",
            b"1",
            b"oom:key"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"GET", b"oom:key"]), b"$5\r\nafter\r\n");
    assert_eq!(req(&[b"CONFIG", b"SET", b"maxmemory", b"0"]), b"+OK\r\n");
    assert_eq!(req(&[b"EVAL", legacy, b"1", b"oom:key"]), b"+OK\r\n");
    assert_eq!(req(&[b"FCALL", b"oom_plain", b"1", b"oom:key"]), b"+OK\r\n");
}

#[cfg(feature = "replication")]
#[test]
fn scripting_allow_stale_admits_computation_but_not_stale_data() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    let math = b"#!lua flags=no-writes,allow-stale\nreturn 7";
    let read=b"#!lua flags=no-writes,allow-stale\nlocal e=redis.pcall('GET',KEYS[1]);return e.err and 1 or 0";
    let plain = b"#!lua flags=no-writes\nreturn 7";
    let library=b"#!lua name=stale_test\nredis.register_function{function_name='stale_math',flags={'no-writes','allow-stale'},callback=function() return 7 end};redis.register_function{function_name='stale_read',flags={'no-writes','allow-stale'},callback=function(KEYS) local e=redis.pcall('GET',KEYS[1]);return e.err and 1 or 0 end};redis.register_function{function_name='stale_plain',flags={'no-writes'},callback=function() return 7 end}";
    assert_eq!(req(&[b"SET", b"stale:key", b"before"]), b"+OK\r\n");
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", library]),
        b"$10\r\nstale_test\r\n"
    );
    let hash = req(&[b"SCRIPT", b"LOAD", math]);
    assert!(hash.starts_with(b"$40\r\n"));
    let digest = &hash[5..45];
    assert_eq!(
        req(&[b"CONFIG", b"SET", b"replica-serve-stale-data", b"no"]),
        b"+OK\r\n"
    );
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
        .to_string();
    assert_eq!(
        req(&[b"REPLICAOF", b"127.0.0.1", port.as_bytes()]),
        b"+OK\r\n"
    );
    assert!(req(&[b"GET", b"stale:key"]).starts_with(b"-MASTERDOWN "));
    assert!(req(&[b"EVAL_RO", plain, b"0"]).starts_with(b"-MASTERDOWN "));
    assert!(req(&[b"FCALL_RO", b"stale_plain", b"0"]).starts_with(b"-MASTERDOWN "));
    assert_eq!(req(&[b"EVAL", math, b"0"]), b":7\r\n");
    assert_eq!(req(&[b"EVALSHA_RO", digest, b"0"]), b":7\r\n");
    assert_eq!(req(&[b"FCALL", b"stale_math", b"0"]), b":7\r\n");
    assert_eq!(req(&[b"EVAL_RO", read, b"1", b"stale:key"]), b":1\r\n");
    assert_eq!(
        req(&[b"FCALL_RO", b"stale_read", b"1", b"stale:key"]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(req(&[b"EVAL_RO", math, b"0"]), b"+QUEUED\r\n");
    assert_eq!(req(&[b"FCALL_RO", b"stale_math", b"0"]), b"+QUEUED\r\n");
    assert_eq!(req(&[b"EXEC"]), b"*2\r\n:7\r\n:7\r\n");
    assert_eq!(req(&[b"REPLICAOF", b"NO", b"ONE"]), b"+OK\r\n");
    assert_eq!(req(&[b"GET", b"stale:key"]), b"$6\r\nbefore\r\n");
}

#[test]
fn scripting_recognizes_cross_slot_flag_without_relaxing_declared_keys() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let math = b"#!lua flags=allow-cross-slot-keys\nreturn 7";
    let library=b"#!lua name=cross_test\nredis.register_function{function_name='cross_math',flags={'allow-cross-slot-keys'},callback=function() return 7 end}";
    assert_eq!(req(&[b"EVAL", math, b"0"]), b":7\r\n");
    assert_eq!(
        req(&[b"FUNCTION", b"LOAD", library]),
        b"$10\r\ncross_test\r\n"
    );
    assert_eq!(req(&[b"FCALL", b"cross_math", b"0"]), b":7\r\n");
    let undeclared=b"#!lua flags=allow-cross-slot-keys\nlocal r=redis.pcall('GET',ARGV[1]);return r.err and 1 or 0";
    assert_eq!(req(&[b"EVAL", undeclared, b"0", b"private"]), b":1\r\n");
}

#[test]
fn scripting_bless_reuses_native_eviction_metadata() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(req(&[b"SET", b"k", b"v"]), b"+OK\r\n");
    let code =
        b"return {redis.call('BLESS','SET',KEYS[1],'NO-EVICT'),redis.call('BLESS','GET',KEYS[1])}";
    assert_eq!(
        req(&[b"EVAL", code, b"1", b"k"]),
        b"*2\r\n:1\r\n*1\r\n$8\r\nNO-EVICT\r\n"
    );
    assert_eq!(req(&[b"BLESS", b"GET", b"k"]), b"*1\r\n$8\r\nNO-EVICT\r\n");
    let clear = b"return redis.call('BLESS','CLEAR',KEYS[1],'NO-EVICT')";
    assert!(req(&[b"EVAL_RO", clear, b"1", b"k"]).starts_with(b"-"));
    assert_eq!(req(&[b"BLESS", b"GET", b"k"]), b"*1\r\n$8\r\nNO-EVICT\r\n");
    let scan = b"local p=redis.call('BLESS','SCAN',0,'NO-EVICT'); return p[2]";
    assert_eq!(req(&[b"EVAL_RO", scan, b"1", b"k"]), b"*1\r\n$1\r\nk\r\n");
    assert!(req(&[b"EVAL", b"return redis.call('BLESS','GET','k')", b"0"]).starts_with(b"-"));
    assert_eq!(req(&[b"SET", b"other", b"hidden"]), b"+OK\r\n");
    assert!(req(&[b"EVAL_RO", scan, b"1", b"k"]).starts_with(b"-"));
    assert_eq!(req(&[b"DEL", b"other"]), b":1\r\n");
    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(req(&[b"EVAL", clear, b"1", b"k"]), b"+QUEUED\r\n");
    assert_eq!(req(&[b"EXEC"]), b"*1\r\n:1\r\n");
    assert_eq!(req(&[b"BLESS", b"GET", b"k"]), b"*0\r\n");
    assert_eq!(req(&[b"GET", b"k"]), b"$1\r\nv\r\n");
}

#[cfg(feature = "json")]
#[test]
fn scripting_json_debug_uses_native_bounded_size_projection() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |a: &[&[u8]]| request(&mut peer, RespVersion::Resp2, a);
    assert_eq!(
        req(&[b"JSON.SET", b"j", b"$", br#"{"a":[1,2,3]}"#]),
        b"+OK\r\n"
    );
    for path in [b".".as_slice(), b"$.a[*]"] {
        let expected = req(&[b"JSON.DEBUG", b"MEMORY", b"j", path]);
        assert!(!expected.starts_with(b"-"));
        assert_eq!(
            req(&[
                b"EVAL_RO",
                b"return redis.call('JSON.DEBUG','MEMORY',KEYS[1],ARGV[1])",
                b"1",
                b"j",
                path
            ]),
            expected
        );
    }
    assert!(
        req(&[
            b"EVAL_RO",
            b"return redis.call('JSON.DEBUG','MEMORY','j')",
            b"0"
        ])
        .starts_with(b"-")
    );
}

#[test]
fn scripting_sorted_rank_direct_and_typed_paths_match() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        let key = b"rank:shared";
        req(&[b"DEL", key]);
        let members: Vec<_> = (0..256).map(|i| format!("member-{i:03}")).collect();
        let mut add = vec![b"ZADD".as_slice(), key];
        for member in &members {
            add.extend([b"1".as_slice(), member.as_bytes()]);
        }
        assert_eq!(req(&add), b":256\r\n");
        // Exercise forward/backward cursors, near/far seek plans, and empty ranges.
        for (start, end) in [
            (b"0".as_slice(), b"3".as_slice()),
            (b"-4", b"-1"),
            (b"252", b"300"),
            (b"5", b"4"),
        ] {
            for name in [b"ZRANGE".as_slice(), b"ZREVRANGE"] {
                let normal = req(&[name, key, start, end]);
                let lua = req(&[
                    b"EVAL_RO",
                    b"return redis.call(ARGV[1],KEYS[1],ARGV[2],ARGV[3])",
                    b"1",
                    key,
                    name,
                    start,
                    end,
                ]);
                assert_eq!(normal, lua, "{name:?} {start:?} {end:?}");
            }
        }
        assert_eq!(
            req(&[b"ZRANGESTORE", b"rank:dest", key, b"-4", b"-1"]),
            b":4\r\n"
        );
        assert_eq!(
            req(&[b"ZRANGE", b"rank:dest", b"0", b"-1"]),
            req(&[b"ZRANGE", key, b"-4", b"-1"])
        );
    }
}

#[cfg(feature = "json")]
#[test]
fn scripting_dynamic_json_edits_share_native_projection_and_budget() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let doc = br#"{"rows":[{"n":1,"a":[1,2]},{"n":2,"a":[3,4]},{"n":3,"a":[6]}]}"#;
    assert_eq!(req(&[b"JSON.SET", b"doc", b"$", doc]), b"+OK\r\n");
    let incr = b"return redis.call('JSON.NUMINCRBY',KEYS[1],'$.rows[*].n','1')";
    assert_eq!(req(&[b"EVAL", incr, b"1", b"doc"]), b"$7\r\n[2,3,4]\r\n");
    let append = b"return redis.call('JSON.ARRAPPEND',KEYS[1],'$.rows[*].a','5')";
    assert_eq!(
        req(&[b"EVAL", append, b"1", b"doc"]),
        b"*3\r\n:3\r\n:3\r\n:2\r\n"
    );
    let pop = b"return redis.call('JSON.ARRPOP',KEYS[1],'$.rows[*].a')";
    assert_eq!(
        req(&[b"EVAL", pop, b"1", b"doc"]),
        b"*3\r\n$1\r\n5\r\n$1\r\n5\r\n$1\r\n5\r\n"
    );
    let before = req(&[b"JSON.GET", b"doc"]);
    let huge = format!("\"{}\"", "x".repeat(400_000));
    let deny = b"return redis.pcall('JSON.ARRAPPEND',KEYS[1],'$.rows[*].a',ARGV[1]).err";
    let reply = req(&[b"EVAL", deny, b"1", b"doc", huge.as_bytes()]);
    assert!(
        reply
            .windows(b"value exceeds budget".len())
            .any(|w| w == b"value exceeds budget"),
        "{reply:?}"
    );
    assert_eq!(req(&[b"JSON.GET", b"doc"]), before);
    let many = serde_json::json!({"rows":vec![vec![0]; 160]}).to_string();
    assert_eq!(
        req(&[b"JSON.SET", b"doc", b"$", many.as_bytes()]),
        b"+OK\r\n"
    );
    let before = req(&[b"JSON.GET", b"doc"]);
    let reject = b"return redis.pcall('JSON.ARRAPPEND',KEYS[1],'$.rows[*]','1').err";
    let reply = req(&[b"EVAL", reject, b"1", b"doc"]);
    assert!(
        reply
            .windows(b"mutation exceeds work budget".len())
            .any(|w| w == b"mutation exceeds work budget"),
        "{reply:?}"
    );
    assert_eq!(req(&[b"JSON.GET", b"doc"]), before);
    let many = serde_json::json!({"rows":vec![true; 160]}).to_string();
    assert_eq!(
        req(&[b"JSON.SET", b"doc", b"$", many.as_bytes()]),
        b"+OK\r\n"
    );
    let before = req(&[b"JSON.GET", b"doc"]);
    let reject = b"return redis.pcall('JSON.TOGGLE',KEYS[1],'$.rows[*]').err";
    let reply = req(&[b"EVAL", reject, b"1", b"doc"]);
    assert!(
        reply
            .windows(b"reply exceeds budget".len())
            .any(|w| w == b"reply exceeds budget"),
        "{reply:?}"
    );
    assert_eq!(req(&[b"JSON.GET", b"doc"]), before);
}
