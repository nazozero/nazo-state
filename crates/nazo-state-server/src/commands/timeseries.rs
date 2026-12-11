//! Time-series argument and wire conventions differ from core numeric commands.
use super::module_number::number_text;
mod query;
mod read;
use super::{Adapter, Args, Native, NativeBackend, RespVersion, bulk, count, int, invalid, resp};
use crate::{
    engine::Engine, pipeline::Staged, timeseries_cluster::native::WireFormat,
    transaction::AtomicRows,
};
use nazo_state::native::timeseries::aggregate::{aggregate_samples, weighted_average};
use nazo_state::native::timeseries::{Duplicate, Sample, SeriesOptions, SeriesWrite, TimeSeries};
pub(crate) use read::Read;
use std::{
    io,
    time::{SystemTime, UNIX_EPOCH},
};

fn syntax() -> io::Error {
    invalid("ERR TSDB: wrong number of arguments")
}
fn eq(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
}
fn unsigned(a: &[u8]) -> io::Result<u64> {
    std::str::from_utf8(a)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(|| invalid("ERR TSDB: invalid timestamp, must be a nonnegative integer"))
}
fn timestamp(a: &[u8]) -> io::Result<u64> {
    if a == b"*" {
        Ok(SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis() as u64)
    } else {
        unsigned(a)
    }
}
fn bound(a: &[u8]) -> io::Result<u64> {
    match a {
        b"-" => Ok(0),
        b"+" => Ok(i64::MAX as u64),
        _ => unsigned(a),
    }
}
fn num(a: &[u8]) -> io::Result<f64> {
    std::str::from_utf8(a)
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| !v.is_infinite())
        .ok_or_else(|| invalid("ERR TSDB: invalid value"))
}
fn numeric(out: &mut Vec<u8>, value: f64, ver: RespVersion) {
    let value = number_text(value, ver);
    out.push(if ver == RespVersion::Resp3 {
        b','
    } else {
        b'+'
    });
    out.extend_from_slice(value.as_bytes());
    out.extend_from_slice(b"\r\n");
}
fn simple(out: &mut Vec<u8>, text: &str) {
    out.push(b'+');
    out.extend_from_slice(text.as_bytes());
    out.extend_from_slice(b"\r\n");
}
fn sample(out: &mut Vec<u8>, value: Option<Sample>, v: RespVersion) {
    if let Some((t, n)) = value {
        count(out, b'*', 2);
        int(out, t as i64);
        numeric(out, n, v);
    } else {
        count(out, b'*', 0);
    }
}
struct Options {
    series: SeriesOptions,
    policy: Option<Duplicate>,
    time: Option<u64>,
}
fn options(a: Args<'_>, mut at: usize, add: bool, inc: bool) -> io::Result<Options> {
    let mut series = SeriesOptions::default();
    let mut policy = None;
    let mut time = None;
    while at < a.len() {
        let token = a.at(at);
        at += 1;
        if eq(token, b"LABELS") {
            if !(a.len() - at).is_multiple_of(2) {
                return Err(invalid("ERR TSDB: invalid labels argument"));
            }
            let mut labels = Vec::new();
            while at < a.len() {
                labels.push((a.at(at).to_vec(), a.at(at + 1).to_vec()));
                at += 2;
            }
            series.labels = Some(labels);
            break;
        }
        let value = a.get(at).ok_or_else(syntax)?;
        at += 1;
        if eq(token, b"RETENTION") {
            series.retention = Some(unsigned(value)?);
        } else if eq(token, b"ENCODING") {
            series.compressed = Some(if eq(value, b"compressed") {
                true
            } else if eq(value, b"uncompressed") {
                false
            } else {
                return Err(invalid("ERR TSDB: unknown ENCODING parameter"));
            });
        } else if eq(token, b"CHUNK_SIZE") {
            series.chunk_size = Some(u32::try_from(unsigned(value)?).map_err(|_| syntax())?);
        } else if eq(token, b"DUPLICATE_POLICY") {
            series.duplicate = Some(Duplicate::parse(value)?);
        } else if add && eq(token, b"ON_DUPLICATE") {
            policy = Some(Duplicate::parse(value)?);
        } else if inc && eq(token, b"TIMESTAMP") {
            time = Some(timestamp(value)?);
        } else if eq(token, b"IGNORE") {
            let delay = unsigned(value)?;
            let delta = num(a.get(at).ok_or_else(syntax)?)?;
            at += 1;
            if !delta.is_finite() || delta < 0. {
                return Err(syntax());
            }
            series.ignore = Some((delay, delta));
        } else {
            return Err(syntax());
        }
    }
    Ok(Options {
        series,
        policy,
        time,
    })
}
fn labels(out: &mut Vec<u8>, labels: &[(&[u8], &[u8])], ver: RespVersion) {
    let map = ver == RespVersion::Resp3;
    count(out, if map { b'%' } else { b'*' }, labels.len());
    for &(k, v) in labels {
        if !map {
            count(out, b'*', 2);
        }
        bulk(out, Some(k));
        bulk(out, Some(v));
    }
}

