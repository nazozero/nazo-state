use super::*;

#[test]
fn string_view_survives_collection_and_nested_heap_activation() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    let other = Lua::new_versioned(LuaVersion::V51);
    let expected: Vec<_> = (0..65537).map(|n| (n % 256) as u8).collect();
    let input = lua.create_string(&expected).unwrap();
    let heap = lua.with_state(|state| state.global().heap.clone());
    let other_heap = other.with_state(|state| state.global().heap.clone());
    other
        .with_memory_budget(|| {
            input.with_bytes(|bytes| {
                lua_gc::with_current_heap(|current| {
                    assert!(Rc::ptr_eq(current.unwrap(), &heap));
                });
                assert_eq!(bytes, expected);
                lua.gc_collect();
                assert_eq!(lua.load("collectgarbage();return 17").eval::<i64>()?, 17);
                other.gc_collect();
                assert_eq!(bytes, expected);
                lua_gc::with_current_heap(|current| {
                    assert!(Rc::ptr_eq(current.unwrap(), &heap));
                });
                Ok(())
            })?;
            lua_gc::with_current_heap(|current| {
                assert!(Rc::ptr_eq(current.unwrap(), &other_heap));
            });
            Ok(())
        })
        .unwrap();
    lua_gc::with_current_heap(|current| assert!(current.is_none()));
    assert_eq!(input.as_bytes().unwrap(), expected);
}

#[test]
fn string_view_keeps_native_copy_charged_and_releases_it_after_quota_failure() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    let input = lua.create_string(vec![b'a'; 700_000]).unwrap();
    let sandbox = lua
        .install_sandbox(SandboxConfig {
            instruction_limit: None,
            memory_limit_bytes: Some(1024 * 1024),
            check_interval: 1000,
            remove_globals: Vec::new(),
        })
        .unwrap();
    assert_eq!(input.with_bytes(|bytes| Ok(bytes.len())).unwrap(), 700_000);
    let error = input
        .with_bytes(|bytes| Ok(BudgetBuffer::from_slice(bytes)))
        .unwrap_err();
    assert!(matches!(error.kind(), LuaError::Memory));
    lua_gc::with_current_heap(|current| assert!(current.is_none()));
    sandbox.reset();
    lua.gc_collect();
    assert_eq!(
        input
            .with_bytes(|bytes| Ok((bytes.len(), bytes[0], bytes[699_999])))
            .unwrap(),
        (700_000, b'a', b'a')
    );
    assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);
}

#[test]
fn string_view_restores_heap_and_root_after_host_unwind() {
    let lua = Lua::new_versioned(LuaVersion::V51);
    let input = lua.create_string(b"a\0b\xff").unwrap();
    let heap = lua.with_state(|state| state.global().heap.clone());
    let before = heap.memory_used();
    let panic = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let _ = input.with_bytes::<()>(|bytes| {
            let _copied = BudgetBuffer::from_slice(bytes);
            std::panic::panic_any(41u8)
        });
    }))
    .unwrap_err();
    assert_eq!(panic.downcast_ref::<u8>(), Some(&41));
    assert_eq!(heap.memory_used(), before);
    lua_gc::with_current_heap(|current| assert!(current.is_none()));
    lua.gc_collect();
    assert_eq!(input.as_bytes().unwrap(), b"a\0b\xff");
}
