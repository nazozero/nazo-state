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
        move |_, (value, source, count): (LuaString, usize, usize)| {
            prepare_template(&template_budget, value, source, count)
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
    budget: &Budget,
    value: LuaString,
    source: usize,
    count: usize,
) -> omnilua::Result<(LuaString, bool)> {
    // The private wrapper checks and charges input bytes before this copy.
    let bytes = value.as_bytes()?;
    debug_assert!(bytes.len() <= MAX_TEMPLATE_BYTES);
    let mut units = bytes.iter().copied();
    let (mut literal, mut whole, mut captures) = (0, 0, 0);
    let mut trailing_percent = false;
    while let Some(byte) = units.next() {
        if byte != b'%' {
            literal += 1;
            continue;
        }
        match units.next() {
            Some(b'0') => whole += 1,
            Some(b'1'..=b'9') => captures += 1,
            Some(b'%') => literal += 1,
            None => trailing_percent = true,
            _ => literal += 1,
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
    // The Lua 5.5 matcher owns replacement syntax and error behavior.
    Ok((value, trailing_percent))
}

fn substitution_limit() -> omnilua::Error {
    invalid("string.gsub result exceeds substitution byte budget")
}

const WRAPPERS: &[u8] = br#"
local kind, tostring, tonumber, error = type, tostring, tonumber, error
local byte, integer = string.byte, math.tointeger
local min, max = math.min, math.max
local specials = {}
for i = 1, 10 do specials[byte('^$*+?.([%-', i)] = true end

local function as_string(value)
    if kind(value) == 'number' then return tostring(value) end
    if kind(value) == 'string' then return value end
    error('string pattern argument must be a string', 3)
end

local function index(value, default)
    if value == nil then return default end
    if kind(value) == 'string' then
        if #value > 128 then error('string pattern index exceeds byte limit', 3) end
        value = tonumber(value)
    end
    value = integer(value)
    if value == nil then error('string pattern index must be an integer', 3) end
    return value
end

return function(native, charge, template)
    local native_find, native_match, native_gmatch, native_gsub = native.find, native.match, native.gmatch, native.gsub
    local template_max, substitution_max = native.template_max, native.substitution_max
    local function prepare(subject, pattern, init, plain, finding)
        subject, pattern = as_string(subject), as_string(pattern)
        local n, m = #subject, #pattern
        if m > 128 then error('string pattern exceeds byte limit', 3) end
        local offset = index(init, 1)
        local position = offset < 0 and n + offset + 1 or offset
        position = max(1, min(position, n + 1))
        local magic = false
        if not (finding and plain) then
            for i = 1, m do
                if specials[byte(pattern, i)] then magic = true; break end
            end
        end
        local literal = finding and (plain or not magic)
        if literal then
            if n > 16384 then error('string search subject exceeds literal byte limit', 3) end
            charge((n - position + 2) * (m + 1))
        else
            -- Native matching has its own sandbox step limit. Bound input and
            -- each scan before entering it, including binary patterns.
            if n > 512 then error('string search subject exceeds pattern byte limit', 3) end
            charge((n + 1) * (m + 1))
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
    local function iterate(subject, pattern, init)
        local s, p, offset = prepare(subject, pattern, init, false, false)
        local iterator = native_gmatch(s, p, offset)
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
            limit = index(limit, count)
            count = limit <= 0 and 0 or min(count, limit)
        end
        local form = kind(replacement)
        if form == 'string' or form == 'number' then
            local value = form == 'string' and replacement or tostring(replacement)
            if #value > template_max then error('string.gsub replacement template exceeds byte limit', 2) end
            charge(#value)
            local prepared, trailing_percent = template(value, #s, count)
            if trailing_percent then
                if count == 0 then return s, 0 end
                charge((#s + 1) * (#p + 1))
                if native_find(s, p, 1, false) ~= nil then
                    error("invalid use of '%' in replacement string", 2)
                end
                return s, 0
            end
            return native_gsub(s, p, prepared, count)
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
