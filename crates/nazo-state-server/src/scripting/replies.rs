//! Translate script values at the client RESP boundary.
use super::{MAX_BYTES, invalid};
use crate::{
    resp,
    resp_codec::{self, Frame, RespVersion},
};
use crate::{resp::MAX_FRAME, scripting::MAX_REPLY_NODES};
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

use crate::engine::ReadReply;
pub(super) enum FunctionReply {
    Packed(Packed),
    Encoded(Vec<u8>),
    Bulk(Option<Vec<u8>>),
    Array(Vec<u8>, Vec<Option<std::ops::Range<usize>>>),
}
impl FunctionReply {
    pub(super) fn from_read(read: ReadReply<'_>, capacity: usize) -> Self {
        match read {
            ReadReply::Value { bytes, .. } => Self::Bulk(bytes.map(<[u8]>::to_vec)),
            ReadReply::Array(values) => {
                let mut data = Vec::with_capacity(capacity);
                let spans = values
                    .iter()
                    .map(|v| {
                        v.map(|bytes| {
                            let start = data.len();
                            data.extend_from_slice(bytes);
                            start..data.len()
                        })
                    })
                    .collect();
                Self::Array(data, spans)
            }
        }
    }
    pub(super) fn into_lua(self, lua: &Lua, inner: RespVersion) -> omnilua::Result<Value> {
        match self {
            Self::Packed(data) => data.into_lua(lua),
            Self::Encoded(wire) => nested_reply(lua, &wire, inner),
            Self::Bulk(bytes) => read_item(lua, bytes.as_deref(), inner),
            Self::Array(bytes, spans) => read_array(
                lua,
                spans.into_iter().map(|r| r.map(|r| &bytes[r])),
                inner,
                None,
            ),
        }
    }
}
pub(super) fn read_to_lua(
    lua: &Lua,
    read: ReadReply<'_>,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    match read {
        ReadReply::Value { bytes, .. } => read_item(lua, bytes, inner),
        ReadReply::Array(values) => read_array(lua, values.iter().copied(), inner, None),
    }
}
fn read_item(lua: &Lua, bytes: Option<&[u8]>, inner: RespVersion) -> omnilua::Result<Value> {
    match bytes {
        Some(bytes) => lua.create_string(bytes).map(Value::String),
        None => Ok(nested_null(inner)),
    }
}

