//! Time-series argument and wire conventions differ from core numeric commands.
use super::module_number::number_text;
mod query;
#[cfg(feature = "lua")]
pub use query::{QueryPage, QuerySamples};
mod read;
use super::{
    Adapter, Args, ExecutionBudget, Native, NativeBackend, NativeExecution, ReplyLimits,
    RespVersion, bulk, count, int, invalid, resp,
};
use crate::{engine::Engine, pipeline::Staged, transaction::AtomicRows};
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
use crate::resp::simple;
pub(crate) fn sample(out: &mut Vec<u8>, value: Option<Sample>, v: RespVersion) {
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

fn options(a: Args<'_>, mode: OptionMode) -> io::Result<Options> {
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

pub struct SeriesRule<B> {
    pub(crate) dest: B,
    pub(crate) aggregation: B,
    pub(crate) width: u64,
    pub(crate) align: u64,
}
pub struct SeriesChunk {
    pub(crate) numbers: [i64; 4],
    pub(crate) ratio: f64,
}
pub struct SeriesInfo<B> {
    pub(crate) numbers: [u64; 7],
    pub(crate) compressed: bool,
    pub(crate) duplicate: Option<&'static str>,
    pub(crate) labels: Vec<(B, B)>,
    pub(crate) source: Option<B>,
    pub(crate) rules: Vec<SeriesRule<B>>,
    pub(crate) ignore: (u64, f64),
    pub(crate) debug: Option<(B, Vec<SeriesChunk>)>,
}
pub(crate) const SERIES_INFO_NUMBERS: [&str; 7] = [
    "totalSamples",
    "memoryUsage",
    "firstTimestamp",
    "lastTimestamp",
    "retentionTime",
    "chunkCount",
    "chunkSize",
];
pub(crate) const SERIES_CHUNK_NUMBERS: [&str; 4] =
    ["startTimestamp", "endTimestamp", "samples", "size"];

impl<B> SeriesInfo<B> {
    #[cfg(feature = "lua")]
    pub(crate) fn map_bytes<T>(self, mut map: impl FnMut(B) -> T) -> SeriesInfo<T> {
        SeriesInfo {
            numbers: self.numbers,
            compressed: self.compressed,
            duplicate: self.duplicate,
            labels: self
                .labels
                .into_iter()
                .map(|(k, v)| (map(k), map(v)))
                .collect(),
            source: self.source.map(&mut map),
            rules: self
                .rules
                .into_iter()
                .map(|r| SeriesRule {
                    dest: map(r.dest),
                    aggregation: map(r.aggregation),
                    width: r.width,
                    align: r.align,
                })
                .collect(),
            ignore: self.ignore,
            debug: self.debug.map(|(key, chunks)| (map(key), chunks)),
        }
    }
}
impl SeriesInfo<&[u8]> {
    pub(crate) fn wire_bound(&self, limits: ReplyLimits) -> Option<usize> {
        let items = 29usize
            .saturating_add(self.labels.len().saturating_mul(3))
            .saturating_add(self.rules.len().saturating_mul(5))
            .saturating_add(
                self.debug
                    .as_ref()
                    .map_or(0, |(_, c)| 4 + c.len().saturating_mul(11)),
            );
        if items > limits.nodes
            || self.labels.iter().any(|(key, value)| {
                key.len() > limits.value_bytes || value.len() > limits.value_bytes
            })
            || self
                .source
                .is_some_and(|source| source.len() > limits.value_bytes)
            || self.rules.iter().any(|rule| {
                rule.dest.len() > limits.value_bytes || rule.aggregation.len() > limits.value_bytes
            })
            || self
                .debug
                .as_ref()
                .is_some_and(|(key, _)| key.len() > limits.value_bytes)
        {
            return None;
        }
        let bytes = self
            .labels
            .iter()
            .map(|(k, v)| k.len().saturating_add(v.len()))
            .sum::<usize>()
            .saturating_add(self.source.map_or(0, <[u8]>::len))
            .saturating_add(
                self.rules
                    .iter()
                    .map(|r| r.dest.len().saturating_add(r.aggregation.len()))
                    .sum(),
            )
            .saturating_add(self.debug.as_ref().map_or(0, |(key, _)| key.len()))
            .saturating_add(items.saturating_mul(40));
        (bytes <= limits.frame_bytes).then_some(bytes)
    }
}
fn info_page<'a>(
    view: TimeSeries<'a>,
    key: &'a [u8],
    debug: bool,
    work: Option<&RangeBudget>,
    limits: Option<ReplyLimits>,
) -> io::Result<SeriesInfo<&'a [u8]>> {
    let floor = view.cutoff();
    let mut visible = 0u64;
    let mut first = 0;
    for chunk in &view.chunks {
        if let Some(work) = work {
            work.charge(1)?;
        }
        if chunk.last().is_none_or(|s| s.0 < floor) {
            continue;
        }
        if chunk.first() >= floor {
            if visible == 0 {
                first = chunk.first();
            }
            visible += chunk.count();
            continue;
        }
        for sample in chunk.samples() {
            if let Some(work) = work {
                work.charge(1)?;
            }
            let (ts, _) = sample?;
            if ts >= floor {
                if visible == 0 {
                    first = ts;
                }
                visible += 1;
            }
        }
    }
    let m = view.meta;
    if let Some(limits) = limits {
        let nodes = 29usize
            .saturating_add(m.labels.len().saturating_mul(3))
            .saturating_add(m.rules.len().saturating_mul(5))
            .saturating_add(if debug {
                4 + view.chunks.len().saturating_mul(11)
            } else {
                0
            });
        if nodes > limits.nodes {
            return Err(invalid("ERR command reply exceeds budget"));
        }
    }
    Ok(SeriesInfo {
        numbers: [
            visible,
            view.physical_bytes as u64,
            first,
            view.last.map_or(0, |s| s.0),
            m.retention,
            view.chunks.len() as u64,
            u64::from(m.chunk_size),
        ],
        compressed: m.compressed,
        duplicate: m.duplicate_explicit.then(|| m.duplicate.name()),
        labels: m.labels,
        source: m.source,
        rules: m
            .rules
            .into_iter()
            .map(|r| SeriesRule {
                dest: r.dest,
                aggregation: r.aggregation,
                width: r.width,
                align: r.align,
            })
            .collect(),
        ignore: m.ignore,
        debug: debug.then(|| {
            (
                key,
                view.chunks
                    .iter()
                    .map(|c| SeriesChunk {
                        numbers: [
                            if c.count() == 0 { -1 } else { c.first() as i64 },
                            c.last().map_or(-1, |s| s.0 as i64),
                            c.count() as i64,
                            c.size() as i64,
                        ],
                        ratio: if c.count() == 0 {
                            0.
                        } else {
                            f64::from(c.size() as f32 / c.count() as f32)
                        },
                    })
                    .collect(),
            )
        }),
    })
}

