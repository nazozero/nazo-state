//! Suggestion dictionaries use native values, including inside EXEC.
use super::{
    Aggregate, Args, Native, NativeBackend, NativeExecution, RespVersion, invalid, io, resp,
};
use nazo_state::native::SuggestionQuery;

use crate::search::invalid as argument_error;

#[cfg(feature = "lua")]
pub struct SuggestionPage<'a> {
    pub(crate) hits: &'a [nazo_state::native::Suggestion<'a>],
    pub(crate) scores: bool,
    pub(crate) payloads: bool,
    pub(crate) bound: usize,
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
    mut exec: NativeExecution<'_>,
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
    match execute(db, name, a, out, ver, &mut exec) {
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
    exec: &mut NativeExecution<'_>,
) -> io::Result<()> {
    let key = a.at(1);
    let work_bytes = exec.budget.value_bytes(usize::MAX);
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
            let length =
                db.suggestion_add_bounded(key, a.at(2), score, increment, payload, work_bytes)?;
            super::scalar_integer(&mut exec.sink, out, length as i64);
        }
        b"FT.SUGDEL" => {
            let removed = db.suggestion_delete_bounded(key, a.at(2), work_bytes)?;
            super::scalar_integer(&mut exec.sink, out, i64::from(removed));
        }
        b"FT.SUGLEN" => super::scalar_integer(&mut exec.sink, out, db.suggestion_len(key)? as i64),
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
            let width = 1 + usize::from(scores) + usize::from(payloads);
            let work_limit = exec.budget.collection_work().unwrap_or(usize::MAX);
            let result_limit = exec
                .budget
                .reply_items()
                .map_or(usize::MAX, |items| items / width);
            db.suggestion_query_bounded(key, prefix, options, work_limit, result_limit, |hits| {
                let measure = |limits: super::ReplyLimits| {
                    hits.iter()
                        .try_fold(8usize, |n, hit| {
                            let bytes = hit.text.len();
                            let payload = if payloads {
                                hit.payload.map_or(0, <[u8]>::len)
                            } else {
                                0
                            };
                            if bytes > limits.value_bytes || payload > limits.value_bytes {
                                return None;
                            }
                            n.checked_add(bytes + payload + 64)
                        })
                        .filter(|&n| n <= limits.frame_bytes)
                        .ok_or_else(|| invalid("ERR script command reply exceeds budget"))
                };
                // Resource admission is independent of the reply consumer.
                let bound = exec.budget.reply_limits().map(measure).transpose()?;
                #[cfg(feature = "lua")]
                if let Some(emit) = exec.sink.as_deref_mut() {
                    let bound = match bound {
                        Some(bound) => bound,
                        None => measure(super::ReplyLimits {
                            nodes: usize::MAX,
                            value_bytes: resp::MAX_BULK,
                            frame_bytes: resp::MAX_FRAME,
                        })?,
                    };
                    emit(
                        out,
                        crate::engine::ReadReply::Suggestion(&SuggestionPage {
                            hits,
                            scores,
                            payloads,
                            bound,
                        }),
                    );
                    return Ok(());
                }
                let _ = bound;
                wire_suggestions(out, hits, scores, payloads, ver)
            })?;
        }
        _ => unreachable!(),
    }
    Ok(())
}

pub(crate) fn wire_suggestions(
    out: &mut Vec<u8>,
    hits: &[nazo_state::native::Suggestion<'_>],
    scores: bool,
    payloads: bool,
    ver: RespVersion,
) -> io::Result<()> {
    let width = 1 + usize::from(scores) + usize::from(payloads);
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
    result.finish(hits.len() * width)
}
