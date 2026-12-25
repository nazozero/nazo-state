//! Wire types for the JSON document operations. Storage and selection live in the native API.
use super::{Args, Native, NativeBackend, RespVersion, count, int, item, resp};
use crate::engine::{JsonAtom, JsonScalar};
use nazo_state::native::{DocumentPath, JsonFloatHint, JsonFormat, JsonSetMode};
use serde_json::Value;
use std::io;

fn wrong_arity(name: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(b"-ERR wrong number of arguments for '");
    out.extend(name.iter().map(u8::to_ascii_lowercase));
    out.extend_from_slice(b"' command\r\n");
}

fn input_format(raw: &[u8]) -> io::Result<JsonFormat> {
    match text(raw)? {
        "BSON" => Ok(JsonFormat::Bson),
        "JSON" | "STRING" => Ok(JsonFormat::Json),
        _ => Err(super::invalid("ERR wrong format")),
    }
}

fn text(raw: &[u8]) -> io::Result<&str> {
    std::str::from_utf8(raw).map_err(|_| super::invalid("Couldn't parse as UTF-8 string"))
}

pub(super) fn mset<E: crate::engine::Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    if a.len() < 4 || !(a.len() - 1).is_multiple_of(3) {
        wrong_arity(b"json.mset", out);
        return Ok(true);
    }
    let mut keys = Vec::new();
    let mut positions = std::collections::BTreeMap::new();
    for key in a.tail(1).step_by(3) {
        if let std::collections::btree_map::Entry::Vacant(entry) = positions.entry(key) {
            entry.insert(keys.len());
            keys.push(key);
        }
    }
    if keys.len() > nazo_state::MAX_WRITE_KEYS {
        return Err(super::invalid("ERR too many keys"));
    }
    if !engine.atomic_commands() {
        return Err(super::invalid(
            "ERR atomic commands unavailable in this persistence mode",
        ));
    }
    let ops = (1..a.len())
        .step_by(3)
        .map(|i| (positions[a.at(i)], a.at(i + 1), a.at(i + 2)))
        .collect::<Vec<_>>();
    match engine
        .indexed_commit(&keys, |entries| {
            Ok(nazo_state::native::json_mset_observed_with_policy(
                entries,
                &ops,
                |path| constrain_mutation(path, exec.budget, ops.len()),
            ))
        })
        .and_then(|result| result)
    {
        Ok(changed) => write_status(out, ver, changed, exec),
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
            out.push(b'-');
            resp::error(out, &e.to_string().replace(['\r', '\n'], " "));
        }
        Err(e) => return Err(e),
    }
    Ok(true)
}

pub(super) fn edit_path(
    raw: &[u8],
    budget: impl crate::commands::CommandBudget,
) -> io::Result<DocumentPath> {
    mutation_path(raw, budget)
}

fn constrain_mutation(
    path: &mut DocumentPath,
    budget: impl crate::commands::CommandBudget,
    operations: usize,
) -> io::Result<()> {
    if let Some((work, bytes)) = budget.collection_work().zip(budget.max_value_bytes())
        && !path.has_defined_order()
    {
        path.limit_selection(work / operations.max(1), bytes)?;
    }
    Ok(())
}

fn mutation_path(
    raw: &[u8],
    budget: impl crate::commands::CommandBudget,
) -> io::Result<DocumentPath> {
    let mut path = DocumentPath::parse(raw)?;
    constrain_mutation(&mut path, budget, 1)?;
    Ok(path)
}

