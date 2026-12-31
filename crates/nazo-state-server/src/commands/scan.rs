//! RESP keyspace SCAN. Decode options once before borrowing any storage rows.
use crate::{
    engine::Engine,
    resp::{self, Args, bulk, error},
};
use nazo_state::ByteGlob;
use std::io;

const SOFT_REPLY_BYTES: usize = 64 * 1024;
pub(crate) const MATCH_WORK: usize = 1 << 20;

pub(crate) fn has_glob_meta(input: &[u8]) -> bool {
    input.iter().any(|b| b"*?[\\".contains(b))
}

pub(crate) fn config_pattern(input: &[u8]) -> impl Fn(&[u8]) -> bool + '_ {
    let glob = has_glob_meta(input).then(|| ByteGlob::new(&input.to_ascii_lowercase()));
    move |key| {
        input.eq_ignore_ascii_case(key)
            || glob.as_ref().is_some_and(|pattern| {
                let mut budget = usize::MAX;
                pattern
                    .matches_with_budget(key, &mut budget)
                    .unwrap_or(false)
            })
    }
}

// Keep only one compiled glob live. The number of settings bounds the
// scratch space even when CONFIG GET supplies many overlapping patterns.
pub(crate) fn filter_config<'a, K: AsRef<[u8]>, V>(
    rows: &mut Vec<(K, V)>,
    mut patterns: impl ExactSizeIterator<Item = &'a [u8]>,
) {
    if patterns.len() == 1 {
        let matches = config_pattern(patterns.next().unwrap());
        rows.retain(|(key, _)| matches(key.as_ref()));
        return;
    }
    let mut selected = vec![false; rows.len()];
    let mut remaining = rows.len();
    for raw in patterns {
        if remaining == 0 {
            break;
        }
        let matches = config_pattern(raw);
        for (hit, (key, _)) in selected.iter_mut().zip(rows.iter()) {
            if !*hit && matches(key.as_ref()) {
                *hit = true;
                remaining -= 1;
            }
        }
    }
    let mut selected = selected.into_iter();
    rows.retain(|_| selected.next().unwrap());
}

pub(super) fn matches(pattern: &ByteGlob, key: &[u8], budget: &mut usize) -> io::Result<bool> {
    pattern.matches_with_budget(key, budget).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "SCAN pattern work exceeds service limit",
        )
    })
}

pub(super) fn unsigned(value: &[u8]) -> Option<u64> {
    if value.is_empty() {
        return None;
    }
    value.iter().try_fold(0u64, |n, &b| {
        if b.is_ascii_digit() {
            n.checked_mul(10)?.checked_add(u64::from(b - b'0'))
        } else {
            None
        }
    })
}

pub(crate) fn run(db: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    if a.len() < 2 {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    }
    let Some(cursor) = a.get(1).and_then(unsigned) else {
        error(out, "-ERR invalid cursor");
        return Ok(());
    };
    let mut count = 10;
    let mut filter = None;
    let mut kind = None;
    let mut args = a.tail(2);
    while let Some(opt) = args.next() {
        let Some(value) = args.next() else {
            error(out, "-ERR syntax error");
            return Ok(());
        };
        if opt.eq_ignore_ascii_case(b"MATCH") && value.len() <= 1024 {
            filter = (value != b"*").then(|| ByteGlob::new(value));
        } else if opt.eq_ignore_ascii_case(b"TYPE") {
            kind = Some(value);
        } else if opt.eq_ignore_ascii_case(b"COUNT") {
            let Some(n) = unsigned(value).filter(|&v| v > 0) else {
                error(out, "-ERR syntax error");
                return Ok(());
            };
            count = n.min(64) as usize;
        } else {
            error(out, "-ERR syntax error");
            return Ok(());
        }
    }
    let mut keys = Vec::new();
    let mut found = 0;
    let mut work = MATCH_WORK;
    let next = db.scan_keys(kind.is_some(), cursor, count, |key, value| {
        if let Some(p) = &filter
            && !matches(p, key, &mut work)?
        {
            return Ok(work > MATCH_WORK / 2);
        }
        if kind.is_some_and(|wanted| {
            nazo_state::native::value_type(value).map_or(true, |actual| {
                !wanted.eq_ignore_ascii_case(actual.as_bytes())
            })
        }) {
            return Ok(true);
        }
        if keys.len().saturating_add(key.len()).saturating_add(72) > resp::MAX_FRAME
            || key.len() > resp::MAX_BULK
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "SCAN reply exceeds service limit",
            ));
        }
        bulk(&mut keys, Some(key));
        found += 1;
        Ok(keys.len() < SOFT_REPLY_BYTES && found < count && work > MATCH_WORK / 2)
    });
    let next = match next {
        Ok(next) => next,
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
            out.extend_from_slice(b"-ERR ");
            error(out, &e.to_string());
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    out.extend_from_slice(b"*2\r\n");
    bulk(out, Some(next.to_string().as_bytes()));
    resp::array(out, found);
    out.extend_from_slice(&keys);
    Ok(())
}

pub(crate) fn member_matches(pattern: &ByteGlob, key: &[u8]) -> bool {
    let mut work = MATCH_WORK;
    pattern.matches_with_budget(key, &mut work).unwrap_or(false)
}

pub(super) fn all_keys(db: &impl Engine, glob: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let tokens = ByteGlob::new(glob);
    let mut budget = crate::resp::MAX_FRAME.saturating_mul(16);
    let mut array = super::Aggregate::new(out, b'*');
    let mut count = 0;
    db.visit_live_keys(&mut |key| {
        if matches(&tokens, key, &mut budget)? {
            array.bytes(key)?;
            count += 1;
        }
        Ok(())
    })?;
    array.finish(count)
}

#[cfg(test)]
#[path = "../../tests/unit/commands/scan.rs"]
mod tests;
