//! Read-only Redis globals implemented with ordinary Lua tables and a private
//! backing graph. Only the public read operations translate a protected table;
//! user-created tables keep the interpreter's normal Lua 5.1 behavior.
use omnilua::{Function, Lua, Result, Table};
use std::sync::OnceLock;

/// One service-owned internal program, never a user source/Function/GC handle.
/// An empty owner allocates nothing. The fixed cap only controls whether this
/// optional cache is populated; an oversize program keeps using its source.
#[derive(Default)]
pub(crate) struct Bootstrap(OnceLock<Vec<u8>>);
const MAX_BOOTSTRAP_BYTES: usize = 64 * 1024;

pub(super) fn install(
    lua: &Lua,
    base: &Table,
    api: &Table,
    bootstrap: &Bootstrap,
) -> Result<(Table, Function)> {
    let factory = if let Some(bytes) = bootstrap.0.get() {
        // Load only this fixed internal artifact into a fresh VM; no prototype
        // or closure crosses owners. Full debug names preserve Lua 5.1's
        // synthetic _ENV binding. The cache cap is not a general proof of
        // undump's temporary allocation budget.
        lua.load(bytes)
            .set_name("=redis_environment")
            .eval::<Function>()?
    } else {
        let chunk = lua
            .load(BOOTSTRAP)
            .set_name("=redis_environment")
            .into_function()?;
        if let Some((bytes, _reservation)) = chunk.try_dump_lua51(MAX_BOOTSTRAP_BYTES)? {
            // The producer's temporary heap charge ends after publication.
            // Retained capacity remains a bounded resource of this owner; it
            // is not freed when that reservation is refunded. A losing first
            // initializer drops its complete bytes without retaining its VM.
            let _ = bootstrap.0.set(bytes);
        }
        chunk.call::<_, Function>(())?
    };
    factory.call((base.clone(), api.clone()))
}

const BOOTSTRAP: &str = r#"
return function(base, api)
    local rawget, rawset, next = rawget, rawset, next
    local getmetatable, setmetatable = getmetatable, setmetatable
    local type, error, unpack = type, error, unpack
    local original_pairs, original_ipairs = pairs, ipairs
    local proxies, backing = {}, {}
    local loading = false
    local loadapi = {}
    local function readonly() error('Attempt to modify a readonly table', 2) end
    local freeze
    local function translate(v) return proxies[v] or v end
    local function missing(name)
        error("Script attempted to access nonexistent global variable '" .. tostring(name) .. "'", 2)
    end
    freeze = function(t)
        if type(t) ~= 'table' then return t end
        local cached = proxies[t]
        if cached then return cached end
        local p = {}
        proxies[t] = p
        backing[p] = t
        setmetatable(p, {
            __index = function(_, key) return translate(rawget(t, key)) end,
            __newindex = readonly,
            __metatable = false
        })
        for _, v in next, t do if type(v) == 'table' then freeze(v) end end
        return p
    end
    local env = {}
    proxies[base], backing[env] = env, base
    rawset(base, '_G', base)
    setmetatable(env, {
        __index = function(_, key)
            if loading then
                if key == 'redis' then return freeze(loadapi) end
                return missing(key)
            end
            local v = rawget(base, key)
            if v == nil then return missing(key) end
            return translate(v)
        end,
        __newindex = readonly,
        __metatable = false
    })
    base.rawget = function(t, k)
        local original = backing[t]
        if original then return translate(rawget(original, k)) end
        return rawget(t, k)
    end
    base.rawset = function(t, k, v)
        if backing[t] then return readonly() end
        return rawset(t, k, v)
    end
    base.next = function(t, k)
        local original = backing[t]
        if original then
            local nk, v = next(original, k)
            return nk, translate(v)
        end
        return next(t, k)
    end
    base.pairs = function(t)
        if backing[t] then return base.next, t, nil end
        return original_pairs(t)
    end
    base.ipairs = function(t)
        if backing[t] then
            local function step(t, i)
                i = i + 1
                local v = base.rawget(t, i)
                if v ~= nil then return i, v end
            end
            return step, t, 0
        end
        return original_ipairs(t)
    end
    base.getmetatable = function(t)
        if t == env then return false end
        return translate(getmetatable(backing[t] or t))
    end
    base.setmetatable = function(t, mt)
        if backing[t] then return readonly() end
        return setmetatable(t, backing[mt] or mt)
    end
    base.unpack = function(t, i, j) return unpack(backing[t] or t, i, j) end
    for _, name in ipairs({'insert', 'remove', 'sort', 'setn'}) do
        local fn = base.table[name]
        if fn then
            base.table[name] = function(t, ...)
                if backing[t] then return readonly() end
                return fn(t, ...)
            end
        end
    end
    for _, name in ipairs({'concat', 'maxn', 'getn'}) do
        local fn = base.table[name]
        if fn then base.table[name] = function(t, ...) return fn(backing[t] or t, ...) end end
    end
    for _, value in next, base do if type(value) == 'table' then freeze(value) end end
    local stringmeta = getmetatable('')
    if type(stringmeta) == 'table' then freeze(stringmeta) end
    freeze(loadapi)
    return env, function(value)
        loading = value
        if value then
            loadapi.register_function = api.register_function
            loadapi.log = api.log
            loadapi.LOG_DEBUG = api.LOG_DEBUG
            loadapi.LOG_VERBOSE = api.LOG_VERBOSE
            loadapi.LOG_NOTICE = api.LOG_NOTICE
            loadapi.LOG_WARNING = api.LOG_WARNING
            loadapi.REDIS_VERSION = api.REDIS_VERSION
            loadapi.REDIS_VERSION_NUM = api.REDIS_VERSION_NUM
        end
    end
