use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn function_state_and_cached_callbacks_move_between_workers() {
    let store = ByteStore::new(4);
    let service = EmbeddedCommands::memory(&store);
    let library = b"#!lua name=shared\nlocal count=0;local call;local co;redis.register_function('shared',function() count=count+1;if not call then call=redis.call;co=coroutine.create(function() for i=1,129 do coroutine.yield(i) end end) end;local ok,n=coroutine.resume(co);local scratch={};for i=1,40 do scratch[i]={i,string.rep('x',80)} end;collectgarbage();return {count,call('PING'),ok,n} end)";
    assert_eq!(
        service
            .connect(RespVersion::Resp2)
            .command(&[b"FUNCTION", b"LOAD", library])
            .unwrap(),
        b"$6\r\nshared\r\n"
    );
    let mut replies = std::thread::scope(|scope| {
        (0..8)
            .map(|_| {
                scope.spawn(|| {
                    let mut connection = service.connect(RespVersion::Resp2);
                    (0..16)
                        .map(|_| connection.command(&[b"FCALL", b"shared", b"0"]).unwrap())
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    let mut expected = (1..=128)
        .map(|n| format!("*4\r\n:{n}\r\n+PONG\r\n:1\r\n:{n}\r\n").into_bytes())
        .collect::<Vec<_>>();
    replies.sort();
    expected.sort();
    assert_eq!(replies, expected);
    assert_eq!(
        service
            .connect(RespVersion::Resp2)
            .command(&[b"FCALL", b"shared", b"0"])
            .unwrap(),
        b"*4\r\n:129\r\n+PONG\r\n:1\r\n:129\r\n"
    );
}

#[test]
fn script_and_function_settings_share_only_their_own_lifecycle() {
    let store = ByteStore::new(4);
    let service = EmbeddedCommands::memory(&store);
    let mut a = service.connect(RespVersion::Resp2);
    let mut b = service.connect(RespVersion::Resp3);
    assert_eq!(
        a.command(&[b"EVAL", b"return cjson.encode_number_precision(6)", b"0"])
            .unwrap(),
        b":6\r\n"
    );
    assert_eq!(
        b.command(&[b"EVAL", b"return cjson.encode_number_precision()", b"0"])
            .unwrap(),
        b":6\r\n"
    );
    let library = b"#!lua name=settings\nredis.register_function('settings',function(keys,args) if args[1] then cjson.encode_number_precision(tonumber(args[1])) end;return cjson.encode_number_precision() end)";
    assert_eq!(
        a.command(&[b"FUNCTION", b"LOAD", library]).unwrap(),
        b"$8\r\nsettings\r\n"
    );
    assert_eq!(
        b.command(&[b"FCALL", b"settings", b"0"]).unwrap(),
        b":14\r\n"
    );
    assert_eq!(
        b.command(&[b"FCALL", b"settings", b"0", b"4"]).unwrap(),
        b":4\r\n"
    );
    assert_eq!(a.command(&[b"SCRIPT", b"FLUSH"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        b.command(&[b"EVAL", b"return cjson.encode_number_precision()", b"0"])
            .unwrap(),
        b":14\r\n"
    );
    assert_eq!(
        a.command(&[b"FCALL", b"settings", b"0"]).unwrap(),
        b":4\r\n"
    );
    assert_eq!(b.command(&[b"FUNCTION", b"FLUSH"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        a.command(&[b"FUNCTION", b"LOAD", library]).unwrap(),
        b"$8\r\nsettings\r\n"
    );
    assert_eq!(
        b.command(&[b"FCALL", b"settings", b"0"]).unwrap(),
        b":14\r\n"
    );
}

#[test]
fn lua51_constants_preserve_first_zero_sign_per_function() {
    let store = ByteStore::new(2);
    let service = EmbeddedCommands::memory(&store);
    let mut connection = service.connect(RespVersion::Resp2);
    for (source, json) in [
        ("return cjson.encode({0.0,-0.0})", "[0,0]"),
        ("return cjson.encode({-0.0,0.0})", "[-0,-0]"),
        ("return cjson.encode(-0.0)", "-0"),
        (
            "local f=function() return -0.0 end;return cjson.encode({0.0,f()})",
            "[0,-0]",
        ),
    ] {
        assert_eq!(
            connection
                .command(&[b"EVAL", source.as_bytes(), b"0"])
                .unwrap(),
            format!("${}\r\n{json}\r\n", json.len()).as_bytes()
        );
    }
}

#[test]
fn lua_collection_at_its_quota_preserves_weak_tables_and_suspended_upvalues() {
    let runtime = omnilua::LuaRuntime::with_hooks_versioned(
        omnilua::HostHooks::default(),
        omnilua::LuaVersion::V51,
    )
    .unwrap();
    let heap = runtime.state().global().heap.clone();
    let lua = runtime.into_lua();
    lua.load(
        "collectgarbage('stop'); weak=setmetatable({}, {__mode='kv'}); \
         keep={tag=42};weak[keep]=keep;for i=1,1000 do local v={i};weak[v]=v end; \
         strings=setmetatable({}, {__mode='v'});for i=1,20000 do strings[i]='same' end; \
         local co=coroutine.create(function() local data={42}; \
         retained=function() return data[1] end;coroutine.yield() end);coroutine.resume(co)",
    )
    .exec()
    .unwrap();
    let ceiling = heap.memory_used();
    heap.set_memory_limit(Some(ceiling));
    lua.gc_collect();
    assert!(heap.memory_used() < ceiling);
    assert_eq!(
        lua.load("local n=0;for k,v in pairs(weak) do n=n+1 end;return n,#strings,retained()")
            .eval::<(i64, i64, i64)>()
            .unwrap(),
        (1, 20000, 42)
    );
    lua.gc_collect();
    assert!(heap.memory_used() <= ceiling);
}

#[test]
fn lua_command_arguments_preserve_binary_aliases_numbers_and_atomic_errors() {
    let store = ByteStore::new(4);
    let service = EmbeddedCommands::memory(&store);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut connection = service.connect(version);
        for size in [0, 1, 31, 4096, 65537] {
            let value: Vec<_> = (0..size).map(|n| (n % 256) as u8).collect();
            assert_eq!(
                connection
                    .command(&[
                        b"EVAL",
                        b"local value=ARGV[1];collectgarbage();redis.call('MSET',KEYS[1],value,KEYS[2],value,KEYS[3],value);return #value",
                        b"3", b"argument-a", b"argument-b", b"argument-c", &value,
                    ])
                    .unwrap(),
                format!(":{size}\r\n").as_bytes()
            );
            let mut expected = format!("${size}\r\n").into_bytes();
            expected.extend_from_slice(&value);
            expected.extend_from_slice(b"\r\n");
            for key in [b"argument-a", b"argument-b", b"argument-c"] {
                assert_eq!(connection.command(&[b"GET", key]).unwrap(), expected);
            }
        }
        assert_eq!(
            connection.command(&[
                b"EVAL",
                b"for _,n in ipairs({-0.0,0.0,1.25,-17,1/0,-1/0,0/0,9007199254740992}) do local expected=tostring(n);redis.call('SET',KEYS[1],n);assert(redis.call('GET',KEYS[1])==expected) end;return 8",
                b"1", b"numeric-argument",
            ]).unwrap(),
            b":8\r\n"
        );
        assert_eq!(
            connection
                .command(&[b"SET", b"argument-keep", b"before"])
                .unwrap(),
            b"+OK\r\n"
        );
        // Argument conversion fails before redis.pcall can protect a native
        // command reply. Catch the Lua error and still verify no partial MSET.
        let reply = connection.command(&[
            b"EVAL",
            b"local ok,err=pcall(redis.pcall,'MSET',KEYS[1],'after',KEYS[2],{});assert(not ok and type(err)=='string' and string.find(err,'ERR Lua redis lib command arguments must be strings or integers',1,true));collectgarbage();return redis.call('GET',KEYS[1])",
            b"2", b"argument-keep", b"argument-invalid",
        ]).unwrap();
        assert_eq!(reply, b"$6\r\nbefore\r\n");
        assert_eq!(
            connection
                .command(&[b"EXISTS", b"argument-invalid"])
                .unwrap(),
            b":0\r\n"
        );
    }
}

#[test]
fn lua_command_arguments_cannot_escape_the_existing_memory_budget() {
    let store = ByteStore::new(4);
    let service = EmbeddedCommands::memory(&store);
    let mut connection = service.connect(RespVersion::Resp2);
    assert_eq!(
        connection
            .command(&[b"SET", b"quota-keep", b"before"])
            .unwrap(),
        b"+OK\r\n"
    );
    // Aliasing one Lua string does not duplicate its GC allocation, but the
    // command's two owned value spans still have to fit the same 64 MiB budget.
    let reply = connection.command(&[
        b"EVAL",
        b"local value=string.rep('x',24*1024*1024);return redis.call('MSET',KEYS[1],value,KEYS[2],value)",
        b"2", b"quota-keep", b"quota-new",
    ]).unwrap();
    assert!(reply.starts_with(b"-ERR "), "{reply:?}");
    assert!(
        String::from_utf8_lossy(&reply)
            .to_ascii_lowercase()
            .contains("memory")
    );
    assert_eq!(
        connection.command(&[b"GET", b"quota-keep"]).unwrap(),
        b"$6\r\nbefore\r\n"
    );
    assert_eq!(
        connection.command(&[b"EXISTS", b"quota-new"]).unwrap(),
        b":0\r\n"
    );
    assert_eq!(
        connection
            .command(&[b"EVAL", b"return redis.call('PING')", b"0"])
            .unwrap(),
        b"+PONG\r\n"
    );
}
