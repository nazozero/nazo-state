use super::{
    Change, Native, NativeBackend, corrupt, invalid,
    packed::{Pack, append, take_array, write_header},
};
use std::{
    collections::{BTreeSet, VecDeque},
    io,
};

pub(super) mod config;
mod groups;
pub(super) mod idempotency;
mod nodes;
pub use config::StreamConfig;
pub(crate) mod pages;
pub mod persistence;
#[cfg(feature = "persistence")]
pub(super) use groups::TAG as GROUP_TAG;
pub use idempotency::{StreamProducer, StreamProducerInfo};
mod info;
pub use groups::{
    PendingEntry, PendingRange, PendingSummary, StreamAutoClaim, StreamClaim, StreamClaimOptions,
    StreamClaimPage, StreamClaimTime, StreamDeletePolicy, StreamDelivery, StreamNackMode,
};
pub use info::{
    StreamConsumerInfo, StreamFullConsumer, StreamFullGroup, StreamFullGroups, StreamFullInfo,
    StreamFullPending, StreamGroupInfo, StreamInfo,
};

pub type StreamFields = Vec<(Vec<u8>, Vec<u8>)>;
pub type StreamEntry = (Vec<u8>, StreamFields);
/// Borrowed field pairs in insertion order, including repeated field names.
#[derive(Clone, Copy)]
pub struct StreamFieldsRef<'a> {
    record: Pack<'a>,
}
impl StreamFieldsRef<'_> {
    pub fn len(&self) -> usize {
        self.record.count
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
impl<'a> Iterator for StreamFieldsRef<'a> {
    type Item = io::Result<(&'a [u8], &'a [u8])>;
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.record.count == 0 {
            return None;
        }
        self.record.count -= 1;
        let pair = (|| {
            let f = self.record.one()?;
            let v = self.record.one()?;
            if self.record.count == 0 {
                self.record.done()?;
            }
            Ok((f, v))
        })();
        if pair.is_err() {
            self.record.count = 0;
        }
        Some(pair)
    }
}
// The pre-release x/X layout did not carry the XINFO metadata.
const STREAM: u8 = b'y';
// Tag/count, stream metadata, and the unused suffix before any group directory.
pub(super) const HEADER: usize = 6 + 40 + 4;
const MAX_SPARE: usize = 8192;

// Lexicographic integer comparison orders (timestamp, sequence).
type Id = (u64, u64);
fn bad_id() -> io::Error {
    invalid("ERR Invalid stream ID specified as stream command argument")
}
fn stale() -> io::Error {
    invalid("ERR The ID specified in XADD is equal or smaller than the target stream top item")
}
fn number(value: &[u8]) -> io::Result<u64> {
    let value = value.strip_prefix(b"+").unwrap_or(value);
    if !value.iter().all(u8::is_ascii_digit) {
        return Err(bad_id());
    }
    std::str::from_utf8(value)
        .map_err(|_| bad_id())?
        .parse()
        .map_err(|_| bad_id())
}
fn parse(value: &[u8], missing: u64) -> io::Result<Id> {
    if value.len() > 127 {
        return Err(bad_id());
    }
    match value.iter().position(|&b| b == b'-') {
        Some(pos) => Ok((number(&value[..pos])?, number(&value[pos + 1..])?)),
        None => Ok((number(value)?, missing)),
    }
}
#[derive(Clone, Copy)]
enum AppendId {
    Automatic,
    Milliseconds(u64),
    Exact(Id),
}

impl AppendId {
    fn parse(raw: &[u8]) -> io::Result<Self> {
        if raw.len() > 127 {
            return Err(bad_id());
        }
        if raw == b"*" {
            return Ok(Self::Automatic);
        }
        if let Some(milliseconds) = raw.strip_suffix(b"-*") {
            return number(milliseconds).map(Self::Milliseconds);
        }
        let id = parse(raw, 0)?;
        if id == (0, 0) {
            return Err(invalid(
                "ERR The ID specified in XADD must be greater than 0-0",
            ));
        }
        Ok(Self::Exact(id))
    }

    fn generate(self, last: Id, now: u64) -> io::Result<Id> {
        if last == (u64::MAX, u64::MAX) {
            return Err(invalid(
                "ERR The stream has exhausted the last possible ID, unable to add more items",
            ));
        }
        let id = match self {
            Self::Automatic => {
                if now > last.0 {
                    (now, 0)
                } else if let Some(sequence) = last.1.checked_add(1) {
                    (last.0, sequence)
                } else {
                    (last.0 + 1, 0)
                }
            }
            Self::Milliseconds(milliseconds) => (
                milliseconds,
                if milliseconds == last.0 {
                    last.1.checked_add(1).ok_or_else(stale)?
                } else {
                    0
                },
            ),
            Self::Exact(id) => id,
        };
        if id <= last {
            return Err(stale());
        }
        Ok(id)
    }
}

fn bound(value: &[u8], missing: u64) -> io::Result<(Id, bool)> {
    match value {
        b"-" => Ok(((0, 0), false)),
        b"+" => Ok(((u64::MAX, u64::MAX), false)),
        _ => match value.strip_prefix(b"(") {
            Some(v) => Ok((parse(v, missing)?, true)),
            None => Ok((parse(value, missing)?, false)),
        },
    }
}
/// Parsed inclusive or exclusive stream ID bounds; sequence defaults depend on the bound.
#[derive(Clone, Copy)]
pub struct StreamRange {
    low: (Id, bool),
    high: (Id, bool),
}

impl StreamRange {
    pub fn parse(min: &[u8], max: &[u8]) -> io::Result<Self> {
        let low = bound(min, 0)?;
        let high = bound(max, u64::MAX)?;
        if low == ((u64::MAX, u64::MAX), true) {
            return Err(invalid("ERR invalid start ID for the interval"));
        }
        if high == ((0, 0), true) {
            return Err(invalid("ERR invalid end ID for the interval"));
        }
        Ok(Self { low, high })
    }
}

fn stream_fields(mut record: &[u8]) -> io::Result<StreamFieldsRef<'_>> {
    let count = u32::from_le_bytes(take_array(&mut record)?) as usize;
    if count == 0 || count > record.len() / 8 {
        return Err(corrupt());
    }
    Ok(StreamFieldsRef {
        record: Pack {
            count,
            data: record,
        },
    })
}

