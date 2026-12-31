use super::{
    Args, Native, NativeBackend, RespVersion, bulk, count, index, integer, invalid, io, unsigned,
};
use crate::commands::scan;
use nazo_regex::Expression;
use nazo_state::ByteGlob;
use smallvec::SmallVec;
use std::collections::HashSet;

enum Predicate<'a, G = ByteGlob, R = Expression> {
    Exact(&'a [u8]),
    Contains(&'a [u8]),
    Glob(G),
    Regular(R),
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<()> {
    let bound = |raw: &[u8]| match raw {
        b"-" => Ok((0, false)),
        b"+" => Ok((0, true)),
        _ => index(raw, false).map(|n| (n, false)),
    };
    let start = bound(a.at(2))?;
    let end = bound(a.at(3))?;
    let mut raw = SmallVec::<[Predicate<'_, &[u8], &[u8]>; 4]>::new();
    let mut regex_count = 0;
    let (mut withvalues, mut nocase, mut all) = (false, false, false);
    let mut limit = usize::MAX;
    let mut args = a.tail(4);
    while let Some(token) = args.next() {
        if [b"EXACT".as_slice(), b"MATCH", b"GLOB", b"RE"]
            .iter()
            .any(|name| token.eq_ignore_ascii_case(name))
        {
            let pattern = args.next().ok_or_else(|| invalid("ERR syntax error"))?;
            if raw.len() == 250 {
                return Err(invalid("ERR too many predicates, maximum is 250"));
            }
            raw.push(if token.eq_ignore_ascii_case(b"EXACT") {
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
                regex_count += 1;
                Predicate::Regular(pattern)
            });
        } else if token.eq_ignore_ascii_case(b"LIMIT") {
            let value = integer::<i64>(args.next().ok_or_else(|| invalid("ERR syntax error"))?)?;
            if value <= 0 {
                return Err(invalid("ERR LIMIT must be positive"));
            }
            limit = crate::commands::count_limit(value);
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
    if raw.is_empty() {
        return Err(invalid("ERR syntax error"));
    }
    // Validate the original count before deduplication. NOCASE can follow the patterns.
    let mut seen = (regex_count > 1).then(HashSet::new);
    let mut predicates = Vec::with_capacity(raw.len());
    for predicate in raw {
        predicates.push(match predicate {
            Predicate::Exact(s) => Predicate::Exact(s),
            Predicate::Contains(s) => Predicate::Contains(s),
            Predicate::Glob(s) => Predicate::Glob(if nocase {
                ByteGlob::new(&s.to_ascii_lowercase())
            } else {
                ByteGlob::new(s)
            }),
            Predicate::Regular(s) => {
                if let Some(seen) = &mut seen
                    && !seen.insert(s)
                {
                    continue;
                }
                Predicate::Regular(Expression::compile(s, nocase)?)
            }
        });
    }
    db.read_array(a.at(1), |array| {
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
        let matches = |predicate: &Predicate<'_>, value: &[u8]| -> io::Result<bool> {
            Ok(match predicate {
                Predicate::Exact(pattern) => equal(pattern, value),
                Predicate::Contains(pattern) => {
                    pattern.is_empty()
                        || value
                            .windows(pattern.len())
                            .any(|part| equal(part, pattern))
                }
                Predicate::Glob(pattern) => {
                    let mut work = scan::MATCH_WORK;
                    if nocase {
                        pattern.matches_ascii_lowercase_with_budget(value, &mut work)
                    } else {
                        pattern.matches_with_budget(value, &mut work)
                    }
                    .ok_or_else(|| invalid("ERR ARGREP pattern work exceeds service limit"))?
                }
                Predicate::Regular(compiled) => compiled.is_match(value),
            })
        };
        let mut selected = Vec::new();
        for item in array.range(start, end)? {
            let item = item?;
            let mut accepted = all;
            for predicate in &predicates {
                let matched = matches(predicate, item.1)?;
                if matched != all {
                    accepted = matched;
                    break;
                }
            }
            if accepted {
                selected.push(item);
            }
            if selected.len() == limit {
                break;
            }
        }
        count(out, b'*', selected.len());
        for (index, value) in selected {
            if withvalues {
                count(out, b'*', 2);
            }
            unsigned(out, index, ver);
            if withvalues {
                bulk(out, Some(value));
            }
        }
        Ok(())
    })
}
