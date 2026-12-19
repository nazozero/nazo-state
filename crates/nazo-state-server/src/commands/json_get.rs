use super::{
    Args, Native, NativeBackend, RespVersion, bulk, count, float, int, invalid, io, item, resp,
};
use serde_json::Value;

#[derive(Default)]
struct Format<'a> {
    indent: &'a [u8],
    newline: &'a [u8],
    space: &'a [u8],
}
impl Format<'_> {
    fn line(&self, out: &mut Vec<u8>, depth: usize) -> io::Result<()> {
        if self
            .indent
            .len()
            .saturating_mul(depth)
            .saturating_add(self.newline.len())
            .saturating_add(out.len())
            > resp::MAX_BULK
        {
            return Err(invalid("ERR JSON reply exceeds limit"));
        }
        out.extend_from_slice(self.newline);
        for _ in 0..depth {
            out.extend_from_slice(self.indent)
        }
        Ok(())
    }
    fn render(&self, out: &mut Vec<u8>, value: &Value, depth: usize) -> io::Result<()> {
        match value {
            Value::Object(fields) => {
                out.push(b'{');
                for (i, (k, v)) in fields.iter().enumerate() {
                    if i != 0 {
                        out.push(b',')
                    }
                    self.line(out, depth + 1)?;
                    nazo_state::native::json_write(&mut *out, k)?;
                    out.push(b':');
                    out.extend_from_slice(self.space);
                    self.render(out, v, depth + 1)?;
                }
                if !fields.is_empty() {
                    self.line(out, depth)?
                }
                out.push(b'}');
            }
            Value::Array(values) => {
                out.push(b'[');
                for (i, value) in values.iter().enumerate() {
                    if i != 0 {
                        out.push(b',')
                    }
                    self.line(out, depth + 1)?;
                    self.render(out, value, depth + 1)?;
                }
                if !values.is_empty() {
                    self.line(out, depth)?
                }
                out.push(b']');
            }
            _ => {
                nazo_state::native::json_write(&mut *out, value)?;
            }
        };
        if out.len() > resp::MAX_BULK {
            return Err(invalid("ERR JSON reply exceeds limit"));
        }
        Ok(())
    }
}
pub(super) fn expanded(out: &mut Vec<u8>, value: &Value) -> io::Result<()> {
    if out.len() > resp::MAX_FRAME {
        return Err(invalid("ERR JSON reply exceeds limit"));
    }
    match value {
        Value::Null => out.extend_from_slice(b"_\r\n"),
        Value::Bool(v) => out.extend_from_slice(if *v { b"#t\r\n" } else { b"#f\r\n" }),
        Value::Number(v) => {
            if let Some(v) = v.as_i64() {
                int(out, v)
            } else {
                float(out, v.as_f64().unwrap(), RespVersion::Resp3)
            }
        }
        Value::String(s) => {
            bulk(out, Some(s.as_bytes()));
        }
        Value::Array(values) => {
            count(out, b'*', values.len());
            for v in values {
                expanded(out, v)?
            }
        }
        Value::Object(values) => {
            count(out, b'%', values.len());
            for (k, v) in values {
                bulk(out, Some(k.as_bytes()));
                expanded(out, v)?
            }
        }
    }
    Ok(())
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReplyFormat {
    String,
    Strings,
    Expand,
    ExpandOne,
}
impl ReplyFormat {
    pub(super) fn parse(raw: &[u8]) -> io::Result<Self> {
        match raw {
            b"STRING" => Ok(Self::String),
            b"STRINGS" => Ok(Self::Strings),
            b"EXPAND" => Ok(Self::Expand),
            b"EXPAND1" => Ok(Self::ExpandOne),
            _ => Err(invalid("ERR wrong reply format")),
        }
    }
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<()> {
    if a.len() == 2 || a.len() == 3 && a.at(2) == b"." {
        db.json_read(a.at(1), |value| item(out, value, ver))?;
        return Ok(());
    }
    let mut formatting = Format::default();
    let mut reply_format = ReplyFormat::String;
    let mut paths = Vec::new();
    let mut args = a.tail(2);
    while let Some(word) = args.next() {
        let slot = if word.eq_ignore_ascii_case(b"INDENT") {
            Some(&mut formatting.indent)
        } else if word.eq_ignore_ascii_case(b"NEWLINE") {
            Some(&mut formatting.newline)
        } else if word.eq_ignore_ascii_case(b"SPACE") {
            Some(&mut formatting.space)
        } else {
            None
        };
        if let Some(slot) = slot {
            *slot = args
                .next()
                .ok_or_else(|| invalid("ERR wrong number of arguments for 'json.get' command"))?
        } else if word.eq_ignore_ascii_case(b"FORMAT") {
            if ver == RespVersion::Resp2 && paths.is_empty() {
                return Err(invalid("ERR FORMAT argument is not supported on RESP2"));
            }
            reply_format =
                ReplyFormat::parse(args.next().ok_or_else(|| {
                    invalid("ERR wrong number of arguments for 'json.get' command")
                })?)?;
            if reply_format == ReplyFormat::Strings {
                return Err(invalid("ERR wrong reply format"));
            }
        } else if word.eq_ignore_ascii_case(b"NOESCAPE") {
            continue;
        } else {
            paths.push(word)
        }
    }
    if paths.is_empty() {
        paths.push(b".")
    }
    if ver == RespVersion::Resp3
        && matches!(reply_format, ReplyFormat::Expand | ReplyFormat::ExpandOne)
    {
        db.json_selections(a.at(1), &paths, |selected| -> io::Result<()> {
            let Some((_, selections)) = selected else {
                out.extend_from_slice(resp::nil(ver));
                return Ok(());
            };
            count(out, b'*', paths.len());
            for values in selections {
                count(out, b'*', values.len());
                for value in values {
                    if reply_format == ReplyFormat::ExpandOne
                        && matches!(
                            &**value,
                            Value::String(_) | Value::Array(_) | Value::Object(_)
                        )
                    {
                        bulk(
                            out,
                            Some(&value.render(
                                formatting.indent,
                                formatting.newline,
                                formatting.space,
                            )?),
                        );
                    } else {
                        expanded(out, value)?;
                    }
                }
            }
            Ok(())
        })?;
        return Ok(());
    }
    let formatted = !formatting.indent.is_empty()
        || !formatting.newline.is_empty()
        || !formatting.space.is_empty();
    if !formatted && paths.len() == 1 && paths[0] == b"." {
        db.json_read(a.at(1), |value| item(out, value, ver))?;
    } else {
        let raw = db.json_get_paths_raw(a.at(1), &paths)?;
        if formatted && let Some(raw) = raw {
            let doc = nazo_state::native::json_read_serialized(&raw)?;
            let mut result = Vec::new();
            formatting.render(&mut result, &doc, 0)?;
            item(out, Some(&result), ver);
        } else {
            item(out, raw.as_deref(), ver)
        }
    }
    Ok(())
}
