//! One logical key carries its options, labels and ordered samples through the
//! same update, expiry, checkpoint, and recovery paths as other native types.
use super::{
    Change, Native, NativeBackend, corrupt, invalid,
    packed::{append, take_array},
};
use std::io;

pub mod chunk;
pub mod context;
pub use chunk::Chunk;
use context::{Context, OpenBucket};

pub mod aggregate;
mod rules;
pub use rules::Rule;
pub const TAG: u8 = b't';
const NO_KEY: &str = "ERR TSDB: the key does not exist";
const NOT_SERIES: &str = "ERR TSDB: the key is not a TSDB key";
const BLOCKED: &str = "ERR TSDB: Error at upsert, update is not supported when DUPLICATE_POLICY is set to BLOCK mode, or either current or new value is NaN and DUPLICATE_POLICY is MAX/MIN/SUM";

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Duplicate {
    #[default]
    Block,
    First,
    Last,
    Min,
    Max,
    Sum,
}
impl Duplicate {
    // None keeps the previous sample, including its original NaN representation.
    fn resolve(self, previous: f64, incoming: f64) -> io::Result<Option<f64>> {
        if incoming.is_nan() && !previous.is_nan() && matches!(self, Self::First | Self::Last) {
            return Ok(None);
        }
        match self {
            Self::Block => Err(invalid(BLOCKED)),
            Self::First if previous.is_nan() => Ok(Some(incoming)),
            Self::First => Ok(None),
            Self::Last => Ok(Some(incoming)),
            _ if previous.is_nan() || incoming.is_nan() => Err(invalid(BLOCKED)),
            Self::Min => Ok(Some(previous.min(incoming))),
            Self::Max => Ok(Some(previous.max(incoming))),
            Self::Sum => Ok(Some(previous + incoming)),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::First => "first",
            Self::Last => "last",
            Self::Min => "min",
            Self::Max => "max",
            Self::Sum => "sum",
        }
    }
    pub fn parse(raw: &[u8]) -> io::Result<Self> {
        [
            Self::Block,
            Self::First,
            Self::Last,
            Self::Min,
            Self::Max,
            Self::Sum,
        ]
        .into_iter()
        .find(|p| raw.eq_ignore_ascii_case(p.name().as_bytes()))
        .ok_or_else(|| invalid("ERR TSDB: unknown DUPLICATE_POLICY"))
    }
}
#[derive(Default, Clone)]
pub struct SeriesOptions {
    pub retention: Option<u64>,
    pub chunk_size: Option<u32>,
    pub compressed: Option<bool>,
    pub duplicate: Option<Duplicate>,
    pub ignore: Option<(u64, f64)>,
    pub labels: Option<Vec<(Vec<u8>, Vec<u8>)>>,
}
pub struct SeriesMeta<'a> {
    pub retention: u64,
    pub chunk_size: u32,
    pub compressed: bool,
    pub duplicate: Duplicate,
    pub duplicate_explicit: bool,
    pub ignore: (u64, f64),
    pub labels: Vec<(&'a [u8], &'a [u8])>,
    pub rules: Vec<Rule<'a>>,
    pub source: Option<&'a [u8]>,
    pub latest: Option<Sample>,
}
impl Default for SeriesMeta<'_> {
    fn default() -> Self {
        Self {
            retention: 0,
            chunk_size: 4096,
            compressed: true,
            duplicate: Duplicate::Block,
            duplicate_explicit: true,
            ignore: (0, 0.),
            labels: Vec::new(),
            rules: Vec::new(),
            source: None,
            latest: None,
        }
    }
}
impl<'a> SeriesMeta<'a> {
    fn apply(&mut self, o: &'a SeriesOptions) -> io::Result<()> {
        if let Some(retention) = o.retention {
            self.retention = retention;
        }
        if let Some(chunk_size) = o.chunk_size {
            if !(48..=1048576).contains(&chunk_size) || !chunk_size.is_multiple_of(8) {
                return Err(invalid(
                    "ERR TSDB: CHUNK_SIZE value must be a multiple of 8 in the range [48 .. 1048576]",
                ));
            }
            self.chunk_size = chunk_size;
        }
        if let Some(v) = o.compressed {
            self.compressed = v;
        }
        if let Some(v) = o.duplicate {
            self.duplicate = v;
            self.duplicate_explicit = true;
        }
        if let Some(v) = o.ignore {
            self.ignore = v;
        }
        if let Some(v) = &o.labels {
            self.labels = v
                .iter()
                .map(|(k, v)| (k.as_slice(), v.as_slice()))
                .collect();
        }
        Ok(())
    }
}
pub type Sample = (u64, f64);

