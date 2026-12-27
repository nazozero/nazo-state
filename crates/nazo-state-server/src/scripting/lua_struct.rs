//! Redis-compatible binary packing extension, backed by the shared host-work budget.
use super::{strings::Budget, vm::invalid};
use omnilua::{Function, Lua, LuaString, Value, Variadic};

type Result<T> = omnilua::Result<T>;
const MAX_FIELDS: usize = 127;
const NATIVE_LITTLE: bool = cfg!(target_endian = "little");
const LONG: usize = size_of::<std::ffi::c_long>();

#[derive(Clone, Copy)]
enum Kind {
    Integer { signed: bool, little: bool },
    Float { little: bool },
    Bytes,
    ZeroTerminated,
    Pad,
}

#[derive(Clone, Copy)]
struct Field {
    kind: Kind,
    align: usize,
    width: usize,
}

fn spend(budget: &Budget, bytes: usize) -> Result<()> {
    budget
        .charge(bytes)
        .ok_or_else(|| invalid("struct host byte budget exceeded"))
}

fn number(fmt: &mut &[u8], default: usize) -> Result<usize> {
    let mut result = None::<usize>;
    while let Some((first, rest)) = fmt.split_first() {
        if !first.is_ascii_digit() {
            break;
        }
        result = Some(
            result
                .unwrap_or(0)
                .checked_mul(10)
                .and_then(|v| v.checked_add(usize::from(first - b'0')))
                .filter(|&v| v <= i32::MAX as usize)
                .ok_or_else(|| invalid("integral size overflow"))?,
        );
        *fmt = rest;
    }
    Ok(result.unwrap_or(default))
}

fn parse(mut fmt: &[u8]) -> Result<Vec<Field>> {
    let mut fields = Vec::new();
    let mut little = NATIVE_LITTLE;
    let mut align = 1;
    while let Some((&op, tail)) = fmt.split_first() {
        fmt = tail;
        let width = match op {
            0 => break,
            b' ' => continue,
            b'<' | b'>' => {
                little = op == b'<';
                continue;
            }
            b'!' => {
                align = number(&mut fmt, align_of::<f64>().max(size_of::<i32>()))?;
                if !align.is_power_of_two() {
                    return Err(invalid("alignment is not a power of 2"));
                }
                continue;
            }
            b'x' | b'b' | b'B' => 1,
            b'h' | b'H' => 2,
            b'l' | b'L' => LONG,
            b'T' => size_of::<usize>(),
            b'i' | b'I' => {
                let width = number(&mut fmt, 4)?;
                if !(1..=32).contains(&width) {
                    return Err(invalid("integral width must be between 1 and 32"));
                }
                width
            }
            b'f' => 4,
            b'd' => 8,
            b'c' => number(&mut fmt, 1)?,
            b's' => 0,
            _ => return Err(invalid("invalid struct format option")),
        };
        if fields.len() == MAX_FIELDS {
            return Err(invalid("too many struct fields"));
        }
        let kind = match op {
            b'x' => Kind::Pad,
            b'c' => Kind::Bytes,
            b's' => Kind::ZeroTerminated,
            b'f' | b'd' => Kind::Float { little },
            _ => Kind::Integer {
                signed: op.is_ascii_lowercase(),
                little,
            },
        };
        fields.push(Field {
            kind,
            width,
            align: if op == b'c' {
                1
            } else {
                align.min(width).max(1)
            },
        });
    }
    Ok(fields)
}

fn padded(offset: usize, align: usize) -> Result<usize> {
    let mask = align - 1;
    offset
        .checked_add((align - (offset & mask)) & mask)
        .ok_or_else(|| invalid("struct size overflow"))
}

fn arg_number(value: &Value) -> Result<f64> {
    match value {
        Value::Integer(v) => Ok(*v as f64),
        Value::Number(v) => Ok(*v),
        _ => Err(invalid("struct expects a number")),
    }
}

fn argument(l: &Lua, value: &Value) -> Result<Value> {
    match value {
        Value::Integer(_) | Value::Number(_) => Ok(value.clone()),
        _ => {
            let coerce: Function = l.named_registry_value("nazo:struct:scalar")?;
            coerce.call(value.clone())
        }
    }
}

fn word_bytes(bytes: &[u8], little: bool) -> u64 {
    if little {
        bytes
            .iter()
            .rev()
            .fold(0u64, |n, v| (n << 8) | u64::from(*v))
    } else {
        bytes.iter().fold(0u64, |n, v| (n << 8) | u64::from(*v))
    }
}

