use super::{
    Args, Native, NativeBackend, NativeExecution, RespVersion, bulk, count, float, int, integer,
    invalid, io, resp, score,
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

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let _budget = exec.budget;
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
                super::scalar_integer(&mut exec.sink, out, db.zadd_multiple(key, &entries)? as i64);
            } else {
                let (added, updated, value) = db.zadd_options(key, &entries, opt)?;
                if opt.increment {
                    if let Some(v) = value {
                        super::scalar_score(&mut exec.sink, out, v, ver)
                    } else {
                        super::scalar_item(&mut exec.sink, out, None, ver)
                    }
                } else {
                    super::scalar_integer(
                        &mut exec.sink,
                        out,
                        if changed { updated } else { added } as i64,
                    )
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
            super::scalar_score(&mut exec.sink, out, value.unwrap(), ver);
        }
        b"ZMSCORE" if n >= 3 => {
            // A single native read returns one consistent source snapshot without cloning members.
            if exec.budget.reply_limits().is_some_and(|limits| {
                n - 2 >= limits.nodes
                    || (n - 2).saturating_mul(48).saturating_add(8) > limits.frame_bytes
            }) {
                return Err(invalid("ERR command reply exceeds budget"));
            }
            db.with_sorted_set(key, |iter| {
                #[cfg(feature = "lua")]
                if let Some(emit) = exec.sink.as_deref_mut() {
                    let values = a
                        .tail(2)
                        .map(|target| iter.score(target))
                        .collect::<io::Result<smallvec::SmallVec<[Option<f64>; 8]>>>()?;
                    emit(out, crate::engine::ReadReply::Scores(&values));
                    return Ok::<_, io::Error>(());
                }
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
                    #[cfg(feature = "lua")]
                    if let Some(emit) = exec.sink.as_deref_mut() {
                        emit(
                            out,
                            if n == 4 {
                                crate::engine::ReadReply::RankScore(rank as i64, score)
                            } else {
                                crate::engine::ReadReply::Integer(rank as i64)
                            },
                        );
                        return Ok::<_, io::Error>(());
                    }
                    if n == 4 {
                        count(out, b'*', 2);
                    }
                    int(out, rank as i64);
                    if n == 4 {
                        float(out, score, ver);
                    }
                } else {
                    #[cfg(feature = "lua")]
                    if let Some(emit) = exec.sink.as_deref_mut() {
                        emit(out, crate::engine::ReadReply::Null);
                        return Ok::<_, io::Error>(());
                    }
                    out.extend_from_slice(if n == 4 && ver == RespVersion::Resp2 {
                        b"*-1\r\n"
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
                .map(integer::<usize>)
                .transpose()
                .map_err(|_| invalid("ERR value is out of range, must be positive"))?
                .unwrap_or(1);
            let flat = ver == RespVersion::Resp2 || n == 2;
            let max = _budget
                .reply_items()
                .map_or(usize::MAX, |items| items / if flat { 2 } else { 3 });
            db.zpop_projected(key, take, name == b"ZPOPMAX", max, |rows| {
                super::scored_selection(exec, out, None, rows, flat, ver)
            })?;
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
                db.zremove_where_bounded(
                    key,
                    _budget.collection_work().unwrap_or(usize::MAX),
                    |_, m, s, _| wanted(m, s),
                )?
            } else {
                if let Some(max_work) = _budget.collection_work() {
                    count_matching::<true>(db, key, wanted, max_work)?
                } else {
                    count_matching::<false>(db, key, wanted, 0)?
                }
            };
            super::scalar_integer(&mut exec.sink, out, count as i64);
        }
        b"ZREMRANGEBYRANK" if n == 4 => {
            let first = integer::<i64>(a.at(2))?;
            let last = integer::<i64>(a.at(3))?;
            super::scalar_integer(
                &mut exec.sink,
                out,
                db.zremove_where_bounded(
                    key,
                    _budget.collection_work().unwrap_or(usize::MAX),
                    |i, _, _, len| rank_range(len, first, last).contains(&i),
                )? as i64,
            );
        }
        b"ZRANGE" | b"ZREVRANGE" | b"ZRANGEBYSCORE" | b"ZREVRANGEBYSCORE" | b"ZRANGEBYLEX"
        | b"ZREVRANGEBYLEX"
            if n >= 4 =>
        {
            let selection = RangeSelection::parse(name, a, 2, false)?;
            db.with_sorted_set(key, |iter| {
                #[cfg(feature = "lua")]
                if exec.sink.is_some() || exec.budget.collection_work().is_some() {
                    let items_per_row = if selection.withscores {
                        if ver == RespVersion::Resp3 { 3 } else { 2 }
                    } else {
                        1
                    };
                    let max_rows = exec
                        .budget
                        .reply_items()
                        .map_or(usize::MAX, |items| items / items_per_row);
                    let max_work = exec.budget.collection_work().unwrap_or(usize::MAX);
                    let rows = selection.collect_rows::<true>(iter, max_rows, max_work)?;
                    return project_rows(exec, out, &rows, selection.withscores, ver);
                }
                // The wire rank path writes directly from the borrowed iterator.
                selection.emit(iter, out, ver)
            })?;
        }
        b"ZADD" | b"ZINCRBY" | b"ZMSCORE" | b"ZRANK" | b"ZREVRANK" | b"ZPOPMIN" | b"ZPOPMAX"
        | b"ZCOUNT" | b"ZLEXCOUNT" | b"ZREMRANGEBYSCORE" | b"ZREMRANGEBYLEX"
        | b"ZREMRANGEBYRANK" | b"ZRANGE" | b"ZREVRANGE" | b"ZRANGEBYSCORE"
        | b"ZREVRANGEBYSCORE" | b"ZRANGEBYLEX" | b"ZREVRANGEBYLEX" => resp::wrong_arity(out, name),
        _ => return Ok(false),
    }
    Ok(true)
}
// Choose the budget once, outside the scan. Ordinary ZCOUNT has no
// per-element budget bookkeeping.
fn count_matching<const BOUNDED: bool>(
    db: &Native<impl NativeBackend>,
    key: &[u8],
    wanted: impl Fn(&[u8], f64) -> bool,
    max_work: usize,
) -> io::Result<usize> {
    let mut count = 0;
    let mut work = 0;
    db.visit_zrange(key, 0, -1, |member, score| {
        if BOUNDED {
            work += 1;
            if work > max_work {
                return Err(invalid(LUA_RANGE_LIMIT));
            }
        }
        count += usize::from(wanted(member, score));
        Ok(())
    })?;
    Ok(count)
}

#[cfg(feature = "lua")]
pub(super) fn project_rows(
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
    out: &mut Vec<u8>,
    rows: &[(&[u8], f64)],
    scores: bool,
    version: RespVersion,
) -> io::Result<()> {
    if !scores {
        let values: smallvec::SmallVec<[Option<&[u8]>; 8]> =
            rows.iter().map(|(member, _)| Some(*member)).collect();
        return super::projected_array(exec, out, &values, version);
    }
    let page = crate::engine::BorrowedScores {
        rows,
        flat: version == RespVersion::Resp2,
    };
    if exec
        .budget
        .reply_limits()
        .is_some_and(|limits| page.wire_bound(version, limits).is_none())
    {
        return Err(invalid(LUA_RANGE_LIMIT));
    }
    if let Some(emit) = exec.sink.as_deref_mut() {
        emit(out, crate::engine::ReadReply::BorrowedScores(&page));
    } else {
        page.append(out, version);
    }
    Ok(())
}

const LUA_RANGE_LIMIT: &str = "ERR script sorted-set read exceeds budget";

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

    pub(super) fn emit(
        &self,
        mut iter: nazo_state::native::SortedSetIter<'_>,
        out: &mut Vec<u8>,
        ver: RespVersion,
    ) -> io::Result<()> {
        if let RangeBounds::Rank(lo, hi) = self.bounds {
            let total = iter.len();
            let range = rank_range(total, lo, hi);
            let nested = self.withscores && ver == RespVersion::Resp3;
            let len = range.len();
            if len == 0 {
                count(out, b'*', 0);
                return Ok(());
            }
            self.seek_rank(&mut iter, total, range)?;
            count(
                out,
                b'*',
                len * if self.withscores && !nested { 2 } else { 1 },
            );
            self.visit_rank(&mut iter, len, |(member, score)| {
                if nested {
                    count(out, b'*', 2);
                }
                bulk(out, Some(member));
                if self.withscores {
                    float(out, score, ver);
                }
                Ok(())
            })?;
            return Ok(());
        }
        let rows = self.collect_rows::<false>(iter, 0, 0)?;
        emit_borrowed(out, &rows, self.withscores, ver);
        Ok(())
    }

    pub(super) fn rows<'v>(
        &self,
        value: Option<&'v [u8]>,
        max_work: Option<usize>,
    ) -> io::Result<Vec<(&'v [u8], f64)>> {
        let iter = nazo_state::native::sorted_set_stream(value)?;
        match max_work {
            Some(max) => self.collect_rows::<true>(iter, max, max),
            None => self.collect_rows::<false>(iter, 0, 0),
        }
    }

    #[inline]
    fn visit_rank<'v>(
        &self,
        iter: &mut nazo_state::native::SortedSetIter<'v>,
        len: usize,
        mut visit: impl FnMut((&'v [u8], f64)) -> io::Result<()>,
    ) -> io::Result<()> {
        let corrupt = || io::Error::new(io::ErrorKind::InvalidData, "corrupt sorted set");
        if self.reverse {
            for _ in 0..len {
                visit(iter.prev_entry()?.ok_or_else(corrupt)?)?;
            }
        } else {
            for _ in 0..len {
                visit(iter.next_entry()?.ok_or_else(corrupt)?)?;
            }
        }
        Ok(())
    }

    #[inline]
    fn seek_rank(
        &self,
        iter: &mut nazo_state::native::SortedSetIter<'_>,
        total: usize,
        range: std::ops::Range<usize>,
    ) -> io::Result<()> {
        let far = total - range.end;
        match (self.reverse, range.start <= far) {
            (false, true) => iter.skip_n(range.start),
            (true, true) => iter.skip_back(range.start),
            (false, false) => {
                iter.skip_back(far)?;
                iter.narrow_tail(range.len())
            }
            (true, false) => {
                iter.skip_n(far)?;
                iter.narrow_head(range.len())
            }
        }
    }

    fn collect_rows<'v, const BOUNDED: bool>(
        &self,
        mut iter: nazo_state::native::SortedSetIter<'v>,
        max_rows: usize,
        max_work: usize,
    ) -> io::Result<Vec<(&'v [u8], f64)>> {
        if let RangeBounds::Rank(lo, hi) = self.bounds {
            let total = iter.len();
            let range = rank_range(total, lo, hi);
            let len = range.len();
            if len == 0 {
                return Ok(Vec::new());
            }
            if BOUNDED && (len > max_rows || range.start.min(total - range.end) + len > max_work) {
                return Err(invalid(LUA_RANGE_LIMIT));
            }
            let mut rows = Vec::with_capacity(len);
            self.seek_rank(&mut iter, total, range)?;
            self.visit_rank(&mut iter, len, |row| {
                rows.push(row);
                Ok(())
            })?;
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
        let mut skip = self.limit.map_or(0usize, |(o, _)| o as usize);
        let take = self.limit.and_then(|(_, c)| (c >= 0).then_some(c as usize));
        let mut rows = Vec::new();
        let mut work = 0;
        if !self.reverse {
            while let Some((member, score)) = iter.next_entry()? {
                if BOUNDED {
                    work += 1;
                    if work > max_work {
                        return Err(invalid(LUA_RANGE_LIMIT));
                    }
                }
                if !hi.accepts(member, score, false) {
                    if matches!(hi, Bound::Score(_, _)) {
                        break;
                    }
                    continue;
                }
                if !lo.accepts(member, score, true) {
                    continue;
                }
                if skip != 0 {
                    skip -= 1;
                    continue;
                }
                if BOUNDED && rows.len() == max_rows {
                    return Err(invalid(LUA_RANGE_LIMIT));
                }
                rows.push((member, score));
                if take.is_some_and(|limit| rows.len() >= limit) {
                    break;
                }
            }
            return Ok(rows);
        }
        while let Some((member, score)) = iter.prev_entry()? {
            if BOUNDED {
                work += 1;
                if work > max_work {
                    return Err(invalid(LUA_RANGE_LIMIT));
                }
            }
            if !lo.accepts(member, score, true) {
                if matches!(lo, Bound::Score(_, _)) {
                    break;
                }
                continue;
            }
            if !hi.accepts(member, score, false) {
                continue;
            }
            if skip != 0 {
                skip -= 1;
                continue;
            }
            if BOUNDED && rows.len() == max_rows {
                return Err(invalid(LUA_RANGE_LIMIT));
            }
            rows.push((member, score));
            if take.is_some_and(|limit| rows.len() >= limit) {
                break;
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
    if scores {
        crate::engine::selection::write_scores(
            out,
            None,
            rows.iter().copied(),
            ver == RespVersion::Resp2,
            ver,
        );
    } else {
        count(out, b'*', rows.len());
        for (member, _) in rows {
            bulk(out, Some(member));
        }
    }
}
