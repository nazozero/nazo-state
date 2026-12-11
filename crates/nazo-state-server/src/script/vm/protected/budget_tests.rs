use super::{BOOTSTRAP, install};
use omnilua::{Function, Lua, LuaError, LuaVersion, Result, Table, Value};
use std::{process::Command, rc::Rc};

const CHILD: &str = "script::vm::protected::budget_tests::protected_bootstrap_budget_child";
const CHILD_ENV: &str = "NAZO_BOOTSTRAP_BUDGET_CHILD";
const COMPLETE: &str = "protected bootstrap cold/warm budget and lifetime checks complete";

fn require_memory<T>(result: Result<T>) {
    match result {
        Err(error) => assert!(matches!(error.kind(), LuaError::Memory), "{error:?}"),
        Ok(_) => panic!("expected the destination VM's memory limit to reject the load"),
    }
}

fn value(lua: &Lua, env: &Table, source: &str) -> i64 {
    lua.load(source)
        .set_name("=bootstrap_budget_oracle")
        .set_environment(env.clone())
        .eval()
        .unwrap()
}

fn protected_value(lua: &Lua, env: &Table, expected: i64) {
    assert_eq!(value(lua, env, "return probe"), expected);
    let (ok, message): (bool, String) = lua
        .load("return pcall(function() rawset(_G, 'probe', 999) end)")
        .set_name("=bootstrap_budget_oracle")
        .set_environment(env.clone())
        .eval()
        .unwrap();
    assert!(!ok);
    assert!(message.contains("Attempt to modify a readonly table"));
    assert_eq!(value(lua, env, "return probe"), expected);
}

#[test]
fn protected_bootstrap_fresh_vms_keep_budget_and_loading_state() {
    // A normal lib-test process may already have used Lua on another thread.
    // Select only the guarded helper in a new process so its first installer
    // attempt really precedes any successful host-cache initialization.
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            CHILD,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, "run")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "child failed: {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains(COMPLETE));
}

