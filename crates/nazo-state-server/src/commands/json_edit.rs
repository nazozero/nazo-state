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
) -> io::Result<()> {
    use JsonEdit::*;
    let parse = |raw: &[u8]| {
        serde_json::from_slice(raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
    };
    let n = a.len();
    let default_path = matches!(name, b"JSON.STRAPPEND" | b"JSON.ARRAPPEND") && n == 3;
    let first = if default_path { 2 } else { 3 };
    let path = DocumentPath::parse(if default_path {
        b"."
    } else {
        a.get(2).unwrap_or(b".")
    })?;
    let op = match name {
        b"JSON.CLEAR" => Clear,
        b"JSON.TOGGLE" => Toggle,
        b"JSON.ARRPOP" => Pop(a.get(3).map(super::integer).transpose()?.unwrap_or(-1)),
        b"JSON.ARRTRIM" => Trim(super::integer(a.at(3))?, super::integer(a.at(4))?),
        b"JSON.STRAPPEND" => {
            let Value::String(s) = parse(a.at(first))? else {
                return Err(super::invalid("ERR wrong type of argument"));
            };
            AppendString(s)
        }
        b"JSON.ARRAPPEND" => Append(a.tail(first).map(parse).collect::<io::Result<Vec<_>>>()?),
        b"JSON.ARRINSERT" => Insert(
            super::integer(a.at(3))?,
            a.tail(4).map(parse).collect::<io::Result<Vec<_>>>()?,
        ),
        b"JSON.NUMINCRBY" | b"JSON.NUMMULTBY" | b"JSON.NUMPOWBY" => {
            let Value::Number(num) = parse(a.at(3))? else {
                return Err(super::invalid("ERR value is not a number"));
            };
            match name {
                b"JSON.NUMINCRBY" => Add(num),
                b"JSON.NUMPOWBY" => Power(num),
                _ => Multiply(num),
            }
        }
        _ => unreachable!(),
    };
    let results = db.json_edit(a.at(1), &path, &op)?;
    if matches!(op, Clear) {
        int(out, results.iter().flatten().count() as i64);
        return Ok(());
    }
    let numeric = matches!(op, Add(_) | Multiply(_) | Power(_));
    let many = path.modern() || numeric && v == RespVersion::Resp3;
    let missing = || {
        super::invalid(match op {
            Add(_) | Multiply(_) | Power(_) => {
                "ERR Path does not exist or does not contains a number"
            }
            Toggle => "ERR Path does not exist or not a bool",
            AppendString(_) => "ERR Path does not exist or not a string",
            _ => "ERR Path does not exist or not an array",
        })
    };
    if numeric && v == RespVersion::Resp2 {
        let raw = if many {
            serde_json::to_vec(&results)
        } else {
            serde_json::to_vec(results.iter().rev().flatten().next().ok_or_else(missing)?)
        }
        .map_err(io::Error::other)?;
        item(out, Some(&raw), v);
        return Ok(());
    }
    let last;
    let results = if many {
        count(out, b'*', results.len());
        &results[..]
    } else {
        last = [Some(
            results
                .into_iter()
                .rev()
                .flatten()
                .next()
                .ok_or_else(missing)?,
        )];
        &last[..]
    };
    for value in results {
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