fn display(id: Id) -> Vec<u8> {
    id_bytes(id, &mut [0; 41]).to_vec()
}

// Two decimal u64 components and the separator. Visitors borrow the stack
// buffer; only callers returning owned IDs need to allocate.
fn id_bytes(id: Id, buf: &mut [u8; 41]) -> &[u8] {
    let mut i = buf.len();
    for mut part in [id.1, id.0] {
        if i < buf.len() {
            i -= 1;
            buf[i] = b'-';
        }
        // Two decimal digits per division; no heap allocation for either ID part.
        const PAIRS: &[u8;200] = b"00010203040506070809101112131415161718192021222324252627282930313233343536373839404142434445464748495051525354555657585960616263646566676869707172737475767778798081828384858687888990919293949596979899";
        while part >= 100 {
            let offset = (part % 100) as usize * 2;
            i -= 2;
            buf[i..i + 2].copy_from_slice(&PAIRS[offset..offset + 2]);
            part /= 100;
        }
        if part < 10 {
            i -= 1;
            buf[i] = b'0' + part as u8;
        } else {
            let offset = part as usize * 2;
            i -= 2;
            buf[i..i + 2].copy_from_slice(&PAIRS[offset..offset + 2]);
        }
    }
    &buf[i..]
}
fn push_id(out: &mut Vec<u8>, id: Id) {
    out.extend(id.0.to_le_bytes());
    out.extend(id.1.to_le_bytes());
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct StreamMeta {
    last: Id,
    added: u64,
    max_deleted: Id,
}

impl StreamMeta {
    fn write(self, out: &mut Vec<u8>) {
        push_id(out, self.last);
        out.extend(self.added.to_le_bytes());
        push_id(out, self.max_deleted);
    }
}

// Reserve the final packed stream once, including the count and last ID.
fn stream_header(count: usize, meta: StreamMeta, records_len: usize) -> io::Result<Vec<u8>> {
    let len = records_len
        .checked_add(HEADER)
        .ok_or_else(|| invalid("stream too large"))?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).map_err(io::Error::other)?;
    write_header(&mut out, STREAM, count)?;
    meta.write(&mut out);
    out.extend(0u32.to_le_bytes());
    Ok(out)
}
fn first_id(records: Pack<'_>) -> io::Result<Id> {
    let mut data = records.data;
    if records.count == 0 {
        Ok((0, 0))
    } else {
        read_id(&mut data)
    }
}

fn empty_stream(config: StreamConfig) -> io::Result<Vec<u8>> {
    let mut out = stream_header(0, StreamMeta::default(), 0)?;
    let start = out.len();
    nodes::finish(&mut out, start)?;
    idempotency::Registry::configured(config).encode(&mut out)?;
    Ok(out)
}

fn read_id(data: &mut &[u8]) -> io::Result<Id> {
    Ok((
        u64::from_le_bytes(take_array(data)?),
        u64::from_le_bytes(take_array(data)?),
    ))
}
fn open(v: Option<&[u8]>) -> io::Result<(StreamMeta, Pack<'_>)> {
    let (v, trailer) = groups::split(v)?;
    let mut pack = Pack::open(
        v,
        if trailer.is_empty() {
            STREAM
        } else {
            groups::TAG
        },
    )?;
    let meta = if v.is_some() {
        StreamMeta {
            last: read_id(&mut pack.data)?,
            added: u64::from_le_bytes(take_array(&mut pack.data)?),
            max_deleted: read_id(&mut pack.data)?,
        }
    } else {
        StreamMeta::default()
    };
    if v.is_some() {
        let spare = u32::from_le_bytes(take_array(&mut pack.data)?) as usize;
        if spare > MAX_SPARE {
            return Err(corrupt());
        }
        pack.data = &pack.data[..pack.data.len().checked_sub(spare).ok_or_else(corrupt)?];
    }
    if meta.added < pack.count as u64 || meta.max_deleted > meta.last {
        return Err(corrupt());
    }
    Ok((meta, pack))
}
/// A range of entries in a borrowed stream snapshot. Fields remain borrowed
/// until the caller chooses to materialize them. IDs are rendered on demand.
pub struct StreamRecords<'a> {
    pack: Pack<'a>,
    high: (Id, bool),
}
impl<'a> StreamRecords<'a> {
    fn seek(
        mut pack: Pack<'a>,
        (lo, exclude): (Id, bool),
        high: (Id, bool),
        count: Option<usize>,
    ) -> io::Result<Self> {
        if count != Some(0) && pack.count != 0 {
            if lo != (0, 0) || exclude {
                let (base, _) = nodes::split(pack.data)?;
                let (body, layout) = nodes::split(base)?;
                let (offset, skipped) = nodes::seek_offset(layout, body.len(), lo, exclude)?;
                if skipped > pack.count {
                    return Err(corrupt());
                }
                pack.data = &body[offset..];
                pack.count -= skipped;
            }
            while pack.count != 0 {
                let mut after = pack.data;
                let id = read_id(&mut after)?;
                if id > lo || (!exclude && id == lo) {
                    break;
                }
                pack.data = after;
                pack.one()?;
                pack.count -= 1;
            }
        }
        pack.count = pack.count.min(count.unwrap_or(usize::MAX));
        Ok(Self { pack, high })
    }

