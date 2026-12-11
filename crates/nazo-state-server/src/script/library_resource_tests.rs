use super::*;
use nazo_state::ByteStore;

fn bulk(value: &[u8]) -> Vec<u8> {
    let mut reply = format!("${}\r\n", value.len()).into_bytes();
    reply.extend_from_slice(value);
    reply.extend_from_slice(b"\r\n");
    reply
}

fn integer(reply: Vec<u8>) -> i64 {
    let (value, used) = crate::resp_codec::decode(
        &reply,
        RespVersion::Resp2,
        crate::resp_codec::Limits::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(used, reply.len());
    match value {
        crate::resp_codec::Frame::Integer(value) => value,
        other => panic!("expected integer reply, got {other:?}"),
    }
}

#[test]
fn untouched_catalog_observation_and_reset_do_not_create_config_or_random() {
    let catalog = VmCatalog::default();
    assert!(catalog.1.get().is_none());
    assert!(catalog.2.get().is_none());
    assert_eq!(catalog.counts(), (0, 0));
    assert!(catalog.read(None).unwrap().is_empty());
    catalog.reset();
    catalog.reset_config();
    assert!(catalog.0.lock().unwrap().is_none());
    assert!(catalog.1.get().is_none());
    assert!(catalog.2.get().is_none());
}

#[test]
fn existing_config_callbacks_observe_reset_without_replacing_config_or_random() {
    let catalog = VmCatalog::default();
    let config = catalog.config();
    assert!(catalog.1.get().is_some());
    assert!(
        catalog.2.get().is_none(),
        "config access must not initialize the random sequence"
    );
    assert!(Arc::ptr_eq(&config, &catalog.config()));
    let lua = omnilua::Lua::new_versioned(omnilua::LuaVersion::V51);
    for (name, table) in nazo_lua_libraries::load(&lua, config.clone()).unwrap() {
        lua.globals().set(name, table).unwrap();
    }
    assert_eq!(
        lua.load("return cjson.encode_number_precision(6)")
            .eval::<i64>()
            .unwrap(),
        6
    );
    let random = catalog.random();
    assert!(Arc::ptr_eq(&random, &catalog.random()));
    catalog.reset();
    assert!(Arc::ptr_eq(&config, &catalog.config()));
    assert!(Arc::ptr_eq(&random, &catalog.random()));
    assert_eq!(
        lua.load("return cjson.encode_number_precision()")
            .eval::<i64>()
            .unwrap(),
        14,
        "already-created callbacks must see the reset of their existing config"
    );
}

#[test]
fn eval_function_and_flush_share_one_random_sequence_per_runtime() {
    let control_store = ByteStore::new(2);
    let control_runtime = crate::EmbeddedCommands::memory(&control_store);
    let control = control_runtime
        .connect(RespVersion::Resp2)
        .command(&[
            b"EVAL",
            b"math.randomseed(15806);local r={};for i=1,6 do r[i]=math.random(1,1000000) end;return r",
            b"0",
        ])
        .unwrap();
    let (values, used) = crate::resp_codec::decode(
        &control,
        RespVersion::Resp2,
        crate::resp_codec::Limits::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(used, control.len());
    let expected: Vec<_> = match values {
        crate::resp_codec::Frame::Array(values) => values
            .into_iter()
            .map(|value| match value {
                crate::resp_codec::Frame::Integer(value) => value,
                other => panic!("unexpected random reference {other:?}"),
            })
            .collect(),
        other => panic!("unexpected reference reply {other:?}"),
    };
    assert_eq!(expected.len(), 6);
    let source = b"#!lua name=resource_random\nredis.register_function('resource_random',function() return math.random(1,1000000) end)";
    let name = b"resource_random";
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(2);
        let runtime = crate::EmbeddedCommands::memory(&store);
        let mut a = runtime.connect(version);
        let mut b = runtime.connect(version);
        let mut actual = vec![integer(
            a.command(&[
                b"EVAL",
                b"math.randomseed(15806);return math.random(1,1000000)",
                b"0",
            ])
            .unwrap(),
        )];

        // An independent runtime may reseed itself without disturbing this
        // runtime's pending sequence, even while both are alive.
        let other_store = ByteStore::new(2);
        let other = crate::EmbeddedCommands::memory(&other_store);
        assert_eq!(
            other
                .connect(version)
                .command(&[b"EVAL", b"math.randomseed(7);return 7", b"0"])
                .unwrap(),
            b":7\r\n"
        );
        assert_eq!(
            a.command(&[b"FUNCTION", b"LOAD", source]).unwrap(),
            bulk(name)
        );
        actual.push(integer(b.command(&[b"FCALL", name, b"0"]).unwrap()));
        assert_eq!(
            b.command(&[b"SCRIPT", b"FLUSH", b"SYNC"]).unwrap(),
            b"+OK\r\n"
        );
        actual.push(integer(
            a.command(&[b"EVAL", b"return math.random(1,1000000)", b"0"])
                .unwrap(),
        ));
        assert_eq!(a.command(&[b"FUNCTION", b"FLUSH"]).unwrap(), b"+OK\r\n");
        actual.push(integer(
            b.command(&[b"EVAL", b"return math.random(1,1000000)", b"0"])
                .unwrap(),
        ));
        assert_eq!(
            b.command(&[b"FUNCTION", b"LOAD", source]).unwrap(),
            bulk(name)
        );
        actual.push(integer(a.command(&[b"FCALL", name, b"0"]).unwrap()));
        assert_eq!(
            a.command(&[b"SCRIPT", b"FLUSH", b"ASYNC"]).unwrap(),
            b"+OK\r\n"
        );
        actual.push(integer(b.command(&[b"FCALL", name, b"0"]).unwrap()));
        assert_eq!(
            actual, expected,
            "random sequence changed across a lazy owner/reset boundary"
        );
    }
}
