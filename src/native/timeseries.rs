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
        let mut out = self.header(self.len, self.last, self.encoded_len()?)?;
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
    fn encoded_len(&self) -> io::Result<usize> {
        // Fixed metadata, the sample count and the chunk count. Chunk capacity
        // is only metadata: reserve for initialized bytes, including a short
        // imported tail, rather than for each chunk's declared capacity.
        let mut size = 44usize;
        let mut add = |bytes: usize| -> io::Result<()> {
            size = size
                .checked_add(bytes)
                .ok_or_else(|| invalid("collection too large"))?;
            Ok(())
        };
        if self.last.is_some() {
            add(16)?;
        }
        for &(key, value) in &self.meta.labels {
            add(8)?;
            add(key.len())?;
            add(value.len())?;
        }
        if !self.meta.rules.is_empty() {
            add(4)?;
            for rule in &self.meta.rules {
                add(48)?; // Two lengths, then five u64 fields.
                add(rule.dest.len())?;
                add(rule.aggregation.len())?;
                add(rule.state.context.encoded_len())?;
            }
        }
        if let Some(source) = self.meta.source {
            add(12)?; // Source length and the latest timestamp marker.
            add(source.len())?;
            if self.meta.latest.is_some() {
                add(8)?;
            }
        }
        for chunk in &self.chunks {
            add(if chunk.compressed { 84 } else { 28 })?;
            add(chunk.data().len())?;
        }
        Ok(size)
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
        let before = self.len;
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
    fn header(&self, len: usize, last: Option<Sample>, capacity: usize) -> io::Result<Vec<u8>> {
        let meta = &self.meta;
        let mut out = Vec::with_capacity(capacity);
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
        let ts = sample.0;
        self.ts_edit(key,rules::SampleEdit::Add(ts),|v|{
            let mut value=sample.1;
            let mut view=if let Some(data)=v{TimeSeries::open(data).map_err(|err| if err.kind()==io::ErrorKind::InvalidInput {invalid(NOT_SERIES)} else {err})?}
                else if matches!(write,SeriesWrite::Existing){return Err(invalid(NOT_SERIES));}
                else {let mut series=TimeSeries::empty();series.meta.apply(options)?;series.chunks=vec![Chunk::new(u64::from(series.meta.chunk_size),series.meta.compressed)];series};
            let inc=matches!(write,SeriesWrite::Increment);
            if inc && view.last.is_some_and(|s|s.0>ts){return Err(invalid("TSDB: timestamp must be equal to or higher than the maximum existing timestamp"));}
            if ts<view.cutoff(){return Err(invalid("ERR TSDB: Timestamp is older than retention"));}
            let policy=policy.unwrap_or(view.meta.duplicate);
            if inc {
                if !value.is_finite(){return Err(invalid("ERR TSDB: invalid increase/decrease value"));}
                if view.last.is_some_and(|s|s.1.is_nan()){return Err(invalid("ERR TSDB: cannot increment/decrement NaN value"));}
                value+=view.last.map_or(0.,|s|s.1);
            }
            if !inc && policy==Duplicate::Last && let Some((last,v))=view.last && ts>=last && ts-last<=view.meta.ignore.0 && (value-v).abs()<=view.meta.ignore.1 {
                return Ok((Change::Keep,last));
            }
            if view.last.is_none_or(|s|ts>s.0) {
                view.append((ts,value))?;
                return Ok((Change::set(view.encode()?),ts));
            }
            let mut samples=view.samples().collect::<io::Result<Vec<_>>>()?;
            match samples.binary_search_by_key(&ts,|s|s.0){
                Ok(i) if inc=>samples[i].1=value,
                Ok(i)=>{
                    let prev=samples[i].1;
                    if value.is_nan() && !prev.is_nan() && matches!(policy,Duplicate::First | Duplicate::Last){return Ok((Change::Keep,ts));}
                    samples[i].1=match policy{
                        Duplicate::Block=>return Err(invalid(BLOCKED)),
                        Duplicate::First if prev.is_nan() => value,
                        Duplicate::First=>return Ok((Change::Keep,ts)),
                        Duplicate::Last=>value,
                        _ if prev.is_nan() || value.is_nan()=>return Err(invalid(BLOCKED)),
                        Duplicate::Min=>prev.min(value),Duplicate::Max=>prev.max(value),Duplicate::Sum=>prev+value,
                    };
                }
                Err(i)=>samples.insert(i,(ts,value)),
            }
            // Upserts change only the selected chunk, preserving import and
            // later append geometry as well as already allocated capacity.
            let sample = samples[samples.binary_search_by_key(&ts, |s| s.0).map_err(|_| corrupt())?];
            view.upsert(sample)?;
            Ok((Change::set(view.encode()?),ts))
        })
    }
    pub fn ts_del(&self, key: &[u8], from: u64, to: u64) -> io::Result<usize> {
        self.ts_edit(key, rules::SampleEdit::Delete(from, to), |v| {
            let mut view = TimeSeries::open(v.ok_or_else(|| invalid(NO_KEY))?)?;
            let floor = view.cutoff();
            if !view.meta.rules.is_empty() && (from < floor || view.meta.rules.iter().any(|r| r.bucket(from) < floor)) {
                return Err(invalid("ERR TSDB: When a series has compactions, deleting samples or compaction buckets beyond the series retention period is not possible"));
            }
            let n = view.delete(from, to)?;
            Ok((if n == 0 { Change::Keep } else { Change::set(view.encode()?) }, n))
        })
    }
}

