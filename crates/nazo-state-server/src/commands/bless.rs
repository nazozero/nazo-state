//! Redis key eviction protection uses the shared native metadata transaction.
use super::{Adapter, Engine, Native, count, integer, resp};
use crate::resp::Args;
use std::io;

pub(crate) fn valid_arity(a: Args<'_>) -> bool {
    match a.get(1).map(|sub| sub.to_ascii_uppercase()).as_deref() {
        Some(b"GET") => a.len() == 3,
        Some(b"SET" | b"CLEAR") => a.len() == 4,
        Some(b"SCAN") => a.len() >= 4,
        _ => a.len() >= 2,
    }
}

pub(super) fn run(engine: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    if a.len() < 2 {
        resp::wrong_arity(out, b"bless");
        return Ok(());
    }
    let sub = a.at(1);
    if !valid_arity(a) {
        let mut name = b"bless|".to_vec();
        name.extend_from_slice(sub);
        resp::wrong_arity(out, &name);
        return Ok(());
    }
    let native = Native::new(Adapter(engine));
    if sub.eq_ignore_ascii_case(b"GET") {
        match native.no_evict(a.at(2))? {
            Some(enabled) => {
                count(out, b'*', usize::from(enabled));
                if enabled {
                    resp::bulk(out, Some(b"NO-EVICT"));
                }
            }
            None => resp::error(out, "-ERR no such key"),
        }
    } else if sub.eq_ignore_ascii_case(b"SET") || sub.eq_ignore_ascii_case(b"CLEAR") {
        if !a.at(3).eq_ignore_ascii_case(b"NO-EVICT") {
            resp::error(out, "-ERR syntax error");
            return Ok(());
        }
        match native.set_no_evict(a.at(2), sub.eq_ignore_ascii_case(b"SET"))? {
            Some(changed) => resp::int(out, i64::from(changed)),
            None => resp::error(out, "-ERR no such key"),
        }
    } else if sub.eq_ignore_ascii_case(b"SCAN") {
        let cursor = a.at(2);
        let cursor = (!cursor.is_empty() && cursor.iter().all(u8::is_ascii_digit))
            .then(|| std::str::from_utf8(cursor).ok()?.parse::<u64>().ok())
            .flatten();
        let Some(cursor) = cursor else {
            resp::error(out, "-ERR invalid cursor");
            return Ok(());
        };
        if !a.at(3).eq_ignore_ascii_case(b"NO-EVICT")
            || !matches!(a.len(), 4 | 6)
            || a.len() == 6 && !a.at(4).eq_ignore_ascii_case(b"COUNT")
        {
            resp::error(out, "-ERR syntax error");
            return Ok(());
        }
        let hint = if a.len() == 6 {
            let value = integer::<i64>(a.at(5))?;
            if value < 1 {
                resp::error(
                    out,
                    "-ERR value is out of range, value must between 1 and 9223372036854775807",
                );
                return Ok(());
            }
            crate::commands::count_limit(value)
        } else {
            1024
        };
        // Copy only a bounded page of names before inspecting flags; scan callbacks
        // can hold read guards and must not recursively acquire the same shard.
        let mut names = Vec::new();
        let mut bytes = 0usize;
        let next = engine.scan_keys(0, cursor, hint.min(1024), |key, _| {
            bytes = bytes.saturating_add(key.len());
            names.push(key.to_vec());
            Ok(bytes < 64 * 1024 && names.len() < hint.min(1024))
        })?;
        let mut found = Vec::new();
        for key in names {
            if native.no_evict(&key)? == Some(true) {
                found.push(key);
            }
        }
        count(out, b'*', 2);
        resp::bulk(out, Some(next.to_string().as_bytes()));
        count(out, b'*', found.len());
        for key in found {
            resp::bulk(out, Some(&key));
        }
    } else {
        resp::unknown_command(out, a);
    }
    Ok(())
}
