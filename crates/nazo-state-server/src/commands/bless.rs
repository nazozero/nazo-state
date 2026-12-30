//! Redis key eviction protection uses the shared native metadata transaction.
use super::{Adapter, Engine, Native, count, integer, resp};
use crate::resp::Args;
use std::io;

pub(super) fn run(engine: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    let (_, row) = super::metadata::resolve(a).expect("BLESS command metadata");
    if !row.accepts_arity(a.len()) {
        resp::wrong_arity(out, row.lookup.as_bytes());
        return Ok(());
    }
    let native = Native::new(Adapter(engine));
    if row.lookup == "bless|get" {
        match native.no_evict(a.at(2))? {
            Some(enabled) => {
                count(out, b'*', usize::from(enabled));
                if enabled {
                    resp::bulk(out, Some(b"NO-EVICT"));
                }
            }
            None => resp::error(out, "-ERR no such key"),
        }
    } else if row.lookup == "bless|set" || row.lookup == "bless|clear" {
        if !a.at(3).eq_ignore_ascii_case(b"NO-EVICT") {
            resp::error(out, "-ERR syntax error");
            return Ok(());
        }
        match native.set_no_evict(a.at(2), row.lookup == "bless|set")? {
            Some(changed) => resp::int(out, i64::from(changed)),
            None => resp::error(out, "-ERR no such key"),
        }
    } else if row.lookup == "bless|scan" {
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
