//! Redis-compatible signed 32-bit bit operations for scripts that use the optional host library.
use super::vm::{MAX_ARGUMENTS, invalid};
use omnilua::{Lua, Value, Variadic};

fn word(value: Value) -> omnilua::Result<u32> {
    let number = match value {
        Value::Integer(n) => return Ok(n as u32),
        Value::Number(n) => n,
        _ => return Err(invalid("bit argument must be a number")),
    };
    // Lua BitOp uses the low word after adding the IEEE-754 rounding bias.
    // This rounds fractions to even in the 32-bit range, not toward zero.
    Ok((number + 6_755_399_441_055_744.0).to_bits() as u32)
}

pub(super) fn install(lua: &Lua) -> omnilua::Result<()> {
    let bit = lua.create_table()?;
    for (name, op) in [
        ("tobit", (|value| value) as fn(u32) -> u32),
        ("bnot", |value| !value),
        ("bswap", u32::swap_bytes),
    ] {
        bit.raw_set(
            name,
            lua.create_function(move |_, value: Value| Ok(op(word(value)?) as i32))?,
        )?;
    }
    for (name, op) in [
        ("lshift", (|v, n| v << n) as fn(u32, u32) -> u32),
        ("rshift", |v, n| v >> n),
        ("arshift", |v, n| ((v as i32) >> n) as u32),
        ("rol", u32::rotate_left),
        ("ror", u32::rotate_right),
    ] {
        bit.raw_set(
            name,
            lua.create_function(move |_, (value, shift): (Value, Value)| {
                Ok(op(word(value)?, word(shift)? & 31) as i32)
            })?,
        )?;
    }
    for (name, op) in [
        ("band", (|lhs, rhs| lhs & rhs) as fn(u32, u32) -> u32),
        ("bor", |lhs, rhs| lhs | rhs),
        ("bxor", |lhs, rhs| lhs ^ rhs),
    ] {
        bit.raw_set(
            name,
            lua.create_function(move |_, values: Variadic<Value>| {
                if values.len() > MAX_ARGUMENTS {
                    return Err(invalid("too many bit arguments"));
                }
                let mut values = values.into_vec().into_iter();
                let initial = word(values.next().unwrap_or(Value::Nil))?;
                let result = values.try_fold(initial, |lhs, rhs| {
                    Ok::<_, omnilua::Error>(op(lhs, word(rhs)?))
                })?;
                Ok(result as i32)
            })?,
        )?;
    }
    bit.raw_set(
        "tohex",
        lua.create_function(move |lua, args: Variadic<Value>| {
            let mut args = args.into_vec().into_iter();
            let mut value = word(args.next().unwrap_or(Value::Nil))?;
            let digits = match args.next() {
                Some(width) => word(width)? as i32,
                None => 8,
            };
            let alphabet = if digits < 0 {
                b"0123456789ABCDEF"
            } else {
                b"0123456789abcdef"
            };
            let mut buffer = [0; 8];
            let bytes = &mut buffer[..digits.unsigned_abs().min(8) as usize];
            for digit in bytes.iter_mut().rev() {
                *digit = alphabet[(value & 15) as usize];
                value >>= 4;
            }
            lua.create_string(bytes)
        })?,
    )?;
    // Lua closures own the converters and native functions. Do not capture
    // rooted Lua handles in long-lived Rust callbacks: that would retain the VM.
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(br#"
        local tonumber, type, error, select = tonumber, type, error, select
        local function number(value)
            if type(value) == 'string' then
                if #value > 128 then error('bit numeric string exceeds budget') end
                return tonumber(value)
            end
            return value
        end
        return function(native, unpack)
            local bit = {}
            local function unary(f)
                return function(a) return f(number(a)) end
            end
            local function binary(f)
                return function(a,b) return f(number(a),number(b)) end
            end
            local function fold(f)
                return function(...)
                    local count = select('#',...)
                    if count > 128 then error('too many bit arguments') end
                    local t = {}
                    for i = 1,count do t[i] = number((select(i,...))) end
                    return f(unpack(t,1,count))
                end
            end
            bit.tobit, bit.bnot, bit.bswap = unary(native.tobit), unary(native.bnot), unary(native.bswap)
            bit.lshift, bit.rshift, bit.arshift = binary(native.lshift), binary(native.rshift), binary(native.arshift)
            bit.rol, bit.ror = binary(native.rol), binary(native.ror)
            bit.band, bit.bor, bit.bxor = fold(native.band), fold(native.bor), fold(native.bxor)
            bit.tohex = function(a,...)
                if select('#',...) == 0 then return native.tohex(number(a)) end
                return native.tohex(number(a),number((...)))
            end
            return bit
        end
    "#);
    let wrap = FACTORY.factory(lua)?;
    let bit: omnilua::Table = wrap.call((bit, super::tables::host_unpack(lua)?))?;
    lua.globals().raw_set("bit", bit)
}
