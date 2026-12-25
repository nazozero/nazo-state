use super::{Change, Native, NativeBackend, decode_string, encode_owned_string, invalid};
use std::{io, ops::Range, sync::atomic::Ordering};
mod roaring;
use ::roaring::RoaringTreemap;
pub use roaring::{BitmapView, bitmap_from_portable};

impl crate::ByteStore {
    pub fn bitmap_default_roaring(&self) -> bool {
        self.bitmap_roaring.load(Ordering::Acquire)
    }
    pub fn set_bitmap_default_roaring(&self, enabled: bool) {
        self.bitmap_roaring.store(enabled, Ordering::Release);
    }
    /// Node-local defaults never change the representation on a replica.
    pub fn bitmap_roaring(&self) -> bool {
        let enabled = self.bitmap_default_roaring();
        #[cfg(feature = "replication")]
        let enabled = enabled && !self.replica_mode();
        enabled
    }
}

/// An inclusive bitmap interval. Byte units finish the last matching byte when
/// `limit` is reached, so the next page can resume at the following byte.
#[derive(Clone, Copy, Debug)]
pub struct BitRange {
    pub start: i64,
    pub end: i64,
    pub bit_units: bool,
    pub limit: u64,
    pub zeros: bool,
}
impl Default for BitRange {
    fn default() -> Self {
        Self {
            start: 0,
            end: -1,
            bit_units: false,
            limit: u64::MAX,
            zeros: false,
        }
    }
}
fn bounds(length: u64, start: i64, end: i64) -> Range<u64> {
    if length == 0 || start < 0 && end < 0 && start > end {
        return 0..0;
    }
    normalized_bounds(length, start, end)
}
fn normalized_bounds(length: u64, start: i64, end: i64) -> Range<u64> {
    let n = i128::from(length);
    let relative = |value: i64| {
        if value < 0 {
            n + i128::from(value)
        } else {
            i128::from(value)
        }
    };
    let first = relative(start).clamp(0, n) as u64;
    let last = (relative(end).max(0) + 1).min(n) as u64;
    first..last.max(first)
}
fn position(offset: u64) -> io::Result<(usize, u8)> {
    if offset > i64::MAX as u64 {
        return Err(offset_error());
    }
    let index = usize::try_from(offset / 8).map_err(|_| offset_error())?;
    Ok((index, 0x80 >> (offset % 8)))
}
fn offset_error() -> io::Error {
    invalid("ERR bit offset is not an integer or out of range")
}