#[test]
#[ignore = "executed only by the isolated, guarded parent test"]
fn protected_bootstrap_budget_child() {
    assert_eq!(std::env::var(CHILD_ENV).as_deref(), Ok("run"));
    let fresh = |probe: i64| {
        let runtime = omnilua::LuaRuntime::with_hooks_versioned(
            omnilua::HostHooks::default(),
            LuaVersion::V51,
        )
        .unwrap();
        let heap = runtime.state().global().heap.clone();
        let lua = runtime.into_lua();
        lua.install_sandbox(omnilua::SandboxConfig {
            instruction_limit: None,
            memory_limit_bytes: Some(64 * 1024 * 1024),
            check_interval: 10_000,
            remove_globals: Vec::new(),
        })
        .unwrap();
        let base = lua.create_table().unwrap();
        let globals = lua.globals();
        for name in [
            "rawget",
            "rawset",
            "next",
            "getmetatable",
            "setmetatable",
            "type",
            "error",
            "unpack",
            "pairs",
            "ipairs",
            "pcall",
            "tostring",
            "table",
            "string",
        ] {
            base.raw_set(name, globals.raw_get::<_, Value>(name).unwrap())
                .unwrap();
        }
        base.raw_set("probe", probe).unwrap();
        let api = lua.create_table().unwrap();
        api.raw_set(
            "register_function",
            lua.create_function(move |_, (): ()| Ok(probe)).unwrap(),
        )
        .unwrap();
        base.raw_set("redis", api.clone()).unwrap();
        (lua, heap, base, api)
    };

    let cold_failed_heap = {
        let (lua, heap, base, api) = fresh(1);
        let weak = Rc::downgrade(&heap);
        lua.gc_collect();
        heap.set_memory_limit(Some(heap.memory_used()));
        require_memory(lua.with_memory_budget(|| install(&lua, &base, &api)));
        assert!(heap.memory_tripped());
        weak
    };
    assert!(cold_failed_heap.upgrade().is_none());

    let (lua_a, heap_a, base_a, api_a) = fresh(41);
    let weak_a = Rc::downgrade(&heap_a);
    let (env_a, loading_a) = install(&lua_a, &base_a, &api_a).unwrap();
    protected_value(&lua_a, &env_a, 41);

    // Candidate takes its bytecode path here; the common parent still parses
    // text. Neither path may share the first VM's environment or loading flag.
    let (lua_b, heap_b, base_b, api_b) = fresh(73);
    let weak_b = Rc::downgrade(&heap_b);
    let (env_b, loading_b) = install(&lua_b, &base_b, &api_b).unwrap();
    protected_value(&lua_b, &env_b, 73);
    loading_a.call::<_, ()>(true).unwrap();
    let error = lua_a
        .load("return probe")
        .set_environment(env_a.clone())
        .eval::<i64>()
        .unwrap_err();
    assert!(
        error
            .message_lossy()
            .contains("nonexistent global variable 'probe'")
    );
    drop(error);
    assert_eq!(
        value(&lua_a, &env_a, "return redis.register_function()"),
        41
    );
    protected_value(&lua_b, &env_b, 73);
    loading_a.call::<_, ()>(false).unwrap();
    protected_value(&lua_a, &env_a, 41);
    drop((loading_a, env_a, api_a, base_a, lua_a, heap_a));
    assert!(weak_a.upgrade().is_none());
    assert!(weak_b.upgrade().is_some());
    protected_value(&lua_b, &env_b, 73);
    assert_eq!(
        value(&lua_b, &env_b, "return redis.register_function()"),
        73
    );
    drop((loading_b, env_b, api_b, base_b, lua_b, heap_b));
    assert!(weak_b.upgrade().is_none());

    let warm_failed_heap = {
        let (lua, heap, base, api) = fresh(2);
        let weak = Rc::downgrade(&heap);
        lua.gc_collect();
        heap.set_memory_limit(Some(heap.memory_used()));
        require_memory(lua.with_memory_budget(|| install(&lua, &base, &api)));
        assert!(heap.memory_tripped());
        weak
    };
    assert!(warm_failed_heap.upgrade().is_none());

    let encoded = {
        let (lua, _heap, _base, _api) = fresh(3);
        lua.load(BOOTSTRAP)
            .set_name("=redis_environment")
            .into_function()
            .unwrap()
            .dump(false)
            .unwrap()
    };
    for source in [BOOTSTRAP.as_bytes(), encoded.as_slice()] {
        let failed_then_recovered_heap = {
            let (lua, heap, _base, _api) = fresh(4);
            let weak = Rc::downgrade(&heap);
            let chunk = lua.load(source).set_name("=redis_environment");
            lua.gc_collect();
            // Chunk already owns one metered input copy. The lower buffer
            // loader reserves a second copy of exactly source.len(); permit
            // that copy but leave no allowance for the parsed/decoded graph.
            heap.set_memory_limit(Some(heap.memory_used().checked_add(source.len()).unwrap()));
            require_memory::<Function>(lua.with_memory_budget(|| chunk.into_function()));
            assert!(heap.memory_tripped());
            heap.set_memory_limit(None);
            lua.gc_collect();
            assert_eq!(lua.load("return 42").eval::<i64>().unwrap(), 42);
            weak
        };
        assert!(failed_then_recovered_heap.upgrade().is_none());
    }

    // A failed fresh destination must not poison the immutable process cache.
    let recovered_heap = {
        let (lua, heap, base, api) = fresh(97);
        let weak = Rc::downgrade(&heap);
        let (env, loading) = install(&lua, &base, &api).unwrap();
        protected_value(&lua, &env, 97);
        drop((loading, env));
        weak
    };
    assert!(recovered_heap.upgrade().is_none());
    println!("{COMPLETE}");
}
