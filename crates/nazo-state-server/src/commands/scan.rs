//! RESP keyspace SCAN. Decode options once before borrowing any storage rows.
use crate::{
    engine::Engine,
    resp::{self, Args, bulk, error},
};
use std::io;

const SOFT_REPLY_BYTES: usize = 64 * 1024;
const MATCH_WORK: usize = 1 << 20;

#[derive(Clone, Copy)]
enum Token {
    Star,
    Literal(u8),
    Any,
    Class([u64; 4], bool),
}

fn pattern(mut input: &[u8]) -> Vec<Token> {
    let mut tokens = Vec::with_capacity(input.len().min(32));
    while let Some((&first, rest)) = input.split_first() {
        input = rest;
        let token = match first {
            b'*' if matches!(tokens.last(), Some(Token::Star)) => continue,
            b'*' => Token::Star,
            b'?' => Token::Any,
            b'\\' if !input.is_empty() => {
                let v = input[0];
                input = &input[1..];
                Token::Literal(v)
            }
            b'[' => {
                let negated = input.first() == Some(&b'^');
                if negated {
                    input = &input[1..];
                }
                let mut bits = [0u64; 4];
                while let Some((&v, rest)) = input.split_first() {
                    input = rest;
                    if v == b']' {
                        break;
                    }
                    let (from, to) = match (v, input) {
                        (b'\\', [v, tail @ ..]) => {
                            input = tail;
                            (*v, *v)
                        }
                        (start, [b'-', end, tail @ ..]) => {
                            input = tail;
                            (start.min(*end), start.max(*end))
                        }
                        (v, _) => (v, v),
                    };
                    for v in from..=to {
                        bits[usize::from(v) / 64] |= 1 << (v % 64);
                    }
                }
                Token::Class(bits, negated)
            }
            v => Token::Literal(v),
        };
        tokens.push(token);
    }
    tokens
}

pub(crate) fn config_pattern_matches(input: &[u8], key: &[u8]) -> bool {
    if input.eq_ignore_ascii_case(key) {
        return true;
    }
    if !input.iter().any(|b| b"*?[\\".contains(b)) {
        return false;
    }
    let lower = input.to_ascii_lowercase();
    let mut budget = usize::MAX;
    matches(&pattern(&lower), key, &mut budget).unwrap_or(false)
}

fn matches(pattern: &[Token], key: &[u8], budget: &mut usize) -> io::Result<bool> {
    let (mut i, mut j) = (0, 0);
    let mut star = None;
    while let Some(&v) = key.get(j) {
        *budget = budget.checked_sub(1).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "SCAN pattern work exceeds service limit",
            )
        })?;
        match pattern.get(i) {
            Some(Token::Star) => {
                i += 1;
                if i == pattern.len() {
                    return Ok(true);
                }
                star = Some((i, j));
            }
            Some(t)
                if match t {
                    Token::Any => true,
                    Token::Literal(c) => *c == v,
                    Token::Class(bits, negated) => {
                        ((bits[usize::from(v) / 64] >> (v % 64)) & 1 != 0) != *negated
                    }
                    Token::Star => unreachable!(),
                } =>
            {
                i += 1;
                j += 1;
            }
            _ => match star.as_mut() {
                Some((a, b)) => {
                    *b += 1;
                    i = *a;
                    j = *b;
                }
                None => return Ok(false),
            },
        }
    }
    Ok(pattern[i..].iter().all(|t| matches!(t, Token::Star)))
}

fn unsigned(value: &[u8]) -> Option<u64> {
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

pub(crate) fn run<const TYPED: bool>(
    db: &impl Engine,
    a: Args<'_>,
    out: &mut Vec<u8>,
    budget: impl crate::commands::CommandBudget,
    emit: impl FnOnce(&mut Vec<u8>, crate::engine::ReadReply<'_>),
) -> io::Result<()> {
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
            filter = (value != b"*").then(|| pattern(value));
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
    #[cfg(feature = "lua")]
    let mut page = TYPED.then(|| super::iterate::ScanPage::new(budget.reply_limits()));
    let mut found = 0;
    let mut work = MATCH_WORK;
    let next = db.scan_keys(0, cursor, count, |key, value| {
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
        found += 1;
        #[cfg(feature = "lua")]
        if let Some(page) = page.as_mut() {
            page.push(key)?;
            return Ok(page.wire_bound() < SOFT_REPLY_BYTES
                && found < count
                && work > MATCH_WORK / 2);
        }
        bulk(&mut keys, Some(key));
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
    #[cfg(feature = "lua")]
    if let Some(mut page) = page {
        page.cursor = next.to_string();
        emit(out, crate::engine::ReadReply::Scan(&mut page));
        return Ok(());
    }
    let _ = (budget, emit);
    out.extend_from_slice(b"*2\r\n");
    bulk(out, Some(next.to_string().as_bytes()));
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', found as i64));
    out.extend_from_slice(&keys);
    Ok(())
}

pub(crate) fn binary_matches(glob: &[u8], key: &[u8]) -> bool {
    let mut work = MATCH_WORK;
    matches(&pattern(glob), key, &mut work).unwrap_or(false)
}

pub(super) fn all_keys(
    db: &impl Engine,
    glob: &[u8],
    out: &mut Vec<u8>,
    execution: &mut super::NativeExecution<'_, impl crate::commands::CommandBudget>,
    version: crate::resp_codec::RespVersion,
) -> io::Result<()> {
    if execution
        .budget
        .pattern_bytes()
        .is_some_and(|limit| glob.len() > limit)
    {
        return Err(super::invalid("ERR script key pattern exceeds work budget"));
    }
    let tokens = pattern(glob);
    #[cfg(feature = "lua")]
    if execution.sink.is_some() {
        let mut page = super::iterate::ScanPage::new(execution.budget.reply_limits());
        let mut work = MATCH_WORK;
        let mut visited = 0usize;
        db.visit_live_rows(&mut |key, _| {
            visited += 1;
            if execution
                .budget
                .collection_work()
                .is_some_and(|limit| visited > limit)
            {
                return Err(super::invalid(
                    "ERR script keyspace scan exceeds work budget",
                ));
            }
            if matches(&tokens, key, &mut work)? {
                page.push(key)?;
            }
            Ok(())
        })?;
        let keys: Vec<_> = page.items().map(Some).collect();
        super::projected_items(execution, out, &keys, version, false)?;
        return Ok(());
    }
    let _ = version;
    let mut budget = crate::resp::MAX_FRAME.saturating_mul(16);
    let mut array = super::Aggregate::new(out, b'*');
    let mut count = 0;
    db.visit_live_rows(&mut |key, _| {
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