fn write_status(
    out: &mut Vec<u8>,
    v: RespVersion,
    changed: bool,
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) {
    #[cfg(feature = "lua")]
    if let Some(emit) = exec.sink.as_deref_mut() {
        emit(
            out,
            if changed {
                crate::engine::ReadReply::Status(b"OK")
            } else {
                crate::engine::ReadReply::Null
            },
        );
        return;
    }
    let _ = exec;
    out.extend_from_slice(if changed { resp::OK } else { resp::nil(v) });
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
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let n = a.len();
    let arity = match name {
        b"JSON.SET" => n >= 4,
        b"JSON.MERGE" => n >= 4,
        b"JSON.GET" => n >= 2,
        b"JSON.DEBUG" => n >= 2,
        b"JSON.MGET" => n >= 3,
        b"JSON.ARRINDEX" => (4..=6).contains(&n),
        b"JSON.OBJKEYS" | b"JSON.RESP" => (2..=3).contains(&n),
        b"JSON.CLEAR" => (2..=3).contains(&n),
        b"JSON.ARRPOP" => n >= 2,
        b"JSON.TOGGLE" => n == 3,
        b"JSON.ARRTRIM" => n == 5,
        b"JSON.STRAPPEND" => n >= 3,
        b"JSON.ARRAPPEND" => n >= 4,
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
        if name == b"JSON.DEBUG" {
            if key.eq_ignore_ascii_case(b"HELP") {
                return super::projected_array(
                    exec,
                    out,
                    &[
                        Some(b"MEMORY <key> [path] - estimate bytes used by a JSON value"),
                        Some(b"HELP                - show JSON.DEBUG syntax"),
                    ],
                    ver,
                );
            }
            if !key.eq_ignore_ascii_case(b"MEMORY") {
                return Err(super::invalid(
                    "ERR unknown subcommand - try `JSON.DEBUG HELP`",
                ));
            }
            let Some(key) = a.get(2) else {
                wrong_arity(name, out);
                return Ok(());
            };
            let path = a.get(3).unwrap_or(b".");
            let modern = !DocumentPath::is_legacy_syntax(path)?;
            let limits = exec
                .budget
                .max_value_bytes()
                .zip(exec.budget.collection_work());
            return db.json_selections_with_limits(key, &[path], limits, |selected| {
                let Some((_, selected)) = selected else {
                    if modern {
                        super::optional_integers(&mut exec.sink, out, &[], ver);
                    } else {
                        super::scalar_integer(&mut exec.sink, out, 0);
                    }
                    return Ok(());
                };
                if modern {
                    if exec.budget.reply_limits().is_some_and(|limits| {
                        selected[0].len() >= limits.nodes
                            || selected[0].len().saturating_mul(24).saturating_add(8)
                                > limits.frame_bytes
                    }) {
                        return Err(super::invalid("ERR command reply exceeds budget"));
                    }
                    let mut remaining = exec.budget.max_value_bytes();
                    let sizes = selected[0].iter().map(|value| {
                        let size =
                            value.storage_size_with_limit(remaining.unwrap_or(usize::MAX))?;
                        if let Some(remaining) = &mut remaining {
                            *remaining = remaining.checked_sub(size).ok_or_else(|| {
                                super::invalid("ERR JSON path exceeds work budget")
                            })?;
                        }
                        Ok::<_, io::Error>(size as i64)
                    });
                    #[cfg(feature = "lua")]
                    if exec.sink.is_some() {
                        let sizes = sizes
                            .map(|size| size.map(Some))
                            .collect::<io::Result<Vec<_>>>()?;
                        super::optional_integers(&mut exec.sink, out, &sizes, ver);
                        return Ok(());
                    }
                    count(out, b'*', selected[0].len());
                    for size in sizes {
                        int(out, size?);
                    }
                } else {
                    let value = selected[0]
                        .first()
                        .ok_or_else(|| super::invalid("ERR Path does not exist"))?;
                    super::scalar_integer(
                        &mut exec.sink,
                        out,
                        value.storage_size_with_limit(
                            exec.budget.max_value_bytes().unwrap_or(usize::MAX),
                        )? as i64,
                    );
                }
                Ok(())
            });
        } else if matches!(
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
            return super::json_edit::edit(db, name, a, out, ver, exec);
        } else if name == b"JSON.MERGE" {
            text(a.at(2))?;
            text(a.at(3))?;
            let mut format = JsonFormat::Json;
            let mut options = a.tail(4);
            while let Some(option) = options.next() {
                if !text(option)?.eq_ignore_ascii_case("FORMAT") {
                    return Err(super::invalid("ERR syntax error"));
                }
                let value = options.next().ok_or_else(|| {
                    super::invalid("ERR wrong number of arguments for 'json.merge' command")
                })?;
                format = input_format(value)?;
            }
            let changed = db.json_merge_with_format(
                key,
                &mutation_path(a.at(2), exec.budget)?,
                a.at(3),
                format,
            )?;
            write_status(out, ver, changed, exec);
        } else if name == b"JSON.SET" {
            text(a.at(2))?;
            text(a.at(3))?;
            let mut mode = JsonSetMode::Set;
            let mut hint = None;
            let mut format = JsonFormat::Json;
            let mut options = a.tail(4);
            while let Some(option) = options.next() {
                text(option)?;
                if mode == JsonSetMode::Set && option.eq_ignore_ascii_case(b"NX") {
                    mode = JsonSetMode::Nx;
                } else if mode == JsonSetMode::Set && option.eq_ignore_ascii_case(b"XX") {
                    mode = JsonSetMode::Xx;
                } else if option.eq_ignore_ascii_case(b"FPHA") {
                    let Some(value) = options.next() else {
                        return Err(super::invalid(
                            "ERR wrong number of arguments for 'json.set' command",
                        ));
                    };
                    text(value)?;
                    hint = Some(if value.eq_ignore_ascii_case(b"FP16") {
                        JsonFloatHint::Fp16
                    } else if value.eq_ignore_ascii_case(b"BF16") {
                        JsonFloatHint::Bf16
                    } else if value.eq_ignore_ascii_case(b"FP32") {
                        JsonFloatHint::Fp32
                    } else if value.eq_ignore_ascii_case(b"FP64") {
                        JsonFloatHint::Fp64
                    } else {
                        return Err(super::invalid("ERR invalid FPHA type"));
                    });
                } else if option.eq_ignore_ascii_case(b"FORMAT") {
                    let Some(value) = options.next() else {
                        return Err(super::invalid(
                            "ERR wrong number of arguments for 'json.set' command",
                        ));
                    };
                    format = input_format(value)?;
                } else {
                    return Err(super::invalid("ERR syntax error"));
                }
            }
            let changed = db.json_set_with_options(
                key,
                &mutation_path(a.at(2), exec.budget)?,
                a.at(3),
                mode,
                format,
                hint,
            )?;
            write_status(out, ver, changed, exec);
        } else if name == b"JSON.MGET" {
            let mut path = DocumentPath::parse(a.at(n - 1))?;
            let keys = a.tail(1).take(n - 2).collect::<Vec<_>>();
            if keys.len() > nazo_state::MAX_READ_KEYS {
                return Err(super::invalid("ERR too many keys"));
            }
            let values = if let Some((work, bytes)) = exec
                .budget
                .collection_work()
                .zip(exec.budget.max_value_bytes())
            {
                path.limit_selection(work / keys.len().max(1), bytes)?;
                db.json_mget_with_limit(&keys, &path, bytes)?
            } else {
                db.json_mget(&keys, &path)?
            };
            #[cfg(feature = "lua")]
            if let Some(emit) = exec.sink.as_deref_mut() {
                let values: smallvec::SmallVec<[Option<&[u8]>; 8]> =
                    values.iter().map(|value| value.as_deref()).collect();
                emit(out, crate::engine::ReadReply::Array(&values));
                return Ok(());
            }
            count(out, b'*', values.len());
            for value in &values {
                item(out, value.as_deref(), ver);
            }
        } else if name == b"JSON.GET" {
            super::json_get::run(db, a, out, ver, exec)?;
        } else if name == b"JSON.RESP" {
            let limits = exec
                .budget
                .max_value_bytes()
                .zip(exec.budget.collection_work());
            db.json_selections_with_limits(key, &[a.get(2).unwrap_or(b".")], limits, |selected| {
                let Some((paths, values)) = selected else {
                    super::scalar_item(&mut exec.sink, out, None, ver);
                    return Ok(());
                };
                #[cfg(feature = "lua")]
                if let Some(emit) = exec.sink.as_deref_mut() {
                    let layout = crate::engine::JsonDocumentLayout::Resp {
                        array: paths[0].modern() || paths[0].computed(),
                    };
                    let page = super::json_reply::project(
                        values,
                        layout,
                        None,
                        exec.budget
                            .reply_limits()
                            .unwrap_or(super::ReplyLimits::SERVICE),
                    )?;
                    emit(out, crate::engine::ReadReply::JsonDocument(Box::new(page)));
                    return Ok(());
                }
                if paths[0].modern() || paths[0].computed() {
                    count(out, b'*', values[0].len());
                    for value in &values[0] {
                        render(out, value, ver)?;
                    }
                } else if let Some(value) = values[0].first() {
                    render(out, value, ver)?;
                } else {
                    return Err(super::invalid("ERR Path does not exist"));
                }
                Ok(())
            })?;
        } else {
            if matches!(name, b"JSON.DEL" | b"JSON.FORGET") {
                let path = mutation_path(a.get(2).unwrap_or(b"."), exec.budget)?;
                super::scalar_integer(&mut exec.sink, out, db.json_del(key, &path)? as i64);
            } else {
                let path = edit_path(a.get(2).unwrap_or(b"."), exec.budget)?;
                db.json_query(key, &path, |values| {
                    read_projection(name, a, &path, values, out, ver, exec)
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

fn read_projection(
    name: &[u8],
    a: Args<'_>,
    path: &DocumentPath,
    values: Option<&[&Value]>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    let extra = name == b"JSON.TYPE" && ver == RespVersion::Resp3;
    let modern = path.modern();
    let missing = || {
        if matches!(name, b"JSON.TYPE" | b"JSON.OBJKEYS" | b"JSON.OBJLEN") {
            Ok(JsonAtom::Scalar(JsonScalar::Null))
        } else {
            Err(super::invalid("ERR Path does not exist"))
        }
    };
    let mut work = exec.budget.collection_work();
    let mut needle = None;
    #[cfg(feature = "lua")]
    if let Some(limits) = exec
        .budget
        .reply_limits()
        .or_else(|| exec.sink.is_some().then_some(super::ReplyLimits::SERVICE))
    {
        let array = modern && values.is_some();
        let mut atoms = smallvec::SmallVec::<[JsonAtom<'_>; 1]>::new();
        let mut nodes = usize::from(extra) + usize::from(array);
        let mut size = 8 + usize::from(extra) * 4 + usize::from(array) * 8;
        let mut push = |atom| -> io::Result<()> {
            nodes = nodes.saturating_add(1);
            size = size.saturating_add(64);
            if let JsonAtom::Keys(map) = &atom {
                nodes = nodes.saturating_add(map.len());
                if nodes > limits.nodes {
                    return Err(super::invalid("ERR command reply exceeds budget"));
                }
                for key in map.keys() {
                    if key.len() > limits.value_bytes {
                        return Err(super::invalid("ERR command reply exceeds budget"));
                    }
                    size = size.saturating_add(key.len()).saturating_add(32);
                    if size > limits.frame_bytes {
                        return Err(super::invalid("ERR command reply exceeds budget"));
                    }
                }
            }
            if matches!(&atom, JsonAtom::Scalar(JsonScalar::Text(value)) if value.len() > limits.value_bytes)
                || nodes > limits.nodes
                || size > limits.frame_bytes
            {
                return Err(super::invalid("ERR command reply exceeds budget"));
            }
            atoms.push(atom);
            Ok(())
        };
        match values {
            None => push(JsonAtom::Scalar(JsonScalar::Null))?,
            Some([]) if !modern => push(missing()?)?,
            Some(values) => {
                let selected = if modern { values } else { &values[..1] };
                for node in selected {
                    push(project_node(name, a, node, modern, &mut work, &mut needle)?)?;
                }
            }
        }
        if nodes > limits.nodes || size > limits.frame_bytes {
            return Err(super::invalid("ERR command reply exceeds budget"));
        }
        let page = crate::engine::JsonReadPage {
            atoms: &atoms,
            array,
            extra,
            wire_bound: size,
        };
        if let Some(emit) = exec.sink.as_deref_mut() {
            emit(out, crate::engine::ReadReply::JsonRead(&page));
        } else {
            page.append(out, ver);
        }
        return Ok(());
    }
    if extra {
        count(out, b'*', 1);
    }
    let Some(values) = values else {
        JsonAtom::Scalar(JsonScalar::Null).append(out, ver);
        return Ok(());
    };
    if modern {
        count(out, b'*', values.len());
    } else if values.is_empty() {
        missing()?.append(out, ver);
        return Ok(());
    }
    let values = if modern { values } else { &values[..1] };
    for node in values {
        project_node(name, a, node, modern, &mut work, &mut needle)?.append(out, ver);
    }
    Ok(())
}

fn project_node<'v>(
    name: &[u8],
    a: Args<'_>,
    node: &'v Value,
    modern: bool,
    work: &mut Option<usize>,
    needle: &mut Option<Value>,
) -> io::Result<JsonAtom<'v>> {
    use JsonAtom::*;
    use JsonScalar::*;
    let scalar = match name {
        b"JSON.TYPE" => Text(json_type(node)),
        b"JSON.OBJKEYS" => {
            return match node.as_object() {
                Some(map) => Ok(Keys(map)),
                None if modern => Ok(Scalar(Null)),
                None => Err(super::invalid("ERR Path does not exist or not an object")),
            };
        }
        b"JSON.ARRINDEX" => {
            if let Some(array) = node.as_array() {
                if needle.is_none() {
                    *needle = Some(
                        serde_json::from_slice(a.at(3))
                            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?,
                    );
                }
                let needle = needle.as_ref().expect("parsed array search value");
                let len = array.len() as i64;
                let start: i64 = a.get(4).map(super::integer).transpose()?.unwrap_or(0);
                let stop: i64 = a.get(5).map(super::integer).transpose()?.unwrap_or(0);
                let offset = |i: i64| {
                    if i < 0 {
                        len.saturating_add(i).max(0)
                    } else {
                        i.min(len)
                    }
                };
                let start = offset(start) as usize;
                let end = if stop == 0 { len } else { offset(stop) } as usize;
                let range = array.get(start..end);
                if let Some(remaining) = work {
                    *remaining = remaining
                        .checked_sub(range.map_or(0, <[Value]>::len))
                        .ok_or_else(|| {
                            super::invalid("ERR script JSON array work exceeds budget")
                        })?;
                }
                Integer(
                    range
                        .and_then(|s| s.iter().position(|v| v == needle))
                        .map_or(-1, |i| (i + start) as i64),
                )
            } else if modern {
                Null
            } else {
                return Err(super::invalid(
                    "WRONGTYPE wrong type of path value - expected array",
                ));
            }
        }
        _ => {
            let size = match name {
                b"JSON.ARRLEN" => node.as_array().map(Vec::len),
                b"JSON.OBJLEN" => node.as_object().map(serde_json::Map::len),
                b"JSON.STRLEN" => node.as_str().map(str::len),
                _ => unreachable!(),
            };
            if let Some(size) = size {
                Integer(size as i64)
            } else if modern {
                Null
            } else {
                return Err(super::invalid(match name {
                    b"JSON.ARRLEN" => "ERR Path does not exist or not an array",
                    b"JSON.OBJLEN" => "WRONGTYPE wrong type of path value - expected object",
                    _ => "WRONGTYPE wrong type of path value - expected string",
                }));
            }
        }
    };
    Ok(Scalar(scalar))
}

pub(crate) fn render(out: &mut Vec<u8>, value: &Value, ver: RespVersion) -> io::Result<()> {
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
                super::float(out, n.as_f64().unwrap(), ver);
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
