use super::*;
use nazo_state::native::ZAddOptions;

#[derive(Clone)]
pub(super) enum Bound<'a> {
    Score(f64, bool),
    Lex(&'a [u8], bool),
    Infinity(bool),
}
impl<'a> Bound<'a> {
    pub(super) fn score(raw: &[u8]) -> io::Result<Self> {
        let (value, exclusive) = raw.strip_prefix(b"(").map_or((raw, false), |v| (v, true));
        Ok(Self::Score(
            score(value).map_err(|_| invalid("ERR min or max is not a float"))?,
            exclusive,
        ))
    }
    fn lex(raw: &'a [u8]) -> io::Result<Self> {
        match raw {
            b"-" => Ok(Self::Infinity(false)),
            b"+" => Ok(Self::Infinity(true)),
            [prefix, body @ ..] if *prefix == b'[' || *prefix == b'(' => {
                Ok(Self::Lex(body, *prefix == b'('))
            }
            _ => Err(invalid("ERR min or max not valid string range item")),
        }
    }
    pub(super) fn accepts(&self, member: &[u8], score: f64, lower: bool) -> bool {
        let (order, exclusive) = match self {
            Self::Score(v, x) => (score.partial_cmp(v).unwrap(), *x),
            Self::Lex(v, x) => (member.cmp(v), *x),
            Self::Infinity(positive) => return *positive != lower,
        };
        if lower {
            order.is_gt() || !exclusive && order.is_eq()
        } else {
            order.is_lt() || !exclusive && order.is_eq()
        }
    }
}

