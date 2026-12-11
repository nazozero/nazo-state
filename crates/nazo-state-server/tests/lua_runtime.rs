use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[path = "support/cache_embedded.rs"]
mod cache_contract;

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

mod evalsha_identity {
    use super::*;
    use sha1::{Digest, Sha1};

    const NOSCRIPT: &[u8] = b"-NOSCRIPT No matching script. Please use EVAL.\r\n";

    fn digest(source: &[u8]) -> String {
        format!("{:x}", Sha1::digest(source))
    }

    fn bulk(value: &[u8]) -> Vec<u8> {
        let mut out = format!("${}\r\n", value.len()).into_bytes();
        out.extend_from_slice(value);
        out.extend_from_slice(b"\r\n");
        out
    }

    fn spellings(hash: &str) -> [Vec<u8>; 3] {
        [
            hash.as_bytes().to_vec(),
            hash.to_ascii_uppercase().into_bytes(),
            hash.bytes()
                .enumerate()
                .map(|(index, byte)| {
                    if index % 2 == 0 {
                        byte.to_ascii_uppercase()
                    } else {
                        byte
                    }
                })
                .collect(),
        ]
    }

    #[test]
    fn cached_script_identity_matches_eval_for_all_sha_spellings() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let store = ByteStore::new(4);
            let service = EmbeddedCommands::memory(&store);
            let mut connection = service.connect(version);
            let source =
                b"#!lua flags=no-writes\nreturn {KEYS[1],ARGV[1],redis.call('GET',KEYS[1])}";
            let hash = digest(source);
            let key = b"identity:key\0\xff";
            let argument = b"argument\0\xff";
            let value = b"stored\0\xff";
            assert_eq!(
                connection.command(&[b"SET", key, value]).unwrap(),
                b"+OK\r\n"
            );
            assert_eq!(
                connection.command(&[b"SCRIPT", b"LOAD", source]).unwrap(),
                bulk(hash.as_bytes())
            );
            let mut expected = b"*3\r\n".to_vec();
            for field in [key.as_slice(), argument.as_slice(), value.as_slice()] {
                expected.extend(bulk(field));
            }
            for verb in [
                b"EVALSHA".as_slice(),
                b"EVALSHA_RO",
                b"eVaLsHa",
                b"eVaLsHa_Ro",
            ] {
                for spelling in spellings(&hash) {
                    assert_eq!(
                        connection
                            .command(&[verb, &spelling, b"1", key, argument])
                            .unwrap(),
                        expected
                    );
                }
            }

            // Distinct sources keep distinct complete-source identities, even
            // with a stripped flags header or an error in a nested function.
            for source in [
                b"local function fail()\n error('identity-one')\nend\nfail()".as_slice(),
                b"#!lua flags=no-writes\nlocal function fail()\n error('identity-two')\nend\nfail()",
            ] {
                let hash = digest(source);
                let expected = connection.command(&[b"EVAL", source, b"0"]).unwrap();
                assert!(expected.starts_with(b"-ERR "), "{expected:?}");
                assert!(String::from_utf8_lossy(&expected)
                    .contains(&format!("script: {hash}, on @user_script:")));
                for verb in [b"EVALSHA".as_slice(), b"EVALSHA_RO"] {
                    for spelling in spellings(&hash) {
                        assert_eq!(
                            connection.command(&[verb, &spelling, b"0"]).unwrap(),
                            expected
                        );
                    }
                }
            }

            let source = b"redis.call('INCR',KEYS[1]);error('identity-write')";
            let hash = digest(source);
            let expected = connection
                .command(&[b"EVAL", source, b"1", b"identity-counter"])
                .unwrap();
            assert!(expected.starts_with(b"-ERR "), "{expected:?}");
            assert!(
                String::from_utf8_lossy(&expected)
                    .contains(&format!("script: {hash}, on @user_script:"))
            );
            assert_eq!(
                connection
                    .command(&[
                        b"EVALSHA",
                        hash.to_ascii_uppercase().as_bytes(),
                        b"1",
                        b"identity-counter"
                    ])
                    .unwrap(),
                expected
            );
            assert_eq!(
                connection.command(&[b"GET", b"identity-counter"]).unwrap(),
                b"$1\r\n2\r\n"
            );
            let denied = connection
                .command(&[b"EVAL_RO", source, b"1", b"identity-counter"])
                .unwrap();
            assert!(denied.starts_with(b"-ERR "), "{denied:?}");
            for spelling in spellings(&hash) {
                assert_eq!(
                    connection
                        .command(&[b"EVALSHA_RO", &spelling, b"1", b"identity-counter"])
                        .unwrap(),
                    denied
                );
            }
            assert_eq!(
                connection.command(&[b"GET", b"identity-counter"]).unwrap(),
                b"$1\r\n2\r\n"
            );