pub(crate) fn wire_series_info(out: &mut Vec<u8>, page: &SeriesInfo<&[u8]>, v: RespVersion) {
    let resp3 = v == RespVersion::Resp3;
    count(
        out,
        if resp3 { b'%' } else { b'*' },
        (14 + usize::from(page.debug.is_some()) * 2) * if resp3 { 1 } else { 2 },
    );
    for (name, n) in SERIES_INFO_NUMBERS.into_iter().zip(page.numbers) {
        simple(out, name);
        int(out, n as i64);
    }
    simple(out, "chunkType");
    simple(
        out,
        if page.compressed {
            "compressed"
        } else {
            "uncompressed"
        },
    );
    simple(out, "duplicatePolicy");
    if let Some(policy) = page.duplicate {
        simple(out, policy);
    } else {
        out.extend_from_slice(resp::nil(v));
    }
    simple(out, "labels");
    labels(out, &page.labels, v);
    simple(out, "sourceKey");
    if let Some(source) = page.source {
        bulk(out, Some(source));
    } else {
        out.extend_from_slice(resp::nil(v));
    }
    simple(out, "rules");
    count(out, if resp3 { b'%' } else { b'*' }, page.rules.len());
    for rule in &page.rules {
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
    int(out, page.ignore.0 as i64);
    simple(out, "ignoreMaxValDiff");
    if resp3 {
        numeric(out, page.ignore.1, v);
    } else {
        bulk(out, Some(page.ignore.1.to_string().as_bytes()));
    }
    if let Some((key, chunks)) = &page.debug {
        simple(out, "keySelfName");
        bulk(out, Some(key));
        simple(out, "Chunks");
        count(out, b'*', chunks.len());
        for chunk in chunks {
            count(
                out,
                if resp3 { b'%' } else { b'*' },
                if resp3 { 5 } else { 10 },
            );
            for (field, value) in SERIES_CHUNK_NUMBERS.into_iter().zip(chunk.numbers) {
                simple(out, field);
                int(out, value);
            }
            simple(out, "bytesPerSample");
            if resp3 {
                numeric(out, chunk.ratio, v);
            } else {
                bulk(
                    out,
                    Some(number_text(chunk.ratio, RespVersion::Resp3).as_bytes()),
                );
            }
        }
    }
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
    fn columns_with_budget(
        &self,
        view: &TimeSeries<'_>,
        lo: u64,
        hi: u64,
        work: Option<&RangeBudget>,
    ) -> io::Result<Vec<Vec<Sample>>> {
        let Some((names, width)) = &self.agg else {
            return Ok(vec![self.rows_with_budget(view, lo, hi, false, work)?]);
        };
        let mut columns = Vec::new();
        let mut budget = crate::timeseries_cluster::QueryBudget::default();
        for name in names.split(|b| *b == b',') {
            let mut one = self.clone();
            one.agg = Some((name.to_vec(), *width));
            one.count = None;
            let rows = one.rows_with_budget(view, lo, hi, false, work)?;
            budget.charge(
                rows.capacity()
                    .saturating_mul(std::mem::size_of::<Sample>())
                    .saturating_add(2 * std::mem::size_of::<Vec<Sample>>()),
            )?;
            columns.push(rows);
        }
        Ok(columns)
    }
    fn rows_with_budget(
        &self,
        view: &TimeSeries<'_>,
        lo: u64,
        hi: u64,
        rev: bool,
        work: Option<&RangeBudget>,
    ) -> io::Result<Vec<Sample>> {
        let floor = lo.max(view.cutoff());
        let mut rows = Vec::new();
        let latest = if self.latest { view.meta.latest } else { None };
        let chunks = view.chunks.iter().filter(|chunk| {
            self.agg.is_some()
                || chunk.first() <= hi && chunk.last().is_some_and(|row| row.0 >= floor)
        });
        if self.count == Some(0) {
            return Ok(rows);
        }
        for row in chunks
            .flat_map(|chunk| chunk.samples())
            .chain(latest.map(Ok))
        {
            if let Some(work) = work {
                work.charge(1)?;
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
                if self.agg.is_none() && !rev && self.count.is_some_and(|count| rows.len() >= count)
                {
                    break;
                }
            }
        }
        if let Some((name, width)) = &self.agg {
            if latest.is_some() {
                rows.sort_by_key(|s| s.0);
            }
            rows = self.aggregate(&rows, floor, hi, name, *width, work)?;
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
        work: Option<&RangeBudget>,
    ) -> io::Result<Vec<Sample>> {
        if let Some(work) = work {
            work.charge(rows.len())?;
        }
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
        while slot <= end {
            if let Some(work) = work {
                work.charge(1)?;
            }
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

pub(super) struct RangeBudget(std::cell::Cell<usize>);
impl RangeBudget {
    fn new(work: usize) -> Self {
        Self(std::cell::Cell::new(work))
    }
    fn open<'a>(work: Option<&Self>, row: &'a [u8]) -> io::Result<TimeSeries<'a>> {
        TimeSeries::open_with_work(row, work.map(|work| &work.0))
    }
    fn charge(&self, n: usize) -> io::Result<()> {
        let remaining = self
            .0
            .get()
            .checked_sub(n)
            .ok_or_else(|| invalid("ERR time-series work exceeds budget"))?;
        self.0.set(remaining);
        Ok(())
    }
}

#[derive(Default)]
pub struct AlignedPage {
    pub(crate) rows: std::collections::BTreeMap<u64, Vec<f64>>,
    pub(crate) reverse: bool,
    pub(crate) limit: Option<usize>,
    pub(crate) nested: bool,
}
impl AlignedPage {
    pub(crate) fn wire_bound(&self, limits: ReplyLimits) -> Option<usize> {
        let mut items = 1usize;
        let limit = self.limit.unwrap_or(usize::MAX).min(self.rows.len());
        let values = self.rows.values().take(limit);
        for row in values {
            items = items.checked_add(row.len() + 2 + usize::from(self.nested))?;
            if items > limits.nodes {
                return None;
            }
        }
        let bytes = items.checked_mul(40)?.checked_add(8)?;
        (bytes <= limits.frame_bytes).then_some(bytes)
    }
    pub(crate) fn wire(&self, out: &mut Vec<u8>, v: RespVersion) -> io::Result<()> {
        read::emit_aligned(out, &self.rows, self.reverse, self.limit, self.nested, v)
    }
}
pub(crate) fn emit_sample_rows(
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
    out: &mut Vec<u8>,
    rows: Vec<Sample>,
    v: RespVersion,
) -> io::Result<()> {
    if let Some(limits) = exec.budget.reply_limits()
        && (1 + rows.len().saturating_mul(3) > limits.nodes
            || 8usize.saturating_add(rows.len().saturating_mul(64)) > limits.frame_bytes)
    {
        return Err(invalid("ERR command reply exceeds budget"));
    }
    #[cfg(feature = "lua")]
    if let Some(emit) = exec.sink.as_deref_mut() {
        let mut rows = rows;
        emit(out, crate::engine::ReadReply::SeriesRows(&mut rows));
        return Ok(());
    }
    emit_rows(out, &rows, v)
}
pub(crate) fn emit_sample_aligned(
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
    out: &mut Vec<u8>,
    page: AlignedPage,
    v: RespVersion,
) -> io::Result<()> {
    if exec
        .budget
        .reply_limits()
        .is_some_and(|limits| page.wire_bound(limits).is_none())
    {
        return Err(invalid("ERR command reply exceeds budget"));
    }
    #[cfg(feature = "lua")]
    if let Some(emit) = exec.sink.as_deref_mut() {
        let mut page = page;
        emit(out, crate::engine::ReadReply::SeriesAligned(&mut page));
        return Ok(());
    }
    page.wire(out, v)
}
pub(crate) fn emit_rows(out: &mut Vec<u8>, rows: &[Sample], v: RespVersion) -> io::Result<()> {
    count(out, b'*', rows.len());
    for &row in rows {
        sample(out, Some(row), v);
        if out.len() > resp::MAX_FRAME {
            return Err(invalid("ERR reply exceeds service limit"));
        }
    }
    Ok(())
}
fn madd_timestamp(raw: &[u8]) -> io::Result<u64> {
    if raw == b"*" {
        return timestamp(raw);
    }
    let value: i64 = super::integer(raw).map_err(|_| invalid("ERR TSDB: invalid timestamp"))?;
    u64::try_from(value)
        .map_err(|_| invalid("ERR TSDB: invalid timestamp, must be a nonnegative integer"))
}

fn madd<B: NativeBackend>(
    db: &Native<B>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<()> {
    #[cfg(feature = "lua")]
    let sink = &mut exec.sink;
    let amount = (a.len() - 1) / 3;
    let work = exec
        .budget
        .collection_work()
        .map(|work| work / amount.max(1));
    if exec
        .budget
        .reply_items()
        .is_some_and(|limit| amount > limit)
    {
        return Err(invalid("ERR command reply exceeds budget"));
    }
    let results = (1..a.len()).step_by(3).map(|i| {
        db.ts_add_with_budget(
            a.at(i),
            (madd_timestamp(a.at(i + 1))?, num(a.at(i + 2))?),
            &SeriesOptions::default(),
            None,
            SeriesWrite::Existing,
            work,
        )
    });
    #[cfg(feature = "lua")]
    if let Some(emit) = sink.as_deref_mut() {
        let mut values: smallvec::SmallVec<[io::Result<u64>; 8]> =
            smallvec::SmallVec::with_capacity(amount);
        for result in results {
            match result {
                Err(e) if e.kind() != io::ErrorKind::InvalidInput => return Err(e),
                other => values.push(other),
            }
        }
        emit(
            out,
            crate::engine::ReadReply::IntegerResults {
                values: &values,
                module: false,
            },
        );
        return Ok(());
    }
    count(out, b'*', amount);
    for result in results {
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
    multi_query_with(
        engine,
        a,
        out,
        v,
        &mut NativeExecution {
            budget: ExecutionBudget::Service,
            sink: None,
        },
    )
}
fn multi_query_with<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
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
    let start = out.len();
    let result = if verb == b"TS.QUERYLABELS" {
        query::label_values(engine, a, out, v, exec)
    } else {
        query::execute(engine, verb, a, out, v, exec)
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
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let policy = exec.budget;
    let work = policy.collection_work();
    let sink = &mut exec.sink;
    if crate::timeseries_cluster::query(verb) {
        multi_query_with(engine, a, out, v, exec)?;
        return Ok(true);
    }
    let db = Native::new(Adapter::new(engine));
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
            let budget = work.map(RangeBudget::new);
            let request = Read::parse_with_work(engine, a, budget.as_ref())?;
            if !request.render_with(
                engine,
                key(),
                request.block.is_none(),
                out,
                v,
                exec,
                budget.as_ref(),
            )? {
                return Err(invalid(
                    "TSDB: blocking TS.READ (with BLOCK) is not allowed inside MULTI, EVAL, or a deny-blocking context",
                ));
            }
        }
        b"TS.NRANGE" | b"TS.NREVRANGE" => {
            read::nrange(engine, a, out, v, verb == b"TS.NREVRANGE", exec)?
        }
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
            super::scalar_ok(sink, out);
        }
        b"TS.DELETERULE" if n == 3 => {
            db.ts_rule(key(), a.at(2), None)?;
            super::scalar_ok(sink, out);
        }
        b"TS.CREATE" | b"TS.ALTER" if n >= 2 => {
            let options = options(a, OptionMode::Configure)?;
            db.ts_configure(key(), &options.series, verb == b"TS.CREATE")?;
            super::scalar_ok(sink, out);
        }
        b"TS.ADD" if n >= 4 => {
            let options = options(a, OptionMode::Add)?;
            super::scalar_integer(
                sink,
                out,
                db.ts_add_with_budget(
                    key(),
                    (timestamp(a.at(2))?, num(a.at(3))?),
                    &options.series,
                    options.policy,
                    SeriesWrite::Add,
                    work,
                )? as i64,
            );
        }
        b"TS.INCRBY" | b"TS.DECRBY" if n >= 3 => {
            let options = options(a, OptionMode::Increment)?;
            let amount = num(a.at(2))?;
            let delta = if verb == b"TS.DECRBY" {
                -amount
            } else {
                amount
            };
            let timestamp_ms = match options.time {
                Some(timestamp) => timestamp,
                None => timestamp(b"*")?,
            };
            super::scalar_integer(
                sink,
                out,
                db.ts_add_with_budget(
                    key(),
                    (timestamp_ms, delta),
                    &options.series,
                    None,
                    SeriesWrite::Increment,
                    work,
                )? as i64,
            );
        }
        b"TS.MADD" if n >= 4 && (n - 1).is_multiple_of(3) => {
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
                            &Native::new(Adapter::new(&Staged::new(&keys, &mut rows))),
                            a,
                            out,
                            &mut NativeExecution {
                                budget: ExecutionBudget::Service,
                                sink: None,
                            },
                        )?;
                        Ok((rows.changes, extra))
                    })?;
                    if missing.is_empty() {
                        break;
                    }
                    dependencies.extend(missing);
                }
            } else {
                madd(&db, a, out, exec)?;
            }
        }
        b"TS.GET" if n == 2 || n == 3 && eq(a.at(2), b"LATEST") => {
            let value = if let Some(work) = work {
                let work = std::cell::Cell::new(work);
                Native::new(Adapter::projected(engine)).ts_read_range(
                    key(),
                    n == 3,
                    Some(&work),
                    |s| {
                        Ok(if n == 3 {
                            s.meta.latest.or(s.last)
                        } else {
                            s.last
                        })
                    },
                )?
            } else if n == 2 {
                db.ts_read_samples(key(), |s| Ok(s.last))?
            } else {
                db.ts_latest_sample(key())?
            };
            #[cfg(feature = "lua")]
            if let Some(emit) = sink.as_deref_mut() {
                use crate::engine::{IntegerDouble, ReadReply};
                if let Some((timestamp, value)) = value {
                    emit(
                        out,
                        ReadReply::IntegerDouble(&IntegerDouble {
                            integer: timestamp as i64,
                            double: value,
                        }),
                    );
                } else {
                    emit(out, ReadReply::Array(&[]));
                }
                return Ok(true);
            }
            sample(out, value, v);
        }
        b"TS.INFO" if n >= 2 => {
            let budget = work.map(RangeBudget::new);
            db.ts_read_with_work(key(), budget.as_ref().map(|work| &work.0), |s| {
                let page = info_page(
                    s,
                    key(),
                    a.tail(2).any(|t| eq(t, b"DEBUG")),
                    budget.as_ref(),
                    policy.reply_limits(),
                )?;
                if policy
                    .reply_limits()
                    .is_some_and(|limits| page.wire_bound(limits).is_none())
                {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
                #[cfg(feature = "lua")]
                if let Some(emit) = sink.as_deref_mut() {
                    let mut page = Some(page);
                    emit(out, crate::engine::ReadReply::SeriesInfo(&mut page));
                    return Ok(());
                }
                wire_series_info(out, &page, v);
                Ok(())
            })?;
        }
        b"TS.DEL" if n == 4 => super::scalar_integer(
            sink,
            out,
            db.ts_del_with_budget(key(), bound(a.at(2))?, bound(a.at(3))?, work)? as i64,
        ),
        b"TS.RANGE" | b"TS.REVRANGE" if n >= 4 => {
            let lo = bound(a.at(2))?;
            let hi = bound(a.at(3))?;
            let s = Selection::parse_options(&a.tail(4).collect::<Vec<_>>(), lo, hi)?;
            let reverse = verb == b"TS.REVRANGE";
            let budget = work.map(RangeBudget::new);
            Native::new(Adapter::projected(engine)).ts_read_range(
                key(),
                s.latest,
                budget.as_ref().map(|work| &work.0),
                |view| {
                    if s.agg.as_ref().is_some_and(|(name, _)| name.contains(&b',')) {
                        let columns = s.columns_with_budget(&view, lo, hi, budget.as_ref())?;
                        emit_sample_aligned(
                            exec,
                            out,
                            AlignedPage {
                                rows: read::aligned_with_budget(&columns, budget.as_ref())?,
                                reverse,
                                limit: s.count,
                                nested: false,
                            },
                            v,
                        )
                    } else {
                        emit_sample_rows(
                            exec,
                            out,
                            s.rows_with_budget(&view, lo, hi, reverse, budget.as_ref())?,
                            v,
                        )
                    }
                },
            )?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}