fn emit_rows(out: &mut Vec<u8>, rows: &[(Vec<u8>, f64)], scores: bool, ver: RespVersion) {
    let nested = scores && ver == RespVersion::Resp3;
    count(
        out,
        b'*',
        rows.len() * if scores && !nested { 2 } else { 1 },
    );
    for (member, value) in rows {
        if nested {
            count(out, b'*', 2)
        }
        bulk(out, Some(member));
        if scores {
            float(out, *value, ver)
        }
    }
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    let n = a.len();
    let key = a.get(1).unwrap_or(b"");
    match name {
        b"ZADD" if n >= 4 => {
            let mut opt = ZAddOptions::default();
            let mut changed = false;
            let mut i = 2;
            while i < n {
                let word = a.at(i);
                if word.eq_ignore_ascii_case(b"NX") {
                    opt.nx = true
                } else if word.eq_ignore_ascii_case(b"XX") {
                    opt.xx = true
                } else if word.eq_ignore_ascii_case(b"GT") {
                    opt.gt = true
                } else if word.eq_ignore_ascii_case(b"LT") {
                    opt.lt = true
                } else if word.eq_ignore_ascii_case(b"CH") {
                    changed = true
                } else if word.eq_ignore_ascii_case(b"INCR") {
                    opt.increment = true
                } else {
                    break;
                }
                i += 1;
            }
            if opt.nx && opt.xx {
                return Err(invalid(
                    "ERR XX and NX options at the same time are not compatible",
                ));
            }
            if opt.gt && opt.lt || opt.nx && (opt.gt || opt.lt) {
                return Err(invalid(
                    "ERR GT, LT, and/or NX options at the same time are not compatible",
                ));
            }
            if i == n || !(n - i).is_multiple_of(2) {
                return Err(invalid("ERR syntax error"));
            }
            if opt.increment && n - i != 2 {
                return Err(invalid(
                    "ERR INCR option supports a single increment-element pair",
                ));
            }
            let entries = (i..n)
                .step_by(2)
                .map(|i| Ok((score(a.at(i))?, a.at(i + 1))))
                .collect::<io::Result<Vec<_>>>()?;
            if i == 2 && !changed && !opt.increment {
                int(out, db.zadd_multiple(key, &entries)? as i64);
            } else {
                let (added, updated, value) = db.zadd_options(key, &entries, opt)?;
                if opt.increment {
                    if let Some(v) = value {
                        float(out, v, ver)
                    } else {
                        out.extend_from_slice(resp::nil(ver))
                    }
                } else {
                    int(out, if changed { updated } else { added } as i64)
                }
            }
        }
        b"ZINCRBY" if n == 4 => {
            let (_, _, value) = db.zadd_options(
                key,
                &[(score(a.at(2))?, a.at(3))],
                ZAddOptions {
                    increment: true,
                    ..Default::default()
                },
            )?;
            float(out, value.unwrap(), ver);
        }
        b"ZMSCORE" if n >= 3 => {
            // A single native read returns one consistent source snapshot.
            let rows = db.zrange_withscores(key, 0, -1)?;
            count(out, b'*', n - 2);
            for member in a.tail(2) {
                if let Some((_, v)) = rows.iter().find(|(m, _)| m == member) {
                    float(out, *v, ver)
                } else {
                    out.extend_from_slice(resp::nil(ver))
                }
            }
        }
        b"ZRANK" | b"ZREVRANK"
            if n == 3 || n == 4 && a.at(3).eq_ignore_ascii_case(b"WITHSCORE") =>
        {
            let mut rows = db.zrange_withscores(key, 0, -1)?;
            if name == b"ZREVRANK" {
                rows.reverse()
            }
            if let Some((i, (_, s))) = rows.iter().enumerate().find(|(_, v)| v.0 == a.at(2)) {
                if n == 4 {
                    count(out, b'*', 2)
                }
                int(out, i as i64);
                if n == 4 {
                    float(out, *s, ver)
                }
            } else {
                out.extend_from_slice(if n == 4 && ver == RespVersion::Resp2 {
                    b"*-1\r\n"
                } else {
                    resp::nil(ver)
                })
            }
        }
        b"ZPOPMIN" | b"ZPOPMAX" if n == 2 || n == 3 => {
            let take = a
                .get(2)
                .map(integer::<usize>)
                .transpose()
                .map_err(|_| invalid("ERR value is out of range, must be positive"))?
                .unwrap_or(1);
            let rows = db.zpop(key, take, name == b"ZPOPMAX")?;
            if n == 2 && ver == RespVersion::Resp3 {
                count(out, b'*', rows.len() * 2);
                for (member, value) in rows {
                    bulk(out, Some(&member));
                    float(out, value, ver);
                }
            } else {
                emit_rows(out, &rows, true, ver);
            }
        }
        b"ZCOUNT" | b"ZLEXCOUNT" | b"ZREMRANGEBYSCORE" | b"ZREMRANGEBYLEX" if n == 4 => {
            let lex = matches!(name, b"ZLEXCOUNT" | b"ZREMRANGEBYLEX");
            let lo = if lex {
                Bound::lex(a.at(2))?
            } else {
                Bound::score(a.at(2))?
            };
            let hi = if lex {
                Bound::lex(a.at(3))?
            } else {
                Bound::score(a.at(3))?
            };
            let wanted = |m: &[u8], s: f64| lo.accepts(m, s, true) && hi.accepts(m, s, false);
            let count = if name.starts_with(b"ZREM") {
                db.zremove_where(key, |_, m, s, _| wanted(m, s))?
            } else {
                let mut count = 0;
                db.visit_zrange(key, 0, -1, |m, s| {
                    count += usize::from(wanted(m, s));
                    Ok(())
                })?;
                count
            };
            int(out, count as i64);
        }
        b"ZREMRANGEBYRANK" if n == 4 => {
            let first = integer::<i64>(a.at(2))?;
            let last = integer::<i64>(a.at(3))?;
            int(
                out,
                db.zremove_where(key, |i, _, _, len| {
                    rank_range(len, first, last).contains(&i)
                })? as i64,
            );
        }
        b"ZRANGE" | b"ZREVRANGE" | b"ZRANGEBYSCORE" | b"ZREVRANGEBYSCORE" | b"ZRANGEBYLEX"
        | b"ZREVRANGEBYLEX"
            if n >= 4 =>
        {
            let selection = RangeSelection::parse(name, a, 2, false)?;
            db.backend().native_read(key, |value| {
                let rows = selection.rows(value)?;
                emit_borrowed(out, &rows, selection.withscores, ver);
                Ok::<_, io::Error>(())
            })??;
        }
        b"ZADD" | b"ZINCRBY" | b"ZMSCORE" | b"ZRANK" | b"ZREVRANK" | b"ZPOPMIN" | b"ZPOPMAX"
        | b"ZCOUNT" | b"ZLEXCOUNT" | b"ZREMRANGEBYSCORE" | b"ZREMRANGEBYLEX"
        | b"ZREMRANGEBYRANK" | b"ZRANGE" | b"ZREVRANGE" | b"ZRANGEBYSCORE"
        | b"ZREVRANGEBYSCORE" | b"ZRANGEBYLEX" | b"ZREVRANGEBYLEX" => resp::wrong_arity(out, name),
        _ => return Ok(false),
    }
    Ok(true)
}
fn rank_range(len: usize, first: i64, last: i64) -> std::ops::Range<usize> {
    let l = len as i128;
    let at = |n: i64| {
        if n < 0 {
            l + i128::from(n)
        } else {
            i128::from(n)
        }
    };
    let lo = at(first).clamp(0, l) as usize;
    let hi = (at(last) + 1).clamp(0, l) as usize;
    lo..hi.max(lo)
}

