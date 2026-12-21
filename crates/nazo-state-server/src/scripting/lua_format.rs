//! Keep the versioned format primitive private behind a host-work budget.
use super::{strings::Budget, vm::invalid};
use omnilua::{Function, Lua, LuaString, Table, Value, Variadic};

const NATIVE: &str = "nazo:strings:format";

pub(super) fn retain(lua: &Lua, strings: &Table) -> omnilua::Result<()> {
    let original: Function = strings.raw_get("format")?;
    lua.set_named_registry_value(NATIVE, original)
}

struct Field {
    start: usize,
    end: usize,
    op: u8,
    width: usize,
    left: bool,
    zero: bool,
    alternate: bool,
    precision: Option<usize>,
}

fn validate(bytes: &[u8], sizes: &[usize], budget: &Budget) -> omnilua::Result<Vec<Field>> {
    let limit = || invalid("string.format byte budget exceeded");
    let mut fmt = bytes;
    let mut values = sizes.iter();
    let mut cost = bytes.len();
    let mut fields = Vec::new();
    while let Some(i) = fmt.iter().position(|&b| b == b'%') {
        let start = bytes.len() - fmt.len() + i;
        fmt = &fmt[i + 1..];
        if let Some(tail) = fmt.strip_prefix(b"%") {
            fmt = tail;
            continue;
        }
        let flags = fmt.iter().take_while(|b| b"-+ #0".contains(b)).count();
        if flags > 5 {
            return Err(invalid("invalid format (repeated flags)"));
        }
        let left = fmt[..flags].contains(&b'-');
        let zero = fmt[..flags].contains(&b'0');
        let alternate = fmt[..flags].contains(&b'#');
        fmt = &fmt[flags..];
        let width = fmt.iter().take_while(|b| b.is_ascii_digit()).count();
        if width > 2 {
            return Err(invalid("invalid format (width or precision too long)"));
        }
        let width_value = decimal(&fmt[..width]);
        fmt = &fmt[width..];
        let precision = if let Some(tail) = fmt.strip_prefix(b".") {
            let precision = tail.iter().take_while(|b| b.is_ascii_digit()).count();
            if precision > 2 {
                return Err(invalid("invalid format (width or precision too long)"));
            }
            fmt = &tail[precision..];
            Some(decimal(&tail[..precision]))
        } else {
            None
        };
        let Some((&op, tail)) = fmt.split_first() else {
            return Err(invalid("unfinished format"));
        };
        fmt = tail;
        let size = *values
            .next()
            .ok_or_else(|| invalid("no value for format"))?;
        let output = match op {
            b's' => size.saturating_add(99),
            b'q' => size.saturating_mul(4).saturating_add(2),
            b'c' | b'd' | b'i' | b'o' | b'u' | b'x' | b'X' => 102,
            b'e' | b'E' | b'f' | b'g' | b'G' => 420,
            _ => return Err(invalid("invalid Lua 5.1 format option")),
        };
        cost = cost
            .checked_add(size)
            .and_then(|n| n.checked_add(output))
            .ok_or_else(limit)?;
        fields.push(Field {
            start,
            end: bytes.len() - fmt.len(),
            op,
            width: width_value,
            left,
            zero,
            alternate,
            precision,
        });
    }
    budget.charge(cost).ok_or_else(limit)?;
    Ok(fields)
}

fn decimal(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |n, b| n * 10 + usize::from(b - b'0'))
}

fn numeric_integer(lua: &Lua, value: &Value) -> omnilua::Result<Option<i64>> {
    let parsed;
    let value = if let Value::String(_) = value {
        let tonumber: Function = lua.globals().raw_get("tonumber")?;
        parsed = tonumber.call::<_, Value>(value.clone())?;
        &parsed
    } else {
        value
    };
    Ok(match value {
        Value::Integer(v) => Some(*v),
        Value::Number(v) => Some(*v as i64),
        _ => None,
    })
}

