//! Time-series argument and wire conventions differ from core numeric commands.
use super::module_number::number_text;
mod query;
pub(crate) use query::{Matcher, shard_local};
mod read;
use super::{Adapter, Args, Native, NativeBackend, RespVersion, bulk, count, int, invalid, resp};
use crate::{engine::Engine, pipeline::Staged, transaction::AtomicRows};
use nazo_state::native::timeseries::aggregate::{aggregate_samples, weighted_points};
use nazo_state::native::timeseries::context::Context;
use nazo_state::native::timeseries::{Duplicate, Sample, SeriesOptions, SeriesWrite, TimeSeries};
pub(crate) use read::Read;
use std::io;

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
fn timestamp(a: &[u8], clock: &impl NativeBackend) -> io::Result<u64> {
    if a == b"*" {
        Ok(clock.native_time_millis())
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
pub(crate) fn num(a: &[u8]) -> io::Result<f64> {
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
use crate::resp::simple;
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
enum OptionMode {
    Configure,
    Add,
    Increment,
}

fn options(a: Args<'_>, mode: OptionMode, clock: &impl NativeBackend) -> io::Result<Options> {
    let mut at = match mode {
        OptionMode::Configure => 2,
        OptionMode::Add => 4,
        OptionMode::Increment => 3,
    };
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
        } else if matches!(mode, OptionMode::Add) && eq(token, b"ON_DUPLICATE") {
            policy = Some(Duplicate::parse(value)?);
        } else if matches!(mode, OptionMode::Increment) && eq(token, b"TIMESTAMP") {
            time = Some(timestamp(value, clock)?);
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
    resp::map_header(out, 14 + usize::from(debug) * 2, v);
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
            resp::map_header(out, 5, v);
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

#[derive(Default)]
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
    fn aggregation_names(raw: &[u8]) -> io::Result<Vec<u8>> {
        let names = raw.to_ascii_lowercase();
        if !names
            .split(|b| *b == b',')
            .all(|name| Context::new(name).is_ok())
        {
            return Err(invalid("ERR TSDB: Unknown aggregation type"));
        }
        Ok(names)
    }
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
                s.count = Some(usize::try_from(unsigned(arg)?).unwrap_or(usize::MAX));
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
                s.agg = Some((Self::aggregation_names(arg)?, duration));
            } else {
                return Err(syntax());
            }
        }
        Ok(s)
    }
    fn columns(
        &self,
        view: &TimeSeries<'_>,
        lo: u64,
        hi: u64,
        names: Option<&[u8]>,
        rev: bool,
    ) -> io::Result<Vec<Vec<Sample>>> {
        // All columns use the same filtered samples. COUNT applies after alignment.
        let input = self.filtered(view, lo, hi, usize::MAX, false)?;
        let Some((default_names, width)) = &self.agg else {
            return Ok(vec![input]);
        };
        let mut columns = Vec::new();
        let mut budget = crate::timeseries_cluster::QueryBudget::default();
        for name in names.unwrap_or(default_names).split(|b| *b == b',') {
            let rows = self.aggregate(&input, lo.max(view.cutoff()), hi, name, *width, rev)?;
            budget.charge(
                rows.capacity()
                    .saturating_mul(std::mem::size_of::<Sample>())
                    .saturating_add(2 * std::mem::size_of::<Vec<Sample>>()),
            )?;
            columns.push(rows);
        }
        Ok(columns)
    }
    fn filtered(
        &self,
        view: &TimeSeries<'_>,
        lo: u64,
        hi: u64,
        limit: usize,
        reverse: bool,
    ) -> io::Result<Vec<Sample>> {
        let cutoff = view.cutoff();
        let lo = lo.max(cutoff);
        let mut oldest = 0;
        // LAST can need a predecessor strictly before the first bucket.
        // TWA needs the closest valid sample on either side of the range.
        let bucket = self.agg.as_ref().map(|(_, width)| {
            let width = i128::from(*width);
            self.align + (i128::from(lo) - self.align).div_euclid(width) * width
        });
        let mut neighbors = [None::<Sample>; 3];
        let mut rows = Vec::new();
        let latest = if self.latest { view.meta.latest } else { None };
        for row in view.samples().chain(latest.map(Ok)) {
            // Continue validating the encoded tail even after a forward page fills.
            let (ts, val) = row?;
            if limit == 0
                || (!reverse && rows.len() == limit)
                || ts < cutoff
                || self.range.is_some_and(|(lo, hi)| !(lo <= val && val <= hi))
                || !self.ts.is_empty() && self.ts.binary_search(&ts).is_err()
            {
                continue;
            }
            if !(lo..=hi).contains(&ts) {
                if let Some(bucket) = bucket {
                    let index = if ts > hi {
                        2
                    } else {
                        usize::from(i128::from(ts) >= bucket)
                    };
                    let neighbor = &mut neighbors[index];
                    // All-NaN edges still determine the span of EMPTY buckets.
                    if neighbor.is_none_or(|(at, old)| {
                        if old.is_nan() != val.is_nan() {
                            old.is_nan()
                        } else if index == 2 {
                            ts < at
                        } else {
                            ts >= at
                        }
                    }) {
                        *neighbor = Some((ts, val));
                    }
                }
                continue;
            }
            if rows.len() == limit {
                rows[oldest] = (ts, val);
                oldest = (oldest + 1) % limit;
            } else {
                if rows.len() >= resp::MAX_FRAME / std::mem::size_of::<Sample>() {
                    return Err(invalid("ERR reply exceeds service limit"));
                }
                rows.push((ts, val));
            }
        }
        rows.rotate_left(oldest);
        if self.agg.is_some() {
            rows.extend(neighbors.into_iter().flatten());
            if !rows.is_sorted_by_key(|s| s.0) {
                rows.sort_by_key(|s| s.0);
            }
        }
        Ok(rows)
    }
    fn rows(&self, view: &TimeSeries<'_>, lo: u64, hi: u64, rev: bool) -> io::Result<Vec<Sample>> {
        let limit = if self.agg.is_none() {
            self.count.unwrap_or(usize::MAX)
        } else {
            usize::MAX
        };
        let mut rows = self.filtered(view, lo, hi, limit, rev)?;
        if let Some((name, width)) = &self.agg {
            rows = self.aggregate(&rows, lo.max(view.cutoff()), hi, name, *width, rev)?;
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
        rev: bool,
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
        let first_slot = bucket(lo);
        let mut slot = first_slot;
        let mut end = bucket(hi);
        const MAX_ROWS: usize = resp::MAX_FRAME / 8;
        if self.empty {
            // Exactly one result per bucket. Clip the requested page before
            // enforcing the output budget, including reverse and aligned reads.
            let count = ((end - slot) / w + 1).min(self.count.unwrap_or(usize::MAX) as i128);
            if count == 0 {
                return Ok(Vec::new());
            }
            if count > MAX_ROWS as i128 {
                return Err(invalid("ERR reply exceeds service limit"));
            }
            let span = (count - 1) * w;
            if rev {
                slot = end - span;
            } else {
                end = slot + span;
            }
        }
        let mut out = Vec::new();
        let first = rows.partition_point(|s| s.0 < lo);
        let mut i = if slot == first_slot {
            first
        } else {
            rows.partition_point(|s| i128::from(s.0) < slot)
        };
        let limit = rows.partition_point(|s| s.0 <= hi);
        let before_bucket = rows.partition_point(|s| i128::from(s.0) < first_slot);
        // LAST carries values from earlier selected buckets, excluding
        // samples inside the first bucket but before the query's lower bound.
        let mut previous = rows[..before_bucket]
            .iter()
            .chain(&rows[first..i])
            .rev()
            .find(|s| !s.1.is_nan())
            .map_or(f64::NAN, |s| s.1);
        let mut left = if name == b"twa" {
            rows[..i].iter().rev().find(|s| !s.1.is_nan()).copied()
        } else {
            None
        };
        let mut right = i;
        while slot <= end {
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
            let value = if matches!(name, b"count" | b"countall" | b"countnan") {
                let count = aggregate_samples(name, group);
                (self.empty || count != 0.).then_some(count)
            } else {
                let last = group.iter().rev().find(|s| !s.1.is_nan());
                if let Some(row) = last {
                    previous = row.1;
                }
                (self.empty || last.is_some()).then(|| match name {
                    b"twa" => {
                        right = right.max(i);
                        while right < rows.len() && rows[right].1.is_nan() {
                            right += 1;
                        }
                        let points = left
                            .into_iter()
                            .chain(group.iter().filter(|s| !s.1.is_nan()).copied())
                            .chain(rows.get(right).copied());
                        left = last.copied().or(left);
                        weighted_points(
                            points,
                            lo.max(slot.max(0) as u64),
                            hi.min(u64::try_from(slot + w).unwrap_or(u64::MAX)),
                        )
                    }
                    b"last" => previous,
                    b"sum" if last.is_none() => 0.,
                    _ if last.is_none() => f64::NAN,
                    _ => aggregate_samples(name, group),
                })
            };
            if let Some(value) = value {
                if out.len() >= MAX_ROWS {
                    return Err(invalid("ERR reply exceeds service limit"));
                }
                out.push((timestamp(slot), value));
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
    let mut now = None;
    for i in (1..a.len()).step_by(3) {
        let result = (|| {
            db.ts_add(
                a.at(i),
                (
                    match a.at(i + 1) {
                        b"*" => *now.get_or_insert_with(|| db.backend().native_time_millis()),
                        value => unsigned(value)?,
                    },
                    num(a.at(i + 2))?,
                ),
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
    let mut name = [0; 32];
    let verb = crate::engine::command_word(a.at(0), &mut name).ok_or_else(syntax)?;
    let Some((_, row)) = super::metadata::named(verb) else {
        return Err(syntax());
    };
    if !row.accepts_arity(a.len()) {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    }
    let start = out.len();
    let result = if verb == b"TS.QUERYLABELS" {
        query::label_values(engine, a, out, v)
    } else {
        query::execute(engine, verb, a, out, v)
    };
    match result {
        Err(error) if crate::timeseries_cluster::is_reply(&error) => {
            out.truncate(start);
            resp::error(out, &format!("-{error}"));
            Ok(())
        }
        result => super::finish_reply(out, start, result, ()),
    }
}

pub(super) fn execute<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<bool> {
    if crate::timeseries_cluster::query(verb) {
        multi_query(engine, a, out, v)?;
        return Ok(true);
    }
    let db = Native::new(Adapter(engine));
    let n = a.len();
    // Unknown TS verbs historically report arity before dispatch on short requests.
    if !super::metadata::named(verb).map_or(n >= 4, |(_, row)| row.accepts_execution_arity(n)) {
        resp::wrong_arity(out, a.at(0));
        return Ok(true);
    }
    let key = || a.at(1);
    match verb {
        b"TS.READ" => {
            let mut request = Read::parse(a)?;
            if request.block.is_some() {
                return Err(invalid(
                    "TSDB: blocking TS.READ (with BLOCK) is not allowed inside MULTI, EVAL, or a deny-blocking context",
                ));
            }
            request.render(engine, key(), true, out, v)?;
        }
        b"TS.NRANGE" | b"TS.NREVRANGE" => read::nrange(engine, a, out, v, verb == b"TS.NREVRANGE")?,
        b"TS.CREATERULE" => {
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
        b"TS.DELETERULE" => {
            db.ts_rule(key(), a.at(2), None)?;
            out.extend_from_slice(resp::OK);
        }
        b"TS.CREATE" | b"TS.ALTER" => {
            let options = options(a, OptionMode::Configure, db.backend())?;
            db.ts_configure(key(), &options.series, verb == b"TS.CREATE")?;
            out.extend_from_slice(resp::OK);
        }
        b"TS.ADD" => {
            let options = options(a, OptionMode::Add, db.backend())?;
            int(
                out,
                db.ts_add(
                    key(),
                    (timestamp(a.at(2), db.backend())?, num(a.at(3))?),
                    &options.series,
                    options.policy,
                    SeriesWrite::Add,
                )? as i64,
            );
        }
        b"TS.INCRBY" | b"TS.DECRBY" => {
            let options = options(a, OptionMode::Increment, db.backend())?;
            let amount = num(a.at(2))?;
            let delta = if verb == b"TS.DECRBY" {
                -amount
            } else {
                amount
            };
            let timestamp_ms = match options.time {
                Some(timestamp) => timestamp,
                None => db.backend().native_time_millis(),
            };
            int(
                out,
                db.ts_add(
                    key(),
                    (timestamp_ms, delta),
                    &options.series,
                    None,
                    SeriesWrite::Increment,
                )? as i64,
            );
        }
        b"TS.MADD" => {
            if engine.atomic_commands() && !engine.is_staged() {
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
        b"TS.GET" => {
            if n == 3 && eq(a.at(2), b"LATEST") {
                db.ts_read(key(), |s| {
                    sample(out, s.meta.latest.or(s.last), v);
                    Ok(())
                })?;
            } else {
                db.ts_read_samples(key(), |s| {
                    if n != 2 {
                        return Err(invalid("ERR TSDB: wrong 3rd argument"));
                    }
                    sample(out, s.last, v);
                    Ok(())
                })?;
            }
        }
        b"TS.INFO" => db.ts_read(key(), |s| {
            info(out, s, key(), a.tail(2).any(|t| eq(t, b"DEBUG")), v)
        })?,
        b"TS.DEL" => int(
            out,
            db.ts_del(key(), bound(a.at(2))?, bound(a.at(3))?)? as i64,
        ),
        b"TS.RANGE" | b"TS.REVRANGE" => {
            let lo = bound(a.at(2))?;
            let hi = bound(a.at(3))?;
            let s = Selection::parse_options(&a.tail(4).collect::<Vec<_>>(), lo, hi)?;
            let render = |view: TimeSeries<'_>| {
                if s.agg.as_ref().is_some_and(|(name, _)| name.contains(&b',')) {
                    let mut columns = s.columns(&view, lo, hi, None, verb == b"TS.REVRANGE")?;
                    read::emit_aligned(out, &mut columns, verb == b"TS.REVRANGE", s.count, false, v)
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

#[cfg(test)]
#[path = "../../tests/unit/commands/timeseries.rs"]
mod tests;