end
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::vm::Vm;
    use std::sync::{Arc, mpsc};

    #[test]
    fn bootstrap_cache_keeps_fixed_bytes_without_retaining_producer_vms() {
        let bootstrap = Bootstrap::default();
        assert!(bootstrap.0.get().is_none());
        let mut address = None;
        for _ in 0..3 {
            let vm = Vm::new(&bootstrap).unwrap();
            let live = Arc::downgrade(&vm.running);
            assert_eq!(
                vm.compiled(
                    b"assert(getmetatable(_G)==false);collectgarbage();return 17",
                    "@user_script",
                )
                .unwrap()
                .call::<_, i64>(())
                .unwrap(),
                17
            );
            let bytes = bootstrap
                .0
                .get()
                .expect("fixed program must fit its cache cap");
            assert!(bytes.starts_with(b"\x1bLua"));
            assert!(bytes.capacity() <= MAX_BOOTSTRAP_BYTES);
            if let Some(previous) = address {
                assert_eq!(bytes.as_ptr(), previous);
            } else {
                eprintln!(
                    "bootstrap_archive encoded_bytes={} retained_capacity={} max_capacity={}",
                    bytes.len(),
                    bytes.capacity(),
                    MAX_BOOTSTRAP_BYTES
                );
                address = Some(bytes.as_ptr());
            }
            drop(vm);
            assert!(live.upgrade().is_none(), "archive retained the VM graph");
        }
    }

    #[test]
    fn bootstrap_first_use_can_publish_from_independent_threads() {
        let bootstrap = Bootstrap::default();
        std::thread::scope(|scope| {
            let mut starts = Vec::new();
            let mut joins = Vec::new();
            for _ in 0..4 {
                let bootstrap = &bootstrap;
                let (start, ready) = mpsc::channel();
                starts.push(start);
                joins.push(scope.spawn(move || {
                    if ready.recv().is_err() {
                        return;
                    }
                    let vm = Vm::new(bootstrap).unwrap();
                    let live = Arc::downgrade(&vm.running);
                    assert_eq!(
                        vm.compiled(b"return cjson.encode_number_precision()", "@user_script")
                            .unwrap()
                            .call::<_, i64>(())
                            .unwrap(),
                        14
                    );
                    drop(vm);
                    assert!(live.upgrade().is_none());
                }));
            }
            // Unwind drops unsent gates before the scope joins existing
            // workers if any subsequent thread could not be spawned.
            for start in starts {
                start.send(()).unwrap();
            }
            for join in joins {
                join.join().unwrap();
            }
        });
        let bytes = bootstrap.0.get().unwrap();
        assert!(!bytes.is_empty() && bytes.capacity() <= MAX_BOOTSTRAP_BYTES);
    }
}