/// A new sample, an increment, or one element of TS.MADD.
#[derive(Clone, Copy)]
pub enum SeriesWrite {
    Add,
    Increment,
    Existing,
}
pub struct TimeSeries<'a> {
    pub meta: SeriesMeta<'a>,
    pub len: usize,
    pub last: Option<Sample>,
    pub physical_bytes: usize,
    pub chunks: Vec<Chunk<'a>>,
}
fn bytes<'a>(p: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let n = u32::from_le_bytes(take_array(p)?) as usize;
    let (a, b) = p.split_at_checked(n).ok_or_else(corrupt)?;
    *p = b;
    Ok(a)
}
fn read64(p: &mut &[u8]) -> io::Result<u64> {
    Ok(u64::from_le_bytes(take_array(p)?))
}
impl<'a> TimeSeries<'a> {
    fn empty() -> Self {
        Self {
            meta: SeriesMeta::default(),
            len: 0,
            last: None,
            physical_bytes: 0,
            chunks: vec![Chunk::new(4096, true)],
        }
    }
    /// Decode dependency names only for sources that actually have rules.
    pub fn destinations(value: &'a [u8]) -> io::Result<impl Iterator<Item = &'a [u8]>> {
        let rules = if value.starts_with(&[super::ESC, TAG])
            && value.get(14).is_some_and(|b| b & 128 != 0)
        {
            Self::open(value)?.meta.rules
        } else {
            Vec::new()
        };
        Ok(rules.into_iter().map(|rule| rule.dest))
    }
    pub fn related(value: &'a [u8]) -> io::Result<impl Iterator<Item = &'a [u8]>> {
        let (rules, source) = if value.starts_with(&[super::ESC, TAG])
            && value.get(14).is_some_and(|b| b & 192 != 0)
        {
            let view = Self::open(value)?;
            (view.meta.rules, view.meta.source)
        } else {
            (Vec::new(), None)
        };
        Ok(rules.into_iter().map(|r| r.dest).chain(source))
    }
    pub fn payload_bytes(&self) -> usize {
        self.chunks.iter().map(|c| c.data().len()).sum()
    }
    pub fn open(v: &'a [u8]) -> io::Result<Self> {
        Self::open_impl::<false>(v, &std::cell::Cell::new(0))
    }
    /// Limit metadata decoding before allocating labels, rule headers or chunk descriptors.
    /// The caller owns the remaining work so subsequent sample decoding can share it.
    pub fn open_with_work(
        v: &'a [u8],
        remaining: Option<&std::cell::Cell<usize>>,
    ) -> io::Result<Self> {
        match remaining {
            Some(remaining) => Self::open_impl::<true>(v, remaining),
            None => Self::open(v),
        }
    }
    fn open_impl<const BOUNDED: bool>(
        v: &'a [u8],
        remaining: &std::cell::Cell<usize>,
    ) -> io::Result<Self> {
        let charge = |n| -> io::Result<()> {
            if BOUNDED {
                remaining.set(
                    remaining
                        .get()
                        .checked_sub(n)
                        .ok_or_else(|| crate::resource_limit("time-series work exceeds budget"))?,
                );
            }
            Ok(())
        };
        let mut p = v.strip_prefix(&[super::ESC, TAG]).ok_or_else(|| {
            invalid("ERR WRONGTYPE Operation against a key holding the wrong kind of value")
        })?;
        let retention = read64(&mut p)?;
        let chunk_size = u32::from_le_bytes(take_array(&mut p)?);
        let [encoded, policy] = take_array(&mut p)?;
        let duplicate = match policy {
            0 => Duplicate::Block,
            1 => Duplicate::First,
            2 => Duplicate::Last,
            3 => Duplicate::Min,
            4 => Duplicate::Max,
            5 => Duplicate::Sum,
            _ => return Err(corrupt()),
        };
        let ignore = (read64(&mut p)?, f64::from_bits(read64(&mut p)?));
        let n = u32::from_le_bytes(take_array(&mut p)?) as usize;
        if n > p.len() / 8 {
            return Err(corrupt());
        }
        charge(n)?;
        let mut labels = Vec::with_capacity(n);
        for _ in 0..n {
            labels.push((bytes(&mut p)?, bytes(&mut p)?));
        }
        let mut rules = Vec::new();
        if encoded & 128 != 0 {
            let n = u32::from_le_bytes(take_array(&mut p)?);
            if n as usize > p.len() / 32 {
                return Err(corrupt());
            }
            charge(n as usize)?;
            for _ in 0..n {
                let dest = bytes(&mut p)?;
                let aggregation = bytes(&mut p)?;
                rules.push(Rule {
                    dest,
                    aggregation,
                    width: read64(&mut p)?,
                    align: read64(&mut p)?,
                    first: read64(&mut p)?,
                    state: {
                        let start = read64(&mut p)?;
                        let valid = read64(&mut p)? != 0;
                        OpenBucket {
                            start: (start != u64::MAX).then_some(start),
                            valid,
                            context: Context::decode(aggregation, &mut p)?,
                        }
                    },
                });
            }
        }
        let (source, latest) = if encoded & 64 != 0 {
            let source = bytes(&mut p)?;
            let ts = read64(&mut p)?;
            (
                Some(source),
                if ts == u64::MAX {
                    None
                } else {
                    Some((ts, f64::from_bits(read64(&mut p)?)))
                },
            )
        } else {
            (None, None)
        };
        let len = u32::from_le_bytes(take_array(&mut p)?) as usize;
        let last = if len == 0 {
            None
        } else {
            Some((read64(&mut p)?, f64::from_bits(read64(&mut p)?)))
        };
        if encoded & 0x1e != 0 || chunk_size == 0 || !chunk_size.is_multiple_of(8) {
            return Err(corrupt());
        }
        let count = u32::from_le_bytes(take_array(&mut p)?) as usize;
        if count == 0 || count > p.len() / 28 {
            return Err(corrupt());
        }
        charge(count)?;
        let mut chunks = Vec::with_capacity(count);
        let mut total = 0usize;
        for _ in 0..count {
            let chunk = Chunk::decode(encoded & 1 != 0, &mut p)?;
            total = total
                .checked_add(chunk.count() as usize)
                .ok_or_else(corrupt)?;
            chunks.push(chunk);
        }
        if total != len || !p.is_empty() {
            return Err(corrupt());
        }
        Ok(Self {
            meta: SeriesMeta {
                retention,
                chunk_size,
                compressed: encoded & 1 != 0,
                duplicate,
                duplicate_explicit: encoded & 32 != 0,
                ignore,
                labels,
                rules,
                source,
                latest,
            },
            len,
            last,
            physical_bytes: v.len(),
            chunks,
        })
    }
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut out = self.header(self.len, self.last, self.payload_bytes())?;
        out.extend(
            u32::try_from(self.chunks.len())
                .map_err(io::Error::other)?
                .to_le_bytes(),
        );
        for chunk in &self.chunks {
            chunk.encode(&mut out)?;
        }
        Ok(out)
    }
    fn with_payload(&self) -> io::Result<Vec<u8>> {
        self.encode()
    }
    pub fn from_parts(
        meta: SeriesMeta<'a>,
        chunks: Vec<Chunk<'a>>,
        last: Option<Sample>,
    ) -> io::Result<Self> {
        if chunks.is_empty() || meta.chunk_size == 0 || !meta.chunk_size.is_multiple_of(8) {
            return Err(corrupt());
        }
        let mut count = 0usize;
        let mut previous = None;
        for chunk in &chunks {
            if chunk.compressed != meta.compressed {
                return Err(corrupt());
            }
            count = count
                .checked_add(usize::try_from(chunk.count()).map_err(|_| corrupt())?)
                .ok_or_else(corrupt)?;
            if chunk.count() != 0 {
                if previous.is_some_and(|ts| ts >= chunk.first()) {
                    return Err(corrupt());
                }
                previous = chunk.last().map(|row| row.0);
            }
        }
        Ok(Self {
            meta,
            chunks,
            len: count,
            last,
            physical_bytes: 0,
        })
    }
    fn refresh(&mut self) {
        self.len = self.chunks.iter().map(|c| c.count() as usize).sum();
        self.last = self.chunks.last().and_then(Chunk::last);
    }
    fn append(&mut self, sample: Sample) -> io::Result<()> {
        if !self.chunks.last_mut().ok_or_else(corrupt)?.append(sample)? {
            // Retention reclaims sealed chunks only when allocating a new one,
            // against the previous maximum timestamp.
            let cutoff = self.cutoff();
            let discard = self
                .chunks
                .iter()
                .take_while(|c| c.last().is_none_or(|s| s.0 < cutoff))
                .count();
            self.chunks.drain(..discard);
            let mut chunk = Chunk::new(u64::from(self.meta.chunk_size), self.meta.compressed);
            if !chunk.append(sample)? {
                return Err(corrupt());
            }
            self.chunks.push(chunk);
        }
        self.refresh();
        Ok(())
    }
    fn upsert(&mut self, sample: Sample) -> io::Result<()> {
        if self.last.is_none_or(|last| sample.0 > last.0) {
            return self.append(sample);
        }
        let mut at = self
            .chunks
            .partition_point(|c| c.first() <= sample.0)
            .saturating_sub(1);
        if self.chunks[at].size() as f64 > f64::from(self.meta.chunk_size) * 1.2 {
            let right = self.chunks[at].split()?;
            let right_first = right.first();
            self.chunks.insert(at + 1, right);
            if sample.0 >= right_first {
                at += 1;
            }
        }
        let chunk = &mut self.chunks[at];
        let mut rows = chunk.samples().collect::<io::Result<Vec<_>>>()?;
        match rows.binary_search_by_key(&sample.0, |s| s.0) {
            Ok(i) => rows[i] = sample,
            Err(i) => rows.insert(i, sample),
        }
        chunk.rebuild(&rows)?;
        self.refresh();
        Ok(())
    }
    fn delete(&mut self, from: u64, to: u64) -> io::Result<usize> {
        self.delete_with_budget(from, to, None)
    }
    fn delete_with_budget(&mut self, from: u64, to: u64, work: Option<usize>) -> io::Result<usize> {
        let before = self.len;
        let mut charged = 0usize;
        let mut at = 0;
        while at < self.chunks.len() {
            let chunk = &self.chunks[at];
            if chunk.count() == 0 || chunk.first() > to {
                break;
            }
            if chunk.last().is_some_and(|s| s.0 < from) {
                at += 1;
                continue;
            }
            if chunk.first() >= from
                && chunk.last().is_some_and(|s| s.0 <= to)
                && self.chunks.len() > 1
            {
                self.chunks.remove(at);
                continue;
            }
            if let Some(limit) = work {
                charged = charged.saturating_add(chunk.count() as usize);
                if charged > limit {
                    return Err(crate::resource_limit("time-series work exceeds budget"));
                }
            }
            let rows = chunk
                .samples()
                .filter(|row| row.as_ref().map_or(true, |s| s.0 < from || s.0 > to))
                .collect::<io::Result<Vec<_>>>()?;
            self.chunks[at].rebuild(&rows)?;
            at += 1;
        }
        self.refresh();
        Ok(before - self.len)
    }
    pub fn cutoff(&self) -> u64 {
        if self.meta.retention == 0 {
            0
        } else {
            self.last
                .map_or(0, |s| s.0.saturating_sub(self.meta.retention))
        }
    }
    pub fn samples(&self) -> impl Iterator<Item = io::Result<Sample>> + '_ {
        self.chunks.iter().flat_map(Chunk::samples)
    }
    fn header(&self, len: usize, last: Option<Sample>, payload_size: usize) -> io::Result<Vec<u8>> {
        let meta = &self.meta;
        let mut out = Vec::with_capacity(64 + payload_size);
        out.extend([super::ESC, TAG]);
        out.extend(meta.retention.to_le_bytes());
        out.extend(meta.chunk_size.to_le_bytes());
        out.extend([
            u8::from(meta.compressed)
                | (u8::from(!meta.rules.is_empty()) << 7)
                | (u8::from(meta.source.is_some()) << 6)
                | (u8::from(meta.duplicate_explicit) << 5),
            meta.duplicate as u8,
        ]);
        out.extend(meta.ignore.0.to_le_bytes());
        out.extend(meta.ignore.1.to_bits().to_le_bytes());
        out.extend(
            u32::try_from(meta.labels.len())
                .map_err(io::Error::other)?
                .to_le_bytes(),
        );
        for &(k, v) in &meta.labels {
            append(&mut out, k)?;
            append(&mut out, v)?;
        }
        if !meta.rules.is_empty() {
            out.extend(
                u32::try_from(meta.rules.len())
                    .map_err(io::Error::other)?
                    .to_le_bytes(),
            );
            for rule in &meta.rules {
                append(&mut out, rule.dest)?;
                append(&mut out, rule.aggregation)?;
                out.extend(rule.width.to_le_bytes());
                out.extend(rule.align.to_le_bytes());
                out.extend(rule.first.to_le_bytes());
                out.extend(rule.state.start.unwrap_or(u64::MAX).to_le_bytes());
                out.extend(u64::from(rule.state.valid).to_le_bytes());
                rule.state.context.encode(&mut out);
            }
        }
        if let Some(source) = meta.source {
            append(&mut out, source)?;
            out.extend(meta.latest.map_or(u64::MAX, |s| s.0).to_le_bytes());
            if let Some((_, n)) = meta.latest {
                out.extend(n.to_bits().to_le_bytes());
            }
        }
        out.extend(u32::try_from(len).map_err(io::Error::other)?.to_le_bytes());
        if let Some((t, v)) = last {
            out.extend(t.to_le_bytes());
            out.extend(v.to_bits().to_le_bytes());
        }
        Ok(out)
    }
    fn store(&mut self, samples: &[Sample]) -> io::Result<Vec<u8>> {
        // Used for a set of compaction bucket edits. Preserve unaffected chunk
        // geometry, including imported chunks, rather than repartitioning rows.
        let old = self.samples().collect::<io::Result<Vec<_>>>()?;
        for &(timestamp, _) in &old {
            if samples.binary_search_by_key(&timestamp, |s| s.0).is_err() {
                self.delete(timestamp, timestamp)?;
            }
        }
        for &sample in samples {
            if old
                .binary_search_by_key(&sample.0, |s| s.0)
                .ok()
                .is_none_or(|i| old[i].1.to_bits() != sample.1.to_bits())
            {
                self.upsert(sample)?;
            }
        }
        self.encode()
    }
}

