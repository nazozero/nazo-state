use super::{Change, ESC, Native, NativeBackend, decode_string, invalid};
use std::io;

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

fn bounds(length: usize, start: i64, end: i64) -> std::ops::Range<usize> {
    if length == 0 || start < 0 && end < 0 && start > end {
        return 0..0;
    }
    let n = length as i128;
    let relative = |value: i64| {
        if value < 0 {
            n + i128::from(value)
        } else {
            i128::from(value)
        }
    };
    let first = relative(start).clamp(0, n) as usize;
    let last = (relative(end).max(0) + 1).min(n) as usize;
    first..last.max(first)
}

// Redis bitmap offsets address the 512 MiB string space, most-significant bit first.
fn position(offset: u64) -> io::Result<(usize, u8)> {
    if offset > u64::from(u32::MAX) {
        return Err(invalid("ERR bit offset is not an integer or out of range"));
    }
    Ok(((offset / 8) as usize, 0x80 >> (offset % 8)))
}
impl<B: NativeBackend> Native<B> {
    /// Visit matching bit offsets without copying the string or materializing
    /// an intermediate integer array. A visitor error stops the scan.
    pub fn visit_bitrangeintarray(
        &self,
        key: &[u8],
        options: BitRange,
        mut visit: impl FnMut(u64) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.read(key, |value| {
            let bytes = value.unwrap_or_default();
            let multiplier = if options.bit_units { 1 } else { 8 };
            let selected = bounds(bytes.len() * 8 / multiplier, options.start, options.end);
            let start = selected.start * multiplier;
            let end = selected.end * multiplier;
            let mut emitted = 0;
            if options.limit == 0 || start == end {
                return Ok(0);
            }
            for (index, &byte) in bytes
                .iter()
                .enumerate()
                .take(end.div_ceil(8))
                .skip(start / 8)
            {
                let base = index * 8;
                let mut matches = if options.zeros { !byte } else { byte };
                if start > base {
                    matches &= u8::MAX >> (start - base);
                }
                if end < base + 8 {
                    matches &= u8::MAX << (base + 8 - end);
                }
                while matches != 0 {
                    let offset = matches.leading_zeros();
                    visit((base + offset as usize) as u64)?;
                    emitted += 1;
                    matches &= !(0x80 >> offset);
                    if options.bit_units && emitted as u64 >= options.limit {
                        return Ok(emitted);
                    }
                }
                if emitted as u64 >= options.limit {
                    break;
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
        let (index, mask) = position(offset)?;
        self.read(key, |v| {
            v.and_then(|x| x.get(index)).is_some_and(|b| b & mask != 0)
        })
    }
    pub fn setbit(&self, key: &[u8], offset: u64, bit: bool) -> io::Result<bool> {
        self.setbit_bounded(key, offset, bit, usize::MAX)
    }
    /// Enforce a caller's write limit before allocating a replacement string.
    pub fn setbit_bounded(
        &self,
        key: &[u8],
        offset: u64,
        bit: bool,
        max_len: usize,
    ) -> io::Result<bool> {
        let (index, mask) = position(offset)?;
        if index >= max_len {
            return Err(invalid("ERR bit offset exceeds service limit"));
        }
        self.edit(key, |v| {
            let old = v.map(decode_string).transpose()?.unwrap_or_default();
            let old_bit = old.get(index).is_some_and(|b| b & mask != 0);
            if old_bit == bit && index < old.len() {
                return Ok((Change::Keep, old_bit));
            }
            let mut out = Vec::new();
            let len = old.len().max(index + 1);
            if len > max_len {
                return Err(invalid("ERR string exceeds maximum allowed size"));
            }
            let updated = if bit {
                old.get(index).copied().unwrap_or(0) | mask
            } else {
                old.get(index).copied().unwrap_or(0) & !mask
            };
            let first = if index == 0 {
                updated
            } else {
                old.first().copied().unwrap_or(0)
            };
            let escaped = usize::from(first == ESC);
            out.try_reserve_exact(len + escaped)
                .map_err(io::Error::other)?;
            if escaped != 0 {
                out.push(ESC);
            }
            out.extend_from_slice(old);
            out.resize(len + escaped, 0);
            out[index + escaped] = updated;
            Ok((Change::set(out), old_bit))
        })
    }
    pub fn bitcount(&self, key: &[u8]) -> io::Result<u64> {
        self.read(key, |v| {
            v.unwrap_or_default()
                .iter()
                .map(|b| u64::from(b.count_ones()))
                .sum()
        })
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
fn read_field(bytes: &[u8], field: &BitField) -> i64 {
    let mut value = 0u64;
    for i in 0..field.width {
        let offset = field.offset + u64::from(i);
        value = (value << 1)
            | u64::from(
                bytes
                    .get((offset / 8) as usize)
                    .is_some_and(|&v| v & (0x80 >> (offset % 8)) != 0),
            );
    }
    if field.signed && field.width < 64 && value & (1u64 << (field.width - 1)) != 0 {
        value |= u64::MAX << field.width
    }
    value as i64
}
impl<B: NativeBackend> Native<B> {
    pub fn bitfields(
        &self,
        key: &[u8],
        operations: &[BitField],
        max_bytes: usize,
    ) -> io::Result<Vec<Option<i64>>> {
        for field in operations {
            if field.width == 0
                || field.width > if field.signed { 64 } else { 63 }
                || field
                    .offset
                    .checked_add(u64::from(field.width))
                    .is_none_or(|n| n > u64::from(u32::MAX) + 1)
            {
                return Err(invalid("ERR bit offset is not an integer or out of range"));
            }
        }
        if operations
            .iter()
            .all(|f| matches!(f.action, BitAction::Get))
        {
            return self.read(key, |v| {
                operations
                    .iter()
                    .map(|f| Some(read_field(v.unwrap_or_default(), f)))
                    .collect()
            });
        }
        self.edit(key, |raw| {
            let original = raw.map(decode_string).transpose()?.unwrap_or_default();
            let mut bytes = original.to_vec();
            let mut written = false;
            let mut result = Vec::with_capacity(operations.len());
            for field in operations {
                let old = read_field(&bytes, field);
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
                let end = (field.offset + u64::from(field.width)).div_ceil(8) as usize;
                if end > max_bytes {
                    return Err(invalid("ERR bit offset exceeds service limit"));
                }
                if end > bytes.len() {
                    bytes.resize(end, 0)
                }
                for i in 0..field.width {
                    let offset = field.offset + u64::from(i);
                    let mask = 0x80 >> (offset % 8);
                    let set = ((value as u64) >> (field.width - 1 - i)) & 1 != 0;
                    let byte = &mut bytes[(offset / 8) as usize];
                    if set { *byte |= mask } else { *byte &= !mask }
                }
                written = true;
                result.push(Some(if matches!(field.action, BitAction::Set(_)) {
                    old
                } else {
                    read_field(&bytes, field)
                }));
            }
            Ok((
                if written {
                    Change::set(super::encode_owned_string(bytes))
                } else {
                    Change::Keep
                },
                result,
            ))
        })
    }
}
