use super::{
    Change, Native, NativeBackend, corrupt, invalid,
    packed::{Pack, append, header, take_array, write_header},
};
use std::{
    collections::{BTreeSet, VecDeque},
    io,
    time::{SystemTime, UNIX_EPOCH},
};

mod groups;
mod info;
pub use groups::{
    PendingEntry, PendingRange, PendingSummary, StreamAutoClaim, StreamClaim, StreamClaimOptions,
    StreamClaimPage, StreamClaimTime, StreamDeletePolicy, StreamDelivery,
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
    match value.iter().position(|&b| b == b'-') {
        Some(pos) => Ok((number(&value[..pos])?, number(&value[pos + 1..])?)),
        None => Ok((number(value)?, missing)),
    }
}
fn generated(request: &[u8], last: Id) -> io::Result<Id> {
    let id = if request == b"*" {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        if now > last.0 {
            (now, 0)
        } else if let Some(seq) = last.1.checked_add(1) {
            (last.0, seq)
        } else {
            (last.0.checked_add(1).ok_or_else(stale)?, 0)
        }
    } else if let Some(ms) = request.strip_suffix(b"-*") {
        let ms = number(ms)?;
        (
            ms,
            if ms == last.0 {
                last.1.checked_add(1).ok_or_else(stale)?
            } else {
                0
            },
        )
    } else {
        parse(request, 0)?
    };
    if id == (0, 0) {
        return Err(invalid(
            "ERR The ID specified in XADD must be greater than 0-0",
        ));
    }
    if id <= last {
        return Err(stale());
    }
    Ok(id)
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
    format!("{}-{}", id.0, id.1).into_bytes()
}
fn push_id(out: &mut Vec<u8>, id: Id) {
    out.extend(id.0.to_le_bytes());
    out.extend(id.1.to_le_bytes());
}
#[derive(Clone, Copy, Default)]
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
        .checked_add(6 + 40)
        .ok_or_else(|| invalid("stream too large"))?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).map_err(io::Error::other)?;
    write_header(&mut out, STREAM, count)?;
    meta.write(&mut out);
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
        if count != Some(0) {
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
        if self.pack.count == 0 {
            return None;
        }
        self.pack.count -= 1;
        let item = (|| {
            let id = read_id(&mut self.pack.data)?;
            if id > self.high.0 || (self.high.1 && id == self.high.0) {
                return Ok(None);
            }
            Ok(Some((display(id), stream_fields(self.pack.one()?)?)))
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
impl<B: NativeBackend> Native<B> {
    pub fn xadd(&self, key: &[u8], id: &[u8], fields: &[(&[u8], &[u8])]) -> io::Result<Vec<u8>> {
        if fields.is_empty() {
            return Err(invalid("XADD requires at least one field and value"));
        }
        // The read/modify/write closure decides the ID under the key's lock.
        self.edit(key, |v| {
            let (mut meta, pack) = open(v)?;
            let next = generated(id, meta.last)?;
            meta.last = next;
            meta.added = meta
                .added
                .checked_add(1)
                .ok_or_else(|| invalid("stream too large"))?;
            let count = pack
                .count
                .checked_add(1)
                .ok_or_else(|| invalid("stream too large"))?;
            let mut out = header(STREAM, count)?;
            meta.write(&mut out);
            out.extend_from_slice(pack.data);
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
            groups::suffix(&mut out, groups::split(v)?.1);
            Ok((Change::set(out), display(next)))
        })
    }
    pub fn xlen(&self, key: &[u8]) -> io::Result<usize> {
        self.0.native_read(key, |v| Ok(open(v)?.1.count))?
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
        self.0.native_read(key, |v| {
            let (_, mut pack) = open(v)?;
            if count == Some(0) {
                return Ok(v.is_none().then_some(0));
            }
            if !descending {
                let mut visited = 0;
                for record in StreamRecords::seek(pack, range.low, range.high, count)? {
                    let (id, fields) = record?;
                    visit(&id, fields)?;
                    visited += 1;
                }
                return Ok(Some(visited));
            }

            // The packed records have forward lengths. Retain only the newest
            // matching borrowed slices; do not decode or copy skipped fields.
            let cap = count.unwrap_or(usize::MAX);
            let mut records = VecDeque::new();
            for _ in 0..pack.count {
                let id = read_id(&mut pack.data)?;
                if id > range.high.0 || (range.high.1 && id == range.high.0) {
                    break;
                }
                let record = pack.one()?;
                if id < range.low.0 || (range.low.1 && id == range.low.0) {
                    continue;
                }
                if records.len() == cap {
                    records.pop_front();
                }
                records.try_reserve(1).map_err(io::Error::other)?;
                records.push_back((id, record));
            }
            let visited = records.len();
            for (id, record) in records.into_iter().rev() {
                visit(&display(id), stream_fields(record)?)?;
            }
            Ok(Some(visited))
        })?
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
    /// Nonblocking XREAD over one multi-key snapshot. A stream with no new
    /// entries is omitted. The callback may stop reading a stream early.
    pub fn visit_xread(
        &self,
        keys: &[&[u8]],
        ids: &[&[u8]],
        count: Option<usize>,
        mut visit: impl FnMut(&[u8], StreamRecords<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        if keys.is_empty() || keys.len() != ids.len() {
            return Err(invalid("XREAD requires one ID per key"));
        }
        if keys.len() > crate::MAX_READ_KEYS {
            return Err(invalid("too many read keys"));
        }
        self.0.native_read_many(keys, |values| {
            // Validate all key types and IDs before passing any stream to the visitor.
            let mut streams = smallvec::SmallVec::<[_; 4]>::new();
            for ((&key, &requested), &value) in keys.iter().zip(ids).zip(values) {
                let (last, pack) = open(value)?;
                let after = match requested {
                    b"$" => continue,
                    b"+" => None,
                    b">" => return Err(invalid("ERR The > ID is only valid with XREADGROUP")),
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
        let ids = ids
            .iter()
            .map(|s| parse(s, 0))
            .collect::<io::Result<BTreeSet<_>>>()?;
        self.edit(key, |v| {
            let (meta, pack) = open(v)?;
            let (Some(mut out), removed) = remove_records(meta, pack, |id| ids.contains(&id))?
            else {
                return Ok((Change::Keep, 0));
            };
            groups::suffix(&mut out, groups::split(v)?.1);
            Ok((Change::set(out), removed))
        })
    }
}

// Copy only the retained contiguous spans; field payloads stay opaque.
fn remove_records(
    mut meta: StreamMeta,
    mut pack: Pack<'_>,
    mut remove: impl FnMut(Id) -> bool,
) -> io::Result<(Option<Vec<u8>>, usize)> {
    let original_len = pack.data.len();
    let mut run = pack.data;
    let mut retained = smallvec::SmallVec::<[&[u8]; 4]>::new();
    let mut removed = 0;
    let mut removed_len = 0;
    for _ in 0..pack.count {
        let start = pack.data;
        let id = read_id(&mut pack.data)?;
        pack.one()?;
        if remove(id) {
            meta.max_deleted = meta.max_deleted.max(id);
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
    Ok((Some(out), removed))
}