fn unsigned(field: &Field, word: u64) -> String {
    let digits = match field.op {
        b'o' => format!("{word:o}"),
        b'x' => format!("{word:x}"),
        b'X' => format!("{word:X}"),
        _ => word.to_string(),
    };
    let zeros = field
        .precision
        .unwrap_or_default()
        .saturating_sub(digits.len());
    let prefix = match (field.op, field.alternate) {
        (b'o', true) if zeros == 0 => "0",
        (b'x', true) => "0x",
        (b'X', true) => "0X",
        _ => "",
    };
    let pad = field
        .width
        .saturating_sub(prefix.len() + digits.len() + zeros);
    if field.left {
        format!("{prefix}{}{digits}{}", "0".repeat(zeros), " ".repeat(pad))
    } else if field.zero && field.precision.is_none() {
        format!("{prefix}{}{digits}", "0".repeat(pad + zeros))
    } else {
        format!("{}{prefix}{}{digits}", " ".repeat(pad), "0".repeat(zeros))
    }
}

fn normalize(
    lua: &Lua,
    fmt: LuaString,
    fields: &[Field],
    bytes: &[u8],
    lengths: &[usize],
    mut args: Vec<Value>,
) -> omnilua::Result<(LuaString, Variadic<Value>)> {
    let mut substitutions = Vec::new();
    for (i, field) in fields.iter().enumerate() {
        match field.op {
            b's' if (field.precision.is_some() || lengths[i] < 100) => {
                if let Value::String(value) = &args[i] {
                    let value = value.as_bytes()?;
                    if let Some(end) = value.iter().position(|&b| b == 0) {
                        args[i] = Value::String(lua.create_string(&value[..end])?);
                    }
                }
            }
            b'c' => {
                let numeric = numeric_integer(lua, &args[i])?;
                if numeric.is_some_and(|v| v as u8 == 0) {
                    args[i] = Value::String(lua.create_string(b"")?);
                    let padding = if field.left {
                        0
                    } else {
                        field.width.saturating_sub(1)
                    };
                    let code = if padding == 0 {
                        "%s".into()
                    } else {
                        format!("%{padding}s")
                    };
                    substitutions.push((field.start, field.end, code));
                }
            }
            b'o' | b'u' | b'x' | b'X' => {
                if let Some(value) = numeric_integer(lua, &args[i])?.filter(|n| *n < 0) {
                    args[i] = Value::String(lua.create_string(unsigned(field, value as u64))?);
                    substitutions.push((field.start, field.end, "%s".into()));
                }
            }
            _ => {}
        }
    }
    if substitutions.is_empty() {
        return Ok((fmt, Variadic::from(args)));
    }
    let mut adjusted = Vec::with_capacity(bytes.len());
    let mut prev = 0;
    for (start, end, code) in substitutions {
        adjusted.extend_from_slice(&bytes[prev..start]);
        adjusted.extend_from_slice(code.as_bytes());
        prev = end;
    }
    adjusted.extend_from_slice(&bytes[prev..]);
    Ok((lua.create_string(adjusted)?, Variadic::from(args)))
}

pub(super) fn install(lua: &Lua, strings: &Table, budget: &Budget) -> omnilua::Result<()> {
    let original: Function = lua.named_registry_value(NATIVE)?;
    lua.unset_named_registry_value(NATIVE)?;
    let remaining = budget.clone();
    let guard = lua.create_function(
        move |lua, (fmt, lengths, args): (LuaString, Table, Variadic<Value>)| {
            let bytes: usize = lengths.raw_get(0)?;
            remaining
                .charge(bytes)
                .ok_or_else(|| invalid("string.format byte budget exceeded"))?;
            let sizes: Vec<usize> = (1..=args.len())
                .map(|i| lengths.raw_get(i))
                .collect::<omnilua::Result<_>>()?;
            let data = fmt.as_bytes()?;
            let fields = validate(&data, &sizes, &remaining)?;
            normalize(lua, fmt, &fields, &data, &sizes, args.into_vec())
        },
    )?;
    static FACTORY: super::vm::StaticChunk = super::vm::StaticChunk::new(
        br#"
        local type, tostring, select, error = type, tostring, select, error
        return function(guard, format)
            return function(fmt, ...)
                if type(fmt) == 'number' then fmt = tostring(fmt) end
                if type(fmt) ~= 'string' then error('string.format expects a string') end
                local n, sizes = select('#', ...), {[0]=#fmt}
                if n > 127 then error('too many format arguments') end
                for i=1,n do
                    local value = select(i, ...)
                    sizes[i] = type(value) == 'string' and #value or 32
                end
                return format(guard(fmt, sizes, ...))
            end
        end
    "#,
    );
    let wrap = FACTORY.factory(lua)?;
    strings.raw_set("format", wrap.call::<_, Function>((guard, original))?)
}
