//! Shared external callback oracle: same source and assertions in both arms.
use lua_vm::state::{
    new_state, GcRef, LuaCallable, LuaClosure, LuaClosureC, LuaUserData, LuaValue,
};
use omnilua::{Function, Lua, LuaError, LuaRuntime, LuaVersion, UserData, UserDataMethods, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[test]
fn nested_coroutine_callbacks_restore_parent_arguments_and_gc_roots() {
    for version in [LuaVersion::V51, LuaVersion::V54] {
        let lua = Lua::new_versioned(version);
        let inner = lua
            .create_function(|lua, value: i64| {
                assert_eq!(lua.number_argument(1)?, value as f64);
                let result = lua.create_table()?;
                result.set("value", value + 1)?;
                lua.gc_collect();
                assert_eq!(lua.number_argument(1)?, value as f64);
                Ok(result)
            })
            .unwrap();
        lua.globals().set("inner", inner).unwrap();
        let outer = lua
            .create_function(|lua, value: i64| {
                assert_eq!(lua.number_argument(1)?, value as f64);
                let nested: i64 = lua
                    .load(
                        r#"
                local co = coroutine.create(function(v)
                    local keep = { value = 9000 + v }
                    local result = inner(v)
                    collectgarbage('collect')
                    assert(keep.value == 9017)
                    return result.value
                end)
                local ok, result = coroutine.resume(co, 17)
                assert(ok, result)
                return result
            "#,
                    )
                    .eval()?;
                assert_eq!(nested, 18);
                assert_eq!(lua.number_argument(1)?, value as f64);
                lua.gc_collect();
                Ok(value + nested)
            })
            .unwrap();
        lua.globals().set("outer", outer).unwrap();
        assert_eq!(lua.load("return outer(91)").eval::<i64>().unwrap(), 109);
    }
}

#[test]
fn error_and_panic_restore_parent_state_with_traceback_capture() {
    let lua = Lua::new();
    lua.set_capture_tracebacks(true);
    lua.globals()
        .set(
            "explicit_failure",
            lua.create_function(|_, ()| -> omnilua::Result<()> {
                Err(LuaError::runtime(format_args!("explicit callback failure")).into())
            })
            .unwrap(),
        )
        .unwrap();
    lua.globals()
        .set(
            "panic_failure",
            lua.create_function(|_, ()| -> omnilua::Result<()> {
                panic!("callback oracle panic");
            })
            .unwrap(),
        )
        .unwrap();
    let outer = lua
        .create_function(|lua, value: i64| {
            for (name, expected) in [
                ("explicit_failure", "explicit callback failure"),
                ("panic_failure", "Rust callback panicked"),
            ] {
                let error = lua
                    .load(format!("return {name}()"))
                    .eval::<i64>()
                    .expect_err("nested callback must fail");
                assert!(error.message_lossy().contains(expected));
                assert!(error.traceback_bytes().is_some());
                assert_eq!(lua.number_argument(1)?, value as f64);
            }
            Ok(value)
        })
        .unwrap();
    assert_eq!(outer.call::<_, i64>(73_i64).unwrap(), 73);
}

struct DropProbe(Rc<Cell<usize>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn unrooted_callback_releases_capture_once_after_gc() {
    assert_ne!(
        std::env::var_os("LUA_RS_GC_QUARANTINE").as_deref(),
        Some(std::ffi::OsStr::new("1"))
    );
    let lua = Lua::new();
    let drops = Rc::new(Cell::new(0));
    let probe = Rc::new(DropProbe(drops.clone()));
    let weak = Rc::downgrade(&probe);
    let callback = lua
        .create_function(move |_, value: i64| {
            let _capture = &probe;
            Ok(value)
        })
        .unwrap();
    lua.globals().set("held", callback.clone()).unwrap();
    drop(callback);
    lua.gc_collect();
    assert_eq!(drops.get(), 0);
    let held: Function = lua.globals().get("held").unwrap();
    assert_eq!(held.call::<_, i64>(42_i64).unwrap(), 42);
    drop(held);
    lua.globals().set("held", Value::Nil).unwrap();
    lua.gc_collect();
    assert!(weak.upgrade().is_none());
    assert_eq!(drops.get(), 1);
    lua.gc_collect();
    assert_eq!(drops.get(), 1);
}

#[test]
fn last_function_handle_owns_state_without_a_callback_cycle() {
    let drops = Rc::new(Cell::new(0));
    let probe = Rc::new(DropProbe(drops.clone()));
    let weak = Rc::downgrade(&probe);
    let callback = {
        let lua = Lua::new();
        lua.create_function(move |_, value: i64| {
            let _capture = &probe;
            Ok(value + 1)
        })
        .unwrap()
    };
    assert_eq!(callback.call::<_, i64>(11_i64).unwrap(), 12);
    let last = callback.clone();
    drop(callback);
    assert_eq!(drops.get(), 0);
    assert_eq!(last.call::<_, i64>(22_i64).unwrap(), 23);
    drop(last);
    assert!(weak.upgrade().is_none());
    assert_eq!(drops.get(), 1);
}

#[test]
fn scoped_callback_coroutine_calls_keep_invalidation_and_borrow_rules() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    let mut total = 0_i64;
    let result: (i64, i64) = lua
        .scope(|scope| {
            let callback = scope.create_function_mut(&lua, |lua, delta: i64| {
                assert_eq!(lua.number_argument(1)?, delta as f64);
                total += delta;
                lua.gc_collect();
                Ok(total)
            })?;
            lua.globals().set("scoped", &callback)?;
            lua.load(
                r#"
            local co = coroutine.create(function()
                return scoped(4), scoped(5)
            end)
            local ok, a, b = coroutine.resume(co)
            assert(ok, a)
            return a, b
        "#,
            )
            .eval()
        })
        .unwrap();
    assert_eq!(result, (4, 9));
    assert_eq!(total, 9);
    let (ok, error): (bool, String) = lua.load("return pcall(scoped, 1)").eval().unwrap();
    assert!(!ok);
    assert!(error.contains("scoped function is no longer valid"));
    assert_eq!(total, 9);
    let mut entries = 0;
    let error = lua
        .scope(|scope| {
            let callback = scope.create_function_mut(&lua, |lua, ()| {
                entries += 1;
                lua.load("reenter()").exec()
            })?;
            lua.globals().set("reenter", &callback)?;
            lua.load("reenter()").exec()
        })
        .expect_err("nested mutable callback must be rejected");
    assert!(error.message_lossy().contains("already borrowed"));
    assert_eq!(entries, 1);
}

struct Counter(i64);

impl UserData for Counter {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("add", |lua, counter, delta: i64| {
            assert_eq!(lua.number_argument(2)?, delta as f64);
            counter.0 += delta;
            lua.gc_collect();
            Ok(counter.0)
        });
    }
}

