//! Time-series argument and wire conventions differ from core numeric commands.
mod query;
use super::{Adapter, Args, Native, NativeBackend, RespVersion, bulk, count, int, invalid, resp};
use crate::{engine::Engine, pipeline::Staged, transaction::AtomicRows};
use nazo_state::native::timeseries::{Duplicate, Sample, SeriesOptions, SeriesWrite, TimeSeries};
use std::{
    io,
    time::{Instant, SystemTime, UNIX_EPOCH},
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
// RESP2 uses the module's sample formatter; RESP3 delegates doubles to Redis.
fn number_text(value: f64, ver: RespVersion) -> String {
    if value == 0. || !value.is_finite() {
        return if value.is_nan() && ver == RespVersion::Resp3 {
            "nan".into()
        } else {
            value.to_string()
        };
    }
    if ver == RespVersion::Resp3 && value.abs() <= (i64::MAX / 2) as f64 && value.fract() == 0. {
        return (value as i64).to_string();
    }
    let scientific = format!("{value:e}");
    let (significand, exp) = scientific
        .split_once('e')
        .expect("finite scientific format");
    let exponent: i32 = exp.parse().expect("formatted exponent");
    let digits = significand.bytes().filter(u8::is_ascii_digit).count() as i32;
    let decimal_shift = exponent + 1 - digits;
    match ver {
        RespVersion::Resp2 if exponent < 0 || exponent >= 16 && decimal_shift > 0 => {
            format!("{significand}E{exponent}")
        }
        RespVersion::Resp3
            if !(decimal_shift >= 0 && exponent.abs() < digits + 7
                || decimal_shift < 0 && (decimal_shift > -7 || exponent.abs() < 4)) =>
        {
            format!("{significand}e{exponent:+}")
        }
        _ => value.to_string(),
    }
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

fn info(out: &mut Vec<u8>, view: TimeSeries<'_>, v: RespVersion) -> io::Result<()> {
    let resp3 = v == RespVersion::Resp3;
    count(
        out,
        if resp3 { b'%' } else { b'*' },
        if resp3 { 14 } else { 28 },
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
        ("chunkCount", 1),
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
    simple(out, m.duplicate.name());
    simple(out, "labels");
    labels(out, &m.labels, v);
    simple(out, "sourceKey");
    out.extend_from_slice(resp::nil(v));
    simple(out, "rules");
    count(out, if resp3 { b'%' } else { b'*' }, 0);
    simple(out, "ignoreMaxTimeDiff");
    int(out, m.ignore.0 as i64);
    simple(out, "ignoreMaxValDiff");
    if resp3 {
        numeric(out, m.ignore.1, v);
    } else {
        bulk(out, Some(m.ignore.1.to_string().as_bytes()));
    }
    Ok(())
}

#[derive(Default)]
struct Selection {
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
                if !matches!(
                    kind.as_slice(),
                    b"avg"
                        | b"sum"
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
                ) {
                    return Err(invalid("ERR TSDB: Unknown aggregation type"));
                }
                s.agg = Some((kind, duration));
            } else {
                return Err(syntax());
            }
        }
        Ok(s)
    }
    fn rows(&self, view: &TimeSeries<'_>, lo: u64, hi: u64, rev: bool) -> io::Result<Vec<Sample>> {
        let floor = lo.max(view.cutoff());
        let mut rows = Vec::new();
        for row in view.samples() {
            let (ts, val) = row?;
            if ts < floor
                || ts > hi
                || self.range.is_some_and(|(lo, hi)| !(lo <= val && val <= hi))
                || !self.ts.is_empty() && self.ts.binary_search(&ts).is_err()
            {
                continue;
            }
            rows.push((ts, val));
        }
        if let Some((name, width)) = &self.agg {
            let w = i128::from(*width);
            let bucket = |ts: u64| self.align + (i128::from(ts) - self.align).div_euclid(w) * w;
            let mut grouped = Vec::new();
            let mut previous = None;
            for group in rows.chunk_by(|a, b| bucket(a.0) == bucket(b.0)) {
                let slot = bucket(group[0].0);
                let datetime = |b: i128| {
                    u64::try_from(
                        (b + match self.bucketstamp {
                            1 => w,
                            2 => w / 2,
                            _ => 0,
                        })
                        .max(0),
                    )
                    .unwrap_or(u64::MAX)
                };
                if self.empty
                    && let Some(mut gap) = previous
                {
                    while gap < slot {
                        if grouped.len() >= resp::MAX_FRAME / 8 {
                            return Err(invalid("ERR reply exceeds service limit"));
                        }
                        let value = match name.as_slice() {
                            b"sum" | b"count" => 0.,
                            b"last" => grouped.last().map_or(f64::NAN, |p: &Sample| p.1),
                            _ => f64::NAN,
                        };
                        grouped.push((datetime(gap), value));
                        gap += w;
                    }
                }
                previous = Some(slot + w);
                let mut n = 0u64;
                let (mut sum, mut mean, mut m2, mut first, mut last) = (0., 0., 0., 0., 0.);
                let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
                for &(_, val) in group {
                    if val.is_nan() {
                        continue;
                    }
                    if n == 0 {
                        first = val;
                    }
                    last = val;
                    n += 1;
                    sum += val;
                    min = min.min(val);
                    max = max.max(val);
                    let d = val - mean;
                    mean += d / n as f64;
                    m2 += d * (val - mean);
                }
                if n == 0 {
                    continue;
                }
                let value = match name.as_slice() {
                    b"count" => n as f64,
                    b"avg" => mean,
                    b"sum" => sum,
                    b"min" => min,
                    b"max" => max,
                    b"range" => max - min,
                    b"first" => first,
                    b"last" => last,
                    b"var.p" => m2 / n as f64,
                    b"std.p" => (m2 / n as f64).sqrt(),
                    b"var.s" if n > 1 => m2 / (n - 1) as f64,
                    b"std.s" if n > 1 => (m2 / (n - 1) as f64).sqrt(),
                    _ => 0.,
                };
                grouped.push((datetime(slot), value));
            }
            rows = grouped;
        }
        if rev {
            rows.reverse();
        }
        if let Some(count) = self.count {
            rows.truncate(count);
        }
        Ok(rows)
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
pub(super) fn execute<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<bool> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = || a.at(1);
    match verb {
        b"TS.QUERYINDEX" | b"TS.MGET" | b"TS.MRANGE" | b"TS.MREVRANGE" => {
            query::execute(engine, verb, a, out, v)?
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
            if E::ATOMIC_COMMANDS {
                let mut keys: Vec<_> = a.tail(1).step_by(3).collect();
                keys.sort_unstable();
                keys.dedup();
                engine.commit_commands(&keys, |entries| {
                    let mut rows = AtomicRows::new(entries, Instant::now());
                    madd(
                        &Native::new(Adapter(&Staged::new(&keys, &mut rows))),
                        a,
                        out,
                    )?;
                    Ok((rows.changes, ()))
                })?;
            } else {
                madd(&db, a, out)?;
            }
        }
        b"TS.GET" if n == 2 || n == 3 && eq(a.at(2), b"LATEST") => {
            db.ts_read(key(), |s| {
                sample(out, s.last, v);
                Ok(())
            })?;
        }
        b"TS.INFO" if n == 2 => db.ts_read(key(), |s| info(out, s, v))?,
        b"TS.DEL" if n == 4 => int(
            out,
            db.ts_del(key(), bound(a.at(2))?, bound(a.at(3))?)? as i64,
        ),
        b"TS.RANGE" | b"TS.REVRANGE" if n >= 4 => {
            let lo = bound(a.at(2))?;
            let hi = bound(a.at(3))?;
            let s = Selection::parse_options(&a.tail(4).collect::<Vec<_>>(), lo, hi)?;
            db.ts_read(key(), |view| {
                emit_rows(out, &s.rows(&view, lo, hi, verb == b"TS.REVRANGE")?, v)
            })?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}
