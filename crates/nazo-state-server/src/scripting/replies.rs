//! Translate script values at the client RESP boundary.
use super::{MAX_BYTES, invalid};
use crate::{resp, resp_codec::RespVersion};
use omnilua::{Lua, Value};

pub(super) fn line(out: &mut Vec<u8>, prefix: &[u8], bytes: &[u8]) {
    out.extend_from_slice(prefix);
    out.extend(
        bytes
            .iter()
            .map(|&b| if matches!(b, b'\r' | b'\n') { b' ' } else { b }),
    );
    out.extend_from_slice(b"\r\n");
}

pub(super) fn tag(lua: &Lua, key: &str, bytes: &[u8]) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    table.raw_set(key, lua.create_string(bytes)?)?;
    Ok(Value::Table(table))
}

pub(super) fn write(
    out: &mut Vec<u8>,
    client: RespVersion,
    inner: RespVersion,
    value: Value,
) -> omnilua::Result<()> {
    write_value(out, client, inner, value, 0, &mut 0)
}

fn write_value(
    out: &mut Vec<u8>,
    version: RespVersion,
    inner: RespVersion,
    value: Value,
    depth: usize,
    items: &mut usize,
) -> omnilua::Result<()> {
    *items += 1;
    if depth > 16 || *items > 1024 || out.len() > MAX_BYTES {
        return Err(invalid("script reply exceeds limits"));
    }
    match value {
        Value::Boolean(b) if inner == RespVersion::Resp3 && version == RespVersion::Resp3 => {
            out.extend_from_slice(if b { b"#t\r\n" } else { b"#f\r\n" });
        }
        Value::Nil => out.extend_from_slice(resp::nil(version)),
        Value::Boolean(false) if inner == RespVersion::Resp2 => {
            out.extend_from_slice(resp::nil(version))
        }
        Value::Boolean(b) => resp::int(out, i64::from(b)),
        Value::Integer(i) => resp::int(out, i),
        Value::Number(n) => resp::int(
            out,
            if (i64::MIN as f64..-(i64::MIN as f64)).contains(&n) {
                n as i64
            } else {
                i64::MIN
            },
        ),
        Value::String(s) => {
            let bytes = s.as_bytes()?;
            if bytes.len().saturating_add(out.len()) > MAX_BYTES {
                return Err(invalid("script reply exceeds byte limit"));
            }
            resp::bulk(out, Some(&bytes));
        }
        Value::Table(t) => {
            if let Value::String(s) = t.raw_get("err")? {
                line(out, b"-", &s.as_bytes()?);
            } else if let Value::String(s) = t.raw_get("ok")? {
                line(out, b"+", &s.as_bytes()?);
            } else if let Value::String(big) = t.raw_get("big_number")? {
                let bytes = big.as_bytes()?;
                if version == RespVersion::Resp3 {
                    line(out, b"(", &bytes);
                } else {
                    resp::bulk(out, Some(&bytes));
                }
            } else if let Value::Table(data) = t.raw_get("verbatim_string")? {
                let format: omnilua::LuaString = data.raw_get("format")?;
                let text: omnilua::LuaString = data.raw_get("string")?;
                let bytes = text.as_bytes()?;
                if version == RespVersion::Resp3 {
                    let format = format.as_bytes()?;
                    if format.len() != 3 {
                        return Err(invalid("verbatim reply format must have 3 bytes"));
                    }
                    out.extend_from_slice(resp::numeric_line(
                        &mut [0; 24],
                        b'=',
                        (bytes.len() + 4) as i64,
                    ));
                    out.extend_from_slice(&format);
                    out.push(b':');
                    out.extend_from_slice(&bytes);
                    out.extend_from_slice(b"\r\n");
                } else {
                    resp::bulk(out, Some(&bytes));
                }
            } else if let Some(number) = match t.raw_get("double")? {
                Value::Integer(i) => Some(i as f64),
                Value::Number(n) => Some(n),
                _ => None,
            } {
                let number = if number.is_nan() {
                    "nan".into()
                } else {
                    number.to_string()
                };
                if version == RespVersion::Resp3 {
                    line(out, b",", number.as_bytes());
                } else {
                    resp::bulk(out, Some(number.as_bytes()));
                }
            } else if let Value::Table(map) = t.raw_get("map")? {
                write_pairs(out, version, inner, map, false, depth, items)?;
            } else if let Value::Table(set) = t.raw_get("set")? {
                write_pairs(out, version, inner, set, true, depth, items)?;
            } else {
                let mut values = Vec::new();
                for i in 1..=1025 {
                    let v: Value = t.raw_get(i)?;
                    if matches!(v, Value::Nil) {
                        break;
                    }
                    values.push(v);
                }
                if values.len() > 1024 - *items {
                    return Err(invalid("script reply exceeds item limit"));
                }
                out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', values.len() as i64));
                for v in values {
                    write_value(out, version, inner, v, depth + 1, items)?;
                }
            }
        }
        _ => return Err(invalid("unsupported script return value")),
    }
    if out.len() > MAX_BYTES {
        return Err(invalid("script reply exceeds byte limit"));
    }
    Ok(())
}

fn write_pairs(
    out: &mut Vec<u8>,
    version: RespVersion,
    inner: RespVersion,
    table: omnilua::Table,
    set: bool,
    depth: usize,
    items: &mut usize,
) -> omnilua::Result<()> {
    let multiplier = if set { 1 } else { 2 };
    let mut pairs = Vec::new();
    for pair in table.raw_pairs_iter()? {
        if pairs.len() >= (1024 - *items) / multiplier {
            return Err(invalid("script reply exceeds item limit"));
        }
        pairs.push(pair?);
    }
    let (kind, length) = match (version, set) {
        (RespVersion::Resp3, true) => (b'~', pairs.len()),
        (RespVersion::Resp3, false) => (b'%', pairs.len()),
        (RespVersion::Resp2, _) => (b'*', pairs.len() * multiplier),
    };
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], kind, length as i64));
    for (key, value) in pairs {
        write_value(out, version, inner, key, depth + 1, items)?;
        if !set {
            write_value(out, version, inner, value, depth + 1, items)?;
        }
    }
    Ok(())
}
