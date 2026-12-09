//! Wire types for the JSON document operations. Storage and selection live in the native API.
use super::{Args, Native, NativeBackend, RespVersion, count, int, item, resp};
use nazo_state::native::{DocumentPath, JsonSetMode};
use serde_json::Value;
use std::io;

fn wrong_arity(name: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(b"-ERR wrong number of arguments for '");
    out.extend(name.iter().map(u8::to_ascii_lowercase));
    out.extend_from_slice(b"' command\r\n");
}

pub(super) fn mset<E: crate::engine::Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    if a.len() < 4 || !(a.len() - 1).is_multiple_of(3) {
        wrong_arity(b"json.mset", out);
        return Ok(true);
    }
    let mut keys: Vec<_> = a.tail(1).step_by(3).collect();
    keys.sort_unstable();
    keys.dedup();
    if keys.len() > nazo_state::MAX_WRITE_KEYS {
        return Err(super::invalid("ERR too many keys"));
    }
    if !E::ATOMIC_COMMANDS {
        return Err(super::invalid(
            "ERR atomic commands unavailable in this persistence mode",
        ));
    }
    let ops = (1..a.len())
        .step_by(3)
        .map(|i| {
            Ok((
                keys.binary_search(&a.at(i)).unwrap(),
                DocumentPath::parse(a.at(i + 1))?,
                a.at(i + 2),
            ))
        })
        .collect::<io::Result<Vec<_>>>()?;
    match engine.commit_commands(&keys, |entries| {
        nazo_state::native::json_mset_changes(entries, &ops)
    }) {
        Ok(changed) => out.extend_from_slice(if changed { resp::OK } else { resp::nil(ver) }),
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
            out.push(b'-');
            resp::error(out, &e.to_string().replace(['\r', '\n'], " "));
        }
        Err(e) => return Err(e),
    }
    Ok(true)
}

fn json_type(value: &Value) -> &'static [u8] {
    match value {
        Value::Null => b"null",
        Value::Bool(_) => b"boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => b"integer",
        Value::Number(_) => b"number",
        Value::String(_) => b"string",
        Value::Array(_) => b"array",
        Value::Object(_) => b"object",
    }
}

