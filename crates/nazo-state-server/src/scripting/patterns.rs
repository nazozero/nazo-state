//! Bounded access to the pinned Lua pattern matcher.
use super::{strings::Budget, vm::invalid};
use omnilua::{Function, Lua, Table};

const PRIVATE_MATCHERS: &str = "nazo.script.private_pattern_matchers";

pub(super) fn retain(lua: &Lua, strings: &Table) -> omnilua::Result<()> {
    let private = lua.create_table()?;
    for name in ["find", "match", "gmatch"] {
        private.raw_set(name, strings.raw_get::<_, Function>(name)?)?;
    }
    lua.set_named_registry_value(PRIVATE_MATCHERS, private)
}

pub(super) fn install(lua: &Lua, budget: &Budget) -> omnilua::Result<()> {
    let private: Table = lua.named_registry_value(PRIVATE_MATCHERS)?;
    lua.unset_named_registry_value(PRIVATE_MATCHERS)?;
    let budget = budget.clone();
    let charge = lua.create_function(move |_, bytes: usize| {
        budget
            .charge(bytes)
            .ok_or_else(|| invalid("string pattern work budget exceeded"))
    })?;
    let make: Function = lua.load(WRAPPERS).eval()?;
    let (find, matches, iterate): (Function, Function, Function) = make.call((private, charge))?;
    let strings: Table = lua.globals().raw_get("string")?;
    strings.raw_set("find", find)?;
    strings.raw_set("match", matches)?;
    strings.raw_set("gmatch", iterate)
}

const WRAPPERS: &[u8] = br#"
local kind, tostring, tonumber, error = type, tostring, tonumber, error
local byte, sub, floor, ceil = string.byte, string.sub, math.floor, math.ceil
local specials = {}
for i = 1, 10 do specials[byte('^$*+?.([%-', i)] = true end

local function as_string(value)
    if kind(value) == 'number' then return tostring(value) end
    if kind(value) == 'string' then return value end
    error('string pattern argument must be a string', 3)
end

local function start(value, len)
    if value == nil then return 1 end
    if kind(value) == 'string' then
        if #value > 128 then error('string pattern index exceeds byte limit', 3) end
        value = tonumber(value)
    end
    if kind(value) ~= 'number' or value ~= value then
        error('string pattern start must be an integer', 3)
    end
    value = value < 0 and ceil(value) or floor(value)
    if value < 0 then value = len + value + 1 end
    if value < 1 then return 1 end
    -- Redis's Lua 5.1 clamps the start instead of returning nil early.
    if value > len + 1 then return len + 1 end
    return value
end

return function(native, charge)
    local native_find, native_match, native_gmatch = native.find, native.match, native.gmatch
    local function prepare(subject, pattern, init, plain, finding)
        subject, pattern = as_string(subject), as_string(pattern)
        local n, m = #subject, #pattern
        if m > 128 then error('string pattern exceeds byte limit', 3) end
        local offset = start(init, n)
        local magic, pattern_end = false, m
        if not (finding and plain) then
            for i = 1, m do
                local c = byte(pattern, i)
                if c == 0 then
                    pattern_end = i - 1
                    break
                end
                if specials[c] then magic = true end
            end
        end
        local literal = finding and (plain or not magic)
        if literal then
            if n > 16384 then error('string search subject exceeds literal byte limit', 3) end
            -- Plain search does not charge native backtracking steps.
            charge((n - offset + 2) * (m + 1))
        else
            -- Bound each native scan and recursion depth in addition to the
            -- matcher's sandbox step counter and the shared work allowance.
            if n > 512 then error('string search subject exceeds pattern byte limit', 3) end
            charge((n + 1) * (m + 1))
            -- Lua 5.1 treats a NUL as the end of a pattern, but not a
            -- literal needle. Byte-oriented subjects remain untouched.
            if pattern_end < m then pattern = sub(pattern, 1, pattern_end) end
        end
        return subject, pattern, offset, literal
    end
    return function(subject, pattern, init, plain)
        local s, p, offset, literal = prepare(subject, pattern, init, plain, true)
        return native_find(s, p, offset, literal)
    end, function(subject, pattern, init)
        local s, p, offset = prepare(subject, pattern, init, false, false)
        return native_match(s, p, offset)
    end, function(subject, pattern)
        local s, p = prepare(subject, pattern, nil, false, false)
        -- The older API ignores a third argument. Keep the native 5.1
        -- iterator's capture positions and advance rule for empty matches.
        local iterator = native_gmatch(s, p)
        local step = #p + 1
        local function finish(...)
            if ... == nil then iterator = nil end
            return ...
        end
        return function()
            if iterator == nil then return end
            charge(step)
            return finish(iterator())
        end
    end
end
"#;
