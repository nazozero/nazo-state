//! Lua 5.5 formatting uses the VM's standard primitive. Bound guest-controlled
//! output before it enters the native formatter; do not rewrite its values as
//! Lua 5.1 did. The pointer conversion is deliberately unavailable in sandbox.
use super::{strings::Budget, vm::invalid};
use omnilua::{Function, Lua, Table, Variadic};

const NATIVE: &str = "nazo:strings:format";

pub(super) fn retain(lua: &Lua, strings: &Table) -> omnilua::Result<()> {
    lua.set_named_registry_value(NATIVE, strings.raw_get::<_, Function>("format")?)
}

pub(super) fn install(lua: &Lua, strings: &Table, budget: &Budget) -> omnilua::Result<()> {
    let original: Function = lua.named_registry_value(NATIVE)?;
    lua.unset_named_registry_value(NATIVE)?;
    let remaining = budget.clone();
    let charge = lua.create_function(move |_, bytes: usize| {
        remaining
            .charge(bytes)
            .ok_or_else(|| invalid("string.format byte budget exceeded"))
    })?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(br#"
        local kind, tostring, select, error = type, tostring, select, error
        local byte = string.byte
        local function digit(c) return c and c >= 48 and c <= 57 end
        local function flag(c) return c == 45 or c == 43 or c == 32 or c == 35 or c == 48 end
        return function(charge, format, unpack)
            return function(fmt, ...)
                if kind(fmt) == 'number' then fmt = tostring(fmt) end
                if kind(fmt) ~= 'string' then error('string.format expects a string', 2) end
                local n, args = select('#', ...), {...}
                if n > 127 then error('too many format arguments', 2) end
                charge(#fmt)
                local pos, arg = 1, 0
                while pos <= #fmt do
                    local c = byte(fmt, pos)
                    pos = pos + 1
                    if c == 37 then
                        if byte(fmt, pos) == 37 then pos = pos + 1
                        else
                            arg = arg + 1
                            if arg > n then error('no value for format', 2) end
                            local flags, width, precision = 0, 0, 0
                            while flag(byte(fmt, pos)) do flags=flags+1; pos=pos+1 end
                            while digit(byte(fmt, pos)) do width=width+1; pos=pos+1 end
                            if byte(fmt, pos) == 46 then
                                pos=pos+1
                                while digit(byte(fmt, pos)) do precision=precision+1; pos=pos+1 end
                            end
                            if flags > 5 or width > 2 or precision > 2 then error('invalid format (too long)', 2) end
                            local op = byte(fmt, pos)
                            if op == nil then error('unfinished format', 2) end
                            if op == 112 then error('pointer formatting is unavailable in sandbox', 2) end
                            local value = args[arg]
                            if op == 115 then
                                -- Native %s uses tostring. Evaluate the guest
                                -- conversion once, then charge its actual bytes.
                                if kind(value) ~= 'string' then value=tostring(value); args[arg]=value end
                                charge(2 * #value + 99)
                            elseif op == 113 then
                                charge(kind(value) == 'string' and (5 * #value + 2) or 128)
                            elseif op == 97 or op == 65 or op == 101 or op == 69 or op == 102 or op == 103 or op == 71 then
                                charge(420)
                            elseif op == 99 or op == 100 or op == 105 or op == 111 or op == 117 or op == 120 or op == 88 then
                                charge(102)
                            else
                                error('invalid format conversion', 2)
                            end
                            pos = pos + 1
                        end
                    end
                end
                return format(fmt, unpack(args, 1, n))
            end
        end
    "#);
    let wrap = FACTORY.factory(lua)?;
    strings.raw_set(
        "format",
        wrap.call::<_, Function>(Variadic::from(vec![
            charge,
            original,
            super::tables::host_unpack(lua)?,
        ]))?,
    )
}
