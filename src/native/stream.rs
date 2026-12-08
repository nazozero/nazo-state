use super::{
    Change, Native, NativeBackend, corrupt, invalid,
    packed::{Pack, append, header, take_array},
};
use std::{
    collections::BTreeSet,
    io,
    time::{SystemTime, UNIX_EPOCH},
};

pub type StreamFields = Vec<(Vec<u8>, Vec<u8>)>;
pub type StreamEntry = (Vec<u8>, StreamFields);
/// Borrowed field pairs in insertion order, including repeated field names.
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
const STREAM: u8 = b'x';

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
fn display(id: Id) -> Vec<u8> {
    format!("{}-{}", id.0, id.1).into_bytes()
}
fn push_id(out: &mut Vec<u8>, id: Id) {
    out.extend(id.0.to_le_bytes());
    out.extend(id.1.to_le_bytes());
}
fn read_id(data: &mut &[u8]) -> io::Result<Id> {
    Ok((
        u64::from_le_bytes(take_array(data)?),
        u64::from_le_bytes(take_array(data)?),
    ))
}
fn open(v: Option<&[u8]>) -> io::Result<(Id, Pack<'_>)> {
    let mut pack = Pack::open(v, STREAM)?;
    let last = if v.is_some() {
        read_id(&mut pack.data)?
    } else {
        (0, 0)
    };
    Ok((last, pack))
}
impl<B: NativeBackend> Native<B> {
    pub fn xadd(&self, key: &[u8], id: &[u8], fields: &[(&[u8], &[u8])]) -> io::Result<Vec<u8>> {
        if fields.is_empty() {
            return Err(invalid("XADD requires at least one field and value"));
        }
        // The read/modify/write closure decides the ID under the key's lock.
        self.edit(key, |v| {
            let (last, pack) = open(v)?;
            let next = generated(id, last)?;
            let count = pack
                .count
                .checked_add(1)
                .ok_or_else(|| invalid("stream too large"))?;
            let mut out = header(STREAM, count)?;
            push_id(&mut out, next);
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
            Ok((Change::set(out), display(next)))
        })
    }
    pub fn xlen(&self, key: &[u8]) -> io::Result<usize> {
        self.0
            .native_read(key, |v| Ok(Pack::open(v, STREAM)?.count))?
    }
    pub fn visit_xrange(
        &self,
        key: &[u8],
        min: &[u8],
        max: &[u8],
        count: Option<usize>,
        mut visit: impl FnMut(&[u8], StreamFieldsRef<'_>) -> io::Result<()>,
    ) -> io::Result<usize> {
        let (lo, exclude_lo) = bound(min, 0)?;
        let (hi, exclude_hi) = bound(max, u64::MAX)?;
        if exclude_lo && lo == (u64::MAX, u64::MAX) {
            return Err(invalid("ERR invalid start ID for the interval"));
        }
        if exclude_hi && hi == (0, 0) {
            return Err(invalid("ERR invalid end ID for the interval"));
        }
        self.0.native_read(key, |v| {
            let (_, mut pack) = open(v)?;
            let mut visited = 0;
            for _ in 0..pack.count {
                if Some(visited) == count {
                    break;
                }
                let id = read_id(&mut pack.data)?;
                if id > hi || (exclude_hi && id == hi) {
                    break;
                }
                let mut record = pack.one()?;
                if id < lo || (exclude_lo && id == lo) {
                    continue;
                }
                let field_count = u32::from_le_bytes(take_array(&mut record)?) as usize;
                if field_count == 0 || field_count > record.len() / 8 {
                    return Err(corrupt());
                }
                visit(
                    &display(id),
                    StreamFieldsRef {
                        record: Pack {
                            count: field_count,
                            data: record,
                        },
                    },
                )?;
                visited += 1;
            }
            Ok(visited)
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
            let pairs = fields
                .map(|pair| pair.map(|(f, v)| (f.to_vec(), v.to_vec())))
                .collect::<io::Result<_>>()?;
            entries.push((id.to_vec(), pairs));
            Ok(())
        })?;
        Ok(entries)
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
            let (last, mut pack) = open(v)?;
            let mut retained = Vec::new();
            let mut removed = 0;
            for _ in 0..pack.count {
                let start = pack.data;
                let id = read_id(&mut pack.data)?;
                pack.one()?;
                if ids.contains(&id) {
                    removed += 1;
                } else {
                    retained.push(&start[..start.len() - pack.data.len()]);
                }
            }
            if removed == 0 {
                return Ok((Change::Keep, 0));
            }
            let mut out = header(STREAM, retained.len())?;
            push_id(&mut out, last);
            for record in retained {
                out.extend_from_slice(record);
            }
            Ok((Change::set(out), removed))
        })
    }
}
