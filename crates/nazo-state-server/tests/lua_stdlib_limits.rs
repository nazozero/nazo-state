#![cfg(feature = "lua")]

use omnilua::{Function, HostHooks, Lua, LuaRuntime, LuaVersion, Table, Value, Variadic};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

fn function(lua: &Lua, library: &str, name: &str) -> Function {
    lua.globals()
        .get::<_, Table>(library)
        .unwrap()
        .get(name)
        .unwrap()
}

#[test]
fn string_substitution_charges_intermediate_output_and_recovers() {
    let lua = LuaRuntime::with_hooks_versioned(HostHooks::default(), LuaVersion::V51)
        .unwrap()
        .into_lua();
    let sandbox = lua
        .install_sandbox(omnilua::SandboxConfig {
            instruction_limit: None,
            memory_limit_bytes: Some(1024 * 1024),
            check_interval: 10_000,
            remove_globals: vec![],
        })
        .unwrap();
    // Only the length escapes. Checking the final reply cannot bound the
    // 12,000 * 128 bytes built inside a single standard-library call.
    let expand = |n| {
        lua.load(format!(
            "return #string.gsub(string.rep('a', {n}), 'a', string.rep('b', 128))"
        ))
        .eval::<i64>()
    };
    let error = expand(12_000).unwrap_err();
    assert!(
        matches!(error.kind(), omnilua::LuaError::Memory)
            || error.to_string() == "not enough memory",
        "{error}"
    );
    sandbox.reset();
    assert_eq!(expand(100).unwrap(), 12_800);
}

#[test]
fn data_sized_native_inputs_are_reserved_before_copying() {
    for (version, case) in [
        (LuaVersion::V51, "format"),
        (LuaVersion::V51, "concat"),
        (LuaVersion::V54, "packsize"),
        (LuaVersion::V54, "unpack"),
    ] {
        let lua = Lua::new_versioned(version);
        let input = lua.create_string(vec![b' '; 1024 * 1024]).unwrap();
        let (call, args) = match case {
            "format" => (
                function(&lua, "string", "format"),
                vec![
                    Value::String(lua.create_string("%.0s").unwrap()),
                    Value::String(input),
                ],
            ),
            "concat" => (
                function(&lua, "table", "concat"),
                vec![
                    Value::Table(lua.create_table().unwrap()),
                    Value::String(input),
                ],
            ),
            "packsize" => (
                function(&lua, "string", "packsize"),
                vec![Value::String(input)],
            ),
            _ => (
                function(&lua, "string", "unpack"),
                vec![
                    Value::String(lua.create_string("").unwrap()),
                    Value::String(input),
                ],
            ),
        };
        let sandbox = lua
            .install_sandbox(omnilua::SandboxConfig {
                instruction_limit: None,
                memory_limit_bytes: Some(2 * 1024 * 1024),
                check_interval: 1000,
                remove_globals: vec![],
            })
            .unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            call.call::<_, Value>(Variadic::from(args))
        }));
        let error = result
            .expect("memory exhaustion must remain inside the VM boundary")
            .unwrap_err();
        assert!(
            matches!(error.kind(), omnilua::LuaError::Memory)
                || error.to_string() == "not enough memory",
            "{case}: {error}"
        );
        sandbox.reset();
        assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42, "{case}");
    }
}

#[test]
fn native_string_and_table_work_polls_cancellation_and_recovers() {
    for (version, library, name) in [
        (LuaVersion::V51, "string", "reverse"),
        (LuaVersion::V51, "string", "lower"),
        (LuaVersion::V51, "string", "upper"),
        (LuaVersion::V51, "string", "byte"),
        (LuaVersion::V51, "string", "format"),
        (LuaVersion::V51, "string", "quote"),
        (LuaVersion::V51, "table", "sort"),
        (LuaVersion::V51, "table", "insert"),
        (LuaVersion::V51, "table", "remove"),
        (LuaVersion::V51, "table", "concat"),
        (LuaVersion::V51, "table", "maxn"),
        (LuaVersion::V54, "table", "move"),
        (LuaVersion::V54, "table", "unpack"),
        (LuaVersion::V54, "string", "pack"),
        (LuaVersion::V54, "string", "packsize"),
    ] {
        let active = Arc::new(AtomicBool::new(false));
        let visits = Arc::new(AtomicUsize::new(0));
        let mut runtime = LuaRuntime::with_hooks_versioned(HostHooks::default(), version).unwrap();
        let running = active.clone();
        let progress = visits.clone();
        runtime.state_mut().global_mut().execution_observer = Some(Arc::new(move || {
            if running.load(Ordering::Relaxed) && progress.fetch_add(1, Ordering::Relaxed) >= 1 {
                Err(omnilua::LuaError::runtime(format_args!(
                    "native work cancelled"
                )))
            } else {
                Ok(())
            }
        }));
        let lua = runtime.into_lua();
        let call = function(&lua, library, if name == "quote" { "format" } else { name });
        let args = if library == "table" {
            let table = lua.create_table().unwrap();
            for i in 1..=8192_i64 {
                table.raw_set(i, 8193 - i).unwrap();
            }
            let mut args = vec![Value::Table(table)];
            match name {
                "insert" => args.extend([Value::Integer(1), Value::Integer(0)]),
                "remove" => args.push(Value::Integer(1)),
                "move" => args.extend([Value::Integer(1), Value::Integer(8192), Value::Integer(2)]),
                _ => (),
            }
            args
        } else {
            let text = Value::String(lua.create_string(vec![b'a'; 64 * 1024]).unwrap());
            match name {
                "byte" => vec![text, Value::Integer(1), Value::Integer(8192)],
                "quote" => vec![Value::String(lua.create_string("%q").unwrap()), text],
                "pack" => vec![
                    Value::String(lua.create_string("c8192").unwrap()),
                    Value::String(lua.create_string("").unwrap()),
                ],
                "packsize" => vec![Value::String(lua.create_string(vec![b' '; 8192]).unwrap())],
                _ => vec![text],
            }
        };
        let sandbox = lua
            .install_sandbox(omnilua::SandboxConfig {
                instruction_limit: None,
                memory_limit_bytes: Some(16 * 1024 * 1024),
                check_interval: 1000,
                remove_globals: vec![],
            })
            .unwrap();
        active.store(true, Ordering::Relaxed);
        // Call the native function directly: no Lua bytecode loop can account
        // for the observed progress callbacks on these paths.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            call.call::<_, Value>(Variadic::from(args))
        }));
        let error = result
            .expect("cancellation must remain inside the VM boundary")
            .unwrap_err();
        assert!(
            error.to_string().contains("native work cancelled"),
            "{library}.{name}: {error}"
        );
        assert!(visits.load(Ordering::Relaxed) >= 2, "{library}.{name}");
        active.store(false, Ordering::Relaxed);
        sandbox.reset();
        assert_eq!(
            lua.load("return 42").eval::<i64>().unwrap(),
            42,
            "{library}.{name}"
        );
    }
}
