use super::{Change, ESC, Native, NativeBackend, decode_string, invalid};
use std::io;

// Redis bitmap offsets address the 512 MiB string space, most-significant bit first.
fn position(offset: u64) -> io::Result<(usize, u8)> {
    if offset > u64::from(u32::MAX) {
        return Err(invalid("ERR bit offset is not an integer or out of range"));
    }
    Ok(((offset / 8) as usize, 0x80 >> (offset % 8)))
}
impl<B: NativeBackend> Native<B> {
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
