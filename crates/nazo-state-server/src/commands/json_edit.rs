use super::{Args, Native, NativeBackend, RespVersion, count, int, item, resp};
use nazo_state::native::{DocumentPath, JsonEdit};
use serde_json::Value;
use std::io;

pub(super) fn edit(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    exec: &mut super::NativeExecution<'_>,
) -> io::Result<()> {
    use JsonEdit::*;
    if name == b"JSON.ARRPOP" {
        return pop(db, a, out, v, exec);
    }
    let parse = |raw: &[u8]| {
        std::str::from_utf8(raw).map_err(|_| super::invalid("Couldn't parse as UTF-8 string"))?;
        serde_json::from_slice(raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
    };
    let n = a.len();
    let default_path = name == b"JSON.STRAPPEND" && n == 3;
    let first = if default_path { 2 } else { 3 };
    let path = super::json::edit_path(
        if default_path {
            b"."
        } else {
            a.get(2).unwrap_or(b".")
        },
        exec.budget,
    )?;
    let numeric = matches!(
        name,
        b"JSON.NUMINCRBY" | b"JSON.NUMMULTBY" | b"JSON.NUMPOWBY"
    );
    let many = path.modern() || numeric && v == RespVersion::Resp3;
    let missing = || {
        super::invalid(match name {
            b"JSON.NUMINCRBY" | b"JSON.NUMMULTBY" | b"JSON.NUMPOWBY" => {
                "ERR Path does not exist or does not contains a number"
            }
            b"JSON.TOGGLE" => "ERR Path does not exist or not a bool",
            b"JSON.STRAPPEND" => "ERR Path does not exist or not a string",
            _ => "ERR Path does not exist or not an array",
        })
    };
    enum Prepared {
        Values(Vec<Option<Value>>, Option<usize>),
        #[cfg(feature = "lua")]
        Numeric(Vec<u8>),
    }
    let budget = exec.budget;
    let project = |results: Vec<Option<Value>>| -> io::Result<Prepared> {
        #[cfg(feature = "lua")]
        if let Some(limits) = budget.reply_limits() {
            if numeric && v == RespVersion::Resp2 {
                let limit = limits
                    .value_bytes
                    .min(limits.frame_bytes.saturating_sub(32));
                let raw = if many {
                    nazo_state::native::json_write_bounded(&results, limit)?
                } else {
                    nazo_state::native::json_write_bounded(
                        results.iter().rev().flatten().next().ok_or_else(missing)?,
                        limit,
                    )?
                };
                return Ok(Prepared::Numeric(raw));
            }
            if name != b"JSON.CLEAR" {
                let bound = if many {
                    reply_bound(&results, true, false, limits)?
                } else if let Some(last) = results.iter().rev().find(|v| v.is_some()) {
                    reply_bound(std::slice::from_ref(last), false, false, limits)?
                } else {
                    0
                };
                return Ok(Prepared::Values(results, Some(bound)));
            }
        }
        let _ = budget;
        Ok(Prepared::Values(results, None))
    };
    let results = if numeric || name == b"JSON.STRAPPEND" {
        let argument = a.at(first);
        std::str::from_utf8(argument)
            .map_err(|_| super::invalid("Couldn't parse as UTF-8 string"))?;
        db.json_edit_deferred_projected(
            a.at(1),
            &path,
            |value| {
                if numeric {
                    value.is_number()
                } else {
                    value.is_string()
                }
            },
            || {
                let value: Value = serde_json::from_slice(argument).map_err(|error| {
                    io::Error::new(io::ErrorKind::InvalidInput, format!("ERR {error}"))
                })?;
                if numeric {
                    let Value::Number(number) = value else {
                        return Err(super::invalid("bad input number"));
                    };
                    Ok(match name {
                        b"JSON.NUMINCRBY" => Add(number),
                        b"JSON.NUMPOWBY" => Power(number),
                        _ => Multiply(number),
                    })
                } else {
                    let Value::String(value) = value else {
                        return Err(super::invalid(
                            "WRONGTYPE wrong type of path value - expected string",
                        ));
                    };
                    Ok(AppendString(value))
                }
            },
            project,
        )?
    } else {
        let op = match name {
            b"JSON.CLEAR" => Clear,
            b"JSON.TOGGLE" => Toggle,

            b"JSON.ARRTRIM" => Trim(super::integer(a.at(3))?, super::integer(a.at(4))?),
            b"JSON.ARRAPPEND" => Append(a.tail(first).map(parse).collect::<io::Result<Vec<_>>>()?),
            b"JSON.ARRINSERT" => Insert(
                super::integer(a.at(3))?,
                a.tail(4).map(parse).collect::<io::Result<Vec<_>>>()?,
            ),
            _ => unreachable!(),
        };
        db.json_edit_deferred_projected(a.at(1), &path, |_| true, || Ok(&op), project)?
    };
    let (results, prepared_bound) = match results {
        Prepared::Values(values, bound) => (values, bound),
        #[cfg(feature = "lua")]
        Prepared::Numeric(raw) => {
            if let Some(emit) = exec.sink.as_deref_mut() {
                emit(
                    out,
                    crate::engine::ReadReply::Value {
                        bytes: Some(&raw),
                        detached: true,
                    },
                );
            } else {
                item(out, Some(&raw), v);
            }
            return Ok(());
        }
    };
    if name == b"JSON.CLEAR" {
        super::scalar_integer(&mut exec.sink, out, results.iter().flatten().count() as i64);
        return Ok(());
    }
    if numeric && v == RespVersion::Resp2 {
        let mut raw = Vec::new();
        if many {
            nazo_state::native::json_write(&mut raw, &results)?;
        } else {
            nazo_state::native::json_write(
                &mut raw,
                results.iter().rev().flatten().next().ok_or_else(missing)?,
            )?;
        }
        #[cfg(feature = "lua")]
        if let Some(emit) = exec.sink.as_deref_mut() {
            emit(
                out,
                crate::engine::ReadReply::Value {
                    bytes: Some(&raw),
                    detached: true,
                },
            );
            return Ok(());
        }
        item(out, Some(&raw), v);
        return Ok(());
    }
    let results = select_results(results, many, missing)?;
    if !many && name == b"JSON.TOGGLE" {
        let value = results[0]
            .as_ref()
            .and_then(Value::as_i64)
            .ok_or_else(missing)?;
        let text = if value == 0 {
            b"false".as_slice()
        } else {
            b"true"
        };
        super::scalar_item(&mut exec.sink, out, Some(text), v);
        return Ok(());
    }
    #[cfg(feature = "lua")]
    if let Some(emit) = exec.sink.as_deref_mut() {
        let wire_bound = match prepared_bound {
            Some(bound) => bound,
            None => reply_bound(
                &results,
                many,
                false,
                super::ReplyLimits {
                    nodes: usize::MAX,
                    value_bytes: resp::MAX_BULK,
                    frame_bytes: resp::MAX_FRAME,
                },
            )?,
        };
        let mut page = crate::engine::JsonValues {
            values: results,
            array: many,
            expanded: false,
            wire_bound,
        };
        emit(out, crate::engine::ReadReply::JsonValues(&mut page));
        return Ok(());
    }
    let _ = prepared_bound;
    append_values(out, &results, many, false, v)
}

fn select_results(
    mut values: Vec<Option<Value>>,
    array: bool,
    missing: impl FnOnce() -> io::Error,
) -> io::Result<Vec<Option<Value>>> {
    if !array {
        let last = values
            .drain(..)
            .rev()
            .flatten()
            .next()
            .ok_or_else(missing)?;
        values.push(Some(last));
    }
    Ok(values)
}

pub(crate) fn append_values(
    out: &mut Vec<u8>,
    results: &[Option<Value>],
    array: bool,
    expanded: bool,
    v: RespVersion,
) -> io::Result<()> {
    if array {
        count(out, b'*', results.len());
    }
    for value in results {
        if expanded {
            super::json_get::expanded(out, value.as_ref().unwrap_or(&Value::Null))?;
            continue;
        }
        match value.as_ref() {
            Some(Value::Number(n)) => {
                if let Some(i) = n.as_i64() {
                    int(out, i);
                } else {
                    super::float(out, n.as_f64().unwrap(), v);
                }
            }
            Some(Value::String(s)) => item(out, Some(s.as_bytes()), v),
            _ => out.extend_from_slice(resp::nil(v)),
        }
    }
    Ok(())
}

#[cfg(feature = "lua")]
fn reply_bound(
    values: &[Option<Value>],
    array: bool,
    expanded: bool,
    limits: super::ReplyLimits,
) -> io::Result<usize> {
    let mut budget = super::json_reply::Budget::new(limits);
    if array {
        budget.container(0)?;
    }
    for value in values {
        budget.value(
            value.as_ref().unwrap_or(&Value::Null),
            expanded,
            false,
            usize::from(array),
        )?;
    }
    Ok(budget.bytes())
}

fn pop(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    exec: &mut super::NativeExecution<'_>,
) -> io::Result<()> {
    use super::json_get::ReplyFormat;
    let mut format = ReplyFormat::Strings;
    let mut path_at = 2;
    if a.get(2)
        .is_some_and(|word| word.eq_ignore_ascii_case(b"FORMAT"))
        && let Some(raw) = a.get(3)
    {
        format = ReplyFormat::parse(raw)?;
        if format == ReplyFormat::String {
            return Err(super::invalid("ERR wrong reply format"));
        }
        if v == RespVersion::Resp2 && !crate::replay::replaying() {
            return Err(super::invalid(
                "ERR FORMAT argument is not supported on RESP2",
            ));
        }
        path_at = 4;
    }
    let raw_path = a.get(path_at).unwrap_or(b".");
    let legacy = DocumentPath::is_legacy_syntax(raw_path)?;
    let index = a
        .get(path_at + 1)
        .and_then(|raw| super::integer(raw).ok())
        .unwrap_or(-1);
    // The follower validates command replies with its RESP2 codec. Preserve
    // the accepted mutation while rendering its discarded reply in RESP2.
    let reply_format = if v == RespVersion::Resp2 {
        ReplyFormat::Strings
    } else {
        format
    };
    let expanded = matches!(reply_format, ReplyFormat::Expand | ReplyFormat::ExpandOne);
    let (array, results, bound) = db.json_edit_resolved_projected(
        a.at(1),
        || {
            if legacy && format != ReplyFormat::Strings {
                return Err(super::invalid(
                    "Legacy paths are supported only with FORMAT STRINGS",
                ));
            }
            let edit = match reply_format {
                ReplyFormat::Expand => JsonEdit::PopExpanded(index),
                ReplyFormat::ExpandOne => JsonEdit::PopShallow(index),
                _ => JsonEdit::Pop(index),
            };
            Ok((super::json::edit_path(raw_path, exec.budget)?, edit))
        },
        |path, results| {
            let array = path.modern();
            #[cfg(feature = "lua")]
            if let Some(limits) = exec.budget.reply_limits() {
                let results = select_results(results, array, || {
                    super::invalid("ERR Path does not exist or not an array")
                })?;
                let bound = reply_bound(&results, array, expanded, limits)?;
                return Ok((array, results, bound));
            }
            Ok((array, results, 0usize))
        },
    )?;
    #[cfg(feature = "replication")]
    if path_at == 4 {
        // Replication sessions use RESP2. Reply-only FORMAT options cannot be
        // replayed there, but the resolved path/index retain the mutation.
        let index = index.to_string();
        crate::replication::effects::canonical(&[
            b"JSON.ARRPOP",
            a.at(1),
            raw_path,
            index.as_bytes(),
        ]);
    }
    #[cfg(feature = "lua")]
    if let Some(emit) = exec.sink.as_deref_mut() {
        let mut page = crate::engine::JsonValues {
            values: results,
            array,
            expanded,
            wire_bound: bound,
        };
        emit(out, crate::engine::ReadReply::JsonValues(&mut page));
        return Ok(());
    }
    let _ = bound;
    let results = select_results(results, array, || {
        super::invalid("ERR Path does not exist or not an array")
    })?;
    append_values(out, &results, array, expanded, v)
}