    fn last(mut pack: Pack<'a>) -> io::Result<Self> {
        if pack.count > 1 {
            let (base, _) = nodes::split(pack.data)?;
            let (body, layout) = nodes::split(base)?;
            if let Some(tail) = nodes::peek_last(layout)? {
                let offset = body
                    .len()
                    .checked_sub(tail.body_bytes)
                    .ok_or_else(corrupt)?;
                if tail.live > pack.count {
                    return Err(corrupt());
                }
                pack.data = &body[offset..];
                pack.count = tail.live;
            }
        }
        while pack.count > 1 {
            read_id(&mut pack.data)?;
            pack.one()?;
            pack.count -= 1;
        }
        Ok(Self {
            pack,
            high: ((u64::MAX, u64::MAX), false),
        })
    }
}
impl<'a> Iterator for StreamRecords<'a> {
    type Item = io::Result<(Vec<u8>, StreamFieldsRef<'a>)>;
    fn next(&mut self) -> Option<Self::Item> {
        self.next_raw()
            .map(|row| row.map(|(id, fields)| (display(id), fields)))
    }
}
impl<'a> StreamRecords<'a> {
    pub fn visit(
        mut self,
        mut visit: impl FnMut(&[u8], StreamFieldsRef<'a>) -> io::Result<bool>,
    ) -> io::Result<()> {
        while let Some(row) = self.next_raw() {
            let (id, fields) = row?;
            if !visit(id_bytes(id, &mut [0; 41]), fields)? {
                break;
            }
        }
        Ok(())
    }

    fn next_raw(&mut self) -> Option<io::Result<(Id, StreamFieldsRef<'a>)>> {
        if self.pack.count == 0 {
            return None;
        }
        self.pack.count -= 1;
        let item = (|| {
            let id = read_id(&mut self.pack.data)?;
            if id > self.high.0 || (self.high.1 && id == self.high.0) {
                return Ok(None);
            }
            Ok(Some((id, stream_fields(self.pack.one()?)?)))
        })();
        if !matches!(item, Ok(Some(_))) {
            self.pack.count = 0;
        }
        item.transpose()
    }
}

pub type StreamRead = Vec<(Vec<u8>, Vec<StreamEntry>)>;

fn owned_fields(fields: StreamFieldsRef<'_>) -> io::Result<StreamFields> {
    fields
        .map(|pair| pair.map(|(f, v)| (f.to_vec(), v.to_vec())))
        .collect()
}
#[derive(Clone, Copy)]
pub enum StreamThreshold {
    MaxLen(usize),
    MinId(u64, u64),
}
impl StreamThreshold {
    pub fn min_id(id: &[u8]) -> io::Result<Self> {
        let (ms, seq) = parse(id, 0)?;
        Ok(Self::MinId(ms, seq))
    }
}

#[derive(Clone, Copy)]
pub struct StreamTrim {
    pub threshold: StreamThreshold,
    /// None for exact trimming. Zero permits unlimited approximate work.
    pub approximate_limit: Option<usize>,
}

#[derive(Default)]
pub struct StreamAddOptions<'a> {
    pub no_create: bool,
    pub trim: Option<StreamTrim>,
    pub policy: StreamDeletePolicy,
    pub producer: Option<StreamProducer<'a>>,
}

fn trim(
    value: Option<&[u8]>,
    target: StreamTrim,
    policy: StreamDeletePolicy,
    work: Option<usize>,
) -> io::Result<(Option<Vec<u8>>, usize)> {
    let (meta, records) = open(value)?;
    if records.count == 0
        || matches!(target.threshold, StreamThreshold::MaxLen(max) if max >= records.count)
    {
        return Ok((None, 0));
    }
    let dir = groups::split(value)?.1;
    let mut remaining = work;
    let mut state = if matches!(policy, StreamDeletePolicy::KeepReferences) {
        None
    } else {
        Some(match &mut remaining {
            Some(remaining) => groups::open_directory_with_remaining(dir, remaining)?,
            None => groups::open_directory(dir)?,
        })
    };
    if let Some(limit) = remaining {
        let groups = state.as_ref().map_or(0, |g| g.len());
        if records.count.saturating_mul(groups.saturating_add(1)) > limit {
            return Err(crate::resource_limit("stream trim exceeds work budget"));
        }
    }
    let mut remaining = records.count;
    let mut current = None;
    let mut stopped = false;
    let (mut output, removed) = remove_records(meta, records, false, |id, node| {
        if current != Some(node.last) {
            current = Some(node.last);
            if let Some(limit) = target.approximate_limit {
                let live = node.live;
                let trimmed = records.count - remaining;
                stopped |= limit != 0 && trimmed + live > limit;
                if matches!(policy, StreamDeletePolicy::KeepReferences) {
                    stopped |= match target.threshold {
                        StreamThreshold::MaxLen(len) => remaining.saturating_sub(live) < len,
                        StreamThreshold::MinId(ms, seq) => node.last >= (ms, seq),
                    };
                }
            }
        }
        if stopped
            || match target.threshold {
                StreamThreshold::MaxLen(len) => remaining <= len,
                StreamThreshold::MinId(ms, seq) => id >= (ms, seq),
            }
        {
            return false;
        }
        if let Some(all) = &mut state {
            match policy {
                StreamDeletePolicy::Acked
                    if all
                        .values()
                        .any(|g| g.last < id || g.pending.contains_key(&id)) =>
                {
                    return false;
                }
                StreamDeletePolicy::DeleteReferences => {
                    for g in all.values_mut() {
                        g.pending.remove(&id);
                    }
                }
                _ => {}
            }
        }
        remaining -= 1;
        true
    })?;
    if let Some(out) = &mut output {
        if let Some(all) = state {
            groups::suffix(out, &groups::encode_directory(&all)?);
        } else {
            groups::suffix(out, dir);
        }
    }
    Ok((output, removed))
}

/// One multi-key native read snapshot. Keys and record fields are borrowed
/// for the duration of the projection.
pub struct StreamReadView<'a> {
    keys: &'a [&'a [u8]],
    ids: &'a [&'a [u8]],
    values: &'a [Option<&'a [u8]>],
    count: Option<usize>,
}
impl<'a> StreamReadView<'a> {
    pub fn visit(
        self,
        mut visit: impl FnMut(&'a [u8], StreamRecords<'a>) -> io::Result<()>,
    ) -> io::Result<usize> {
        let Self {
            keys,
            ids,
            values,
            count,
        } = self;
        // Validate all key types and IDs before passing any stream to the visitor.
        let mut streams = smallvec::SmallVec::<[_; 4]>::new();
        for ((&key, &requested), &value) in keys.iter().zip(ids).zip(values) {
            let (last, pack) = open(value)?;
            let after = match requested {
                b"$" => continue,
                b"+" => None,
                b">" => {
                    return Err(invalid(
                        "ERR The > ID can be specified only when calling XREADGROUP using the GROUP <group> <consumer> option.",
                    ));
                }
                _ => Some(parse(requested, 0)?),
            };
            if pack.count != 0 && after.is_none_or(|id| id < last.last) {
                streams.push((key, pack, after));
            }
        }
        let mut served = 0;
        for (key, pack, after) in streams {
            let records = if let Some(id) = after {
                StreamRecords::seek(
                    pack,
                    (id, true),
                    ((u64::MAX, u64::MAX), false),
                    count.filter(|&n| n != 0),
                )?
            } else {
                // '+' ignores COUNT and reads the last surviving entry,
                // even if the last generated ID has since been deleted.
                StreamRecords::last(pack)?
            };
            if records.pack.count != 0 {
                visit(key, records)?;
                served += 1;
            }
        }
        Ok(served)
    }
}

