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
fn busy_scripts_let_watch_observe_only_later_mutations_and_remain_killable() {
    let store = ByteStore::new(4);
    let service = EmbeddedCommands::memory(&store);
    let mut control = service.connect(RespVersion::Resp2);
    control
        .command(&[b"CONFIG", b"SET", b"lua-time-limit", b"10"])
        .unwrap();
    for (before, after, dirty) in [
        ("redis.call('SET',KEYS[1],'same');", "", false),
        ("", "redis.call('SET',KEYS[1],'same');", true),
    ] {
        control.command(&[b"SET", b"key", b"same"]).unwrap();
        let source = format!(
            "{before}local until_at=os.clock()+0.15;repeat until os.clock()>=until_at;{after}return 42"
        );
        std::thread::scope(|threads| {
            let script = threads.spawn(|| {
                service
                    .connect(RespVersion::Resp2)
                    .command(&[b"EVAL", source.as_bytes(), b"1", b"key"])
                    .unwrap()
            });
            loop {
                let reply = control.command(&[b"PING"]).unwrap();
                if reply.starts_with(b"-BUSY ") {
                    break;
                }
                assert!(!script.is_finished(), "script never entered BUSY");
            }
            assert_eq!(control.command(&[b"WATCH", b"key"]).unwrap(), b"+OK\r\n");
            assert_eq!(script.join().unwrap(), b":42\r\n");
        });
        assert_eq!(control.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(control.command(&[b"PING"]).unwrap(), b"+QUEUED\r\n");
        assert_eq!(
            control.command(&[b"EXEC"]).unwrap(),
            if dirty {
                b"*-1\r\n".as_slice()
            } else {
                b"*1\r\n+PONG\r\n".as_slice()
            }
        );
    }
    std::thread::scope(|threads| {
        let script = threads.spawn(|| {
            service
                .connect(RespVersion::Resp2)
                .command(&[
                    b"EVAL",
                    b"local until_at=os.clock()+1;repeat until os.clock()>=until_at;return 7",
                    b"0",
                ])
                .unwrap()
        });
        loop {
            let reply = control.command(&[b"PING"]).unwrap();
            if reply.starts_with(b"-BUSY ") {
                break;
            }
            assert!(!script.is_finished(), "script never entered BUSY");
        }
        assert_eq!(control.command(&[b"SCRIPT", b"KILL"]).unwrap(), b"+OK\r\n");
        assert!(
            script
                .join()
                .unwrap()
                .starts_with(b"-ERR Script killed by user with SCRIPT KILL")
        );
    });
    assert_eq!(control.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
}