fn info(
    out: &mut Vec<u8>,
    view: TimeSeries<'_>,
    key: &[u8],
    debug: bool,
    v: RespVersion,
) -> io::Result<()> {
    let resp3 = v == RespVersion::Resp3;
    count(
        out,
        if resp3 { b'%' } else { b'*' },
        (14 + usize::from(debug) * 2) * if resp3 { 1 } else { 2 },
    );
    let floor = view.cutoff();
    let mut visible = 0;
    let mut first = 0;
    for row in view.samples() {
        let (ts, _) = row?;
        if ts >= floor {
            if visible == 0 {
                first = ts;
            }
            visible += 1;
        }
    }
    let m = &view.meta;
    for (name, n) in [
        ("totalSamples", visible),
        ("memoryUsage", view.physical_bytes as u64),
        ("firstTimestamp", first),
        ("lastTimestamp", view.last.map_or(0, |s| s.0)),
        ("retentionTime", m.retention),
        ("chunkCount", view.chunks.len() as u64),
        ("chunkSize", u64::from(m.chunk_size)),
    ] {
        simple(out, name);
        int(out, n as i64);
    }
    simple(out, "chunkType");
    simple(
        out,
        if m.compressed {
            "compressed"
        } else {
            "uncompressed"
        },
    );
    simple(out, "duplicatePolicy");
    if m.duplicate_explicit {
        simple(out, m.duplicate.name());
    } else {
        out.extend_from_slice(resp::nil(v));
    }
    simple(out, "labels");
    labels(out, &m.labels, v);
    simple(out, "sourceKey");
    if let Some(source) = m.source {
        bulk(out, Some(source));
    } else {
        out.extend_from_slice(resp::nil(v));
    }
    simple(out, "rules");
    count(out, if resp3 { b'%' } else { b'*' }, m.rules.len());
    for rule in &m.rules {
        if !resp3 {
            count(out, b'*', 4);
        }
        bulk(out, Some(rule.dest));
        if resp3 {
            count(out, b'*', 3);
        }
        int(out, rule.width as i64);
        out.push(b'+');
        out.extend(rule.aggregation.iter().map(u8::to_ascii_uppercase));
        out.extend_from_slice(b"\r\n");
        int(out, rule.align as i64);
    }
    simple(out, "ignoreMaxTimeDiff");
    int(out, m.ignore.0 as i64);
    simple(out, "ignoreMaxValDiff");
    if resp3 {
        numeric(out, m.ignore.1, v);
    } else {
        bulk(out, Some(m.ignore.1.to_string().as_bytes()));
    }
    if debug {
        simple(out, "keySelfName");
        bulk(out, Some(key));
        simple(out, "Chunks");
        count(out, b'*', view.chunks.len());
        for chunk in &view.chunks {
            count(
                out,
                if resp3 { b'%' } else { b'*' },
                if resp3 { 5 } else { 10 },
            );
            for (field, value) in [
                (
                    "startTimestamp",
                    if chunk.count() == 0 {
                        -1
                    } else {
                        chunk.first() as i64
                    },
                ),
                ("endTimestamp", chunk.last().map_or(-1, |s| s.0 as i64)),
                ("samples", chunk.count() as i64),
                ("size", chunk.size() as i64),
            ] {
                simple(out, field);
                int(out, value);
            }
            simple(out, "bytesPerSample");
            let ratio = if chunk.count() == 0 {
                0.
            } else {
                f64::from(chunk.size() as f32 / chunk.count() as f32)
            };
            if resp3 {
                numeric(out, ratio, v);
            } else {
                bulk(out, Some(number_text(ratio, RespVersion::Resp3).as_bytes()));
            }
        }
    }
    Ok(())
}