pub struct StreamRangeView<'a> {
    source: super::SetView<'a>,
    range: StreamRange,
    count: Option<usize>,
    descending: bool,
}
impl<'a> StreamRangeView<'a> {
    pub fn visit(
        self,
        mut visit: impl FnMut(&[u8], StreamFieldsRef<'a>) -> io::Result<()>,
    ) -> io::Result<Option<usize>> {
        let Self {
            source,
            range,
            count,
            descending,
        } = self;
        let v = match source {
            super::SetView::Stream(x) => return x.range(range, count, descending, &mut visit),
            super::SetView::Bytes(b) => b,
            _ => return Err(super::wrong_type()),
        };
        let (_, pack) = open(v)?;
        if count == Some(0) {
            return Ok(v.is_none().then_some(0));
        }
        if !descending {
            let mut visited = 0;
            let mut records = StreamRecords::seek(pack, range.low, range.high, count)?;
            while let Some(record) = records.next_raw() {
                let (id, fields) = record?;
                visit(id_bytes(id, &mut [0; 41]), fields)?;
                visited += 1;
            }
            return Ok(Some(visited));
        }

        // Walk the node directory backward using each node's physical byte
        // span so tail XREVRANGE never scans unrelated earlier nodes.
        let cap = count.unwrap_or(usize::MAX);
        if pack.count == 0 {
            return Ok(Some(0));
        }
        let (base, _) = nodes::split(pack.data)?;
        let (body, layout) = nodes::split(base)?;
        let mut visited = 0usize;
        let mut node_end = layout.len();
        let mut body_end = body.len();
        let mut node_records = smallvec::SmallVec::<[(Id, &[u8]); 64]>::new();
        while node_end != 0 && visited < cap {
            let span = nodes::peek_backward(layout, node_end)?;
            let body_start = body_end.checked_sub(span.body_bytes).ok_or_else(corrupt)?;
            node_end = span.pos;
            if span.last < range.low.0 || (range.low.1 && span.last == range.low.0) {
                break;
            }
            if span.first > range.high.0 || (range.high.1 && span.first == range.high.0) {
                body_end = body_start;
                continue;
            }
            node_records.clear();
            let mut slice = Pack {
                count: span.live,
                data: &body[body_start..body_end],
            };
            for _ in 0..span.live {
                let id = read_id(&mut slice.data)?;
                if id > range.high.0 || (range.high.1 && id == range.high.0) {
                    break;
                }
                let record = slice.one()?;
                if id < range.low.0 || (range.low.1 && id == range.low.0) {
                    continue;
                }
                node_records.push((id, record));
            }
            for &(id, record) in node_records.iter().rev() {
                visit(id_bytes(id, &mut [0; 41]), stream_fields(record)?)?;
                visited += 1;
                if visited == cap {
                    break;
                }
            }
            body_end = body_start;
        }
        Ok(Some(visited))
    }
}

impl<B: NativeBackend> Native<B> {
    pub fn xadd(&self, key: &[u8], id: &[u8], fields: &[(&[u8], &[u8])]) -> io::Result<Vec<u8>> {
        self.xadd_options(key, id, fields, StreamAddOptions::default())?
            .ok_or_else(corrupt)
    }
    pub fn xtrim(
        &self,
        key: &[u8],
        target: StreamTrim,
        policy: StreamDeletePolicy,
    ) -> io::Result<usize> {
        let mut count = 0;
        if matches!(policy, StreamDeletePolicy::KeepReferences)
            && let Some(store) = self.0.native_set_store()
            && let Some(r) = store.edit_stream(
                key,
                &mut pages::StreamEdit {
                    trim: Some((target, &mut count)),
                    action: pages::Action::Resolve(&mut |_| Ok(Vec::new())),
                },
            )
        {
            return r.map(|_| count);
        }
        self.trim_rows(key, target, policy, None)
    }

    pub fn xtrim_with_budget(
        &self,
        key: &[u8],
        target: StreamTrim,
        policy: StreamDeletePolicy,
        work: usize,
    ) -> io::Result<usize> {
        self.trim_rows(key, target, policy, Some(work))
    }

    fn trim_rows(
        &self,
        key: &[u8],
        target: StreamTrim,
        policy: StreamDeletePolicy,
        work: Option<usize>,
    ) -> io::Result<usize> {
        self.edit(key, |v| {
            let (out, removed) = trim(v, target, policy, work)?;
            Ok((out.map_or(Change::Keep, Change::set), removed))
        })
    }
    #[inline]
    pub fn xadd_options(
        &self,
        key: &[u8],
        id: &[u8],
        fields: &[(&[u8], &[u8])],
        options: StreamAddOptions<'_>,
    ) -> io::Result<Option<Vec<u8>>> {
        self.xadd_options_impl(key, id, fields, options, None)
    }

    /// Limit the producer and group-directory work of one atomic append. The
    /// same decoder spends the supplied work only when it visits those records.
    pub fn xadd_with_directory_work_limit(
        &self,
        key: &[u8],
        id: &[u8],
        fields: &[(&[u8], &[u8])],
        options: StreamAddOptions<'_>,
        work: usize,
    ) -> io::Result<Option<Vec<u8>>> {
        self.xadd_options_impl(key, id, fields, options, Some(work))
    }

