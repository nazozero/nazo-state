//! RESP rendering stays in the service; native document filters and pipelines
//! use one scalar expression implementation.
use super::{invalid, projection::Sink};
pub(super) use nazo_state::native::search::expression::{Expr, Value};
use std::io;

fn check_space(out: &impl Sink, additional: usize) -> io::Result<()> {
    if out.size().saturating_add(additional) > out.limit() {
        return Err(invalid("ERR search reply exceeds service limit"));
    }
    Ok(())
}

fn expanded_bulk(out: &mut impl Sink, value: &[u8]) -> io::Result<()> {
    let digits = value
        .len()
        .checked_ilog10()
        .map_or(1, |log| log as usize + 1);
    check_space(out, value.len().saturating_add(digits + 5))?;
    out.text(b'$', value);
    Ok(())
}

/// FORMAT EXPAND exposes JSON's typed match sequence. The scalar expression
/// path deliberately keeps its existing string/double rendering contract.
pub(super) fn emit_expanded(value: &Value<'_>, out: &mut impl Sink) -> io::Result<()> {
    use crate::resp_codec::RespVersion;
    if out.size().saturating_add(value.size()) > out.limit() {
        return Err(invalid("ERR search reply exceeds service limit"));
    }
    match value {
        Value::Dual(value) if value.render_first => emit_expanded(&value.value, out)?,
        Value::Dual(value) => emit_json(&value.rendered, out)?,
        Value::Number(number) => expanded_number(*number, out)?,
        Value::Bytes(value) => {
            expanded_bulk(out, value)?;
        }
        Value::Null | Value::Missing => out.null(RespVersion::Resp3),
        Value::Array(items) => {
            out.aggregate(b'*', items.len());
            for item in items {
                emit_expanded(item, out)?;
            }
        }
        Value::Map(items) => {
            out.aggregate(b'%', items.len());
            for (key, item) in items {
                expanded_bulk(out, key)?;
                emit_expanded(item, out)?;
            }
        }
    }
    check_space(out, 0)
}
fn expanded_number(number: f64, out: &mut impl Sink) -> io::Result<()> {
    check_space(out, 32)?;
    if number.fract() == 0. && number >= i64::MIN as f64 && number < i64::MAX as f64 {
        out.integer(number as i64);
    } else {
        out.text(b',', nazo_state::native::format_float(number).as_bytes());
    }
    Ok(())
}
pub(super) fn emit_json(raw: &[u8], out: &mut impl Sink) -> io::Result<()> {
    fn emit(value: &serde_json::Value, out: &mut impl Sink) -> io::Result<()> {
        use serde_json::Value;
        if out.size() > out.limit() {
            return Err(invalid("ERR search reply exceeds service limit"));
        }
        match value {
            Value::Null => out.null(crate::resp_codec::RespVersion::Resp3),
            Value::Bool(value) => {
                check_space(out, 4)?;
                out.integer(i64::from(*value));
            }
            Value::Number(value) => expanded_number(
                value
                    .as_f64()
                    .ok_or_else(|| invalid("ERR invalid JSON number"))?,
                out,
            )?,
            Value::String(value) => {
                expanded_bulk(out, value.as_bytes())?;
            }
            Value::Array(items) => {
                out.aggregate(b'*', items.len());
                for item in items {
                    emit(item, out)?;
                }
            }
            Value::Object(items) => {
                out.aggregate(b'%', items.len());
                for (key, item) in items {
                    expanded_bulk(out, key.as_bytes())?;
                    emit(item, out)?;
                }
            }
        }
        check_space(out, 0)
    }
    let value = serde_json::from_slice(raw).map_err(io::Error::other)?;
    emit(&value, out)
}
pub(super) trait Emit {
    fn emit(
        &self,
        out: &mut Vec<u8>,
        version: crate::resp_codec::RespVersion,
        expand: bool,
    ) -> io::Result<()>;
}
impl Emit for Value<'_> {
    fn emit(
        &self,
        out: &mut Vec<u8>,
        version: crate::resp_codec::RespVersion,
        expand: bool,
    ) -> io::Result<()> {
        use crate::{resp, resp_codec::RespVersion};
        if out.len().saturating_add(self.size()) > crate::limits::MAX_FRAME {
            return Err(invalid("ERR aggregation reply exceeds limit"));
        }
        match self {
            Self::Dual(value) => {
                if value.render_first {
                    value.value.emit(out, version, expand)?;
                } else {
                    resp::bulk(out, Some(&value.rendered));
                }
            }
            Self::Null | Self::Missing => out.extend_from_slice(resp::nil(version)),
            Self::Bytes(value) => {
                resp::bulk(out, Some(value));
            }
            Self::Number(n) if expand => {
                let number = nazo_state::native::format_float(*n);
                if version == RespVersion::Resp3 {
                    out.push(b',');
                    out.extend_from_slice(number.as_bytes());
                    out.extend_from_slice(b"\r\n");
                } else {
                    resp::bulk(out, Some(number.as_bytes()));
                }
            }
            Self::Number(n) => {
                resp::bulk(out, Some(&Self::Number(*n).output().unwrap()));
            }
            Self::Array(values) => {
                super::header(out, b'*', values.len());
                for value in values {
                    value.emit(out, version, expand)?;
                }
            }
            Self::Map(values) => {
                let modern = version == RespVersion::Resp3;
                super::header(
                    out,
                    if modern { b'%' } else { b'*' },
                    values.len() * if modern { 1 } else { 2 },
                );
                for (key, value) in values {
                    resp::bulk(out, Some(key));
                    value.emit(out, version, expand)?;
                }
            }
        }
        Ok(())
    }
}
