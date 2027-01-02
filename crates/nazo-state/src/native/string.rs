use super::{Native, NativeBackend, decode_string, encode_owned_string, encode_string, invalid};
use crate::{Change, Codec, DecimalI64};
use std::io;

/// Redis-compatible string and bitmap offsets are bounded to 512 MiB.
const MAX_STRING: usize = 512 * 1024 * 1024;

impl<B: NativeBackend> Native<B> {
    pub fn strlen(&self, key: &[u8]) -> io::Result<usize> {
        self.read(key, |value| value.map_or(0, <[u8]>::len))
    }

    pub fn getdel(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.0.native_getdel(key)
    }

    #[inline(never)]
    pub(super) fn getdel_indexed(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.edit(key, |old| match old {
            None => Ok((Change::Keep, None)),
            Some(value) => Ok((Change::Delete, Some(decode_string(value)?.to_vec()))),
        })
    }

    pub fn getset(&self, key: &[u8], value: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.0.native_update(key, |old| {
            match old.map(|entry| decode_string(entry.value)).transpose() {
                Ok(previous) => (
                    Change::set(encode_string(value).into_owned()),
                    Ok(previous.map(<[u8]>::to_vec)),
                ),
                Err(error) => (Change::Keep, Err(error)),
            }
        })?
    }

    pub fn set_nx(&self, key: &[u8], value: &[u8]) -> io::Result<bool> {
        self.0.native_update(key, |old| {
            if old.is_some() {
                (Change::Keep, false)
            } else {
                (Change::set(encode_string(value).into_owned()), true)
            }
        })
    }

    pub fn append(&self, key: &[u8], suffix: &[u8]) -> io::Result<usize> {
        self.write_range_bounded(key, None, suffix, MAX_STRING)
    }

    pub fn setrange(&self, key: &[u8], offset: usize, value: &[u8]) -> io::Result<usize> {
        self.write_range_bounded(key, Some(offset), value, MAX_STRING)
    }

    /// Atomically validate the result size before allocation or mutation. Pass None to append.
    pub fn write_range_bounded(
        &self,
        key: &[u8],
        offset: Option<usize>,
        value: &[u8],
        max_len: usize,
    ) -> io::Result<usize> {
        self.edit_bytes(key, super::WriteIntent::PreserveType, |entry| {
            let old = entry.map(decode_string).transpose()?.unwrap_or_default();
            if value.is_empty() && offset.is_some() {
                return Ok((Change::Keep.into(), old.len()));
            }
            let start = offset.unwrap_or(old.len());
            let too_large = || {
                invalid(if max_len < MAX_STRING {
                    "ERR string exceeds maximum allowed size (proto-max-bulk-len)"
                } else {
                    "ERR string exceeds maximum allowed size"
                })
            };
            let end = start
                .checked_add(value.len())
                .filter(|&len| len <= max_len.min(MAX_STRING))
                .ok_or_else(too_large)?;
            let len = old.len().max(end);
            if len > max_len {
                return Err(too_large());
            }
            // A string starting with ESC carries one additional physical byte.
            // Keep the same write even when the replacement bytes compare equal.
            if !value.is_empty()
                && value.len() <= crate::BytePatch::INLINE_BYTES
                && end <= old.len()
                && let Some(raw) = entry
            {
                let prefix = raw.len() - old.len();
                if start != 0 || (value[0] == super::ESC) == (prefix != 0) {
                    let patch = crate::BytePatch::single(raw.len(), prefix + start, value)?;
                    return Ok((crate::ByteEdit::Patch(patch), len));
                }
            }
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(len).map_err(io::Error::other)?;
            bytes.extend_from_slice(old);
            bytes.resize(len, 0);
            bytes[start..end].copy_from_slice(value);
            Ok((Change::set(encode_owned_string(bytes)).into(), len))
        })
    }

    /// Return bytes between two inclusive indexes. Negative indexes count from the end.
    pub fn getrange(&self, key: &[u8], start: i64, stop: i64) -> io::Result<Vec<u8>> {
        self.read_range(key, start, stop, <[u8]>::to_vec)
    }

    /// Borrow an inclusive string range for the duration of the read guard.
    pub fn read_range<R>(
        &self,
        key: &[u8],
        start: i64,
        stop: i64,
        read: impl FnOnce(&[u8]) -> R,
    ) -> io::Result<R> {
        self.read(key, |value| {
            let bytes = value.unwrap_or_default();
            if bytes.is_empty() || start < 0 && stop < 0 && start > stop {
                return read(&[]);
            }
            let len = bytes.len() as i64;
            let relative = |index: i64| if index < 0 { len + index } else { index };
            // Redis clamps both negative endpoints to the first byte for GETRANGE.
            let start = usize::try_from(relative(start).max(0)).unwrap_or(usize::MAX);
            let end = relative(stop).clamp(0, len - 1) as usize;
            read(bytes.get(start..=end).unwrap_or_default())
        })
    }

    /// Increment by a signed amount, following redis-rs argument order.
    pub fn incr(&self, key: &[u8], delta: i64) -> io::Result<i64> {
        self.change_number(key, delta, false)
    }
    pub fn decr(&self, key: &[u8], delta: i64) -> io::Result<i64> {
        self.change_number(key, delta, true)
    }
    fn change_number(&self, key: &[u8], delta: i64, subtract: bool) -> io::Result<i64> {
        self.edit(key, |entry| {
            let number = counter_value(entry, delta, subtract)?;
            Ok((
                Change::set(DecimalI64(number).write_suffix(&mut [0; 20]).to_vec()),
                number,
            ))
        })
    }
}

