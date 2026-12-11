//! Read-only Redis globals implemented with ordinary Lua tables and a private
//! backing graph. Only the public read operations translate a protected table;
//! user-created tables keep the interpreter's normal Lua 5.1 behavior.
use omnilua::{Function, Lua, Result, Table};
use std::sync::OnceLock;

// Only the fixed host program is shared. Loading it creates fresh prototypes,
// closures and environment tables in each VM's own metered heap. No Lua handle
// or caller-provided source crosses VM, thread, runtime or invocation boundaries.
static BOOTSTRAP_CODE: OnceLock<Box<[u8]>> = OnceLock::new();

pub(super) fn install(lua: &Lua, base: &Table, api: &Table) -> Result<(Table, Function)> {
    let chunk = if let Some(code) = BOOTSTRAP_CODE.get() {
        lua.load(code.as_ref())
            .set_name("=redis_environment")
            .into_function()?
    } else {
        let chunk = lua
            .load(BOOTSTRAP)
            .set_name("=redis_environment")
            .into_function()?;
        // Compilation and invocation keep their original error contract. A
        // failed optional serialization does not prevent using this fresh chunk.
        if let Ok(code) = chunk.dump(false) {
            let _ = BOOTSTRAP_CODE.set(code.into_boxed_slice());
        }
        chunk
    };
    chunk
        .call::<_, Function>(())?
        .call((base.clone(), api.clone()))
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
mod budget_tests;
