#![cfg(feature = "lua")]

use omnilua::{Lua, LuaError, LuaVersion, SandboxConfig};
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
};

const WORK: &str = "local n=0; for i=1,1000 do n=n+i end; return n";

struct Released<'a>(&'a Cell<usize>);
impl Drop for Released<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn nested_control_restores_previous_and_releases_borrowed_state() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    lua.install_sandbox(SandboxConfig {
        instruction_limit: None,
        memory_limit_bytes: Some(4 * 1024 * 1024),
        check_interval: 32,
        remove_globals: vec![],
    })
    .unwrap();
    let outer = Cell::new(0);
    let inner = Cell::new(0);
    let released = Cell::new(0);
    lua.scope(|scope| {
        let released_outer = Released(&released);
        let outer = &outer;
        scope.set_execution_callback(&lua, move || {
            let _ = &released_outer;
            outer.set(outer.get() + 1);
            Ok(())
        })?;
        assert_eq!(lua.load(WORK).eval::<i64>()?, 500500);
        let before = outer.get();
        assert!(before > 0);
        let error = lua
            .scope(|scope| {
                let released_inner = Released(&released);
                let inner = &inner;
                scope.set_execution_callback(&lua, move || {
                    let _ = &released_inner;
                    inner.set(inner.get() + 1);
                    Ok(())
                })?;
                lua.load(WORK).eval::<i64>()?;
                Err::<(), _>(LuaError::runtime(format_args!("expected scope error")).into())
            })
            .unwrap_err();
        assert!(error.to_string().contains("expected scope error"));
        assert_eq!(released.get(), 1);
        assert!(inner.get() > 0);
        assert_eq!(outer.get(), before);
        lua.load(WORK).eval::<i64>()?;
        assert!(outer.get() > before);
        Ok(())
    })
    .unwrap();
    assert_eq!(released.get(), 2);
    let after = (outer.get(), inner.get());
    assert_eq!(lua.load(WORK).eval::<i64>().unwrap(), 500500);
    assert_eq!(after, (outer.get(), inner.get()));
}

#[test]
fn same_scope_controls_restore_in_reverse_order_after_unwind() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    lua.install_sandbox(SandboxConfig {
        instruction_limit: None,
        memory_limit_bytes: Some(4 * 1024 * 1024),
        check_interval: 32,
        remove_globals: vec![],
    })
    .unwrap();
    let old = Cell::new(0);
    let current = Cell::new(0);
    let released = Cell::new(0);
    let result = catch_unwind(AssertUnwindSafe(|| {
        lua.scope::<_, ()>(|scope| {
            let first = Released(&released);
            let old = &old;
            scope.set_execution_callback(&lua, move || {
                let _ = &first;
                old.set(old.get() + 1);
                Ok(())
            })?;
            let second = Released(&released);
            let current = &current;
            scope.set_execution_callback(&lua, move || {
                let _ = &second;
                current.set(current.get() + 1);
                Ok(())
            })?;
            lua.load(WORK).eval::<i64>()?;
            panic!("expected host unwind");
        })
    }));
    assert!(result.is_err());
    assert_eq!(old.get(), 0);
    assert!(current.get() > 0);
    assert_eq!(released.get(), 2);
    let after = current.get();
    assert_eq!(lua.load(WORK).eval::<i64>().unwrap(), 500500);
    assert_eq!(current.get(), after);
}

#[test]
fn all_chunk_entry_points_preserve_syntax_category() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    let source = "\nnot a Lua program";
    for error in [
        lua.load(source)
            .set_name("@user_function")
            .into_function()
            .err()
            .unwrap(),
        lua.load(source)
            .set_name("@user_function")
            .eval::<()>()
            .err()
            .unwrap(),
        lua.load(source)
            .set_name("@user_function")
            .exec()
            .err()
            .unwrap(),
    ] {
        assert!(
            matches!(error.kind(), LuaError::Syntax(_) | LuaError::SyntaxMsg(_)),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "user_function:2: unexpected symbol near 'not'"
        );
    }
    assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);
}