#[derive(Clone, Default)]
struct Selection {
    latest: bool,
    count: Option<usize>,
    ts: Vec<u64>,
    range: Option<(f64, f64)>,
    agg: Option<(Vec<u8>, u64)>,
    align: i128,
    bucketstamp: u8,
    empty: bool,
}
impl Selection {
    fn parse_options(a: &[&[u8]], lo: u64, hi: u64) -> io::Result<Self> {
        let mut at = 0;
        let mut s = Self::default();
        while at < a.len() {
            let opt = a[at];
            at += 1;
            if eq(opt, b"LATEST") {
                s.latest = true;
                continue;
            }
            if eq(opt, b"EMPTY") {
                s.empty = true;
                continue;
            }
            let arg = *a.get(at).ok_or_else(syntax)?;
            at += 1;
            if eq(opt, b"COUNT") {
                s.count = Some(usize::try_from(unsigned(arg)?).map_err(|_| syntax())?);
            } else if eq(opt, b"FILTER_BY_VALUE") {
                let max = num(a.get(at).ok_or_else(syntax)?)?;
                at += 1;
                s.range = Some((num(arg)?, max));
            } else if eq(opt, b"FILTER_BY_TS") {
                s.ts.push(unsigned(arg)?);
                while let Some(t) = a.get(at).and_then(|f| unsigned(f).ok()) {
                    s.ts.push(t);
                    at += 1;
                }
                s.ts.sort_unstable();
                s.ts.dedup();
            } else if eq(opt, b"ALIGN") {
                s.align = i128::from(match arg {
                    b"-" => lo,
                    b"+" => hi,
                    _ => unsigned(arg)?,
                });
            } else if eq(opt, b"BUCKETTIMESTAMP") {
                s.bucketstamp = match arg {
                    b"-" | b"low" => 0,
                    b"+" | b"high" => 1,
                    b"~" | b"mid" => 2,
                    _ => return Err(syntax()),
                };
            } else if eq(opt, b"AGGREGATION") {
                let duration = unsigned(a.get(at).ok_or_else(syntax)?)?;
                at += 1;
                if duration == 0 {
                    return Err(syntax());
                }
                let kind = arg.to_ascii_lowercase();
                if !kind.split(|b| *b == b',').all(|kind| {
                    matches!(
                        kind,
                        b"avg"
                            | b"sum"
                            | b"countnan"
                            | b"countall"
                            | b"twa"
                            | b"min"
                            | b"max"
                            | b"range"
                            | b"count"
                            | b"first"
                            | b"last"
                            | b"std.p"
                            | b"std.s"
                            | b"var.p"
                            | b"var.s"
                    )
                }) {
                    return Err(invalid("ERR TSDB: Unknown aggregation type"));
                }
                s.agg = Some((kind, duration));
            } else {
                return Err(syntax());
            }
        }
        Ok(s)
    }
    fn columns(&self, view: &TimeSeries<'_>, lo: u64, hi: u64) -> io::Result<Vec<Vec<Sample>>> {
        let Some((names, width)) = &self.agg else {
            return Ok(vec![self.rows(view, lo, hi, false)?]);
        };
        let mut columns = Vec::new();
        let mut budget = crate::timeseries_cluster::QueryBudget::default();
        for name in names.split(|b| *b == b',') {
            let mut one = self.clone();
            one.agg = Some((name.to_vec(), *width));
            one.count = None;
            let rows = one.rows(view, lo, hi, false)?;
            budget.charge(
                rows.capacity()
                    .saturating_mul(std::mem::size_of::<Sample>())
                    .saturating_add(2 * std::mem::size_of::<Vec<Sample>>()),
            )?;
            columns.push(rows);
        }
        Ok(columns)
    }
    fn rows(&self, view: &TimeSeries<'_>, lo: u64, hi: u64, rev: bool) -> io::Result<Vec<Sample>> {
        let floor = lo.max(view.cutoff());
        let mut rows = Vec::new();
        let latest = self.latest.then_some(view.meta.latest).flatten();
        for (i, row) in view.samples().chain(latest.map(Ok)).enumerate() {
            if i.is_multiple_of(1024) {
                crate::timeseries_cluster::check_deadline()?;
            }
            let (ts, val) = row?;
            if ts < view.cutoff()
                || self.range.is_some_and(|(lo, hi)| !(lo <= val && val <= hi))
                || !self.ts.is_empty() && self.ts.binary_search(&ts).is_err()
            {
                continue;
            }
            if self.agg.is_some() || (floor..=hi).contains(&ts) {
                if rows.len() >= resp::MAX_FRAME / std::mem::size_of::<Sample>() {
                    return Err(invalid("ERR reply exceeds service limit"));
                }
                rows.push((ts, val));
            }
        }
        if let Some((name, width)) = &self.agg {
            if latest.is_some() {
                rows.sort_by_key(|s| s.0);
            }
            rows = self.aggregate(&rows, floor, hi, name, *width)?;
        }
        if rev {
            rows.reverse();
        }
        if let Some(count) = self.count {
            rows.truncate(count);
        }
        Ok(rows)
    }
    fn aggregate(
        &self,
        rows: &[Sample],
        lo: u64,
        hi: u64,
        name: &[u8],
        width: u64,
    ) -> io::Result<Vec<Sample>> {
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return Ok(Vec::new());
        };
        let (lo, hi) = (lo.max(first.0), hi.min(last.0));
        if lo > hi {
            return Ok(Vec::new());
        }
        let w = i128::from(width);
        let bucket = |ts: u64| self.align + (i128::from(ts) - self.align).div_euclid(w) * w;
        let timestamp = |slot: i128| {
            u64::try_from(
                (slot
                    + match self.bucketstamp {
                        1 => w,
                        2 => w / 2,
                        _ => 0,
                    })
                .max(0),
            )
            .unwrap_or(u64::MAX)
        };
        let mut slot = bucket(lo);
        let end = bucket(hi);
        let mut out = Vec::new();
        let mut i = rows.partition_point(|s| s.0 < lo);
        let limit = rows.partition_point(|s| s.0 <= hi);
        let before_bucket = rows.partition_point(|s| i128::from(s.0) < slot);
        let mut previous = rows[..before_bucket]
            .iter()
            .rev()
            .find(|s| !s.1.is_nan())
            .map_or(f64::NAN, |s| s.1);
        let mut visited = 0usize;
        while slot <= end {
            if visited.is_multiple_of(1024) {
                crate::timeseries_cluster::check_deadline()?;
            }
            visited += 1;
            if !self.empty {
                if i == limit {
                    break;
                }
                slot = bucket(rows[i].0);
            }
            let begin = i;
            while i < limit && bucket(rows[i].0) == slot {
                i += 1;
            }
            let group = &rows[begin..i];
            let nans = group.iter().filter(|s| s.1.is_nan()).count();
            let n = group.len() - nans;
            let present = match name {
                b"countnan" => nans > 0,
                b"countall" => !group.is_empty(),
                _ => n > 0,
            };
            if self.empty || present {
                let value = match name {
                    b"countnan" => nans as f64,
                    b"countall" => group.len() as f64,
                    b"count" => n as f64,
                    b"twa" => weighted_average(
                        rows,
                        begin,
                        i,
                        lo.max(slot.max(0) as u64),
                        hi.min(u64::try_from(slot + w).unwrap_or(u64::MAX)),
                    ),
                    b"last" => group
                        .iter()
                        .rev()
                        .find(|s| !s.1.is_nan())
                        .map_or(previous, |s| s.1),
                    b"sum" if n == 0 => 0.,
                    _ if n == 0 => f64::NAN,
                    _ => aggregate_samples(name, group),
                };
                if out.len() >= resp::MAX_FRAME / 8 {
                    return Err(invalid("ERR reply exceeds service limit"));
                }
                out.push((timestamp(slot), value));
            }
            if let Some(row) = group.iter().rev().find(|s| !s.1.is_nan()) {
                previous = row.1;
            }
            slot += w;
        }
        Ok(out)
    }
}

