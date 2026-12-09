use super::{Config, load};
use omnilua::{Lua, LuaString, LuaVersion};
use std::sync::Arc;

fn instance(config: Arc<Config>) -> Lua {
    let lua = Lua::new_versioned(LuaVersion::V51);
    for (name, table) in load(&lua, config).unwrap() {
        lua.globals().set(name, table).unwrap();
    }
    lua
}

#[test]
fn data_library_temporaries_fail_as_lua_memory_before_growing_past_the_budget() {
    for (script, input, format) in [
        ("return cjson.encode(input)", vec![0; 350_000], None),
        ("return struct.pack('c0',input)", vec![b'x'; 350_000], None),
        ("return cmsgpack.pack(input)", vec![b'x'; 350_000], None),
        ("return cmsgpack.unpack(input)", vec![1; 50_000], None),
        (
            "return struct.unpack(format,input)",
            vec![1; 50_000],
            Some("B".repeat(50_000)),
        ),
        (
            "cjson.encode_sparse_array(false,0); return cjson.encode({[1048576]=1})",
            vec![],
            None,
        ),
    ] {
        let config = Arc::new(Config::default());
        let lua = instance(config.clone());
        lua.globals()
            .set("input", lua.create_string(input).unwrap())
            .unwrap();
        if let Some(format) = format {
            lua.globals().set("format", format).unwrap();
        }
        let function = lua.load(script).into_function().unwrap();
        let sandbox = lua
            .install_sandbox(omnilua::SandboxConfig {
                instruction_limit: None,
                memory_limit_bytes: Some(1024 * 1024),
                check_interval: 1000,
                remove_globals: vec![],
            })
            .unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            function.call::<_, omnilua::Value>(())
        }));
        let failure = result
            .expect("quota must not escape the protected VM boundary")
            .unwrap_err();
        assert!(
            matches!(failure.kind(), omnilua::LuaError::Memory)
                || failure.to_string() == "not enough memory",
            "{script}: {failure}; {failure:?}"
        );
        assert!(
            config.buffer.lock().is_ok(),
            "encoding must not hold its cache mutex"
        );
        sandbox.reset();
        assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42, "{script}");
    }
}

#[test]
fn cached_json_capacity_from_a_larger_vm_does_not_consume_the_next_vms_budget() {
    let config = Arc::new(Config::default());
    *config.buffer.lock().unwrap() = Vec::with_capacity(2 * 1024 * 1024);
    let lua = instance(config.clone());
    let function = lua
        .load("return cjson.encode({ok=1})")
        .into_function()
        .unwrap();
    lua.install_sandbox(omnilua::SandboxConfig {
        instruction_limit: None,
        memory_limit_bytes: Some(1024 * 1024),
        check_interval: 1000,
        remove_globals: vec![],
    })
    .unwrap();
    assert_eq!(
        function
            .call::<_, LuaString>(())
            .unwrap()
            .as_bytes()
            .unwrap(),
        b"{\"ok\":1}"
    );
    assert!(config.buffer.lock().unwrap().capacity() < 1024 * 1024);
}

fn data(lua: &Lua, source: &str) -> Vec<u8> {
    lua.load(source)
        .set_name("@user_script")
        .eval::<LuaString>()
        .unwrap()
        .as_bytes()
        .unwrap()
}

#[test]
fn reference_ieee_rounding_including_subnormal_hexadecimal_input() {
    let lua = instance(Arc::new(Config::default()));
    for (text, expected) in [
        (
            "-0xc.13c97d4cb1f390cfa9ec99e1p-1066",
            0x8000_0000_0000_0c14u64,
        ),
        ("0xf.7f2612dc36b1d803ef7p-1041", 0x0000_001e_fe4c_25b8),
        (
            "0xd.9e586989f59e44cf1d53a4dc4f6b4e59fb8373e2424a58p68",
            0x446b_3cb0_d313_eb3d,
        ),
        ("-0", 0x8000_0000_0000_0000),
    ] {
        assert_eq!(
            data(
                &lua,
                &format!("return struct.pack('>d',cjson.decode('{text}'))")
            ),
            expected.to_be_bytes()
        );
    }
}

