use super::{
    Adapter, Args, Engine, Native, RespVersion, bulk, count, float, int, integer, invalid, io,
    resp, score,
};
use nazo_state::native::ZAddOptions;

#[derive(Clone)]
pub(super) enum Bound<'a> {
    Score(f64, bool),
    Lex(&'a [u8], bool),
    Infinity(bool),
}
impl<'a> Bound<'a> {
    pub(super) fn score(raw: &[u8]) -> io::Result<Self> {
        let (value, exclusive) = score_bound(raw)?;
        Ok(Self::Score(value, exclusive))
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

pub(super) fn score_bound(raw: &[u8]) -> io::Result<(f64, bool)> {
    let (value, exclusive) = raw.strip_prefix(b"(").map_or((raw, false), |v| (v, true));
    Ok((
        score(value).map_err(|_| invalid("ERR min or max is not a float"))?,
        exclusive,
    ))
}

pub(super) fn emit_rows(
    out: &mut Vec<u8>,
    rows: &[(impl AsRef<[u8]>, f64)],
    scores: bool,
    ver: RespVersion,
) {
    super::emit_members(
        out,
        rows.iter().map(|(member, value)| (member.as_ref(), *value)),
        scores,
        ver,
        |out, score| float(out, score, ver),
    );
}

pub(super) fn add_options(name: &[u8], a: Args<'_>) -> io::Result<(usize, ZAddOptions, bool)> {
    let mut opt = ZAddOptions::default();
    let mut changed = false;
    let mut i = 2;
    while let Some(word) = a.get(i) {
        if word.eq_ignore_ascii_case(b"NX") {
            opt.nx = true
        } else if word.eq_ignore_ascii_case(b"XX") {
            opt.xx = true
        } else if word.eq_ignore_ascii_case(b"CH") {
            changed = true
        } else if name == b"ZADD" && word.eq_ignore_ascii_case(b"GT") {
            opt.gt = true
        } else if name == b"ZADD" && word.eq_ignore_ascii_case(b"LT") {
            opt.lt = true
        } else if name == b"ZADD" && word.eq_ignore_ascii_case(b"INCR") {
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
    Ok((i, opt, changed))
}

pub(super) fn run(
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.get(1).unwrap_or(b"");
    match name {
        b"ZADD" if n >= 4 => {
            let (i, opt, changed) = add_options(name, a)?;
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
            engine.list_pushed(key);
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
            engine.list_pushed(key);
        }
        b"ZMSCORE" if n >= 3 => {
            // A single native read returns one consistent source snapshot without cloning members.
            db.with_sorted_set(key, |iter| {
                count(out, b'*', n - 2);
                for target in a.tail(2) {
                    let slot = iter.score(target)?;
                    if let Some(v) = slot {
                        float(out, v, ver);
                    } else {
                        out.extend_from_slice(resp::nil(ver));
                    }
                }
                Ok::<_, io::Error>(())
            })?;
        }
        b"ZRANK" | b"ZREVRANK"
            if n == 3 || n == 4 && a.at(3).eq_ignore_ascii_case(b"WITHSCORE") =>
        {
            let target = a.at(2);
            let rev = name == b"ZREVRANK";
            db.with_sorted_set(key, |iter| {
                let total = iter.len();
                if let Some((idx, score)) = iter.rank(target)? {
                    let rank = if rev { total - 1 - idx } else { idx };
                    if n == 4 {
                        count(out, b'*', 2);
                    }
                    int(out, rank as i64);
                    if n == 4 {
                        float(out, score, ver);
                    }
                } else {
                    out.extend_from_slice(if n == 4 {
                        resp::nil_array(ver)
                    } else {
                        resp::nil(ver)
                    });
                }
                Ok::<_, io::Error>(())
            })?;
        }
        b"ZPOPMIN" | b"ZPOPMAX" if n == 2 || n == 3 => {
            let take = a
                .get(2)
                .map(super::parse_limit)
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
            int(out, db.zremrange_by_rank(key, first, last)? as i64);
        }
        b"ZRANGE" | b"ZREVRANGE" | b"ZRANGEBYSCORE" | b"ZREVRANGEBYSCORE" | b"ZRANGEBYLEX"
        | b"ZREVRANGEBYLEX"
            if n >= 4 =>
        {
            let selection = RangeSelection::parse(name, a, 2, false)?;
            db.with_sorted_set(key, |iter| selection.emit(iter, out, ver))?;
        }
        _ => resp::wrong_arity(out, name),
    }
    Ok(true)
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

    pub(super) fn emit(
        &self,
        iter: nazo_state::native::SortedSetIter<'_>,
        out: &mut Vec<u8>,
        ver: RespVersion,
    ) -> io::Result<()> {
        if let RangeBounds::Rank(lo, hi) = self.bounds {
            let rows = iter.rank_window(lo, hi, self.reverse)?;
            let nested = self.withscores && ver == RespVersion::Resp3;
            count(
                out,
                b'*',
                rows.len() * if self.withscores && !nested { 2 } else { 1 },
            );
            for row in rows {
                let (member, score) = row?;
                if nested {
                    count(out, b'*', 2);
                }
                bulk(out, Some(member));
                if self.withscores {
                    float(out, score, ver);
                }
            }
            return Ok(());
        }
        let rows = self.collect_rows(iter)?;
        emit_rows(out, &rows, self.withscores, ver);
        Ok(())
    }

    pub(super) fn rows<'v>(&self, value: Option<&'v [u8]>) -> io::Result<Vec<(&'v [u8], f64)>> {
        self.collect_rows(nazo_state::native::sorted_set_stream(value)?)
    }
    fn collect_rows<'v>(
        &self,
        mut iter: nazo_state::native::SortedSetIter<'v>,
    ) -> io::Result<Vec<(&'v [u8], f64)>> {
        if let RangeBounds::Rank(lo, hi) = self.bounds {
            let window = iter.rank_window(lo, hi, self.reverse)?;
            let mut rows = Vec::with_capacity(window.len());
            for row in window {
                rows.push(row?);
            }
            return Ok(rows);
        }
        let RangeBounds::Values(lo, hi) = &self.bounds else {
            unreachable!()
        };

        if let Some((offset, count)) = self.limit
            && (offset < 0 || count == 0)
        {
            return Ok(Vec::new());
        }
        let mut skip = self.limit.map_or(0usize, |(o, _)| super::count_limit(o));
        let take = self.limit.and_then(|(_, c)| usize::try_from(c).ok());
        let mut rows = Vec::new();
        let (end, start) = if self.reverse { (lo, hi) } else { (hi, lo) };
        let mut next = || {
            if self.reverse {
                iter.prev_entry()
            } else {
                iter.next_entry()
            }
        };
        while let Some((member, score)) = next()? {
            if !end.accepts(member, score, self.reverse) {
                if matches!(end, Bound::Score(_, _)) {
                    break;
                }
                continue;
            }
            if !start.accepts(member, score, !self.reverse) {
                continue;
            }
            if skip != 0 {
                skip -= 1;
                continue;
            }
            rows.push((member, score));
            if take.is_some_and(|limit| rows.len() >= limit) {
                break;
            }
        }
        Ok(rows)
    }
}
