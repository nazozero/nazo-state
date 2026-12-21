//! Bounded access to the pinned Lua pattern matcher.
use super::{strings::Budget, vm::invalid};
use omnilua::{Function, Lua, LuaString, Table};

const PRIVATE_MATCHERS: &str = "nazo.script.private_pattern_matchers";
const MATCHERS: [&str; 4] = ["find", "match", "gmatch", "gsub"];
const MAX_TEMPLATE_BYTES: usize = 1024;
const MAX_SUBSTITUTION_BYTES: usize = 64 * 1024;

pub(super) fn retain(lua: &Lua, strings: &Table) -> omnilua::Result<()> {
    let private = lua.create_table()?;
    for name in MATCHERS {
        private.raw_set(name, strings.raw_get::<_, Function>(name)?)?;
    }
    private.raw_set("template_max", MAX_TEMPLATE_BYTES)?;
    private.raw_set("substitution_max", MAX_SUBSTITUTION_BYTES)?;
    lua.set_named_registry_value(PRIVATE_MATCHERS, private)
}

pub(super) fn install(lua: &Lua, budget: &Budget) -> omnilua::Result<()> {
    let private: Table = lua.named_registry_value(PRIVATE_MATCHERS)?;
    lua.unset_named_registry_value(PRIVATE_MATCHERS)?;
    let scan_budget = budget.clone();
    let charge = lua.create_function(move |_, bytes: usize| {
        scan_budget
            .charge(bytes)
            .ok_or_else(|| invalid("string pattern work budget exceeded"))
    })?;
    let template_budget = budget.clone();
    let template = lua.create_function(
        move |lua, (value, source, count): (LuaString, usize, usize)| {
            prepare_template(lua, &template_budget, value, source, count)
        },
    )?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(WRAPPERS);
    let make = FACTORY.factory(lua)?;
    let wrappers: Table = make.call((private, charge, template))?;
    let strings: Table = lua.globals().raw_get("string")?;
    for name in MATCHERS {
        strings.raw_set(name, wrappers.raw_get::<_, Function>(name)?)?;
    }
    Ok(())
}

fn prepare_template(
    lua: &Lua,
    budget: &Budget,
    value: LuaString,
    source: usize,
    count: usize,
) -> omnilua::Result<LuaString> {
    // The private wrapper checks and charges input bytes before this copy.
    let bytes = value.as_bytes()?;
    debug_assert!(bytes.len() <= MAX_TEMPLATE_BYTES);
    let mut units = bytes.iter().copied();
    let (mut literal, mut whole, mut captures) = (0, 0, 0);
    let mut normalize = false;
    while let Some(byte) = units.next() {
        if byte != b'%' {
            literal += 1;
            continue;
        }
        match units.next() {
            Some(b'0') => whole += 1,
            Some(b'1'..=b'9') => captures += 1,
            Some(b'%') => literal += 1,
            _ => {
                normalize = true;
                literal += 1;
            }
        }
    }
    // Native substitutions advance past matches. For any one capture token,
    // byte ranges across all matches are disjoint. Position captures can add
    // up to three ASCII digits per match for the 512-byte subject limit.
    let mut output = source;
    if count != 0 {
        output += literal * count + whole * source + captures * (source + 3 * count);
    }
    if output > MAX_SUBSTITUTION_BYTES {
        return Err(substitution_limit());
    }
    budget.charge(2 * output).ok_or_else(substitution_limit)?;
    if !normalize {
        return Ok(value);
    }
    // Lua 5.1 copies an unknown escape's operand, or a NUL after a
    // final percent. The pinned matcher implements a stricter grammar.
    budget
        .charge(2 * bytes.len())
        .ok_or_else(substitution_limit)?;
    let mut result = Vec::with_capacity(bytes.len());
    let mut units = bytes.iter().copied();
    while let Some(byte) = units.next() {
        if byte == b'%' {
            let next = units.next().unwrap_or(0);
            if next == b'%' || next.is_ascii_digit() {
                result.push(b'%');
            }
            result.push(next);
        } else {
            result.push(byte);
        }
    }
    lua.create_string(result)
}

fn substitution_limit() -> omnilua::Error {
    invalid("string.gsub result exceeds substitution byte budget")
}

const WRAPPERS: &[u8] = br#"
local kind, tostring, tonumber, error = type, tostring, tonumber, error
local byte, sub, floor, ceil = string.byte, string.sub, math.floor, math.ceil
local min, huge = math.min, math.huge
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

return function(native, charge, template)
    local native_find, native_match, native_gmatch, native_gsub = native.find, native.match, native.gmatch, native.gsub
    local template_max, substitution_max = native.template_max, native.substitution_max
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
    local function find(subject, pattern, init, plain)
        local s, p, offset, literal = prepare(subject, pattern, init, plain, true)
        return native_find(s, p, offset, literal)
    end
    local function matches(subject, pattern, init)
        local s, p, offset = prepare(subject, pattern, init, false, false)
        return native_match(s, p, offset)
    end
    local function iterate(subject, pattern)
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
    local function substitute(subject, pattern, replacement, limit)
        local s, p = prepare(subject, pattern, nil, false, false)
        local count = byte(p, 1) == 94 and 1 or #s + 1
        if limit ~= nil then
            if kind(limit) == 'string' then
                if #limit > 128 then error('string.gsub count exceeds byte limit', 2) end
                limit = tonumber(limit)
            end
            if kind(limit) ~= 'number' or limit ~= limit or limit == huge or limit == -huge then
                error('string.gsub count must be a number', 2)
            end
            count = limit <= 0 and 0 or min(count, floor(limit))
        end
        local form = kind(replacement)
        if form == 'string' or form == 'number' then
            local value = form == 'string' and replacement or tostring(replacement)
            if #value > template_max then error('string.gsub replacement template exceeds byte limit', 2) end
            charge(#value)
            return native_gsub(s, p, template(value, #s, count), count)
        end
        if form ~= 'function' and form ~= 'table' then
            error('string.gsub replacement must be a string, function or table', 2)
        end
        charge(2 * #s)
        local remaining = substitution_max - #s
        local function checked(value)
            local ty = kind(value)
            if ty == 'number' then value, ty = tostring(value), 'string' end
            if ty == 'string' then
                remaining = remaining - #value
                if remaining < 0 then error('string.gsub result exceeds substitution byte budget', 3) end
                -- Native coercion, appending, and the final Lua string can copy.
                charge(3 * #value)
            end
            return value
        end
        if form == 'table' then
            return native_gsub(s, p, function(key)
                return checked(replacement[key])
            end, count)
        end
        return native_gsub(s, p, function(...)
            return checked(replacement(...))
        end, count)
    end
    return {find=find, match=matches, gmatch=iterate, gsub=substitute}
end
"#;