#[test]
fn reference_wide_struct_fields_use_the_release_integer_layout() {
    let lua = instance(Arc::new(Config::default()));
    assert_eq!(
        data(&lua, "return struct.pack('>i9',-12345)"),
        [0, 255, 255, 255, 255, 255, 255, 207, 199]
    );
    assert_eq!(
        data(
            &lua,
            "return cjson.encode({struct.unpack('<i9',struct.pack('<i9',-12345))})"
        ),
        b"[-57,10]"
    );
    assert_eq!(
        data(&lua, "return struct.pack('>I4',16909060)"),
        [1, 2, 3, 4]
    );
}

#[test]
fn reference_messagepack_integer_edges_and_stream_offset() {
    let lua = instance(Arc::new(Config::default()));
    assert_eq!(
        data(
            &lua,
            "return cmsgpack.pack({-32,-33,-128,-129,127,128,255,256,65535,65536})"
        ),
        [
            0x9a, 0xe0, 0xd0, 0xdf, 0xd0, 0x80, 0xd1, 0xff, 0x7f, 0x7f, 0xcc, 0x80, 0xcc, 0xff,
            0xcd, 1, 0, 0xcd, 0xff, 0xff, 0xce, 0, 1, 0, 0
        ]
    );
    assert_eq!(
        data(
            &lua,
            "return cjson.encode({cmsgpack.unpack_limit(cmsgpack.pack(1,2,3),2,1)})"
        ),
        b"[-1,2,3]"
    );
    assert_eq!(
        data(
            &lua,
            "return cjson.encode(cmsgpack.unpack(string.char(207)..string.rep(string.char(255),8)))"
        ),
        b"-1"
    );
}

#[test]
fn error_origins_preserve_library_locations_and_vm_raw_errors() {
    let lua = instance(Arc::new(Config::default()));
    assert_eq!(
        data(
            &lua,
            "local ok,value=pcall(function()\n return bit.tobit() end);return value"
        ),
        b"user_script:2: bad argument #1 to 'tobit' (number expected, got no value)"
    );
    assert_eq!(
        data(
            &lua,
            "local ok,value=pcall(function() return cmsgpack.unpack(string.char(129,192,192)) end);return value"
        ),
        b"table index is nil"
    );
}

#[test]
fn json_settings_have_owned_vm_lifetimes_and_independent_new_instances() {
    let config = Arc::new(Config::default());
    {
        let lua = instance(config.clone());
        assert_eq!(
            data(
                &lua,
                "cjson.encode_number_precision(3);return cjson.encode(1.23456)"
            ),
            b"1.23"
        );
        assert_eq!(data(&lua, "return cjson.new().encode(1.23456)"), b"1.23456");
        config.reset();
        assert_eq!(data(&lua, "return cjson.encode(1.23456)"), b"1.23456");
    }
    assert_eq!(
        Arc::strong_count(&config),
        1,
        "callbacks must not keep a dropped Lua instance alive"
    );
}

#[test]
fn json_binary_strings_and_deep_containers_are_not_recursive_rust_calls() {
    let lua = instance(Arc::new(Config::default()));
    assert_eq!(
        data(&lua, "return cjson.encode('a/'..string.char(0,127,255))"),
        b"\"a\\/\\u0000\\u007f\xff\""
    );
    let document = format!("{}0{}", "[".repeat(1200), "]".repeat(1200));
    lua.globals().set("document", document.as_str()).unwrap();
    assert_eq!(
        data(
            &lua,
            "cjson.decode_max_depth(1200);cjson.encode_max_depth(1200);return cjson.encode(cjson.decode(document))"
        ),
        document.as_bytes()
    );
}
