//! Suggestion dictionaries use native values, including inside EXEC.
use super::{Aggregate, Args, Native, NativeBackend, RespVersion, int, invalid, io, resp};
use nazo_state::native::SuggestionQuery;

fn argument_error(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn maximum(value: &[u8]) -> io::Result<usize> {
    let number = nazo_state::native::parse_float(value).map_err(|_| {
        invalid("SEARCH_PARSE_ARGS MAX: Could not convert argument to expected type")
    })?;
    let number = number.trunc();
    if !(1.0..=f64::from(u32::MAX)).contains(&number) {
        return Err(invalid(
            "SEARCH_PARSE_ARGS MAX: Value is outside acceptable bounds",
        ));
    }
    Ok(number as usize)
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    let valid = match name {
        b"FT.SUGADD" => (4..=7).contains(&a.len()),
        b"FT.SUGGET" => (3..=10).contains(&a.len()),
        b"FT.SUGDEL" => a.len() == 3,
        b"FT.SUGLEN" => a.len() == 2,
        _ => return Ok(false),
    };
    if !valid {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let start = out.len();
    match execute(db, name, a, out, ver) {
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
            out.truncate(start);
            out.push(b'-');
            resp::error(out, &error.to_string());
        }
        result => result?,
    }
    Ok(true)
}

fn execute(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<()> {
    let key = a.at(1);
    match name {
        b"FT.SUGADD" => {
            let mut increment = false;
            let mut payload = None;
            let mut position = 4;
            while let Some(token) = a.get(position) {
                position += 1;
                if token.eq_ignore_ascii_case(b"INCR") {
                    increment = true;
                } else if token.eq_ignore_ascii_case(b"PAYLOAD") {
                    payload = Some(a.get(position).ok_or_else(|| {
                        invalid("Invalid payload: Expected an argument, but none provided")
                    })?);
                    position += 1;
                } else {
                    return Err(argument_error(format!(
                        "Unknown argument `{}`",
                        String::from_utf8_lossy(token)
                    )));
                }
            }
            // Native admission checks the existing value's type before score.
            let score = nazo_state::native::parse_float(a.at(3)).unwrap_or(f64::NAN);
            int(
                out,
                db.suggestion_add(key, a.at(2), score, increment, payload)? as i64,
            );
        }
        b"FT.SUGDEL" => int(out, i64::from(db.suggestion_delete(key, a.at(2))?)),
        b"FT.SUGLEN" => int(out, db.suggestion_len(key)? as i64),
        b"FT.SUGGET" => {
            let prefix = a.at(2);
            if prefix.len() > 200 {
                return Err(invalid("Invalid query length"));
            }
            let mut options = SuggestionQuery::default();
            let mut scores = false;
            let mut payloads = false;
            let mut position = 3;
            while let Some(token) = a.get(position) {
                position += 1;
                if token.eq_ignore_ascii_case(b"FUZZY") {
                    options.fuzzy = true;
                } else if token.eq_ignore_ascii_case(b"TRIM") {
                    options.trim = true;
                } else if token.eq_ignore_ascii_case(b"WITHSCORES") {
                    scores = true;
                } else if token.eq_ignore_ascii_case(b"WITHPAYLOADS") {
                    payloads = true;
                } else if token.eq_ignore_ascii_case(b"OPTIMIZE") {
                    // The native trie always uses branch score bounds.
                } else if token.eq_ignore_ascii_case(b"MAX") {
                    let value = a.get(position).ok_or_else(|| {
                        invalid("SEARCH_PARSE_ARGS MAX: Expected an argument, but none provided")
                    })?;
                    options.limit = maximum(value)?;
                    position += 1;
                } else {
                    return Err(argument_error(format!(
                        "SEARCH_PARSE_ARGS Unrecognized argument: {}",
                        String::from_utf8_lossy(token)
                    )));
                }
            }
            db.suggestion_query(key, prefix, options, |hits| {
                let mut result = Aggregate::new(out, b'*');
                for hit in hits {
                    result.bytes(hit.text)?;
                    if scores {
                        result.score(hit.score, ver)?;
                    }
                    if payloads {
                        if let Some(payload) = hit.payload {
                            result.bytes(payload)?;
                        } else {
                            result.room(5)?;
                            result.out.extend_from_slice(resp::nil(ver));
                        }
                    }
                }
                result.finish(hits.len() * (1 + usize::from(scores) + usize::from(payloads)))
            })?;
        }
        _ => unreachable!(),
    }
    Ok(())
}