fn write_word(out: &mut Vec<u8>, word: u64, width: usize, little: bool) {
    let bytes = word.to_le_bytes();
    out.extend((0..width).map(|idx| {
        let idx = if little { idx } else { width - 1 - idx };
        bytes.get(idx).copied().unwrap_or_default()
    }));
}

fn pack(lua: &Lua, budget: &Budget, fmt: &[u8], argv: Vec<Value>) -> Result<omnilua::LuaString> {
    let mut offset = 0_usize;
    let mut out = Vec::new();
    let mut args = argv.into_iter();
    for field in parse(fmt)? {
        let start = padded(offset, field.align)?;
        spend(budget, start - offset)?;
        out.resize(start, 0);
        if matches!(field.kind, Kind::Pad) {
            spend(budget, 1)?;
            out.push(0);
            offset = out.len();
            continue;
        }
        // The Lua wrapper supplies the byte length before the Rust string is copied.
        let next = args
            .next()
            .ok_or_else(|| invalid("missing struct pack argument"))?;
        let Value::Integer(length) = args
            .next()
            .ok_or_else(|| invalid("missing struct argument length"))?
        else {
            return Err(invalid("invalid struct argument length"));
        };
        let str_repr = args
            .next()
            .ok_or_else(|| invalid("missing struct argument representation"))?;
        match field.kind {
            Kind::Integer { little, .. } => {
                if length >= 0 {
                    spend(budget, length as usize)?;
                }
                let number = argument(lua, &next)?;
                let word = match number {
                    Value::Integer(value) => value as u64,
                    Value::Number(value) if value < 0.0 => (value as i64) as u64,
                    Value::Number(value) => value as u64,
                    _ => return Err(invalid("struct expects a number")),
                };
                spend(budget, field.width)?;
                write_word(&mut out, word, field.width, little);
            }
            Kind::Float { little } => {
                if length >= 0 {
                    spend(budget, length as usize)?;
                }
                let number = arg_number(&argument(lua, &next)?)?;
                let bits = if field.width == 4 {
                    u64::from((number as f32).to_bits())
                } else {
                    number.to_bits()
                };
                spend(budget, field.width)?;
                write_word(&mut out, bits, field.width, little);
            }
            Kind::Bytes | Kind::ZeroTerminated => {
                let Value::String(value) = str_repr else {
                    return Err(invalid("struct expects a string"));
                };
                let length =
                    usize::try_from(length).map_err(|_| invalid("invalid struct string"))?;
                let width = if field.width == 0 {
                    length
                } else {
                    field.width
                };
                if width > length {
                    return Err(invalid("struct string too short"));
                }
                spend(budget, length)?;
                spend(
                    budget,
                    width + usize::from(matches!(field.kind, Kind::ZeroTerminated)),
                )?;
                let value = value.as_bytes()?;
                out.extend(&value[..width]);
                if matches!(field.kind, Kind::ZeroTerminated) {
                    out.push(0);
                }
            }
            Kind::Pad => unreachable!(),
        }
        offset = out.len();
    }
    lua.create_string(out)
}

fn unpack(
    lua: &Lua,
    budget: &Budget,
    fmt: &[u8],
    data: &[u8],
    mut offset: usize,
) -> Result<Variadic<Value>> {
    let mut output = Vec::new();
    for field in parse(fmt)? {
        offset = padded(offset, field.align)?;
        let data = data
            .get(offset..)
            .ok_or_else(|| invalid("data string too short"))?;
        let width = match field.kind {
            Kind::Bytes if field.width == 0 => {
                let len = output
                    .pop()
                    .ok_or_else(|| invalid("format 'c0' needs a previous size"))?;
                let len = arg_number(&argument(lua, &len)?)?;
                if len < 0.0 || len > data.len() as f64 {
                    return Err(invalid("data string too short"));
                }
                len as usize
            }
            Kind::ZeroTerminated => {
                data.iter()
                    .position(|&v| v == 0)
                    .ok_or_else(|| invalid("unfinished string in data"))?
                    + 1
            }
            _ => field.width,
        };
        let value = data
            .get(..width)
            .ok_or_else(|| invalid("data string too short"))?;
        let value = match field.kind {
            Kind::Pad => {
                offset += width;
                continue;
            }
            Kind::Bytes | Kind::ZeroTerminated => {
                let content =
                    &value[..width - usize::from(matches!(field.kind, Kind::ZeroTerminated))];
                spend(budget, content.len())?;
                Value::String(lua.create_string(content)?)
            }
            Kind::Integer { signed, little } => {
                let bits = word_bytes(value, little);
                let n = if signed {
                    let shift = 64 - 8 * width.min(8);
                    ((bits << shift) as i64) >> shift
                } else {
                    bits as i64
                };
                Value::Integer(n)
            }
            Kind::Float { little } => {
                let bits = word_bytes(value, little);
                Value::Number(if width == 4 {
                    f64::from(f32::from_bits(bits as u32))
                } else {
                    f64::from_bits(bits)
                })
            }
        };
        output.push(value);
        offset += width;
    }
    let end = offset
        .checked_add(1)
        .and_then(|n| i64::try_from(n).ok())
        .ok_or_else(|| invalid("struct position overflow"))?;
    output.push(Value::Integer(end));
    Ok(Variadic::from(output))
}

