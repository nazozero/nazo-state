//! Lua 5.5 binary string operations retain native format semantics. The
//! caller charges a conservative bound before the native code allocates.
use super::{strings::Budget, vm::invalid};
use omnilua::{Function, Lua, Table};

const NATIVE: &str = "nazo:lua:native-packing";
const FUNCTIONS: [&str; 3] = ["pack", "unpack", "packsize"];

pub(super) fn retain(lua: &Lua, strings: &Table) -> omnilua::Result<()> {
    let private = lua.create_table()?;
    for name in FUNCTIONS {
        private.raw_set(name, strings.raw_get::<_, Function>(name)?)?;
    }
    lua.set_named_registry_value(NATIVE, private)
}

pub(super) fn install(lua: &Lua, budget: &Budget) -> omnilua::Result<()> {
    let native: Table = lua.named_registry_value(NATIVE)?;
    lua.unset_named_registry_value(NATIVE)?;
    let remaining = budget.clone();
    let charge = lua.create_function(move |_, bytes: usize| {
        remaining
            .charge(bytes)
            .ok_or_else(|| invalid("string packing work budget exceeded"))
    })?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(br#"
        local kind, tostring, select, error, byte = type, tostring, select, error, string.byte
        local function text(s)
            if kind(s) == 'number' then s = tostring(s) end
            if kind(s) ~= 'string' then error('binary format expects a string', 3) end
            return s
        end
        local function format(s)
            s = text(s)
            if #s > 1024 then error('binary format exceeds work budget', 3) end
            return s
        end
        return function(native, charge)
            local function extent(fmt)
                -- Every directive has at most 16 bytes of native alignment
                -- and 16 bytes of fixed data, except explicit numeric sizes.
                -- Overestimate every byte and digit run; native owns parsing
                -- and rejects invalid directives. Never multiply an unchecked
                -- guest integer or allocate by an untrusted format length.
                local total, digits = 32 * #fmt, 0
                for i=1,#fmt do
                    local c = byte(fmt,i)
                    if c >= 48 and c <= 57 then
                        digits = digits * 10 + c - 48
                        if digits > 262144 then error('binary format size exceeds work budget', 3) end
                    else
                        total, digits = total + digits, 0
                    end
                end
                return total + digits
            end
            return {
                pack = function(fmt, ...)
                    fmt = format(fmt)
                    local count = select('#', ...)
                    if count > 127 then error('too many binary packing arguments', 2) end
                    local cost = extent(fmt) + 32 * count
                    for i=1,count do
                        local v = select(i,...)
                        if kind(v) == 'string' then cost = cost + 2 * #v end
                    end
                    charge(cost)
                    return native.pack(fmt, ...)
                end,
                unpack = function(fmt, data, position)
                    fmt, data = format(fmt), text(data)
                    charge(extent(fmt) + 3 * #data)
                    return native.unpack(fmt, data, position)
                end,
                packsize = function(fmt)
                    fmt = format(fmt)
                    -- Pure arithmetic; a large numeric result allocates no
                    -- payload. The bounded format is the only input work.
                    charge(2 * #fmt + 1)
                    return native.packsize(fmt)
                end,
            }
        end
    "#);
    let wrappers: Table = FACTORY.factory(lua)?.call((native, charge))?;
    let strings: Table = lua.globals().raw_get("string")?;
    for name in FUNCTIONS {
        strings.raw_set(name, wrappers.raw_get::<_, Function>(name)?)?;
    }
    Ok(())
}