#[derive(Clone, Copy)]
enum Bits<'a> {
    String(&'a [u8]),
    Roaring(BitmapView<'a>),
}
impl<'a> Bits<'a> {
    fn new(raw: Option<&'a [u8]>) -> io::Result<Self> {
        let bytes = raw.unwrap_or_default();
        if bytes.starts_with(&[super::ESC, roaring::TAG]) {
            Ok(Self::Roaring(BitmapView::new(bytes)?))
        } else {
            Ok(Self::String(decode_string(bytes)?))
        }
    }
    fn len(self) -> u64 {
        match self {
            Self::String(v) => v.len() as u64,
            Self::Roaring(v) => v.byte_len(),
        }
    }
    fn get(self, bit: u64) -> io::Result<bool> {
        match self {
            Self::String(v) => Ok(usize::try_from(bit / 8)
                .ok()
                .and_then(|i| v.get(i))
                .is_some_and(|b| b & (0x80 >> (bit % 8)) != 0)),
            Self::Roaring(v) => v.contains(bit),
        }
    }
    fn range(self, options: BitRange) -> Range<u64> {
        let multiplier = if options.bit_units { 1 } else { 8 };
        let selected = bounds(self.len() * 8 / multiplier, options.start, options.end);
        selected.start * multiplier..selected.end * multiplier
    }
    fn count(self, range: Range<u64>) -> io::Result<u64> {
        match self {
            Self::Roaring(v) => v.count(range),
            Self::String(bytes) => {
                if range.is_empty() {
                    return Ok(0);
                }
                let mut count = 0;
                for (i, &byte) in bytes
                    .iter()
                    .enumerate()
                    .take(range.end.div_ceil(8) as usize)
                    .skip((range.start / 8) as usize)
                {
                    let base = i as u64 * 8;
                    let mut bits = byte;
                    if range.start > base {
                        bits &= u8::MAX >> (range.start - base);
                    }
                    if range.end < base + 8 {
                        bits &= u8::MAX << (base + 8 - range.end);
                    }
                    count += u64::from(bits.count_ones());
                }
                Ok(count)
            }
        }
    }
    fn owned(self) -> io::Result<RoaringTreemap> {
        match self {
            Self::String(v) => Ok(roaring::from_string(v)),
            Self::Roaring(v) => v.owned(),
        }
    }
}

fn check_scan_work(
    bits: Bits<'_>,
    range: &Range<u64>,
    raw: Option<&[u8]>,
    limit: usize,
) -> io::Result<()> {
    if limit != usize::MAX && !range.is_empty() {
        let bytes = range.end.div_ceil(8) - range.start / 8;
        // Dense scans touch the selected bytes. Sparse scans may also visit
        // containers and group metadata; bound encoded input separately.
        if bytes > limit as u64
            || matches!(bits, Bits::Roaring(_)) && raw.is_some_and(|v| v.len() > limit)
        {
            return Err(crate::resource_limit("bitmap scan exceeds work budget"));
        }
    }
    Ok(())
}

impl<B: NativeBackend> Native<B> {
    pub fn visit_bitrangeintarray(
        &self,
        key: &[u8],
        options: BitRange,
        visit: impl FnMut(u64) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.visit_bitrangeintarray_bounded(key, options, usize::MAX, visit)
    }
    pub fn visit_bitrangeintarray_bounded(
        &self,
        key: &[u8],
        options: BitRange,
        work_bytes: usize,
        mut visit: impl FnMut(u64) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_read_projected(key, |raw| {
            let bits = Bits::new(raw)?;
            let range = bits.range(options);
            if options.limit == 0 || range.is_empty() {
                return Ok(0);
            }
            check_scan_work(bits, &range, raw, work_bytes)?;
            let mut emitted = 0usize;
            let mut stop_byte = None;
            let mut emit = |range: Range<u64>| -> io::Result<bool> {
                for bit in range {
                    if stop_byte.is_some_and(|stop| bit / 8 > stop) {
                        return Ok(false);
                    }
                    visit(bit)?;
                    emitted += 1;
                    if emitted as u64 >= options.limit {
                        if options.bit_units {
                            return Ok(false);
                        }
                        stop_byte = Some(bit / 8);
                    }
                }
                Ok(true)
            };
            match bits {
                Bits::String(bytes) => {
                    for (i, &byte) in bytes
                        .iter()
                        .enumerate()
                        .take(range.end.div_ceil(8) as usize)
                        .skip((range.start / 8) as usize)
                    {
                        let base = i as u64 * 8;
                        let mut matching = if options.zeros { !byte } else { byte };
                        if range.start > base {
                            matching &= u8::MAX >> (range.start - base);
                        }
                        if range.end < base + 8 {
                            matching &= u8::MAX << (base + 8 - range.end);
                        }
                        while matching != 0 {
                            let bit = matching.leading_zeros();
                            if !emit(base + u64::from(bit)..base + u64::from(bit) + 1)? {
                                return Ok(emitted);
                            }
                            matching &= !(0x80 >> bit);
                        }
                    }
                }
                Bits::Roaring(map) if !options.zeros => map.ranges(range, &mut emit)?,
                Bits::Roaring(map) => {
                    let mut next = range.start;
                    let mut stopped = false;
                    map.ranges(range.clone(), |set| {
                        if next < set.start && !emit(next..set.start)? {
                            stopped = true;
                            return Ok(false);
                        }
                        next = set.end;
                        Ok(true)
                    })?;
                    if !stopped && next < range.end {
                        emit(next..range.end)?;
                    }
                }
            }
            Ok(emitted)
        })?
    }
    pub fn bitrangeintarray(&self, key: &[u8], options: BitRange) -> io::Result<Vec<u64>> {
        let mut offsets = Vec::new();
        self.visit_bitrangeintarray(key, options, |offset| {
            offsets.push(offset);
            Ok(())
        })?;
        Ok(offsets)
    }
    pub fn getbit(&self, key: &[u8], offset: u64) -> io::Result<bool> {
        position(offset)?;
        self.0
            .native_read_projected(key, |v| Bits::new(v)?.get(offset))?
    }
    pub fn setbit(&self, key: &[u8], offset: u64, bit: bool) -> io::Result<bool> {
        self.setbit_bounded(key, offset, bit, usize::MAX)
    }
    pub fn setbit_bounded(
        &self,
        key: &[u8],
        offset: u64,
        bit: bool,
        max_len: usize,
    ) -> io::Result<bool> {
        let (index, mask) = position(offset)?;
        if index >= max_len {
            return Err(offset_error());
        }
        self.edit(key, |raw| {
            let bits = Bits::new(raw)?;
            let previous = bits.get(offset)?;
            let sparse = matches!(bits, Bits::Roaring(_)) || self.0.native_bitmap_roaring();
            if sparse {
                if offset / 8 >= roaring::MAX_BYTES {
                    return Err(invalid("ERR bit offset is out of range"));
                }
                if matches!(bits, Bits::Roaring(_)) && previous == bit && offset / 8 < bits.len() {
                    return Ok((Change::Keep, previous));
                }
                let mut map = bits.owned()?;
                if bit {
                    map.insert(offset);
                } else {
                    map.remove(offset);
                }
                return Ok((
                    Change::set(roaring::encode(bits.len().max(offset / 8 + 1), &map)?),
                    previous,
                ));
            }
            let Bits::String(old) = bits else {
                unreachable!()
            };
            if previous == bit && index < old.len() {
                return Ok((Change::Keep, previous));
            }
            let len = old.len().max(index + 1);
            if len > max_len {
                return Err(offset_error());
            }
            let mut out = Vec::new();
            out.try_reserve_exact(len).map_err(io::Error::other)?;
            out.extend_from_slice(old);
            out.resize(len, 0);
            if bit {
                out[index] |= mask;
            } else {
                out[index] &= !mask;
            }
            Ok((Change::set(encode_owned_string(out)), previous))
        })
    }
    /// Explicit logical transition used by the replication stream. The selected
    /// encoding is carried by the primary, never re-derived from replica config.
    pub fn bitmap_convert(&self, key: &[u8]) -> io::Result<()> {
        self.edit(key, |raw| match Bits::new(raw)? {
            Bits::Roaring(_) => Ok((Change::Keep, ())),
            Bits::String(bytes) => Ok((
                Change::set(roaring::encode(
                    bytes.len() as u64,
                    &roaring::from_string(bytes),
                )?),
                (),
            )),
        })
    }
    pub fn bitcount(&self, key: &[u8]) -> io::Result<u64> {
        self.bitcount_range(key, BitRange::default())
    }
    pub fn bitcount_range(&self, key: &[u8], range: BitRange) -> io::Result<u64> {
        self.bitcount_range_bounded(key, range, usize::MAX)
    }
    pub fn bitcount_range_bounded(
        &self,
        key: &[u8],
        range: BitRange,
        work_bytes: usize,
    ) -> io::Result<u64> {
        self.0.native_read_projected(key, |raw| {
            let bits = Bits::new(raw)?;
            let range = bits.range(range);
            check_scan_work(bits, &range, raw, work_bytes)?;
            bits.count(range)
        })?
    }
    pub fn bitpos(
        &self,
        key: &[u8],
        target: bool,
        options: BitRange,
        end_given: bool,
    ) -> io::Result<i64> {
        self.bitpos_bounded(key, target, options, end_given, usize::MAX)
    }
    pub fn bitpos_bounded(
        &self,
        key: &[u8],
        target: bool,
        options: BitRange,
        end_given: bool,
        work_bytes: usize,
    ) -> io::Result<i64> {
        self.0.native_read_projected(key, |raw| {
            if raw.is_none() {
                return Ok(if target { -1 } else { 0 });
            }
            let bits = Bits::new(raw)?;
            // BITPOS normalizes both negative bounds before comparing them;
            // BITCOUNT/BITRANGEINTARRAY reject an inverted negative pair first.
            let unit = if options.bit_units { 1 } else { 8 };
            let selected = normalized_bounds(bits.len() * 8 / unit, options.start, options.end);
            let range = selected.start * unit..selected.end * unit;
            check_scan_work(bits, &range, raw, work_bytes)?;
            if range.is_empty() {
                return Ok(-1);
            }
            let mut found = None;
            match bits {
                Bits::Roaring(map) if target => map.ranges(range.clone(), |r| {
                    found = Some(r.start);
                    Ok(false)
                })?,
                Bits::Roaring(map) => {
                    let mut next = range.start;
                    map.ranges(range.clone(), |r| {
                        if r.start > next {
                            found = Some(next);
                            return Ok(false);
                        }
                        next = r.end;
                        Ok(true)
                    })?;
                    if found.is_none() && next < range.end {
                        found = Some(next);
                    }
                }
                Bits::String(bytes) => {
                    for (i, &byte) in bytes
                        .iter()
                        .enumerate()
                        .take(range.end.div_ceil(8) as usize)
                        .skip((range.start / 8) as usize)
                    {
                        let base = i as u64 * 8;
                        let mut matching = if target { byte } else { !byte };
                        if range.start > base {
                            matching &= u8::MAX >> (range.start - base);
                        }
                        if range.end < base + 8 {
                            matching &= u8::MAX << (base + 8 - range.end);
                        }
                        if matching != 0 {
                            found = Some(base + u64::from(matching.leading_zeros()));
                            break;
                        }
                    }
                }
            }
            Ok(found.map_or_else(
                || {
                    if !target && !end_given {
                        (bits.len() * 8) as i64
                    } else {
                        -1
                    }
                },
                |n| n as i64,
            ))
        })?
    }
}

#[derive(Clone, Copy)]
pub enum BitOverflow {
    Wrap,
    Saturate,
    Fail,
}
#[derive(Clone, Copy)]
pub enum BitAction {
    Get,
    Set(i64),
    Increment(i64),
}
pub struct BitField {
    pub signed: bool,
    pub width: u8,
    pub offset: u64,
    pub action: BitAction,
    pub overflow: BitOverflow,
}
fn read_field(field: &BitField, mut get: impl FnMut(u64) -> io::Result<bool>) -> io::Result<i64> {
    let mut value = 0u64;
    for i in 0..field.width {
        value = (value << 1) | u64::from(get(field.offset + u64::from(i))?);
    }
    if field.signed && field.width < 64 && value & (1u64 << (field.width - 1)) != 0 {
        value |= u64::MAX << field.width;
    }
    Ok(value as i64)
}
enum MutableBits {
    String(Vec<u8>),
    Roaring(RoaringTreemap),
}
impl MutableBits {
    fn get(&self, bit: u64) -> bool {
        match self {
            Self::String(v) => v
                .get((bit / 8) as usize)
                .is_some_and(|b| b & (0x80 >> (bit % 8)) != 0),
            Self::Roaring(v) => v.contains(bit),
        }
    }
    fn set(&mut self, bit: u64, value: bool) {
        match self {
            Self::Roaring(v) => {
                if value {
                    v.insert(bit);
                } else {
                    v.remove(bit);
                }
            }
            Self::String(v) => {
                let byte = &mut v[(bit / 8) as usize];
                let mask = 0x80 >> (bit % 8);
                if value {
                    *byte |= mask;
                } else {
                    *byte &= !mask;
                }
            }
        }
    }
}
impl<B: NativeBackend> Native<B> {
    pub fn bitfields(
        &self,
        key: &[u8],
        operations: &[BitField],
        max_bytes: usize,
    ) -> io::Result<Vec<Option<i64>>> {
        self.bitfields_bounded(key, operations, max_bytes, usize::MAX)
    }
    pub fn bitfields_bounded(
        &self,
        key: &[u8],
        operations: &[BitField],
        max_bytes: usize,
        work_bytes: usize,
    ) -> io::Result<Vec<Option<i64>>> {
        let mut end = 0u64;
        for field in operations {
            if field.width == 0
                || field.width > if field.signed { 64 } else { 63 }
                || field
                    .offset
                    .checked_add(u64::from(field.width))
                    .is_none_or(|n| n > i64::MAX as u64)
            {
                return Err(offset_error());
            }
            if !matches!(field.action, BitAction::Get) {
                end = end.max((field.offset + u64::from(field.width)).div_ceil(8));
            }
        }
        if end == 0 {
            return self.0.native_read_projected(key, |v| {
                let bits = Bits::new(v)?;
                operations
                    .iter()
                    .map(|f| read_field(f, |bit| bits.get(bit)).map(Some))
                    .collect()
            })?;
        }
        if end > max_bytes as u64 {
            return Err(offset_error());
        }
        self.edit(key, |raw| {
            let original = Bits::new(raw)?;
            let sparse = matches!(original, Bits::Roaring(_)) || self.0.native_bitmap_roaring();
            let length = original.len().max(end);
            // A write currently materializes a replacement, unlike point GET.
            // Bound its actual prospective span before allocating any copy.
            if work_bytes != usize::MAX
                && (length > work_bytes as u64 || raw.is_some_and(|v| v.len() > work_bytes))
            {
                return Err(crate::resource_limit("bitmap edit exceeds work budget"));
            }
            if sparse && length > roaring::MAX_BYTES {
                return Err(invalid("ERR bit offset is out of range"));
            }
            let mut bits = if sparse {
                MutableBits::Roaring(original.owned()?)
            } else {
                let Bits::String(bytes) = original else {
                    unreachable!()
                };
                let length = usize::try_from(length).map_err(|_| offset_error())?;
                let mut out = Vec::new();
                out.try_reserve_exact(length).map_err(io::Error::other)?;
                out.extend_from_slice(bytes);
                out.resize(length, 0);
                MutableBits::String(out)
            };
            let mut written =
                length != original.len() || sparse && !matches!(original, Bits::Roaring(_));
            let mut result = Vec::with_capacity(operations.len());
            for field in operations {
                let old = read_field(field, |bit| Ok(bits.get(bit)))?;
                let value = match field.action {
                    BitAction::Get => {
                        result.push(Some(old));
                        continue;
                    }
                    BitAction::Set(value) => i128::from(value),
                    BitAction::Increment(delta) => {
                        let value = i128::from(old) + i128::from(delta);
                        let (min, max) = if field.signed {
                            (
                                -(1i128 << (field.width - 1)),
                                (1i128 << (field.width - 1)) - 1,
                            )
                        } else {
                            (0, (1i128 << field.width) - 1)
                        };
                        if value < min || value > max {
                            match field.overflow {
                                BitOverflow::Fail => {
                                    result.push(None);
                                    continue;
                                }
                                BitOverflow::Saturate => value.clamp(min, max),
                                BitOverflow::Wrap => value,
                            }
                        } else {
                            value
                        }
                    }
                };
                for i in 0..field.width {
                    let offset = field.offset + u64::from(i);
                    let set = ((value as u64) >> (field.width - 1 - i)) & 1 != 0;
                    written |= bits.get(offset) != set;
                    bits.set(offset, set);
                }
                result.push(Some(if matches!(field.action, BitAction::Set(_)) {
                    old
                } else {
                    read_field(field, |bit| Ok(bits.get(bit)))?
                }));
            }
            Ok((
                if written {
                    Change::set(match bits {
                        MutableBits::String(v) => encode_owned_string(v),
                        MutableBits::Roaring(v) => roaring::encode(length, &v)?,
                    })
                } else {
                    Change::Keep
                },
                result,
            ))
        })
    }
}

/// Compute a BITOP afterimage over borrowed string/bitmap operands. A bitmap
/// operand preserves the native type even when automatic conversion is disabled.
pub fn bitmap_operation(
    inputs: &[Option<&[u8]>],
    op: &[u8],
    default_roaring: bool,
    max_dense_bytes: usize,
) -> io::Result<Option<Vec<u8>>> {
    bitmap_operation_bounded(inputs, op, default_roaring, max_dense_bytes, usize::MAX)
}
pub fn bitmap_operation_bounded(
    inputs: &[Option<&[u8]>],
    op: &[u8],
    default_roaring: bool,
    max_dense_bytes: usize,
    work_bytes: usize,
) -> io::Result<Option<Vec<u8>>> {
    if inputs.is_empty()
        || ![
            b"AND".as_slice(),
            b"OR",
            b"XOR",
            b"NOT",
            b"DIFF",
            b"DIFF1",
            b"ANDOR",
            b"ONE",
        ]
        .contains(&op)
    {
        return Err(invalid("ERR syntax error"));
    }
    if op == b"NOT" && inputs.len() != 1 {
        return Err(invalid(
            "ERR BITOP NOT must be called with a single source key.",
        ));
    }
    if matches!(op, b"DIFF" | b"DIFF1" | b"ANDOR") && inputs.len() < 2 {
        return Err(invalid(
            "ERR BITOP operation requires at least two source keys.",
        ));
    }
    if work_bytes != usize::MAX
        && inputs
            .iter()
            .flatten()
            .fold(0usize, |sum, raw| sum.saturating_add(raw.len()))
            > work_bytes
    {
        return Err(crate::resource_limit(
            "bitmap operation exceeds work budget",
        ));
    }
    let inputs = inputs
        .iter()
        .map(|&raw| Bits::new(raw))
        .collect::<io::Result<Vec<_>>>()?;
    let length = inputs.iter().map(|b| b.len()).max().unwrap_or(0);
    // The dense implementation visits every operand at every output byte;
    // this also bounds sparse NOT expansion and dense-to-roaring conversion.
    if work_bytes != usize::MAX && length.saturating_mul(inputs.len() as u64) > work_bytes as u64 {
        return Err(crate::resource_limit(
            "bitmap operation exceeds work budget",
        ));
    }
    if length == 0 {
        return Ok(None);
    }
    if default_roaring || inputs.iter().any(|v| matches!(v, Bits::Roaring(_))) {
        let mut maps = inputs
            .iter()
            .map(|v| v.owned())
            .collect::<io::Result<Vec<_>>>()?;
        let first = maps.first().ok_or_else(|| invalid("ERR syntax error"))?;
        let result = match op {
            b"NOT" => {
                // Bound missing-container expansion as Redis does. Sparse NOT
                // is the only operation whose output may grow with empty space.
                let chunks = length.div_ceil(8192);
                let existing = first
                    .bitmaps()
                    .map(|(_, b)| b.statistics().n_containers as u64)
                    .sum::<u64>();
                let limit = 65536u64.max((max_dense_bytes as u64).div_ceil(8192));
                if chunks.saturating_sub(existing) > limit {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!(
                            "ERR BITOP NOT would materialize more than {limit} missing Roaring chunks"
                        ),
                    ));
                }
                let mut out = RoaringTreemap::new();
                out.insert_range(0..length * 8);
                out -= first;
                out
            }
            b"AND" => {
                let mut out = maps.remove(0);
                for map in maps {
                    out &= map;
                }
                out
            }
            b"XOR" => {
                let mut out = RoaringTreemap::new();
                for map in maps {
                    out ^= map;
                }
                out
            }
            b"DIFF" | b"DIFF1" | b"ANDOR" => {
                let first = maps.remove(0);
                let mut rest = RoaringTreemap::new();
                for map in maps {
                    rest |= map;
                }
                match op {
                    b"DIFF" => first - rest,
                    b"DIFF1" => rest - first,
                    _ => first & rest,
                }
            }
            b"ONE" => {
                let mut union = RoaringTreemap::new();
                let mut repeated = RoaringTreemap::new();
                for map in maps {
                    repeated |= &union & &map;
                    union |= map;
                }
                union - repeated
            }
            _ => {
                let mut union = RoaringTreemap::new();
                for map in maps {
                    union |= map;
                }
                union
            }
        };
        return Ok(Some(roaring::encode(length, &result)?));
    }
    let len = usize::try_from(length).map_err(|_| offset_error())?;
    if len > max_dense_bytes {
        return Err(invalid("ERR string exceeds maximum allowed size"));
    }
    let mut out = Vec::new();
    out.try_reserve_exact(len).map_err(io::Error::other)?;
    out.resize(len, 0);
    for (i, byte) in out.iter_mut().enumerate() {
        let mut union = 0;
        let mut intersect = 255;
        let mut xor = 0;
        let mut repeated = 0;
        let mut first = 0;
        let mut others = 0;
        for (j, input) in inputs.iter().enumerate() {
            let Bits::String(bytes) = input else {
                unreachable!()
            };
            let v = bytes.get(i).copied().unwrap_or(0);
            if j == 0 {
                first = v;
            } else {
                others |= v;
            }
            repeated |= union & v;
            union |= v;
            intersect &= v;
            xor ^= v;
        }
        *byte = match op {
            b"AND" => intersect,
            b"OR" => union,
            b"XOR" => xor,
            b"NOT" => !first,
            b"DIFF" => first & !others,
            b"DIFF1" => !first & others,
            b"ANDOR" => first & others,
            _ => union & !repeated,
        };
    }
    Ok(Some(encode_owned_string(out)))
}