pub(super) struct RangeSelection<'a> {
    reverse: bool,
    bounds: RangeBounds<'a>,
    limit: Option<(i64, i64)>,
    withscores: bool,
}

enum RangeBounds<'a> {
    Rank(i64, i64),
    Values(Bound<'a>, Bound<'a>),
}

impl<'a> RangeSelection<'a> {
    pub(super) fn parse(name: &[u8], a: Args<'a>, first: usize, store: bool) -> io::Result<Self> {
        let mut reverse = name.starts_with(b"ZREV");
        let mut byscore = name.ends_with(b"BYSCORE");
        let mut bylex = name.ends_with(b"BYLEX");
        let mut withscores = false;
        let mut limit = None;
        let modern = name == b"ZRANGE" || store;
        let mut opts = a.tail(first + 2);
        while let Some(opt) = opts.next() {
            if opt.eq_ignore_ascii_case(b"REV") && modern {
                reverse = true;
            } else if opt.eq_ignore_ascii_case(b"BYSCORE") && modern && !bylex {
                byscore = true;
            } else if opt.eq_ignore_ascii_case(b"BYLEX") && modern && !byscore {
                bylex = true;
            } else if opt.eq_ignore_ascii_case(b"WITHSCORES") && !store && !bylex {
                withscores = true;
            } else if opt.eq_ignore_ascii_case(b"LIMIT") {
                limit = Some((
                    integer(opts.next().ok_or_else(|| invalid("ERR syntax error"))?)?,
                    integer(opts.next().ok_or_else(|| invalid("ERR syntax error"))?)?,
                ));
            } else {
                return Err(invalid("ERR syntax error"));
            }
        }
        if limit.is_some() && !byscore && !bylex {
            return Err(invalid(
                "ERR syntax error, LIMIT is only supported in combination with either BYSCORE or BYLEX",
            ));
        }
        let (lo, hi) = if reverse && (byscore || bylex) {
            (a.at(first + 1), a.at(first))
        } else {
            (a.at(first), a.at(first + 1))
        };
        let bounds = if bylex {
            RangeBounds::Values(Bound::lex(lo)?, Bound::lex(hi)?)
        } else if byscore {
            RangeBounds::Values(Bound::score(lo)?, Bound::score(hi)?)
        } else {
            RangeBounds::Rank(integer(lo)?, integer(hi)?)
        };
        Ok(Self {
            reverse,
            bounds,
            limit,
            withscores,
        })
    }

    pub(super) fn rows<'v>(&self, value: Option<&'v [u8]>) -> io::Result<Vec<(&'v [u8], f64)>> {
        let mut rows = nazo_state::native::sorted_set_rows(value)?;
        if self.reverse {
            rows.reverse();
        }
        match &self.bounds {
            RangeBounds::Rank(lo, hi) => {
                let range = rank_range(rows.len(), *lo, *hi);
                rows.truncate(range.end);
                rows.drain(..range.start);
            }
            RangeBounds::Values(lo, hi) => rows.retain(|(member, score)| {
                lo.accepts(member, *score, true) && hi.accepts(member, *score, false)
            }),
        }
        if let Some((offset, count)) = self.limit {
            if offset < 0 {
                rows.clear();
            } else {
                rows.drain(..(offset as usize).min(rows.len()));
                if count >= 0 {
                    rows.truncate(count as usize);
                }
            }
        }
        Ok(rows)
    }
}

pub(super) fn emit_borrowed(
    out: &mut Vec<u8>,
    rows: &[(&[u8], f64)],
    scores: bool,
    ver: RespVersion,
) {
    let nested = scores && ver == RespVersion::Resp3;
    count(
        out,
        b'*',
        rows.len() * if scores && !nested { 2 } else { 1 },
    );
    for (member, value) in rows {
        if nested {
            count(out, b'*', 2);
        }
        bulk(out, Some(member));
        if scores {
            float(out, *value, ver);
        }
    }
}