fn emit_rows(out: &mut Vec<u8>, rows: &[Sample], v: RespVersion) -> io::Result<()> {
    count(out, b'*', rows.len());
    for &row in rows {
        sample(out, Some(row), v);
        if out.len() > resp::MAX_FRAME {
            return Err(invalid("ERR reply exceeds service limit"));
        }
    }
    Ok(())
}
fn madd<B: NativeBackend>(db: &Native<B>, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    count(out, b'*', (a.len() - 1) / 3);
    for i in (1..a.len()).step_by(3) {
        let result = (|| {
            db.ts_add(
                a.at(i),
                (timestamp(a.at(i + 1))?, num(a.at(i + 2))?),
                &SeriesOptions::default(),
                None,
                SeriesWrite::Existing,
            )
        })();
        match result {
            Ok(t) => int(out, t as i64),
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => super::native_error(out, &e),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
/// The synchronous and background paths share the same query parser, wire
/// formatting and reply limit without instantiating unrelated command engines.
pub(crate) fn multi_query<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<()> {
    query_command(engine, a, out, v, None)
}

pub(crate) fn local_query<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    format: WireFormat,
) -> io::Result<()> {
    query_command(engine, a, out, RespVersion::Resp2, Some(format))
}

fn query_command<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    local: Option<WireFormat>,
) -> io::Result<()> {
    let mut name = [0; 16];
    let Some(verb) = name.get_mut(..a.at(0).len()) else {
        return Err(syntax());
    };
    verb.copy_from_slice(a.at(0));
    verb.make_ascii_uppercase();
    let verb: &[u8] = verb;
    let minimum = match verb {
        b"TS.QUERYINDEX" | b"TS.QUERYLABELS" => 2,
        b"TS.MGET" => 3,
        b"TS.MRANGE" | b"TS.MREVRANGE" => 4,
        _ => return Err(syntax()),
    };
    if a.len() < minimum {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    }
    // An asynchronous query may have waited while its caller's command grant
    // changed. Recheck the original operation as well as the per-key grants;
    // the native envelope and ordered EXEC children use this same entry.
    if !crate::acl::current_multi(a, out) {
        return Ok(());
    }
    let start = out.len();
    let result = if verb == b"TS.QUERYLABELS" {
        query::label_values(engine, a, out, v, local)
    } else {
        query::execute(engine, verb, a, out, v, local)
    };
    if out.len() - start > resp::MAX_FRAME {
        out.truncate(start);
        resp::error(out, "-ERR reply exceeds service limit");
    }
    match result {
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
            out.truncate(start);
            super::native_error(out, &error);
            Ok(())
        }
        result => result,
    }
}

