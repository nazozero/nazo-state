//! One logical key carries its options, labels and ordered samples through the
//! same update, expiry, checkpoint, and recovery paths as other native types.
use super::{
    Change, Native, NativeBackend, corrupt, invalid,
    packed::{append, take_array},
};
use std::io;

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
    payload: &'a [u8],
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
fn putvar(out: &mut Vec<u8>, mut v: u64) {
    while v >= 128 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
}
fn var(data: &mut &[u8]) -> io::Result<u64> {
    let mut v = 0;
    for shift in (0..64).step_by(7) {
        let [b] = take_array(data)?;
        if shift == 63 && b > 1 {
            return Err(corrupt());
        }
        v |= u64::from(b & 127) << shift;
        if b < 128 {
            return Ok(v);
        }
    }
    Err(corrupt())
}

impl<'a> TimeSeries<'a> {
    fn empty() -> Self {
        Self {
            meta: SeriesMeta::default(),
            len: 0,
            last: None,
            physical_bytes: 0,
            payload: &[],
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
        self.payload.len()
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
                rules.push(Rule {
                    dest: bytes(&mut p)?,
                    aggregation: bytes(&mut p)?,
                    width: read64(&mut p)?,
                    align: read64(&mut p)?,
                    first: read64(&mut p)?,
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
        if len > p.len() / 2 || encoded & 0x3e != 0 {
            return Err(corrupt());
        }
        Ok(Self {
            meta: SeriesMeta {
                retention,
                chunk_size,
                compressed: encoded & 1 != 0,
                duplicate,
                ignore,
                labels,
                rules,
                source,
                latest,
            },
            len,
            last,
            physical_bytes: v.len(),
            payload: p,
        })
    }
    fn with_payload(&self) -> io::Result<Vec<u8>> {
        let mut out = self.header(self.len, self.last, self.payload.len())?;
        out.extend_from_slice(self.payload);
        Ok(out)
    }
    fn append_sample(&self, (t, n): Sample) -> io::Result<Vec<u8>> {
        let mut out = self.header(self.len + 1, Some((t, n)), self.payload.len() + 20)?;
        out.extend_from_slice(self.payload);
        if self.meta.compressed {
            let (p, v) = self.last.unwrap_or((0, 0.));
            putvar(&mut out, t - p);
            putvar(&mut out, n.to_bits() ^ v.to_bits());
        } else {
            out.extend(t.to_le_bytes());
            out.extend(n.to_bits().to_le_bytes());
        }
        Ok(out)
    }
    pub fn cutoff(&self) -> u64 {
        if self.meta.retention == 0 {
            0
        } else {
            self.last
                .map_or(0, |s| s.0.saturating_sub(self.meta.retention))
        }
    }
    pub fn samples(&self) -> impl Iterator<Item = io::Result<Sample>> + 'a {
        let (mut payload, compressed, mut prev, mut bits) =
            (self.payload, self.meta.compressed, 0u64, 0u64);
        (0..self.len).map(move |_| {
            if compressed {
                prev = prev.checked_add(var(&mut payload)?).ok_or_else(corrupt)?;
                bits ^= var(&mut payload)?;
            } else {
                prev = read64(&mut payload)?;
                bits = read64(&mut payload)?;
            }
            Ok((prev, f64::from_bits(bits)))
        })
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
                | (u8::from(meta.source.is_some()) << 6),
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
    fn store(&self, samples: &[Sample]) -> io::Result<Vec<u8>> {
        let meta = &self.meta;
        let mut out = self.header(samples.len(), samples.last().copied(), self.payload.len())?;
        let (mut prev, mut bits) = (0, 0);
        for &(ts, val) in samples {
            let value = val.to_bits();
            if meta.compressed {
                putvar(&mut out, ts - prev);
                putvar(&mut out, value ^ bits);
                prev = ts;
                bits = value;
            } else {
                out.extend(ts.to_le_bytes());
                out.extend(value.to_le_bytes());
            }
        }
        Ok(out)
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
            let samples = view.samples().collect::<io::Result<Vec<_>>>()?;
            view.meta.apply(options)?;
            Ok((Change::set(view.store(&samples)?), ()))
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
            let view=if let Some(data)=v{TimeSeries::open(data).map_err(|err| if err.kind()==io::ErrorKind::InvalidInput {invalid(NOT_SERIES)} else {err})?}
                else if matches!(write,SeriesWrite::Existing){return Err(invalid(NOT_SERIES));}
                else {let mut series=TimeSeries::empty();series.meta.apply(options)?;series};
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
            // A chronological append can reuse the complete encoded prefix.
            if view.last.is_none_or(|s|ts>s.0) && (view.meta.retention==0 ||
                view.len < view.meta.chunk_size as usize/16 || view.samples().next().transpose()?.is_none_or(|s|s.0>=ts.saturating_sub(view.meta.retention))) {
                return Ok((Change::set(view.append_sample((ts,value))?),ts));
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
            // Retain the open chunk for out-of-order edits. Expired complete
            // chunks can be reclaimed on write without changing range results.
            if view.meta.retention!=0 {
                let floor=samples.last().map_or(0,|s|s.0.saturating_sub(view.meta.retention));
                let expired=samples.partition_point(|s|s.0<floor);
                let chunk=(view.meta.chunk_size as usize/16).max(1);
                let remove=expired/chunk*chunk;
                samples.drain(..remove);
            }
            Ok((Change::set(view.store(&samples)?),ts))
        })
    }
    pub fn ts_del(&self, key: &[u8], from: u64, to: u64) -> io::Result<usize> {
        self.ts_edit(key, rules::SampleEdit::Delete(from, to), |v| {
            let view = TimeSeries::open(v.ok_or_else(|| invalid(NO_KEY))?)?;
            let mut samples = view.samples().collect::<io::Result<Vec<_>>>()?;
            let old = samples.len();
            samples.retain(|s| s.0 < from || s.0 > to);
            let n = old - samples.len();
            Ok((
                if n == 0 {
                    Change::Keep
                } else {
                    Change::set(view.store(&samples)?)
                },
                n,
            ))
        })
    }
}