    fn xadd_options_impl(
        &self,
        key: &[u8],
        id: &[u8],
        fields: &[(&[u8], &[u8])],
        options: StreamAddOptions<'_>,
        mut work: Option<usize>,
    ) -> io::Result<Option<Vec<u8>>> {
        if fields.is_empty() {
            return Err(invalid("XADD requires at least one field and value"));
        }
        let request = AppendId::parse(id)?;
        if options.producer.is_some() && !matches!(request, AppendId::Automatic) {
            return Err(invalid(
                "ERR syntax error, IDMP/IDMPAUTO can be used only with auto-generated IDs",
            ));
        }
        let now = if matches!(request, AppendId::Automatic) || options.producer.is_some() {
            self.0.native_time_millis()
        } else {
            0
        };
        let config = self.0.native_stream_config();
        let mut trimmed = 0;
        if (options.trim.is_none() || matches!(options.policy, StreamDeletePolicy::KeepReferences))
            && let Some(store) = self.0.native_set_store()
        {
            let mut result = None;
            if let Some(r) = store.edit_stream(
                key,
                &mut pages::StreamEdit {
                    trim: options.trim.map(|t| (t, &mut trimmed)),
                    action: pages::Action::Resolve(&mut |view| {
                        let token = options.producer.map(|p| p.token(fields)).transpose()?;
                        let mut registry = None;
                        if let Some((producer, token)) = options.producer.zip(token.as_deref()) {
                            let mut state = idempotency::Registry::decode_with_work(
                                view.registry(),
                                &mut work,
                            )?;
                            if let Some(old) = state.lookup(producer.producer, token) {
                                state.duplicates = state.duplicates.saturating_add(1);
                                result = Some(display(old));
                                let mut log = Vec::new();
                                pages::registry_log(&mut log, &state)?;
                                return Ok(log);
                            }
                            registry = Some((state, producer.producer, token));
                        }
                        let next = request.generate(view.last(), now)?;
                        result = Some(display(next));
                        let mut log = pages::addition(next, fields, config)?;
                        if let Some((mut state, producer, token)) = registry {
                            state.insert(producer, token, next);
                            pages::registry_log(&mut log, &state)?;
                        }
                        Ok(log)
                    }),
                },
            ) {
                return r.map(|_| result);
            }
        }
        // The read/modify/write closure decides the ID under the key's lock.
        self.edit_bytes(key, super::WriteIntent::All, |v| {
            let (mut meta, pack) = open(v)?;
            if options.no_create && v.is_none() {
                return Ok((Change::Keep.into(), None));
            }
            let (base, raw_registry) = nodes::split(pack.data)?;
            let token = options.producer.map(|p| p.token(fields)).transpose()?;
            let mut registry = None;
            if let Some((producer, token)) = options.producer.zip(token.as_deref()) {
                let mut state = if v.is_none() {
                    idempotency::Registry::configured(config)
                } else {
                    idempotency::Registry::decode_with_work(raw_registry, &mut work)?
                };
                if let Some(old) = state.lookup(producer.producer, token) {
                    state.duplicates = state.duplicates.saturating_add(1);
                    let out = idempotency::replace(meta, pack, groups::split(v)?.1, &state)?;
                    return Ok((Change::set(out).into(), Some(display(old))));
                }
                registry = Some((state, producer.producer, token));
            }
            let next = request.generate(meta.last, now)?;
            let payload = fields
                .iter()
                .try_fold(0_usize, |length, (field, value)| {
                    length.checked_add(field.len())?.checked_add(value.len())
                })
                .filter(|length| *length <= 1 << 30)
                .ok_or_else(|| invalid("ERR Elements are too large to be stored"))?;
            meta.last = next;
            meta.added = meta.added.saturating_add(1).min(i64::MAX as u64);
            let count = pack
                .count
                .checked_add(1)
                .ok_or_else(|| invalid("stream too large"))?;
            let (body, layout) = nodes::split(base)?;
            // Reuse the encoded extent as a size estimate, including the
            // directory and groups. A new tail node can still grow the buffer.
            let record_size = 24 + 8 * fields.len() + payload;
            let (.., groups) = groups::split(v)?;
            // The live record prefix is immutable on append. Prepare just the
            // new record and trailing directory when the row has room. The
            // same checked byte edit is used for publication and replay.
            let growable = body.len() >= 4096
                && options.trim.is_none()
                && options.producer.is_none()
                && groups.is_empty();
            let spare = if growable {
                (body.len() / 16).min(MAX_SPARE)
            } else {
                0
            };
            let physical = v.map_or(0, |row| row.len());
            let available = physical.saturating_sub(HEADER + pack.data.len());
            let partial = growable && available >= record_size;
            let prefix = if partial { 0 } else { body.len() };
            let mut out = stream_header(
                count,
                meta,
                pack.data.len() - body.len()
                    + prefix
                    + record_size
                    + groups.len()
                    + 4
                    + if partial { 0 } else { spare },
            )?;
            if !partial {
                out.extend_from_slice(body);
            }
            let record_start = out.len();
            push_id(&mut out, next);
            // A length prefix for the entire record permits range scans to skip
            // unrelated entries without traversing or decoding their fields.
            let len_at = out.len();
            out.extend([0u8; 4]);
            let field_count =
                u32::try_from(fields.len()).map_err(|_| invalid("stream record too large"))?;
            out.extend(field_count.to_le_bytes());
            for &(f, v) in fields {
                append(&mut out, f)?;
                append(&mut out, v)?;
            }
            let len = u32::try_from(out.len() - len_at - 4)
                .map_err(|_| invalid("stream record too large"))?;
            out[len_at..len_at + 4].copy_from_slice(&len.to_le_bytes());
            let record_bytes = out.len() - record_start;
            nodes::append_node(
                &mut out,
                layout,
                next,
                fields,
                config,
                payload,
                record_bytes,
            )?;
            if let Some((mut state, producer, token)) = registry {
                state.insert(producer, token, next);
                state.encode(&mut out)?;
            } else if v.is_none() && (config.idmp_duration != 100 || config.idmp_max_size != 100) {
                idempotency::Registry::configured(config).encode(&mut out)?;
            } else {
                let start = out.len();
                out.extend_from_slice(raw_registry);
                nodes::finish(&mut out, start)?;
            }
            if partial {
                let used = body.len() + out.len();
                if let Some(left) = physical.checked_sub(used) {
                    out[HEADER - 4..HEADER].copy_from_slice(&(left as u32).to_le_bytes());
                    let mut patch = crate::BytePatch::new(physical);
                    patch.replace(0, &out[..HEADER])?;
                    patch.replace(HEADER + body.len(), &out[HEADER..])?;
                    return Ok((crate::ByteEdit::Patch(patch), Some(display(next))));
                }
                // A new directory node can exhaust the remaining space.
                let tail = out;
                out = stream_header(count, meta, body.len() + tail.len() - HEADER + spare)?;
                out.extend_from_slice(body);
                out.extend_from_slice(&tail[HEADER..]);
            }
            if spare != 0 {
                out[HEADER - 4..HEADER].copy_from_slice(&(spare as u32).to_le_bytes());
                out.resize(out.len() + spare, 0);
            }
            groups::suffix(&mut out, groups);
            if let Some(target) = options.trim {
                let group_trim_work =
                    if matches!(options.policy, StreamDeletePolicy::KeepReferences) {
                        None
                    } else {
                        work
                    };
                if let (Some(trimmed), _) =
                    trim(Some(&out), target, options.policy, group_trim_work)?
                {
                    out = trimmed;
                }
            }
            Ok((Change::set(out).into(), Some(display(next))))
        })
    }
    #[inline]
    pub fn xcfgset(
        &self,
        key: &[u8],
        duration: Option<u64>,
        max_size: Option<usize>,
    ) -> io::Result<()> {
        self.xcfgset_with_work_limit(key, duration, max_size, None)
    }