#[cfg(test)]
mod capacity_tests {
    use super::*;
    use std::borrow::Cow;

    // Freeze the previous reservation policy while using the unchanged wire
    // encoders. The candidate changes capacity, not encoded field contents.
    fn previous_encode(series: &TimeSeries<'_>) -> io::Result<Vec<u8>> {
        let mut out = series.header(series.len, series.last, 64 + series.payload_bytes())?;
        out.extend(
            u32::try_from(series.chunks.len())
                .map_err(io::Error::other)?
                .to_le_bytes(),
        );
        for chunk in &series.chunks {
            chunk.encode(&mut out)?;
        }
        Ok(out)
    }

    fn check_capacity(series: &TimeSeries<'_>) -> io::Result<()> {
        let size = series.encoded_len()?;
        let encoded = series.encode()?;
        assert_eq!(encoded, previous_encode(series)?);
        // with_capacity(size) guarantees at least size bytes. Equal planned
        // and written lengths mean no append can grow the initial allocation.
        assert_eq!(size, encoded.len());
        Ok(())
    }

    #[test]
    fn encoded_capacity_covers_labels_rules_and_source_states() -> io::Result<()> {
        let long_label = vec![b'v'; 1_001];
        for compressed in [false, true] {
            for op in [
                None,
                Some(b"sum".as_slice()),
                Some(b"count"),
                Some(b"first"),
                Some(b"last"),
                Some(b"min"),
                Some(b"max"),
                Some(b"range"),
                Some(b"avg"),
                Some(b"var.p"),
                Some(b"std.s"),
                Some(b"twa"),
            ] {
                for labels in [false, true] {
                    for source in 0..3 {
                        let mut series = TimeSeries::empty();
                        series.meta.compressed = compressed;
                        series.chunks = vec![Chunk::new(48, compressed)];
                        series.append((13, -0.))?;
                        series.append((29, f64::from_bits(1)))?;
                        if labels {
                            series.meta.labels = vec![(b"", b""), (b"label", &long_label)];
                        }
                        if let Some(op) = op {
                            let mut context = Context::new(op)?;
                            context.set_bounds(0, 100);
                            context.append(op, (13, 1.25));
                            context.append(op, (29, -0.));
                            let mut encoded_context = Vec::new();
                            context.encode(&mut encoded_context);
                            assert_eq!(context.encoded_len(), encoded_context.len());
                            series.meta.rules = vec![Rule {
                                dest: b"destination",
                                aggregation: op,
                                width: 100,
                                align: 7,
                                first: 13,
                                state: OpenBucket {
                                    start: Some(0),
                                    valid: true,
                                    context,
                                },
                            }];
                        }
                        match source {
                            1 => series.meta.source = Some(b""),
                            2 => {
                                series.meta.source = Some(b"source");
                                series.meta.latest = Some((1 << 53, f64::INFINITY));
                            }
                            _ => {}
                        }
                        check_capacity(&series)?;
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn encoded_capacity_uses_initialized_chunks_including_imported_tails() -> io::Result<()> {
        for compressed in [false, true] {
            let mut series = TimeSeries::empty();
            series.meta.compressed = compressed;
            series.chunks = vec![Chunk::new(1 << 20, compressed)];
            check_capacity(&series)?;
            assert!(series.encoded_len()? < 256);
            for i in 0..17u64 {
                let mut chunk = Chunk::new(48 + 8 * i, compressed);
                chunk.append_growing((i * 100, i as f64))?;
                chunk.append_growing((i * 100 + 1, -(i as f64)))?;
                if i == 0 {
                    series.chunks.clear();
                }
                series.chunks.push(chunk);
                series.refresh();
                check_capacity(&series)?;
            }

            // Import accepts initialized byte slices shorter than a u64 word
            // boundary. Capacity metadata remains 1 MiB and is not allocated.
            let mut header = [
                1 << 20,
                1,
                0,
                1.25f64.to_bits(),
                99,
                99,
                0,
                1.25f64.to_bits(),
                32,
                32,
            ];
            let data = if compressed {
                vec![0xa5; 7]
            } else {
                header[8] = 0;
                header[9] = 0;
                let mut data = Vec::new();
                data.extend(99u64.to_le_bytes());
                data.extend(1.25f64.to_le_bytes());
                data.extend([0xa5; 3]);
                data
            };
            series.chunks = vec![Chunk::from_parts(compressed, header, Cow::Owned(data))?];
            series.refresh();
            check_capacity(&series)?;
            assert!(series.encoded_len()? < 256);
        }
        Ok(())
    }

    #[test]
    fn capacity_planning_keeps_existing_count_errors_and_header_encoding() -> io::Result<()> {
        let mut series = TimeSeries::empty();
        if let Ok(oversize) = usize::try_from(u64::from(u32::MAX) + 1) {
            series.len = oversize;
            let old = previous_encode(&series).unwrap_err();
            let new = series.encode().unwrap_err();
            assert_eq!(new.kind(), old.kind());
            assert_eq!(new.to_string(), old.to_string());
        }

        series.len = 0;
        series.meta.latest = Some((u64::MAX, f64::NAN));
        check_capacity(&series)?; // latest is encoded only with a source.
        series.last = Some((u64::MAX, f64::NEG_INFINITY));
        check_capacity(&series)?; // The encoder does not validate cached last.
        series.chunks.clear();
        check_capacity(&series)?; // Preserve the encoder's existing behavior.
        Ok(())
    }
}