pub(super) fn execute<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<bool> {
    if verb == crate::timeseries_cluster::native::LOCAL {
        crate::timeseries_cluster::native::execute(engine, a, out)?;
        return Ok(true);
    }
    if crate::timeseries_cluster::query(verb) {
        multi_query(engine, a, out, v)?;
        return Ok(true);
    }
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let minimum = match verb {
        b"TS.CREATE" | b"TS.ALTER" | b"TS.GET" | b"TS.INFO" => 2,
        b"TS.INCRBY" | b"TS.DECRBY" | b"TS.DELETERULE" | b"TS.READ" => 3,
        b"TS.CREATERULE" => 6,
        b"TS.NRANGE" | b"TS.NREVRANGE" => 5,
        _ => 4,
    };
    if n < minimum {
        resp::wrong_arity(out, a.at(0));
        return Ok(true);
    }
    let key = || a.at(1);
    match verb {
        b"TS.READ" => {
            let request = Read::parse(engine, a)?;
            if request.block.is_some() {
                return Err(invalid(
                    "TSDB: blocking TS.READ (with BLOCK) is not allowed inside MULTI, EVAL, or a deny-blocking context",
                ));
            }
            request.render(engine, key(), true, out, v)?;
        }
        b"TS.NRANGE" | b"TS.NREVRANGE" => read::nrange(engine, a, out, v, verb == b"TS.NREVRANGE")?,
        b"TS.CREATERULE" if n == 6 || n == 7 => {
            if !eq(a.at(3), b"AGGREGATION") {
                return Err(syntax());
            }
            db.ts_rule(
                key(),
                a.at(2),
                Some((
                    &a.at(4).to_ascii_lowercase(),
                    unsigned(a.at(5))?,
                    a.get(6).map(unsigned).transpose()?.unwrap_or(0),
                )),
            )?;
            out.extend_from_slice(resp::OK);
        }
        b"TS.DELETERULE" if n == 3 => {
            db.ts_rule(key(), a.at(2), None)?;
            out.extend_from_slice(resp::OK);
        }
        b"TS.CREATE" | b"TS.ALTER" if n >= 2 => {
            let o = options(a, 2, false, false)?;
            db.ts_configure(key(), &o.series, verb == b"TS.CREATE")?;
            out.extend_from_slice(resp::OK);
        }
        b"TS.ADD" if n >= 4 => {
            let o = options(a, 4, true, false)?;
            int(
                out,
                db.ts_add(
                    key(),
                    (timestamp(a.at(2))?, num(a.at(3))?),
                    &o.series,
                    o.policy,
                    SeriesWrite::Add,
                )? as i64,
            );
        }
        b"TS.INCRBY" | b"TS.DECRBY" if n >= 3 => {
            let o = options(a, 3, false, true)?;
            let val = num(a.at(2))?;
            let ts = match o.time {
                Some(t) => t,
                None => timestamp(b"*")?,
            };
            int(
                out,
                db.ts_add(
                    key(),
                    (ts, if verb == b"TS.DECRBY" { -val } else { val }),
                    &o.series,
                    None,
                    SeriesWrite::Increment,
                )? as i64,
            );
        }
        b"TS.MADD" if n >= 4 && (n - 1).is_multiple_of(3) => {
            if E::ATOMIC_COMMANDS && !E::STAGED {
                let mut dependencies = Vec::<Vec<u8>>::new();
                loop {
                    let mut keys: Vec<_> = a
                        .tail(1)
                        .step_by(3)
                        .chain(dependencies.iter().map(Vec::as_slice))
                        .collect();
                    keys.sort_unstable();
                    keys.dedup();
                    let missing = engine.commit_commands(&keys, |entries| {
                        let mut extra = Vec::new();
                        for row in entries.iter().flatten() {
                            for dest in TimeSeries::destinations(row.value)? {
                                if keys.binary_search(&dest).is_err() {
                                    extra.push(dest.to_vec());
                                }
                            }
                        }
                        if !extra.is_empty() {
                            return Ok((
                                (0..keys.len())
                                    .map(|_| nazo_state::Change::Keep.into())
                                    .collect(),
                                extra,
                            ));
                        }
                        let mut rows = AtomicRows::new(entries, engine.command_time());
                        madd(
                            &Native::new(Adapter(&Staged::new(&keys, &mut rows))),
                            a,
                            out,
                        )?;
                        Ok((rows.changes, extra))
                    })?;
                    if missing.is_empty() {
                        break;
                    }
                    dependencies.extend(missing);
                }
            } else {
                madd(&db, a, out)?;
            }
        }
        b"TS.GET" if n == 2 || n == 3 && eq(a.at(2), b"LATEST") => {
            if n == 2 {
                db.ts_read_samples(key(), |s| {
                    sample(out, s.last, v);
                    Ok(())
                })?;
            } else {
                db.ts_read(key(), |s| {
                    sample(out, s.meta.latest.or(s.last), v);
                    Ok(())
                })?;
            }
        }
        b"TS.INFO" if n >= 2 => db.ts_read(key(), |s| {
            info(out, s, key(), a.tail(2).any(|t| eq(t, b"DEBUG")), v)
        })?,
        b"TS.DEL" if n == 4 => int(
            out,
            db.ts_del(key(), bound(a.at(2))?, bound(a.at(3))?)? as i64,
        ),
        b"TS.RANGE" | b"TS.REVRANGE" if n >= 4 => {
            let lo = bound(a.at(2))?;
            let hi = bound(a.at(3))?;
            let s = Selection::parse_options(&a.tail(4).collect::<Vec<_>>(), lo, hi)?;
            let render = |view: TimeSeries<'_>| {
                if s.agg.as_ref().is_some_and(|(name, _)| name.contains(&b',')) {
                    let columns = s.columns(&view, lo, hi)?;
                    read::emit_aligned(
                        out,
                        &read::aligned(&columns),
                        verb == b"TS.REVRANGE",
                        s.count,
                        false,
                        v,
                    )
                } else {
                    emit_rows(out, &s.rows(&view, lo, hi, verb == b"TS.REVRANGE")?, v)
                }
            };
            if s.latest {
                db.ts_read(key(), render)?;
            } else {
                db.ts_read_samples(key(), render)?;
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}