/// Apply Redis integer parsing, type checks and overflow semantics to a physical value.
pub fn counter_value(entry: Option<&[u8]>, delta: i64, subtract: bool) -> io::Result<i64> {
    let old = match entry {
        None => 0,
        Some(raw) => DecimalI64::decode(decode_string(raw)?)
            .map_err(|_| invalid("ERR value is not an integer or out of range"))?,
    };
    let number = if subtract {
        delta
            .checked_neg()
            .and_then(|change| old.checked_add(change))
    } else {
        old.checked_add(delta)
    }
    .ok_or_else(|| invalid("ERR increment or decrement would overflow"))?;
    Ok(number)
}

impl<B: NativeBackend> Native<B> {
    /// Seconds remaining, -1 for a permanent key or -2 for a missing key.
    pub fn ttl(&self, key: &[u8]) -> io::Result<i64> {
        self.remaining(key, true)
    }
    pub fn pttl(&self, key: &[u8]) -> io::Result<i64> {
        self.remaining(key, false)
    }
    fn remaining(&self, key: &[u8], seconds: bool) -> io::Result<i64> {
        match self.0.native_ttl(key)? {
            None => Ok(-2),
            Some(None) => Ok(-1),
            Some(Some(time)) => {
                let ms = time.as_millis();
                i64::try_from(if seconds { (ms + 500) / 1000 } else { ms })
                    .map_err(|_| invalid("ERR TTL exceeds integer range"))
            }
        }
    }
    pub fn expire(&self, key: &[u8], seconds: i64) -> io::Result<bool> {
        self.expire_after(key, std::time::Duration::from_secs(seconds.max(0) as u64))
    }
    pub fn pexpire(&self, key: &[u8], milliseconds: i64) -> io::Result<bool> {
        self.expire_after(
            key,
            std::time::Duration::from_millis(milliseconds.max(0) as u64),
        )
    }
    fn expire_after(&self, key: &[u8], duration: std::time::Duration) -> io::Result<bool> {
        let deadline = crate::time::Instant::now()
            .checked_add(duration)
            .ok_or_else(|| invalid("ERR invalid expire time"))?;
        self.0.native_expire(key, Some(deadline))
    }
    pub fn persist(&self, key: &[u8]) -> io::Result<bool> {
        self.0.native_expire(key, None)
    }
}

fn mget_string(row: Option<&[u8]>) -> Option<&[u8]> {
    row.and_then(super::string_bytes)
}

/// Ordinary strings can reuse the borrowed snapshot. Mixed batches need
/// separate views, but a non-string is a normal miss and needs no error.
#[doc(hidden)]
#[inline]
pub fn with_mget_rows<const INLINE: usize, R>(
    rows: &[Option<&[u8]>],
    read: impl FnOnce(&[Option<&[u8]>]) -> R,
) -> R {
    let Some(first) = rows
        .iter()
        .position(|value| matches!(value, Some([super::ESC, ..])))
    else {
        return read(rows);
    };
    let mut decoded = smallvec::SmallVec::<[_; INLINE]>::from_slice(rows);
    for item in &mut decoded[first..] {
        *item = mget_string(*item);
    }
    read(&decoded)
}

impl<B: NativeBackend> Native<B> {
    /// Borrow every string in one snapshot. Redis MGET reports non-string values as missing.
    pub fn mread<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.0
            .native_read_many(keys, |rows| with_mget_rows::<8, _>(rows, read))
    }
    pub fn mget(&self, keys: &[&[u8]]) -> io::Result<Vec<Option<Vec<u8>>>> {
        // Decode into the owned result directly. Only borrowed callbacks need
        // a separate slice of decoded views.
        self.0.native_read_many(keys, |rows| {
            rows.iter()
                .map(|row| mget_string(*row).map(<[u8]>::to_vec))
                .collect()
        })
    }
    pub fn mset(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        if !B::WIDE_PUTS && pairs.len() > crate::MAX_WRITE_KEYS {
            // Wide protocol writes are already distinct and ordered. Direct
            // native callers may supply duplicate keys, with the last value winning.
            if pairs.is_sorted_by(|a, b| a.0 < b.0) {
                return self.mset_wide(pairs.iter().copied());
            }
            let final_values: std::collections::BTreeMap<_, _> = pairs.iter().copied().collect();
            return self.mset_wide(final_values.iter().map(|(&key, &value)| (key, value)));
        }
        if pairs.iter().all(|(_, v)| v.first() != Some(&super::ESC)) {
            return self.0.native_put_many(pairs);
        }
        let encoded: Vec<_> = pairs.iter().map(|(k, v)| (*k, encode_string(v))).collect();
        let views: Vec<_> = encoded.iter().map(|(k, v)| (*k, v.as_ref())).collect();
        self.0.native_put_many(&views)
    }

    fn mset_wide<'a>(
        &self,
        pairs: impl Iterator<Item = (&'a [u8], &'a [u8])> + Clone,
    ) -> io::Result<()> {
        let keys: Vec<_> = pairs.clone().map(|(key, _)| key).collect();
        self.0.native_indexed_transaction(&keys, |_| {
            let edits = pairs
                .map(|(_, value)| Change::set(encode_string(value).into_owned()).into())
                .collect();
            Ok((edits, ()))
        })
    }
}