pub(super) fn install(lua: &Lua, budget: &Budget) -> Result<()> {
    let lib = lua.create_table()?;
    static COERCE: super::vm::StaticChunk = super::vm::StaticChunk::new(b"return tonumber");
    let coerce = COERCE.factory(lua)?;
    lua.set_named_registry_value("nazo:struct:scalar", coerce)?;
    let remaining = budget.clone();
    let raw_pack = lua.create_function(
        move |lua, (fmt, size, args): (LuaString, usize, Variadic<Value>)| {
            spend(&remaining, size)?;
            pack(lua, &remaining, &fmt.as_bytes()?, args.into_vec())
        },
    )?;
    let remaining = budget.clone();
    let raw_unpack = lua.create_function(
        move |lua, (fmt, bytes, sizes): (LuaString, LuaString, Variadic<usize>)| {
            let [len, size, offset] = sizes.as_slice() else {
                return Err(invalid("invalid struct input lengths"));
            };
            let offset = offset
                .checked_sub(1)
                .ok_or_else(|| invalid("offset must be 1 or greater"))?;
            spend(&remaining, *len)?;
            spend(&remaining, *size)?;
            unpack(
                lua,
                &remaining,
                &fmt.as_bytes()?,
                &bytes.as_bytes()?,
                offset,
            )
        },
    )?;
    let remaining = budget.clone();
    let raw_size = lua.create_function(move |_, (fmt, size): (LuaString, usize)| {
        spend(&remaining, size)?;
        parse(&fmt.as_bytes()?)?
            .into_iter()
            .try_fold(0usize, |n, field| {
                if matches!(field.kind, Kind::ZeroTerminated)
                    || (matches!(field.kind, Kind::Bytes) && field.width == 0)
                {
                    return Err(invalid("struct field has no fixed size"));
                }
                padded(n, field.align)?
                    .checked_add(field.width)
                    .ok_or_else(|| invalid("struct size overflow"))
            })
    })?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(br#"
        local tonumber, tostring, type, select, error, floor = tonumber, tostring, type, select, error, math.floor
        local function bytes(value)
            if type(value) == 'number' then return tostring(value) end
            if type(value) ~= 'string' then error('struct expects a string') end
            return value
        end
        return function(pack, unpackbytes, size, unpack)
            return function(fmt, ...)
                fmt = bytes(fmt)
                local n, args = select('#', ...), {}
                if n > 127 then error('too many struct arguments') end
                for i=1,n do
                    local v = select(i, ...)
                    local text = type(v) == 'number' and tostring(v) or v
                    args[3*i-2] = v
                    args[3*i-1] = type(text) == 'string' and #text or -1
                    args[3*i] = text
                end
                return pack(fmt, #fmt, unpack(args, 1, n*3))
            end, function(fmt, data, offset)
                fmt, data = bytes(fmt), bytes(data)
                if offset == nil then offset = 1 end
                if type(offset) == 'string' and #offset > 128 then error('invalid struct offset') end
                offset = tonumber(offset)
                if not offset or offset < 1 then error('offset must be 1 or greater') end
                return unpackbytes(fmt, data, #fmt, #data, floor(offset))
            end, function(fmt)
                fmt = bytes(fmt)
                return size(fmt, #fmt)
            end
        end
    "#);
    let wrap = FACTORY.factory(lua)?;
    let (p, u, s): (Function, Function, Function) = wrap.call(Variadic::from(vec![
        raw_pack,
        raw_unpack,
        raw_size,
        super::tables::host_unpack(lua)?,
    ]))?;
    lib.raw_set("pack", p)?;
    lib.raw_set("unpack", u)?;
    lib.raw_set("size", s)?;
    lua.globals().raw_set("struct", lib)
}
