#![cfg(feature = "lua")]

use omnilua::{Lua, LuaError, LuaVersion, SandboxConfig, Value};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[test]
fn owned_error_messages_reserve_before_formatting_and_leave_the_vm_usable() {
    for syntax in [false, true] {
        let lua = Lua::new_versioned(LuaVersion::V51);
        // A normal retained input leaves less room than the host callback's
        // diagnostic. Each case stays bounded to a 1 MiB VM quota.
        let retained = lua.create_string(vec![b'a'; 700_000]).unwrap();
        let diagnostic = "detail".repeat(70_000);
        let finished = Arc::new(AtomicBool::new(false));
        let completed = finished.clone();
        let callback = lua
            .create_function(move |_, (): ()| {
                let error = if syntax {
                    LuaError::syntax(format_args!("{diagnostic}"))
                } else {
                    LuaError::runtime(format_args!("{diagnostic}"))
                };
                // The reservation must reject construction itself, before
                // error materialization later tries to allocate a GC string.
                completed.store(true, Ordering::Relaxed);
                Err::<(), _>(error.into())
            })
            .unwrap();
        let sandbox = lua
            .install_sandbox(SandboxConfig {
                instruction_limit: None,
                memory_limit_bytes: Some(1024 * 1024),
                check_interval: 1000,
                remove_globals: vec![],
            })
            .unwrap();
        let failure = catch_unwind(AssertUnwindSafe(|| callback.call::<_, Value>(())))
            .expect("quota rejection stays within the Lua call boundary")
            .unwrap_err();
        assert!(!finished.load(Ordering::Relaxed));
        assert!(
            matches!(failure.kind(), LuaError::Memory)
                || failure.to_string() == "not enough memory",
            "{failure}"
        );
        sandbox.reset();
        assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);
        let length = lua
            .globals()
            .get::<_, omnilua::Table>("string")
            .unwrap()
            .get::<_, omnilua::Function>("len")
            .unwrap();
        assert_eq!(length.call::<_, i64>(retained).unwrap(), 700_000);
    }
}

#[test]
fn diagnostic_byte_formatting_preserves_invalid_utf8_and_location() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    let failure = lua
        .create_function(|_, (): ()| {
            Err::<(), _>(
                LuaError::syntax_at(format_args!("bad token"), b"a\xffb\xe2\x82", 17).into(),
            )
        })
        .unwrap()
        .call::<_, ()>(())
        .unwrap_err();
    assert_eq!(failure.to_string(), "a\u{fffd}b\u{fffd}:17: bad token");
    assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);
}