            let invalid = b"local incomplete =";
            assert!(
                connection
                    .command(&[b"EVAL", invalid, b"0"])
                    .unwrap()
                    .starts_with(b"-ERR Error compiling script (new function): ")
            );
            for spelling in spellings(&digest(invalid)) {
                assert_eq!(
                    connection.command(&[b"EVALSHA", &spelling, b"0"]).unwrap(),
                    NOSCRIPT
                );
            }
            for unknown in [
                b"".as_slice(),
                b"not-a-sha",
                b"\xff",
                b"0000000000000000000000000000000000000000",
            ] {
                assert_eq!(
                    connection.command(&[b"EVALSHA", unknown, b"0"]).unwrap(),
                    NOSCRIPT
                );
            }
        }
    }

    #[test]
    fn evalsha_hits_preserve_eval_lru_pins_and_script_flush() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let store = ByteStore::new(4);
            let service = EmbeddedCommands::memory(&store);
            let mut connection = service.connect(version);
            let pinned = b"return 'explicitly-pinned'";
            let pinned_hash = digest(pinned);
            assert_eq!(
                connection.command(&[b"SCRIPT", b"LOAD", pinned]).unwrap(),
                bulk(pinned_hash.as_bytes())
            );
            let sources: Vec<_> = (0..503).map(|n| format!("return {n}")).collect();
            let hashes: Vec<_> = sources
                .iter()
                .map(|source| digest(source.as_bytes()))
                .collect();
            for (number, source) in sources.iter().take(500).enumerate() {
                assert_eq!(
                    connection
                        .command(&[b"EVAL", source.as_bytes(), b"0"])
                        .unwrap(),
                    format!(":{number}\r\n").as_bytes()
                );
            }
            assert_eq!(
                connection
                    .command(&[b"EVALSHA", hashes[0].to_ascii_uppercase().as_bytes(), b"0"])
                    .unwrap(),
                b":0\r\n"
            );
            assert_eq!(
                connection
                    .command(&[b"EVAL", sources[500].as_bytes(), b"0"])
                    .unwrap(),
                b":500\r\n"
            );
            assert_eq!(
                connection
                    .command(&[
                        b"SCRIPT",
                        b"EXISTS",
                        hashes[0].as_bytes(),
                        hashes[1].as_bytes(),
                        pinned_hash.as_bytes()
                    ])
                    .unwrap(),
                b"*3\r\n:1\r\n:0\r\n:1\r\n"
            );
            assert_eq!(
                connection
                    .command(&[b"EVALSHA_RO", hashes[1].as_bytes(), b"0"])
                    .unwrap(),
                NOSCRIPT
            );

            // Promoting an EVAL entry removes it from the evictable set. A
            // subsequent EVAL of the same source must not unpin that entry.
            assert_eq!(
                connection
                    .command(&[b"SCRIPT", b"LOAD", sources[2].as_bytes()])
                    .unwrap(),
                bulk(hashes[2].as_bytes())
            );
            assert_eq!(
                connection
                    .command(&[b"EVAL", sources[2].as_bytes(), b"0"])
                    .unwrap(),
                b":2\r\n"
            );
            assert_eq!(
                connection
                    .command(&[b"EVAL", sources[501].as_bytes(), b"0"])
                    .unwrap(),
                b":501\r\n"
            );
            assert_eq!(
                connection
                    .command(&[b"SCRIPT", b"EXISTS", hashes[3].as_bytes()])
                    .unwrap(),
                b"*1\r\n:1\r\n"
            );
            assert_eq!(
                connection
                    .command(&[b"EVAL", sources[502].as_bytes(), b"0"])
                    .unwrap(),
                b":502\r\n"
            );
            assert_eq!(
                connection
                    .command(&[
                        b"SCRIPT",
                        b"EXISTS",
                        hashes[0].as_bytes(),
                        hashes[2].as_bytes(),
                        hashes[3].as_bytes(),
                        pinned_hash.as_bytes()
                    ])
                    .unwrap(),
                b"*4\r\n:1\r\n:1\r\n:0\r\n:1\r\n"
            );

            for mode in [None, Some(b"SYNC".as_slice()), Some(b"ASYNC".as_slice())] {
                let mut args = vec![b"SCRIPT".as_slice(), b"FLUSH"];
                if let Some(mode) = mode {
                    args.push(mode);
                }
                assert_eq!(connection.command(&args).unwrap(), b"+OK\r\n");
                for hash in [&hashes[0], &hashes[2], &pinned_hash] {
                    for spelling in spellings(hash) {
                        assert_eq!(
                            connection.command(&[b"EVALSHA", &spelling, b"0"]).unwrap(),
                            NOSCRIPT
                        );
                    }
                }
                assert_eq!(
                    connection.command(&[b"SCRIPT", b"LOAD", pinned]).unwrap(),
                    bulk(pinned_hash.as_bytes())
                );
                assert_eq!(
                    connection
                        .command(&[b"EVAL", sources[0].as_bytes(), b"0"])
                        .unwrap(),
                    b":0\r\n"
                );
                assert_eq!(
                    connection
                        .command(&[
                            b"EVALSHA_RO",
                            pinned_hash.to_ascii_uppercase().as_bytes(),
                            b"0"
                        ])
                        .unwrap(),
                    bulk(b"explicitly-pinned")
                );
            }
        }
    }
}