impl<B: NativeBackend> Native<B> {
    pub fn ts_read_samples<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(TimeSeries<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0.native_read(key, |v| {
            read(TimeSeries::open(v.ok_or_else(|| invalid(NO_KEY))?)?)
        })?
    }
    pub fn ts_configure(
        &self,
        key: &[u8],
        options: &SeriesOptions,
        create: bool,
    ) -> io::Result<()> {
        self.edit(key, |v| {
            if create && v.is_some() {
                return Err(invalid("ERR TSDB: key already exists"));
            }
            let mut view = if let Some(data) = v {
                TimeSeries::open(data)?
            } else if create {
                TimeSeries::empty()
            } else {
                return Err(invalid(NO_KEY));
            };
            let compressed = view.meta.compressed;
            view.meta.apply(options)?;
            if !create {
                view.meta.compressed = compressed;
            }
            if create {
                view.chunks = vec![Chunk::new(
                    u64::from(view.meta.chunk_size),
                    view.meta.compressed,
                )];
            }
            Ok((Change::set(view.encode()?), ()))
        })
    }
    pub fn ts_add(
        &self,
        key: &[u8],
        sample: Sample,
        options: &SeriesOptions,
        policy: Option<Duplicate>,
        write: SeriesWrite,
    ) -> io::Result<u64> {
        self.ts_add_with_budget(key, sample, options, policy, write, None)
    }
    pub fn ts_add_with_budget(
        &self,
        key: &[u8],
        sample: Sample,
        options: &SeriesOptions,
        policy: Option<Duplicate>,
        write: SeriesWrite,
        work: Option<usize>,
    ) -> io::Result<u64> {
        let ts = sample.0;
        self.ts_edit(key, rules::SampleEdit::Add(ts), work, |raw| {
            let mut view = match raw {
                Some(data) => TimeSeries::open(data).map_err(|err| match err.kind() {
                    io::ErrorKind::InvalidInput => invalid(NOT_SERIES),
                    _ => err,
                })?,
                None if matches!(write, SeriesWrite::Existing) => return Err(invalid(NOT_SERIES)),
                None => {
                    let mut series = TimeSeries::empty();
                    series.meta.apply(options)?;
                    series.chunks = vec![Chunk::new(
                        u64::from(series.meta.chunk_size), series.meta.compressed,
                    )];
                    series
                }
            };
            let increment = matches!(write, SeriesWrite::Increment);
            if increment && view.last.is_some_and(|(last, _)| last > ts) {
                return Err(invalid(
                    "TSDB: timestamp must be equal to or higher than the maximum existing timestamp",
                ));
            }
            if ts < view.cutoff() {
                return Err(invalid("ERR TSDB: Timestamp is older than retention"));
            }
            let policy = policy.unwrap_or(view.meta.duplicate);
            let mut value = sample.1;
            if increment {
                if !value.is_finite() {
                    return Err(invalid("ERR TSDB: invalid increase/decrease value"));
                }
                if view.last.is_some_and(|(_, last)| last.is_nan()) {
                    return Err(invalid("ERR TSDB: cannot increment/decrement NaN value"));
                }
                value += view.last.map_or(0., |(_, last)| last);
            } else if policy == Duplicate::Last
                && let Some((last, previous)) = view.last
                && ts >= last && ts - last <= view.meta.ignore.0
                && (value - previous).abs() <= view.meta.ignore.1
            {
                return Ok((Change::Keep, last));
            }

            if view.last.is_none_or(|(last, _)| ts > last) {
                view.append((ts, value))?;
            } else {
                // Validate the complete series before editing the selected chunk.
                // upsert owns insertion and preserves the imported chunk geometry.
                if work.is_some_and(|limit| view.len > limit) {
                    return Err(crate::resource_limit("time-series work exceeds budget"));
                }
                let mut previous = None;
                for sample in view.samples() {
                    let (timestamp, previous_value) = sample?;
                    if !increment && timestamp == ts {
                        previous = Some(previous_value);
                    }
                }
                if let Some(previous) = previous {
                    let Some(resolved) = policy.resolve(previous, value)? else {
                        return Ok((Change::Keep, ts));
                    };
                    value = resolved;
                }
                view.upsert((ts, value))?;
            }
            Ok((Change::set(view.encode()?), ts))
        })
    }
    pub fn ts_del(&self, key: &[u8], from: u64, to: u64) -> io::Result<usize> {
        self.ts_del_with_budget(key, from, to, None)
    }
    pub fn ts_del_with_budget(
        &self,
        key: &[u8],
        from: u64,
        to: u64,
        work: Option<usize>,
    ) -> io::Result<usize> {
        self.ts_edit(key, rules::SampleEdit::Delete(from, to), work, |v| {
            let mut view = TimeSeries::open(v.ok_or_else(|| invalid(NO_KEY))?)?;
            let floor = view.cutoff();
            let rules = &view.meta.rules;
            if !rules.is_empty()
                && (from < floor || rules.iter().any(|rule| rule.bucket(from) < floor))
            {
                return Err(invalid(concat!(
                    "ERR TSDB: When a series has compactions, deleting samples or compaction ",
                    "buckets beyond the series retention period is not possible",
                )));
            }
            let removed = view.delete_with_budget(from, to, work)?;
            let change = if removed == 0 {
                Change::Keep
            } else {
                Change::set(view.encode()?)
            };
            Ok((change, removed))
        })
    }
}
