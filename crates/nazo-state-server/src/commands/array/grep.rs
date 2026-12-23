use super::{
    Args, Native, NativeBackend, NativeExecution, RespVersion, index, integer, invalid, io,
};
use nazo_regex::Expression;

enum Predicate<'a> {
    Exact(&'a [u8]),
    Contains(&'a [u8]),
    Glob(&'a [u8]),
    Regular(&'a [u8], Option<Expression>),
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut NativeExecution<'_>,
) -> io::Result<()> {
    if exec.budget.script() {
        run_with_limit::<true>(db, a, out, ver, exec)
    } else {
        run_with_limit::<false>(db, a, out, ver, exec)
    }
}

fn run_with_limit<const BOUNDED: bool>(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut NativeExecution<'_>,
) -> io::Result<()> {
    let bound = |raw: &[u8]| match raw {
        b"-" => Ok((0, false)),
        b"+" => Ok((0, true)),
        _ => index(raw, false).map(|n| (n, false)),
    };
    let start = bound(a.at(2))?;
    let end = bound(a.at(3))?;
    let mut predicates = Vec::new();
    let (mut withvalues, mut nocase, mut all) = (false, false, false);
    let mut limit = usize::MAX;
    let mut args = a.tail(4);
    while let Some(token) = args.next() {
        if [b"EXACT".as_slice(), b"MATCH", b"GLOB", b"RE"]
            .iter()
            .any(|name| token.eq_ignore_ascii_case(name))
        {
            let pattern = args.next().ok_or_else(|| invalid("ERR syntax error"))?;
            if predicates.len() == 250 {
                return Err(invalid("ERR too many predicates, maximum is 250"));
            }
            predicates.push(if token.eq_ignore_ascii_case(b"EXACT") {
                Predicate::Exact(pattern)
            } else if token.eq_ignore_ascii_case(b"MATCH") {
                Predicate::Contains(pattern)
            } else if token.eq_ignore_ascii_case(b"GLOB") {
                Predicate::Glob(pattern)
            } else {
                if pattern.len() > 2048 {
                    return Err(invalid(
                        "ERR regular expression is too long, maximum is 2048 bytes",
                    ));
                }
                Predicate::Regular(pattern, None)
            });
        } else if token.eq_ignore_ascii_case(b"LIMIT") {
            let value = integer::<i64>(args.next().ok_or_else(|| invalid("ERR syntax error"))?)?;
            if value <= 0 {
                return Err(invalid("ERR LIMIT must be positive"));
            }
            limit = value as usize;
        } else if token.eq_ignore_ascii_case(b"WITHVALUES") {
            withvalues = true;
        } else if token.eq_ignore_ascii_case(b"NOCASE") {
            nocase = true;
        } else if token.eq_ignore_ascii_case(b"AND") {
            all = true;
        } else if token.eq_ignore_ascii_case(b"OR") {
            all = false;
        } else {
            return Err(invalid("ERR syntax error"));
        }
    }
    if predicates.is_empty() {
        return Err(invalid("ERR syntax error"));
    }
    let budget = exec.budget;
    let mut memory_left = 1 << 20;
    for predicate in &mut predicates {
        if let Predicate::Regular(raw, compiled) = predicate {
            let expression = if BOUNDED {
                let expression =
                    Expression::compile_bounded(raw, nocase, memory_left.min(256 << 10))?;
                memory_left = memory_left
                    .checked_sub(expression.memory_usage())
                    .ok_or_else(|| invalid("ERR script regex exceeds memory budget"))?;
                expression
            } else {
                Expression::compile(raw, nocase)?
            };
            *compiled = Some(expression);
        }
    }
    super::read_projected(db, a.at(1), budget, |array| {
        let start = if start.1 {
            array.len.saturating_sub(1)
        } else {
            start.0
        };
        let end = if end.1 {
            array.len.saturating_sub(1)
        } else {
            end.0
        };
        let equal = |a: &[u8], b: &[u8]| {
            if nocase {
                a.eq_ignore_ascii_case(b)
            } else {
                a == b
            }
        };
        let matches = |predicate: &Predicate<'_>, value: &[u8]| match predicate {
            Predicate::Exact(pattern) => Ok(equal(pattern, value)),
            Predicate::Contains(pattern) => Ok(pattern.is_empty()
                || value
                    .windows(pattern.len())
                    .any(|part| equal(part, pattern))),
            Predicate::Glob(pattern) => {
                if nocase {
                    Ok(super::super::scan::binary_matches(
                        &pattern.to_ascii_lowercase(),
                        &value.to_ascii_lowercase(),
                    ))
                } else {
                    Ok(super::super::scan::binary_matches(pattern, value))
                }
            }
            Predicate::Regular(_, compiled) => compiled.as_ref().unwrap().is_match(value),
        };
        let mut selected = Vec::new();
        let mut work = crate::script_budget::SCRIPT_COLLECTION_WORK;
        let mut byte_work = 16 * crate::script_budget::SCRIPT_VALUE_BYTES;
        for item in array.range(start, end)? {
            let item = item?;
            if BOUNDED {
                work = work
                    .checked_sub(1)
                    .ok_or_else(|| invalid("ERR script array grep exceeds work budget"))?;
            }
            let mut accepted = all;
            for predicate in &predicates {
                if BOUNDED {
                    work = work
                        .checked_sub(1)
                        .ok_or_else(|| invalid("ERR script array grep exceeds work budget"))?;
                    let factor = match predicate {
                        Predicate::Exact(_) => 1,
                        Predicate::Contains(pattern) | Predicate::Glob(pattern) => {
                            pattern.len().max(1)
                        }
                        Predicate::Regular(_, compiled) => compiled.as_ref().unwrap().state_work(),
                    };
                    byte_work = byte_work
                        .checked_sub((item.1.len() + 1).saturating_mul(factor))
                        .ok_or_else(|| invalid("ERR script array grep exceeds work budget"))?;
                }
                let matched = matches(predicate, item.1)?;
                if matched != all {
                    accepted = matched;
                    break;
                }
            }
            if accepted {
                if BOUNDED && selected.len() >= super::indexed_limit(withvalues) {
                    return Err(invalid("ERR script command reply exceeds budget"));
                }
                selected.push(item);
            }
            if selected.len() == limit {
                break;
            }
        }
        super::project_indexed(exec, out, &selected, withvalues, ver)
    })
}
