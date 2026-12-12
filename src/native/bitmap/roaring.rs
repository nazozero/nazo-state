//! Borrowed reads over portable Roaring containers. The native envelope adds a
//! group directory and cardinality, so GETBIT and a full BITCOUNT neither decode
//! nor allocate. Mutations use the Rust Roaring implementation; RDB uses only
//! the portable payload, independent of this envelope.
use super::super::{ESC, invalid, wrong_type};
use roaring::RoaringTreemap;
use std::{io, ops::Range};

pub(super) const TAG: u8 = b'r';
pub const MAX_BYTES: u64 = (i64::MAX as u64) >> 3;
const HEADER: usize = 27;

fn bad() -> io::Error {
    invalid("ERR invalid bitmap encoding")
}
fn part(bytes: &[u8], at: usize, len: usize) -> io::Result<&[u8]> {
    bytes
        .get(at..at.checked_add(len).ok_or_else(bad)?)
        .ok_or_else(bad)
}
fn u16_at(bytes: &[u8], at: usize) -> io::Result<u16> {
    Ok(u16::from_le_bytes(part(bytes, at, 2)?.try_into().unwrap()))
}
fn u32_at(bytes: &[u8], at: usize) -> io::Result<u32> {
    Ok(u32::from_le_bytes(part(bytes, at, 4)?.try_into().unwrap()))
}
fn u64_at(bytes: &[u8], at: usize) -> io::Result<u64> {
    Ok(u64::from_le_bytes(part(bytes, at, 8)?.try_into().unwrap()))
}
fn size(n: u64) -> io::Result<usize> {
    usize::try_from(n).map_err(|_| bad())
}

struct Map<'a> {
    bytes: &'a [u8],
    count: usize,
    description: usize,
    offsets: Option<usize>,
    data: usize,
    runs: &'a [u8],
}

