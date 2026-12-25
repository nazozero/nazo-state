//! Lua 5.5's native UTF-8 library behind the shared invocation work budget.
use super::{strings::Budget, vm::invalid};
use omnilua::{Lua, Table};

const NATIVE: &str = "nazo:lua:native-utf8";

pub(super) fn retain(lua: &Lua) -> omnilua::Result<()> {
    lua.set_named_registry_value(NATIVE, lua.globals().raw_get::<_, Table>("utf8")?)
}

pub(super) fn install(lua: &Lua, budget: &Budget) -> omnilua::Result<()> {
    let native: Table = lua.named_registry_value(NATIVE)?;
    lua.unset_named_registry_value(NATIVE)?;
    let remaining = budget.clone();
    let charge = lua.create_function(move |_, bytes: usize| {
        remaining
            .charge(bytes)
            .ok_or_else(|| invalid("utf8 work budget exceeded"))
    })?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(br#"
        local kind, tostring, tonumber, integer, select, error = type, tostring, tonumber, math.tointeger, select, error
        local function text(s)
            if kind(s) == 'number' then s = tostring(s) end
            if kind(s) ~= 'string' then error('utf8 expects a string', 3) end
            return s
        end
        local function index(v, default, len)
            if v == nil then v = default end
            if kind(v) == 'string' then
                if #v > 128 then error('utf8 index exceeds byte limit', 3) end
                v = tonumber(v)
            end
            v = integer(v)
            if v == nil then error('utf8 expects integer index', 3) end
            return v < 0 and (len + v + 1) or v
        end
        return function(native, charge)
            local lib = {charpattern = native.charpattern}
            local function linear(s, ...)
                s = text(s)
                charge(3 * #s + 1)
                return s
            end
            function lib.len(s, ...) return native.len(linear(s), ...) end
            function lib.offset(s, ...) return native.offset(linear(s), ...) end
            function lib.codepoint(s, first, last, lax)
                s = linear(s)
                local i = index(first, 1, #s)
                local j = index(last, first or 1, #s)
                if i >= 1 and j <= #s and j >= i and j - i + 1 > 4096 then
                    error('utf8.codepoint result exceeds work budget', 2)
                end
                return native.codepoint(s, first, last, lax)
            end
            function lib.char(...)
                local n = select('#', ...)
                if n > 4096 then error('utf8.char work budget exceeded', 2) end
                charge(12 * n + 1)
                return native.char(...)
            end
            function lib.codes(s, lax)
                local iter, state, first = native.codes(linear(s), lax)
                -- The native iterator copies its subject each time. Charge the
                -- actual argument before every call, including manual calls.
                return function(subject, pos) return iter(linear(subject), pos) end, state, first
            end
            return lib
        end
    "#);
    let library: Table = FACTORY.factory(lua)?.call((native, charge))?;
    lua.globals().raw_set("utf8", library)
}