pub(super) fn execute(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    let n = a.len();
    let arity = match name {
        b"JSON.SET" => (4..=5).contains(&n),
        b"JSON.MERGE" => n == 4,
        b"JSON.GET" => n >= 2,
        b"JSON.MGET" => n >= 3,
        b"JSON.ARRINDEX" => (4..=6).contains(&n),
        b"JSON.OBJKEYS" | b"JSON.RESP" => (2..=3).contains(&n),
        b"JSON.CLEAR" => (2..=3).contains(&n),
        b"JSON.ARRPOP" => (2..=4).contains(&n),
        b"JSON.TOGGLE" => n == 3,
        b"JSON.ARRTRIM" => n == 5,
        b"JSON.STRAPPEND" => (3..=4).contains(&n),
        b"JSON.ARRAPPEND" => n >= 3,
        b"JSON.ARRINSERT" => n >= 5,
        b"JSON.NUMINCRBY" | b"JSON.NUMMULTBY" | b"JSON.NUMPOWBY" => n == 4,
        b"JSON.DEL" | b"JSON.FORGET" | b"JSON.TYPE" | b"JSON.ARRLEN" | b"JSON.STRLEN"
        | b"JSON.OBJLEN" => (2..=3).contains(&n),
        _ => return Ok(false),
    };
    if !arity {
        wrong_arity(name, out);
        return Ok(true);
    }
    let start = out.len();
    let key = a.at(1);
    let result = (|| -> io::Result<()> {
        if matches!(
            name,
            b"JSON.CLEAR"
                | b"JSON.TOGGLE"
                | b"JSON.STRAPPEND"
                | b"JSON.ARRAPPEND"
                | b"JSON.ARRPOP"
                | b"JSON.ARRINSERT"
                | b"JSON.ARRTRIM"
                | b"JSON.NUMINCRBY"
                | b"JSON.NUMMULTBY"
                | b"JSON.NUMPOWBY"
        ) {
            return super::json_edit::edit(db, name, a, out, ver);
        } else if name == b"JSON.MERGE" {
            let changed = db.json_merge(key, &DocumentPath::parse(a.at(2))?, a.at(3))?;
            out.extend_from_slice(if changed { resp::OK } else { resp::nil(ver) });
        } else if name == b"JSON.SET" {
            let mode = match a.get(4) {
                None => JsonSetMode::Set,
                Some(opt) if opt.eq_ignore_ascii_case(b"NX") => JsonSetMode::Nx,
                Some(opt) if opt.eq_ignore_ascii_case(b"XX") => JsonSetMode::Xx,
                _ => return Err(super::invalid("ERR syntax error")),
            };
            let changed = db.json_set(key, &DocumentPath::parse(a.at(2))?, a.at(3), mode)?;
            out.extend_from_slice(if changed { resp::OK } else { resp::nil(ver) });
        } else if name == b"JSON.MGET" {
            let path = DocumentPath::parse(a.at(n - 1))?;
            let keys = a.tail(1).take(n - 2).collect::<Vec<_>>();
            if keys.len() > nazo_state::MAX_READ_KEYS {
                return Err(super::invalid("ERR too many keys"));
            }
            let values = db.json_mget(&keys, &path)?;
            count(out, b'*', values.len());
            for value in &values {
                item(out, value.as_deref(), ver);
            }
        } else if name == b"JSON.GET" {
            if n == 2 || (n == 3 && a.at(2) == b".") {
                db.json_read(key, |value| item(out, value, ver))?;
            } else {
                let paths = a
                    .tail(2)
                    .map(DocumentPath::parse)
                    .collect::<io::Result<Vec<_>>>()?;
                // Multiple paths observe one read snapshot, including with a concurrent writer.
                let bytes = db.json_get_paths(key, &paths)?;
                item(out, bytes.as_deref(), ver);
            }
        } else {
            let path = DocumentPath::parse(a.get(2).unwrap_or(b"."))?;
            if matches!(name, b"JSON.DEL" | b"JSON.FORGET") {
                int(out, db.json_del(key, &path)? as i64);
            } else {
                db.json_query(key, &path, |values| {
                    if name == b"JSON.TYPE" && ver == RespVersion::Resp3 {
                        count(out, b'*', 1);
                    }
                    let Some(values) = values else {
                        out.extend_from_slice(resp::nil(ver));
                        return Ok(());
                    };
                    if path.modern() {
                        count(out, b'*', values.len());
                    } else if values.is_empty() {
                        if matches!(name, b"JSON.TYPE" | b"JSON.OBJKEYS" | b"JSON.OBJLEN") {
                            out.extend_from_slice(resp::nil(ver));
                            return Ok(());
                        }
                        return Err(super::invalid("ERR Path does not exist"));
                    }
                    let values = if path.modern() { values } else { &values[..1] };
                    for node in values {
                        if name == b"JSON.TYPE" {
                            item(out, Some(json_type(node)), ver);
                            continue;
                        }
                        if name == b"JSON.RESP" {
                            render(out, node, ver)?;
                            continue;
                        }
                        if name == b"JSON.OBJKEYS" {
                            if let Some(map) = node.as_object() {
                                count(out, b'*', map.len());
                                for k in map.keys() {
                                    item(out, Some(k.as_bytes()), ver);
                                }
                            } else if path.modern() {
                                out.extend_from_slice(resp::nil(ver));
                            } else {
                                return Err(super::invalid(
                                    "ERR Path does not exist or not an object",
                                ));
                            }
                            continue;
                        }
                        if name == b"JSON.ARRINDEX" {
                            if let Some(array) = node.as_array() {
                                let needle: Value = serde_json::from_slice(a.at(3))
                                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
                                let len = array.len() as i64;
                                let start: i64 =
                                    a.get(4).map(super::integer).transpose()?.unwrap_or(0);
                                let stop: i64 =
                                    a.get(5).map(super::integer).transpose()?.unwrap_or(0);
                                let offset = |i: i64| {
                                    if i < 0 {
                                        len.saturating_add(i).max(0)
                                    } else {
                                        i.min(len)
                                    }
                                };
                                let start = offset(start) as usize;
                                let end = if stop == 0 { len } else { offset(stop) } as usize;
                                let position = array
                                    .get(start..end)
                                    .and_then(|s| s.iter().position(|v| v == &needle));
                                int(out, position.map_or(-1, |i| (i + start) as i64));
                            } else if path.modern() {
                                out.extend_from_slice(resp::nil(ver));
                            } else {
                                return Err(super::invalid(
                                    "WRONGTYPE wrong type of path value - expected array",
                                ));
                            }
                            continue;
                        }
                        let size = match name {
                            b"JSON.ARRLEN" => node.as_array().map(Vec::len),
                            b"JSON.OBJLEN" => node.as_object().map(serde_json::Map::len),
                            b"JSON.STRLEN" => node.as_str().map(str::len),
                            _ => unreachable!(),
                        };
                        if let Some(size) = size {
                            int(out, size as i64);
                        } else if path.modern() {
                            out.extend_from_slice(resp::nil(ver));
                        } else {
                            return Err(super::invalid(match name {
                                b"JSON.ARRLEN" => "ERR Path does not exist or not an array",
                                b"JSON.OBJLEN" => {
                                    "WRONGTYPE wrong type of path value - expected object"
                                }
                                _ => "WRONGTYPE wrong type of path value - expected string",
                            }));
                        }
                    }
                    Ok(())
                })??;
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        if e.kind() != io::ErrorKind::InvalidInput {
            return Err(e);
        }
        out.truncate(start);
        out.push(b'-');
        // A library parse error can quote user data. Keep it within one RESP error line.
        out.extend(
            e.to_string()
                .bytes()
                .map(|b| if matches!(b, b'\r' | b'\n') { b' ' } else { b }),
        );
        out.extend_from_slice(b"\r\n");
    }
    Ok(true)
}

fn render(out: &mut Vec<u8>, value: &Value, ver: RespVersion) -> io::Result<()> {
    if out.len() >= resp::MAX_FRAME {
        return Err(super::invalid("ERR JSON reply exceeds limit"));
    }
    match value {
        Value::Null => out.extend_from_slice(resp::nil(ver)),
        Value::Bool(true) => out.extend_from_slice(b"+true\r\n"),
        Value::Bool(false) => out.extend_from_slice(b"+false\r\n"),
        Value::String(s) => item(out, Some(s.as_bytes()), ver),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                int(out, i);
            } else {
                item(out, Some(n.to_string().as_bytes()), ver);
            }
        }
        Value::Array(a) => {
            count(out, b'*', a.len() + 1);
            out.extend_from_slice(b"+[\r\n");
            for v in a {
                render(out, v, ver)?;
            }
        }
        Value::Object(o) => {
            count(out, b'*', 2 * o.len() + 1);
            out.extend_from_slice(b"+{\r\n");
            for (k, v) in o {
                item(out, Some(k.as_bytes()), ver);
                render(out, v, ver)?;
            }
        }
    }
    Ok(())
}