impl<'a> Map<'a> {
    fn new(bytes: &'a [u8]) -> io::Result<Self> {
        let cookie = u32_at(bytes, 0)?;
        let (count, description, runs) = if cookie == 12346 {
            (u32_at(bytes, 4)? as usize, 8, &[][..])
        } else if cookie as u16 == 12347 {
            let count = (cookie >> 16) as usize + 1;
            let length = count.div_ceil(8);
            (count, 4 + length, part(bytes, 4, length)?)
        } else {
            return Err(bad());
        };
        if count > 65536 {
            return Err(bad());
        }
        part(bytes, description, count * 4)?;
        let offsets = (runs.is_empty() || count >= 4).then_some(description + count * 4);
        let data = if let Some(at) = offsets {
            part(bytes, at, count * 4)?;
            at + count * 4
        } else {
            description + count * 4
        };
        Ok(Self {
            bytes,
            count,
            description,
            offsets,
            data,
            runs,
        })
    }
    fn key(&self, i: usize) -> io::Result<u16> {
        u16_at(self.bytes, self.description + i * 4)
    }
    fn cardinality(&self, i: usize) -> io::Result<usize> {
        Ok(u16_at(self.bytes, self.description + i * 4 + 2)? as usize + 1)
    }
    fn is_run(&self, i: usize) -> bool {
        self.runs
            .get(i / 8)
            .is_some_and(|x| x & (1 << (i % 8)) != 0)
    }
    fn container_size(&self, i: usize, at: usize) -> io::Result<usize> {
        Ok(if self.is_run(i) {
            2 + u16_at(self.bytes, at)? as usize * 4
        } else if self.cardinality(i)? <= 4096 {
            self.cardinality(i)? * 2
        } else {
            8192
        })
    }
    fn container(&self, i: usize) -> io::Result<&'a [u8]> {
        let at = if let Some(offsets) = self.offsets {
            u32_at(self.bytes, offsets + i * 4)? as usize
        } else {
            let mut at = self.data;
            for previous in 0..i {
                at += self.container_size(previous, at)?;
            }
            at
        };
        if at < self.data {
            return Err(bad());
        }
        part(self.bytes, at, self.container_size(i, at)?)
    }
    /// Structural preflight bounds every allocation the third-party decoder
    /// will request by a container actually present in the input.
    fn end(&self) -> io::Result<usize> {
        let mut at = self.data;
        let mut previous = None;
        for i in 0..self.count {
            let key = self.key(i)?;
            if previous.is_some_and(|p| p >= key) {
                return Err(bad());
            }
            previous = Some(key);
            if let Some(offsets) = self.offsets
                && u32_at(self.bytes, offsets + i * 4)? as usize != at
            {
                return Err(bad());
            }
            let length = self.container_size(i, at)?;
            part(self.bytes, at, length)?;
            at += length;
        }
        Ok(at)
    }
    fn lower(&self, key: u16) -> io::Result<usize> {
        let (mut low, mut high) = (0, self.count);
        while low < high {
            let mid = low + (high - low) / 2;
            if self.key(mid)? < key {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        Ok(low)
    }
    fn contains(&self, bit: u32) -> io::Result<bool> {
        let key = (bit >> 16) as u16;
        let i = self.lower(key)?;
        if i == self.count || self.key(i)? != key {
            return Ok(false);
        }
        let bytes = self.container(i)?;
        let value = bit as u16;
        if self.is_run(i) {
            let (mut low, mut high) = (0, u16_at(bytes, 0)? as usize);
            while low < high {
                let mid = low + (high - low) / 2;
                if u16_at(bytes, 2 + mid * 4)? <= value {
                    low = mid + 1;
                } else {
                    high = mid;
                }
            }
            Ok(low > 0
                && u32::from(value)
                    <= u32::from(u16_at(bytes, 2 + (low - 1) * 4)?)
                        + u32::from(u16_at(bytes, 4 + (low - 1) * 4)?))
        } else if self.cardinality(i)? <= 4096 {
            let (mut low, mut high) = (0, self.cardinality(i)?);
            while low < high {
                let mid = low + (high - low) / 2;
                if u16_at(bytes, mid * 2)? < value {
                    low = mid + 1;
                } else {
                    high = mid;
                }
            }
            Ok(low < self.cardinality(i)? && u16_at(bytes, low * 2)? == value)
        } else {
            Ok(bytes[value as usize / 8] & (1 << (value % 8)) != 0)
        }
    }
    fn ranges(
        &self,
        base: u64,
        range: Range<u64>,
        mut visit: impl FnMut(Range<u64>) -> io::Result<bool>,
    ) -> io::Result<bool> {
        let first = self.lower((range.start.saturating_sub(base) >> 16) as u16)?;
        for i in first..self.count {
            let start = base + (u64::from(self.key(i)?) << 16);
            if start >= range.end {
                break;
            }
            let end = start + 65536;
            if end <= range.start {
                continue;
            }
            let selected = range.start.max(start)..range.end.min(end);
            // A full container is one run, regardless of its physical encoding.
            if self.cardinality(i)? == 65536 {
                if !visit(selected)? {
                    return Ok(false);
                }
                continue;
            }
            let bytes = self.container(i)?;
            if self.is_run(i) {
                for run in 0..u16_at(bytes, 0)? as usize {
                    let left = start + u64::from(u16_at(bytes, 2 + run * 4)?);
                    let right = left + u64::from(u16_at(bytes, 4 + run * 4)?) + 1;
                    if left >= selected.end {
                        break;
                    }
                    if right > selected.start
                        && !visit(left.max(selected.start)..right.min(selected.end))?
                    {
                        return Ok(false);
                    }
                }
            } else if self.cardinality(i)? <= 4096 {
                for at in (0..bytes.len()).step_by(2) {
                    let bit = start + u64::from(u16_at(bytes, at)?);
                    if bit >= selected.end {
                        break;
                    }
                    if bit >= selected.start && !visit(bit..bit + 1)? {
                        return Ok(false);
                    }
                }
            } else {
                let first_word = (selected.start - start) as usize / 64;
                let last_word = (selected.end - start).div_ceil(64) as usize;
                for word in first_word..last_word {
                    let word_start = start + word as u64 * 64;
                    let mut bits = u64_at(bytes, word * 8)?;
                    if selected.start > word_start {
                        bits &= u64::MAX << (selected.start - word_start);
                    }
                    if selected.end < word_start + 64 {
                        bits &= u64::MAX >> (word_start + 64 - selected.end);
                    }
                    while bits != 0 {
                        let shift = bits.trailing_zeros();
                        let count = (bits >> shift).trailing_ones();
                        let left = word_start + u64::from(shift);
                        if !visit(left..left + u64::from(count))? {
                            return Ok(false);
                        }
                        let used = shift + count;
                        bits = if used == 64 {
                            0
                        } else {
                            bits & (u64::MAX << used)
                        };
                    }
                }
            }
        }
        Ok(true)
    }
}

fn directory(portable: &[u8]) -> io::Result<Vec<usize>> {
    let groups = size(u64_at(portable, 0)?)?;
    if groups > portable.len().saturating_sub(8) / 12 {
        return Err(bad());
    }
    let mut offsets = Vec::new();
    offsets
        .try_reserve_exact(groups)
        .map_err(io::Error::other)?;
    let mut at = 8;
    let mut previous = None;
    for _ in 0..groups {
        let high = u32_at(portable, at)?;
        if previous.is_some_and(|p| p >= high) {
            return Err(bad());
        }
        previous = Some(high);
        offsets.push(at);
        let map = Map::new(portable.get(at + 4..).ok_or_else(bad)?)?;
        if map.count == 0 {
            return Err(bad());
        }
        at += 4 + map.end()?;
    }
    if at != portable.len() {
        return Err(bad());
    }
    Ok(offsets)
}

/// A borrowed native bitmap. Values returned by the codec have already passed
/// portable-format validation; all accesses remain bounds checked.
#[derive(Clone, Copy)]
pub struct BitmapView<'a> {
    raw: &'a [u8],
    portable: &'a [u8],
    groups: usize,
    length: u64,
    cardinality: u64,
}
impl<'a> BitmapView<'a> {
    pub fn new(raw: &'a [u8]) -> io::Result<Self> {
        if !raw.starts_with(&[ESC, TAG]) {
            return Err(wrong_type());
        }
        if raw.get(2) != Some(&1) {
            return Err(bad());
        }
        let length = u64_at(raw, 3)?;
        let cardinality = u64_at(raw, 11)?;
        let groups = size(u64_at(raw, 19)?)?;
        let directory_len = groups.checked_mul(8).ok_or_else(bad)?;
        part(raw, HEADER, directory_len)?;
        let portable = raw.get(HEADER + directory_len..).ok_or_else(bad)?;
        if length > MAX_BYTES || cardinality > length * 8 || u64_at(portable, 0)? != groups as u64 {
            return Err(bad());
        }
        Ok(Self {
            raw,
            portable,
            groups,
            length,
            cardinality,
        })
    }
    pub fn byte_len(self) -> u64 {
        self.length
    }
    pub fn cardinality(self) -> u64 {
        self.cardinality
    }
    pub fn portable(self) -> &'a [u8] {
        self.portable
    }
    fn group(self, index: usize) -> io::Result<(u32, Map<'a>)> {
        let at = size(u64_at(self.raw, HEADER + index * 8)?)?;
        Ok((
            u32_at(self.portable, at)?,
            Map::new(self.portable.get(at + 4..).ok_or_else(bad)?)?,
        ))
    }
    fn lower(self, high: u32) -> io::Result<usize> {
        let (mut low, mut end) = (0, self.groups);
        while low < end {
            let mid = low + (end - low) / 2;
            if self.group(mid)?.0 < high {
                low = mid + 1;
            } else {
                end = mid;
            }
        }
        Ok(low)
    }
    pub fn contains(self, bit: u64) -> io::Result<bool> {
        if bit / 8 >= self.length {
            return Ok(false);
        }
        let high = (bit >> 32) as u32;
        let i = self.lower(high)?;
        if i == self.groups {
            return Ok(false);
        }
        let (found, map) = self.group(i)?;
        if found == high {
            map.contains(bit as u32)
        } else {
            Ok(false)
        }
    }
    pub(super) fn ranges(
        self,
        range: Range<u64>,
        mut visit: impl FnMut(Range<u64>) -> io::Result<bool>,
    ) -> io::Result<()> {
        if range.is_empty() {
            return Ok(());
        }
        for i in self.lower((range.start >> 32) as u32)?..self.groups {
            let (high, map) = self.group(i)?;
            let base = u64::from(high) << 32;
            if base >= range.end {
                break;
            }
            let selected = range.start.max(base)..range.end.min(base + (1u64 << 32));
            if !map.ranges(base, selected, &mut visit)? {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn count(self, range: Range<u64>) -> io::Result<u64> {
        if range.start == 0 && range.end == self.length * 8 {
            return Ok(self.cardinality);
        }
        let mut count = 0;
        self.ranges(range, |r| {
            count += r.end - r.start;
            Ok(true)
        })?;
        Ok(count)
    }
    pub(super) fn owned(self) -> io::Result<RoaringTreemap> {
        // Validate structural bounds even when the caller inserted raw bytes
        // through the embedded byte API rather than the native codec.
        directory(self.portable)?;
        RoaringTreemap::deserialize_from(self.portable)
    }
}

fn envelope(
    length: u64,
    cardinality: u64,
    portable: &[u8],
    offsets: &[usize],
) -> io::Result<Vec<u8>> {
    if length > MAX_BYTES {
        return Err(invalid("ERR bitmap length exceeds Roaring bitmap limit"));
    }
    let mut out = Vec::new();
    out.try_reserve_exact(HEADER + offsets.len() * 8 + portable.len())
        .map_err(io::Error::other)?;
    out.extend_from_slice(&[ESC, TAG, 1]);
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&cardinality.to_le_bytes());
    out.extend_from_slice(&(offsets.len() as u64).to_le_bytes());
    for &offset in offsets {
        out.extend_from_slice(&(offset as u64).to_le_bytes());
    }
    out.extend_from_slice(portable);
    Ok(out)
}

/// Decode Redis RDB type 33's portable payload without materializing its logical
/// byte length. Invalid counts, ordering and out-of-range bits are rejected.
pub fn bitmap_from_portable(length: u64, portable: &[u8]) -> io::Result<Vec<u8>> {
    if length > MAX_BYTES {
        return Err(bad());
    }
    let offsets = directory(portable)?;
    let map = RoaringTreemap::deserialize_from(portable)?;
    if map.max().is_some_and(|last| last / 8 >= length) {
        return Err(bad());
    }
    envelope(length, map.len(), portable, &offsets)
}
pub(super) fn encode(length: u64, map: &RoaringTreemap) -> io::Result<Vec<u8>> {
    let mut portable = Vec::new();
    portable
        .try_reserve_exact(map.serialized_size())
        .map_err(io::Error::other)?;
    map.serialize_into(&mut portable)?;
    let offsets = directory(&portable)?;
    envelope(length, map.len(), &portable, &offsets)
}
pub(super) fn from_string(bytes: &[u8]) -> RoaringTreemap {
    let mut map = RoaringTreemap::new();
    for (i, &byte) in bytes.iter().enumerate() {
        let mut bits = byte;
        while bits != 0 {
            let bit = bits.leading_zeros();
            map.insert(i as u64 * 8 + u64::from(bit));
            bits &= !(0x80 >> bit);
        }
    }
    map
}
