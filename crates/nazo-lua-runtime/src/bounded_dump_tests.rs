use super::*;

const SOURCE: &[u8] = b"local text='a\\000b\\255'\nreturn function(n)\n if n<0 then error('dump-marker') end\n return host(n),text,-0.0\nend";

#[test]
fn bounded_dump_bytes_outlive_the_producer_and_bind_each_new_environment() {
    let (bytes, expected_error, producer) = {
        let lua = Lua::new_versioned(LuaVersion::V51);
        lua.set_capture_tracebacks(true);
        lua.globals()
            .set(
                "host",
                lua.create_function(|_, n: i64| Ok(n + 999)).unwrap(),
            )
            .unwrap();
        let chunk = lua
            .load(SOURCE)
            .set_name("=bounded_origin")
            .into_function()
            .unwrap();
        let producer = Rc::downgrade(&lua.inner);
        let reference = chunk.dump(false).unwrap();
        let (bytes, charge) = chunk.try_dump_lua51(64 * 1024).unwrap().unwrap();
        assert_eq!(bytes, reference);
        assert_eq!(charge.bytes(), bytes.capacity());
        let function = chunk.call::<_, Function>(()).unwrap();
        let error = function.call::<_, ()>(-1).unwrap_err();
        let expected_error = (
            error.message_lossy(),
            error.traceback_lossy().unwrap().to_owned(),
        );
        // The plain byte artifact can be retained by a different owner. The
        // producer's non-Send budget guard must not cross that boundary.
        drop(charge);
        (bytes, expected_error, producer)
    };
    assert!(producer.upgrade().is_none());
    std::thread::scope(|scope| {
        let mut joins = Vec::new();
        for offset in [7, 19, 43] {
            let (bytes, expected_error) = (&bytes, &expected_error);
            joins.push(scope.spawn(move || {
                let lua = Lua::new_versioned(LuaVersion::V51);
                lua.set_capture_tracebacks(true);
                lua.globals()
                    .set(
                        "host",
                        lua.create_function(move |_, n: i64| Ok(n + offset))
                            .unwrap(),
                    )
                    .unwrap();
                let function = lua.load(bytes).eval::<Function>().unwrap();
                lua.gc_collect();
                let (number, text, zero): (i64, LuaString, f64) = function.call(5).unwrap();
                assert_eq!(number, 5 + offset);
                assert_eq!(text.as_bytes().unwrap(), b"a\0b\xff");
                assert_eq!(zero, 0.0);
                assert!(zero.is_sign_negative());
                let error = function.call::<_, ()>(-1).unwrap_err();
                assert_eq!(error.message_lossy(), expected_error.0);
                assert_eq!(error.traceback_lossy().unwrap(), expected_error.1);
            }));
        }
        for join in joins {
            join.join().unwrap();
        }
    });
}

#[test]
fn bounded_dump_declines_optional_cost_without_clearing_or_tripping_the_budget() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    let function = lua.load("return 'quota'").into_function().unwrap();
    let heap = lua.with_state(|state| state.global().heap.clone());
    let before = heap.memory_used();
    assert!(function.try_dump_lua51(0).unwrap().is_none());
    assert_eq!(heap.memory_used(), before);
    assert!(!heap.memory_tripped());

    heap.set_memory_limit(Some(before));
    assert!(function.try_dump_lua51(64 * 1024).unwrap().is_none());
    assert_eq!(heap.memory_used(), before);
    assert!(!heap.memory_tripped());
    heap.set_memory_limit(Some(before + 64 * 1024));
    let (bytes, charge) = function.try_dump_lua51(64 * 1024).unwrap().unwrap();
    assert_eq!(heap.memory_used(), before + bytes.capacity());
    assert_eq!(charge.bytes(), bytes.capacity());
    drop(bytes);
    drop(charge);
    assert_eq!(heap.memory_used(), before);

    heap.set_memory_limit(Some(before));
    let error = lua
        .with_memory_budget(|| Ok(BudgetBuffer::<u8>::with_capacity(1)))
        .unwrap_err();
    assert!(matches!(error.kind(), LuaError::Memory));
    assert!(heap.memory_tripped());
    assert!(function.try_dump_lua51(64 * 1024).unwrap().is_none());
    assert!(heap.memory_tripped());
    heap.set_memory_limit(None);
    assert_eq!(function.call::<_, String>(()).unwrap(), "quota");
}

#[test]
fn bounded_dump_restores_the_stack_heap_and_root_after_errors_and_host_unwind() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    let function = lua.load("return 17").into_function().unwrap();
    let native = lua.create_function(|_, (): ()| Ok(23)).unwrap();
    let heap = lua.with_state(|state| {
        state.check_stack(1).unwrap();
        state.push(RawLuaValue::Int(91));
        state.global().heap.clone()
    });
    let top = lua.with_state(|state| state.top_idx());
    let error = native.try_dump_lua51(64 * 1024).unwrap_err();
    assert!(error.message_lossy().contains("not a Lua function"));
    drop(error);
    assert_eq!(lua.with_state(|state| state.top_idx()), top);
    let before = heap.memory_used();
    bounded_dump::EXPORT_PANIC.with(|flag| flag.set(true));
    let error = catch_unwind(AssertUnwindSafe(|| function.try_dump_lua51(64 * 1024))).unwrap_err();
    assert_eq!(error.downcast_ref::<u8>(), Some(&41));
    assert_eq!(heap.memory_used(), before);
    assert_eq!(lua.with_state(|state| state.top_idx()), top);
    lua_gc::with_current_heap(|heap| assert!(heap.is_none()));
    lua.gc_collect();
    assert_eq!(function.call::<_, i64>(()).unwrap(), 17);

    let other = Lua::new_versioned(LuaVersion::V54);
    let foreign_version = other.load("return 3").into_function().unwrap();
    let error = foreign_version.try_dump_lua51(64 * 1024).unwrap_err();
    assert!(error.message_lossy().contains("requires Lua 5.1"));
    assert_eq!(foreign_version.call::<_, i64>(()).unwrap(), 3);
}