fn read_array<'a>(
    lua: &Lua,
    items: impl Iterator<Item = Option<&'a [u8]>>,
    inner: RespVersion,
    leading: Option<i64>,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    if let Some(value) = leading {
        table.raw_set(1, value)?;
    }
    let start = 1 + usize::from(leading.is_some());
    for (offset, value) in items.enumerate() {
        table.raw_set(offset + start, read_item(lua, value, inner)?)?;
    }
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
    if depth > 16 || *items > MAX_REPLY_NODES || out.len() > MAX_FRAME {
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
            if bytes.len().saturating_add(out.len()) > MAX_FRAME {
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
                let number = nazo_state::native::format_float(number);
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
                // Reserve only the header. An array ends at the first nil,
                // regardless of the VM's raw length for sparse tables.
                let header = out.len();
                let mut count = 0_i64;
                loop {
                    let v: Value = t.raw_get(count + 1)?;
                    if matches!(v, Value::Nil) {
                        break;
                    }
                    write_value(out, version, inner, v, depth + 1, items)?;
                    count += 1;
                }
                let mut buf = [0; 24];
                let prefix = resp::numeric_line(&mut buf, b'*', count);
                out.splice(header..header, prefix.iter().copied());
            }
        }
        _ => return Err(invalid("unsupported script return value")),
    }
    if out.len() > MAX_FRAME {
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
        if pairs.len() >= (MAX_REPLY_NODES - *items) / multiplier {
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

/// The visitor's slices expire when the native read guard leaves. Keep one
/// packed buffer and end offsets, without a RESP frame or a tree of Frames.
/// VM allocation and GC take place after the native visitor returns.
pub(super) struct Packed {
    marker: u8,
    bytes: Vec<u8>,
    ends: Vec<u32>,
}
impl Packed {
    pub(super) fn collect(
        sequence: crate::commands::Sequence<'_>,
        db: &impl crate::engine::Engine,
        inner: RespVersion,
    ) -> std::io::Result<(Self, usize)> {
        let mut result = Self {
            marker: sequence.marker(inner),
            bytes: Vec::new(),
            ends: Vec::new(),
        };
        let mut size = 0usize;
        let count = sequence.visit(db, inner, |bytes| {
            if bytes.len() > resp::MAX_BULK {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "ERR value exceeds service limit",
                ));
            }
            size += bytes.len() + resp::decimal_digits(bytes.len()) + 5;
            if size > MAX_FRAME || result.ends.len() + 1 >= MAX_REPLY_NODES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "ERR script reply exceeds limits",
                ));
            }
            result.bytes.extend_from_slice(bytes);
            result.ends.push(result.bytes.len() as u32);
            Ok(())
        })?;
        size += resp::decimal_digits(count) + 3;
        if size > MAX_FRAME {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "ERR array reply exceeds service limit",
            ));
        }
        Ok((result, size))
    }
    fn items(&self) -> impl Iterator<Item = &[u8]> {
        let mut start = 0;
        self.ends.iter().map(move |&end| {
            let item = &self.bytes[start..end as usize];
            start = end as usize;
            item
        })
    }
    fn into_lua(self, lua: &Lua) -> omnilua::Result<Value> {
        let table = lua.create_table()?;
        let mut items = self.items();
        match self.marker {
            b'%' => {
                while let Some(key) = items.next() {
                    let value = items.next().ok_or_else(|| invalid("missing hash value"))?;
                    table.raw_set(lua.create_string(key)?, lua.create_string(value)?)?;
                }
            }
            b'~' => {
                for key in items {
                    table.raw_set(lua.create_string(key)?, true)?;
                }
            }
            _ => {
                for (i, bytes) in items.enumerate() {
                    table.raw_set(i + 1, lua.create_string(bytes)?)?;
                }
                return Ok(Value::Table(table));
            }
        }
        let wrapper = lua.create_table()?;
        wrapper.raw_set(if self.marker == b'%' { "map" } else { "set" }, table)?;
        Ok(Value::Table(wrapper))
    }
}
fn nested_reply(lua: &Lua, reply: &[u8], inner: RespVersion) -> omnilua::Result<Value> {
    let limits = resp_codec::Limits {
        max_frame: MAX_FRAME,
        max_bulk: MAX_BYTES,
        max_items: MAX_REPLY_NODES,
    };
    let Some((frame, _)) = resp_codec::decode(reply, inner, limits)
        .map_err(|_| invalid("invalid script command reply"))?
    else {
        return Err(invalid("incomplete script command reply"));
    };
    frame_to_lua(lua, frame, inner)
}

fn frame_to_lua(lua: &Lua, frame: Frame<'_>, inner: RespVersion) -> omnilua::Result<Value> {
    match frame {
        Frame::Integer(n) => Ok(Value::Integer(n)),
        Frame::Double(n) => nested_double(lua, n),
        Frame::Bulk(s) => Ok(Value::String(lua.create_string(s)?)),
        Frame::BigNumber(s) => tag(lua, "big_number", s),
        Frame::NullBulk | Frame::NullArray | Frame::Null => Ok(nested_null(inner)),
        Frame::Array(items) => {
            let table = lua.create_table()?;
            for (offset, item) in items.into_iter().enumerate() {
                let item = frame_to_lua(lua, item, inner)?;
                table.raw_set(offset + 1, item)?;
            }
            Ok(Value::Table(table))
        }
        Frame::Map(entries) => {
            let map = lua.create_table()?;
            for (key, value) in entries {
                map.raw_set(
                    frame_to_lua(lua, key, inner)?,
                    frame_to_lua(lua, value, inner)?,
                )?;
            }
            let reply = lua.create_table()?;
            reply.raw_set("map", map)?;
            Ok(Value::Table(reply))
        }
        Frame::Set(entries) => {
            let set = lua.create_table()?;
            for key in entries {
                set.raw_set(frame_to_lua(lua, key, inner)?, true)?;
            }
            let reply = lua.create_table()?;
            reply.raw_set("set", set)?;
            Ok(Value::Table(reply))
        }
        Frame::Simple(s) => tag(lua, "ok", s),
        Frame::Error(s) => tag(lua, "err", s),
        _ => Err(invalid("unsupported script command reply")),
    }
}

fn nested_double(lua: &Lua, number: f64) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    table.raw_set("double", Value::Number(number))?;
    Ok(Value::Table(table))
}

fn nested_null(version: RespVersion) -> Value {
    if version == RespVersion::Resp3 {
        Value::Nil
    } else {
        Value::Boolean(false)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/scripting/replies.rs"]
mod tests;
