//! RESP rendering stays in the service; native document filters and pipelines
//! use one scalar expression implementation.
use super::invalid;
pub(super) use nazo_state::native::search::expression::{Expr, Value};
use std::io;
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