    /// Change the producer configuration without materializing mappings that
    /// are about to be discarded. The optional bound applies to validation.
    pub fn xcfgset_with_work_limit(
        &self,
        key: &[u8],
        duration: Option<u64>,
        max_size: Option<usize>,
        work: Option<usize>,
    ) -> io::Result<()> {
        self.edit(key, |v| {
            let (meta, pack) = open(Some(v.ok_or_else(|| invalid("ERR no such key"))?))?;
            if duration.is_none() && max_size.is_none() {
                return Err(invalid("ERR At least one parameter must be specified"));
            }
            if duration.is_some_and(|n| !(1..=86400).contains(&n)) {
                return Err(invalid(
                    "ERR IDMP-DURATION must be between 1 and 86400 seconds",
                ));
            }
            if max_size.is_some_and(|n| !(1..=10000).contains(&n)) {
                return Err(invalid(
                    "ERR IDMP-MAXSIZE must be between 1 and 10000 entries",
                ));
            }
            let info = idempotency::Registry::information(nodes::split(pack.data)?.1, work)?;
            let duration = duration.unwrap_or(info.duration);
            let size = max_size.unwrap_or(info.max_size);
            if duration == info.duration && size == info.max_size {
                return Ok((Change::Keep, ()));
            }
            let mut registry = idempotency::Registry::configured(StreamConfig {
                idmp_duration: duration,
                idmp_max_size: size,
                ..Default::default()
            });
            registry.added = info.added;
            registry.duplicates = info.duplicates;
            Ok((
                Change::set(idempotency::replace(
                    meta,
                    pack,
                    groups::split(v)?.1,
                    &registry,
                )?),
                (),
            ))
        })
    }
    pub fn xidmprecord(
        &self,
        key: &[u8],
        producer: &[u8],
        token: &[u8],
        id: &[u8],
    ) -> io::Result<()> {
        self.xidmprecord_with_budget(key, producer, token, id, None)
    }
    pub fn xidmprecord_with_budget(
        &self,
        key: &[u8],
        producer: &[u8],
        token: &[u8],
        id: &[u8],
        work: Option<usize>,
    ) -> io::Result<()> {
        let id = parse(id, 0)?;
        if producer.is_empty() {
            return Err(invalid("ERR producer ID must be non-empty"));
        }
        if token.is_empty() {
            return Err(invalid("ERR idempotent ID must be non-empty"));
        }
        self.edit(key, |v| {
            let (meta, pack) = open(Some(v.ok_or_else(|| invalid("ERR no such key"))?))?;
            let remaining = work
                .map(|limit| {
                    limit.checked_sub(pack.count).ok_or_else(|| {
                        crate::resource_limit("stream record lookup exceeds work budget")
                    })
                })
                .transpose()?;
            let mut cursor = pack;
            if groups::fields_at(&mut cursor, id)?.is_none() {
                return Err(invalid("ERR No such message in stream"));
            }
            let raw = nodes::split(pack.data)?.1;
            let mut registry = match remaining {
                Some(mut remaining) => {
                    idempotency::Registry::decode_with_remaining(raw, &mut remaining)?
                }
                None => idempotency::Registry::decode(raw)?,
            };
            if let Some(old) = registry.lookup(producer, token) {
                return if old == id {
                    Ok((Change::Keep, ()))
                } else {
                    Err(invalid(
                        "ERR IID already exists for this producer with a different stream ID",
                    ))
                };
            }
            registry.insert(producer, token, id);
            Ok((
                Change::set(idempotency::replace(
                    meta,
                    pack,
                    groups::split(v)?.1,
                    &registry,
                )?),
                (),
            ))
        })
    }
    pub fn xsetid(
        &self,
        key: &[u8],
        last: &[u8],
        entries_added: Option<u64>,
        max_deleted: Option<&[u8]>,
    ) -> io::Result<()> {
        self.xsetid_with_budget(key, last, entries_added, max_deleted, None)
    }