#[test]
fn userdata_method_callbacks_keep_the_current_coroutine_stack() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    lua.globals()
        .set("counter", lua.create_userdata(Counter(10)).unwrap())
        .unwrap();
    let result: (i64, i64) = lua
        .load(
            r#"
        local co = coroutine.create(function()
            return counter:add(5), counter:add(7)
        end)
        local ok, a, b = coroutine.resume(co)
        assert(ok, a)
        return a, b
    "#,
        )
        .eval()
        .unwrap();
    assert_eq!(result, (15, 22));
}

#[test]
fn retained_public_payload_after_owner_drop_keeps_original_fallback_error() {
    let calls = Rc::new(Cell::new(0));
    let for_callback = calls.clone();
    // Retain only the public Rc<dyn Any> payload and bare trampoline address,
    // not any GcRef from the old heap or a Function/Lua strong owner.
    let (trampoline, payload) = {
        let runtime = LuaRuntime::new().unwrap();
        let global = runtime.state().global_rc();
        let lua = runtime.into_lua();
        lua.globals()
            .set(
                "host",
                lua.create_function(move |_, ()| {
                    for_callback.set(for_callback.get() + 1);
                    Ok(77_i64)
                })
                .unwrap(),
            )
            .unwrap();
        let global = global.borrow();
        let LuaValue::Table(globals) = &global.globals else {
            panic!("missing globals")
        };
        let LuaValue::Function(LuaClosure::C(closure)) = globals.get_str_bytes(b"host") else {
            panic!("host function must have its native payload")
        };
        let trampoline = global.c_functions[closure.func].as_bare().unwrap();
        let upvalues = closure.upvalues.borrow();
        let LuaValue::UserData(userdata) = &upvalues[0] else {
            panic!("missing payload")
        };
        (trampoline, userdata.host_value().unwrap())
    };
    assert_eq!(calls.get(), 0);
    let mut state = new_state().unwrap();
    let heap = state.global().heap.clone();
    let _guard = lua_vm::HeapGuard::push(&heap);
    let index = state.register_c_function(trampoline, true);
    let userdata = GcRef::new(LuaUserData {
        data: Box::new([]),
        uv: RefCell::new(Vec::new()),
        metatable: RefCell::new(None),
        host_value: RefCell::new(Some(payload)),
    });
    state.push(LuaValue::Function(LuaClosure::C(GcRef::new(LuaClosureC {
        func: index,
        upvalues: RefCell::new(vec![LuaValue::UserData(userdata)]),
    }))));
    let error = lua_vm::api::call_k(&mut state, 0, 1, 0, None)
        .expect_err("the old inner callable must still reject a dropped owner");
    assert!(error
        .message_lossy()
        .contains("Lua callback fired after the state was dropped"));
    assert_eq!(calls.get(), 0);
    assert!(matches!(
        state.global().c_functions[index],
        LuaCallable::Bare(_)
    ));
}
