use super::*;
use nazo_state::native::DocumentPath;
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
                    serde_json::to_writer(&mut *out, k).map_err(io::Error::other)?;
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
                serde_json::to_writer(&mut *out, value).map_err(io::Error::other)?;
            }
        };
        if out.len() > resp::MAX_BULK {
            return Err(invalid("ERR JSON reply exceeds limit"));
        }
        Ok(())
    }
}
fn expanded(out: &mut Vec<u8>, value: &Value) -> io::Result<()> {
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
    let mut expand = false;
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
            if ver == RespVersion::Resp2 {
                return Err(invalid("ERR FORMAT argument is not supported on RESP2"));
            }
            expand = match args.next() {
                Some(v) if v.eq_ignore_ascii_case(b"EXPAND") => true,
                Some(v) if v.eq_ignore_ascii_case(b"STRING") => false,
                Some(_) => return Err(invalid("ERR wrong reply format")),
                None => {
                    return Err(invalid(
                        "ERR wrong number of arguments for 'json.get' command",
                    ));
                }
            }
        } else {
            paths.push(DocumentPath::parse(word)?)
        }
    }
    if paths.is_empty() {
        paths.push(DocumentPath::parse(b".")?)
    }
    if expand {
        db.json_read(a.at(1), |raw| -> io::Result<()> {
            let Some(raw) = raw else {
                out.extend_from_slice(resp::nil(ver));
                return Ok(());
            };
            let doc: Value = serde_json::from_slice(raw).map_err(io::Error::other)?;
            count(out, b'*', paths.len());
            for path in &paths {
                let values = path.matches(&doc)?;
                count(out, b'*', values.len());
                for value in values {
                    expanded(out, value)?
                }
            }
            Ok(())
        })??;
        return Ok(());
    }
    let formatted = !formatting.indent.is_empty()
        || !formatting.newline.is_empty()
        || !formatting.space.is_empty();
    if !formatted && paths.len() == 1 && paths[0].source() == "." {
        db.json_read(a.at(1), |value| item(out, value, ver))?;
    } else {
        let raw = db.json_get_paths(a.at(1), &paths)?;
        if formatted && let Some(raw) = raw {
            let doc: Value = serde_json::from_slice(&raw).map_err(io::Error::other)?;
            let mut result = Vec::new();
            formatting.render(&mut result, &doc, 0)?;
            item(out, Some(&result), ver);
        } else {
            item(out, raw.as_deref(), ver)
        }
    }
    Ok(())
}