    pub fn xsetid_with_budget(
        &self,
        key: &[u8],
        last: &[u8],
        entries_added: Option<u64>,
        max_deleted: Option<&[u8]>,
        work: Option<usize>,
    ) -> io::Result<()> {
        let last = parse(last, 0)?;
        let deleted = max_deleted
            .map(|id| parse(id, 0))
            .transpose()?
            .unwrap_or_default();
        if deleted > last {
            return Err(invalid(
                "ERR The ID specified in XSETID is smaller than the provided max_deleted_entry_id",
            ));
        }
        self.edit(key, |v| {
            let (mut meta, records) = open(Some(v.ok_or_else(|| invalid("ERR no such key"))?))?;
            if last < meta.max_deleted {
                return Err(invalid(
                    "ERR The ID specified in XSETID is smaller than current max_deleted_entry_id",
                ));
            }
            if let Some((top, _)) = StreamRecords::last(records)?.next().transpose()?
                && last < parse(&top, 0)?
            {
                return Err(invalid(
                    "ERR The ID specified in XSETID is smaller than the target stream top item",
                ));
            }
            if entries_added.is_some_and(|n| n < records.count as u64) {
                return Err(invalid(
                    "ERR The entries_added specified in XSETID is smaller than the target stream length",
                ));
            }

            let mut directory = groups::open_directory_with_work(groups::split(v)?.1, work)?;
            if work.is_some() {
                groups::check_work(&directory, work, records.count)?;
            }
            if let Some(added) = entries_added {
                meta.added = added;
                for group in directory.values_mut() {
                    group.entries_read = group.entries_read.map(|n| n.min(added));
                }
            }
            meta.last = last;
            if deleted != (0, 0) {
                meta.max_deleted = deleted;
            }

            let mut out = stream_header(records.count, meta, records.data.len())?;
            out.extend_from_slice(records.data);
            groups::suffix(&mut out, &groups::encode_directory(&directory)?);
            Ok((Change::set(out), ()))
        })
    }
    pub fn xlen(&self, key: &[u8]) -> io::Result<usize> {
        self.0.native_set_read(key, |v| match v {
            super::SetView::Stream(x) => Ok(x.count()),
            super::SetView::Bytes(b) => Ok(open(b)?.1.count),
            _ => Err(super::wrong_type()),
        })
    }
    pub fn visit_xrange(
        &self,
        key: &[u8],
        min: &[u8],
        max: &[u8],
        count: Option<usize>,
        visit: impl FnMut(&[u8], StreamFieldsRef<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        Ok(self
            .visit_stream_range(key, StreamRange::parse(min, max)?, count, false, visit)?
            .unwrap_or(0))
    }

    /// Visit matching entries from a single snapshot without copying their field values.
    /// A zero limit on an existing stream returns None (distinct from a missing stream).
    pub fn visit_stream_range(
        &self,
        key: &[u8],
        range: StreamRange,
        count: Option<usize>,
        descending: bool,
        mut visit: impl FnMut(&[u8], StreamFieldsRef<'_>) -> io::Result<()>,
    ) -> io::Result<Option<usize>> {
        self.with_stream_range(key, range, count, descending, |view| view.visit(&mut visit))
    }

    /// Project a range while the native read guard is held. All field slices
    /// borrowed from the view remain valid until the projection returns.
    pub fn with_stream_range<R>(
        &self,
        key: &[u8],
        range: StreamRange,
        count: Option<usize>,
        descending: bool,
        mut project: impl FnMut(StreamRangeView<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0.native_set_read(key, |source| {
            project(StreamRangeView {
                source,
                range,
                count,
                descending,
            })
        })
    }

    pub fn xrange(
        &self,
        key: &[u8],
        min: &[u8],
        max: &[u8],
        count: Option<usize>,
    ) -> io::Result<Vec<StreamEntry>> {
        let mut entries = Vec::new();
        self.visit_xrange(key, min, max, count, |id, fields| {
            entries.push((id.to_vec(), owned_fields(fields)?));
            Ok(())
        })?;
        Ok(entries)
    }
    /// Freeze each '$' once at entry into a blocking XREAD.
    pub fn xread_cursors(&self, keys: &[&[u8]], ids: &[&[u8]]) -> io::Result<Vec<Vec<u8>>> {
        if keys.len() != ids.len() {
            return Err(invalid("XREAD requires one ID per key"));
        }
        self.0.native_read_many(keys, |values| {
            ids.iter()
                .zip(values)
                .map(|(&id, &value)| {
                    let (meta, _) = open(value)?;
                    if id == b"$" {
                        Ok(display(meta.last))
                    } else if id == b"+" {
                        Ok(id.to_vec())
                    } else {
                        parse(id, 0)?;
                        Ok(id.to_vec())
                    }
                })
                .collect()
        })?
    }
    /// Nonblocking XREAD over one multi-key snapshot. A stream with no new
    /// entries is omitted. The callback may stop reading a stream early.
    pub fn visit_xread(
        &self,
        keys: &[&[u8]],
        ids: &[&[u8]],
        count: Option<usize>,
        mut visit: impl FnMut(&[u8], StreamRecords<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.with_xread(keys, ids, count, |view| view.visit(&mut visit))
    }

    pub fn with_xread<R>(
        &self,
        keys: &[&[u8]],
        ids: &[&[u8]],
        count: Option<usize>,
        project: impl FnOnce(StreamReadView<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        if keys.is_empty() || keys.len() != ids.len() {
            return Err(invalid("XREAD requires one ID per key"));
        }
        self.0.native_read_many(keys, |values| {
            project(StreamReadView {
                keys,
                ids,
                values,
                count,
            })
        })?
    }
    pub fn xread(&self, keys: &[&[u8]], ids: &[&[u8]]) -> io::Result<StreamRead> {
        self.xread_options(keys, ids, None)
    }
    pub fn xread_options(
        &self,
        keys: &[&[u8]],
        ids: &[&[u8]],
        count: Option<usize>,
    ) -> io::Result<StreamRead> {
        let mut out = Vec::new();
        self.visit_xread(keys, ids, count, |key, records| {
            let entries = records
                .map(|record| {
                    let (id, fields) = record?;
                    Ok((id, owned_fields(fields)?))
                })
                .collect::<io::Result<_>>()?;
            out.push((key.to_vec(), entries));
            Ok(())
        })?;
        Ok(out)
    }
    /// Removing the last record preserves the last generated ID and the stream key.
    pub fn xdel(&self, key: &[u8], ids: &[&[u8]]) -> io::Result<usize> {
        if ids.is_empty() {
            return Err(invalid("XDEL requires at least one ID"));
        }
        let mut targets = smallvec::SmallVec::<[Id; 8]>::with_capacity(ids.len());
        for s in ids {
            targets.push(parse(s, 0)?);
        }
        if targets.len() > 1 {
            targets.sort_unstable();
            targets.dedup();
        }
        let mut removed = 0;
        if let Some(store) = self.0.native_set_store()
            && let Some(r) = store.edit_stream(
                key,
                &mut pages::StreamEdit {
                    action: pages::Action::Delete(&targets, &mut removed),
                    trim: None,
                },
            )
        {
            return r.map(|_| removed);
        }
        self.edit(key, |v| {
            let (meta, pack) = open(v)?;
            let dir = groups::split(v)?.1;
            let (Some(mut out), removed) = remove_sorted_ids(meta, pack, &targets, dir.len())?
            else {
                return Ok((Change::Keep, 0));
            };
            groups::suffix(&mut out, dir);
            Ok((Change::set(out), removed))
        })
    }
}

/// Position-invariant XDEL: addresses only the stream nodes overlapping
/// `targets` via each node's physical `body_bytes` span, copying all untouched
/// body and directory bytes verbatim.
fn remove_sorted_ids(
    mut meta: StreamMeta,
    pack: Pack<'_>,
    targets: &[Id],
    groups_len: usize,
) -> io::Result<(Option<Vec<u8>>, usize)> {
    if pack.count == 0 || targets.is_empty() || targets[0] > meta.last {
        return Ok((None, 0));
    }
    let (base, registry) = nodes::split(pack.data)?;
    let (body, layout) = nodes::split(base)?;
    let mut target_idx = 0usize;
    let (mut pos, mut body_pos) = if let Some(tail) = nodes::peek_last(layout)?
        && targets[0] >= tail.first
    {
        let start = body
            .len()
            .checked_sub(tail.body_bytes)
            .ok_or_else(corrupt)?;
        (tail.pos, start)
    } else {
        (0, 0)
    };
    let mut body_run_start = 0usize;
    let mut retained_body = smallvec::SmallVec::<[&[u8]; 4]>::new();
    let mut layout_prefix = 0usize;
    let mut layout_parts = smallvec::SmallVec::<[(bool, usize, usize); 4]>::new();
    let mut patched_nodes = Vec::new();
    let mut node_removed = smallvec::SmallVec::<[&[u8]; 4]>::new();
    let mut removed = 0usize;
    let mut removed_len = 0usize;
    let mut layout_out_len = 0usize;

    while target_idx < targets.len() && pos < layout.len() {
        let span = nodes::peek_forward(layout, pos)?;
        let node_end = body_pos
            .checked_add(span.body_bytes)
            .filter(|&end| end <= body.len())
            .ok_or_else(corrupt)?;
        while target_idx < targets.len() && targets[target_idx] < span.first {
            target_idx += 1;
        }
        if target_idx == targets.len() {
            break;
        }
        if targets[target_idx] > span.last {
            body_pos = node_end;
            pos = span.next_pos;
            continue;
        }

        // Only scan the records inside this overlapping node.
        node_removed.clear();
        let mut cursor = Pack {
            count: span.live,
            data: &body[body_pos..node_end],
        };
        let mut rec_offset = body_pos;
        for _ in 0..span.live {
            let start = cursor.data;
            let id = read_id(&mut cursor.data)?;
            while target_idx < targets.len() && targets[target_idx] < id {
                target_idx += 1;
            }
            if target_idx == targets.len() || targets[target_idx] > span.last {
                break;
            }
            cursor.one()?;
            let rec_len = start.len() - cursor.data.len();
            if targets[target_idx] == id {
                node_removed.push(&start[..rec_len]);
                meta.max_deleted = meta.max_deleted.max(id);
                if body_run_start < rec_offset {
                    retained_body.push(&body[body_run_start..rec_offset]);
                }
                body_run_start = rec_offset + rec_len;
                removed += 1;
                removed_len += rec_len;
                target_idx += 1;
            }
            rec_offset += rec_len;
        }
        if !node_removed.is_empty() {
            if layout_prefix < span.pos {
                layout_parts.push((false, layout_prefix, span.pos));
                layout_out_len += span.pos - layout_prefix;
            }
            let mut slice = &layout[span.pos..span.next_pos];
            let mut node = nodes::Node::decode(&mut slice)?;
            for &rec in &node_removed {
                node.remove(rec)?;
            }
            if node.live != 0 {
                let pstart = patched_nodes.len();
                node.write(&mut patched_nodes)?;
                let pend = patched_nodes.len();
                layout_parts.push((true, pstart, pend));
                layout_out_len += pend - pstart;
            }
            layout_prefix = span.next_pos;
        }
        body_pos = node_end;
        pos = span.next_pos;
    }
    if removed == 0 {
        return Ok((None, 0));
    }
    let layout_tail = &layout[layout_prefix..];
    layout_out_len += layout_tail.len();
    let body_out_len = body.len() - removed_len;
    let total_reserve = body_out_len
        .saturating_add(layout_out_len)
        .saturating_add(registry.len())
        .saturating_add(groups_len)
        .saturating_add(16);
    let mut out = stream_header(pack.count - removed, meta, total_reserve)?;
    for span in retained_body {
        out.extend_from_slice(span);
    }
    out.extend_from_slice(&body[body_run_start..]);
    let layout_start = out.len();
    for (is_patched, s, e) in layout_parts {
        if is_patched {
            out.extend_from_slice(&patched_nodes[s..e]);
        } else {
            out.extend_from_slice(&layout[s..e]);
        }
    }
    out.extend_from_slice(layout_tail);
    nodes::finish(&mut out, layout_start)?;
    let reg_start = out.len();
    out.extend_from_slice(registry);
    nodes::finish(&mut out, reg_start)?;
    Ok((Some(out), removed))
}

// Copy only the retained contiguous spans; field payloads stay opaque.
fn remove_records(
    mut meta: StreamMeta,
    mut pack: Pack<'_>,
    mark_deleted: bool,
    mut remove: impl FnMut(Id, &nodes::Node<'_>) -> bool,
) -> io::Result<(Option<Vec<u8>>, usize)> {
    let (base, registry) = nodes::split(pack.data)?;
    let (body, layout) = nodes::split(base)?;
    pack.data = body;
    let mut nodes = nodes::decode(layout)?;
    let mut current = 0;
    let original_len = pack.data.len();
    let mut run = pack.data;
    let mut retained = smallvec::SmallVec::<[&[u8]; 4]>::new();
    let mut removed = 0;
    let mut removed_len = 0;
    for _ in 0..pack.count {
        let start = pack.data;
        let id = read_id(&mut pack.data)?;
        pack.one()?;
        while nodes.get(current).is_some_and(|n| n.last < id) {
            current += 1;
        }
        let node = nodes.get_mut(current).ok_or_else(corrupt)?;
        if remove(id, node) {
            node.remove(&start[..start.len() - pack.data.len()])?;
            if mark_deleted {
                meta.max_deleted = meta.max_deleted.max(id);
            }
            let keep = run.len() - start.len();
            if keep != 0 {
                retained.push(&run[..keep]);
            }
            removed += 1;
            removed_len += start.len() - pack.data.len();
            run = pack.data;
        }
    }
    if removed == 0 {
        return Ok((None, 0));
    }
    let mut out = stream_header(
        pack.count - removed,
        meta,
        original_len - pack.data.len() - removed_len,
    )?;
    for span in retained {
        out.extend_from_slice(span);
    }
    out.extend_from_slice(&run[..run.len() - pack.data.len()]);
    nodes::write_live(&mut out, &nodes)?;
    let start = out.len();
    out.extend_from_slice(registry);
    nodes::finish(&mut out, start)?;
    Ok((Some(out), removed))
}
