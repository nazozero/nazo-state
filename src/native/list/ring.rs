//! A byte ring with a length at both ends of every record. Most deque edits
//! replace only the header and inserted bytes; each element remains in the one
//! physical value. The at-most-one wrapped element is copied only when a caller
//! requires one contiguous slice.
use super::super::{ESC, corrupt, invalid, wrong_type};
use crate::{ByteEdit, BytePatch, Change};
use std::{borrow::Cow, io};

pub(super) const HEADER: usize = 26;
const MIN: usize = 64;
#[derive(Clone, Copy)]
pub(crate) struct Head {
    pub count: usize,
    pub head: usize,
    pub used: usize,
    pub capacity: usize,
}
impl Head {
    pub fn open(raw: Option<&[u8]>) -> io::Result<Self> {
        let Some(raw) = raw else {
            return Ok(Self {
                count: 0,
                head: 0,
                used: 0,
                capacity: 0,
            });
        };
        if !raw.starts_with(&[ESC, b'l']) {
            return Err(wrong_type());
        }
        if raw.len() < HEADER + MIN {
            return Err(corrupt());
        }
        let read = |at| {
            usize::try_from(u64::from_le_bytes(raw[at..at + 8].try_into().unwrap()))
                .map_err(|_| corrupt())
        };
        let h = Self {
            count: read(2)?,
            head: read(10)?,
            used: read(18)?,
            capacity: raw.len() - HEADER,
        };
        if h.head >= h.capacity || h.used > h.capacity || h.count == 0 || h.count > h.used / 8 {
            return Err(corrupt());
        }
        Ok(h)
    }
    pub fn position(self, n: usize) -> usize {
        (self.head + n) % self.capacity
    }
    pub fn bytes(self) -> [u8; HEADER] {
        let mut out = [0; HEADER];
        out[..2].copy_from_slice(&[ESC, b'l']);
        for (at, n) in [(2, self.count), (10, self.head), (18, self.used)] {
            out[at..at + 8].copy_from_slice(&(n as u64).to_le_bytes());
        }
        out
    }
}
fn capacity(needed: usize, previous: usize) -> io::Result<usize> {
    let grow = previous.checked_add(previous / 2).ok_or_else(corrupt)?;
    let n = needed.max(grow).max(MIN);
    n.checked_add(63)
        .map(|n| n / 64 * 64)
        .filter(|&n| n <= isize::MAX as usize - HEADER)
        .ok_or_else(|| invalid("list too large"))
}
fn allocate(size: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    out.try_reserve_exact(size)
        .map_err(|_| io::ErrorKind::OutOfMemory)?;
    out.resize(size, 0);
    Ok(out)
}
fn parts(raw: &[u8], at: usize, n: usize) -> (&[u8], &[u8]) {
    let first = n.min(raw.len() - HEADER - at);
    (
        &raw[HEADER + at..HEADER + at + first],
        &raw[HEADER..HEADER + n - first],
    )
}
fn length(raw: &[u8], at: usize) -> usize {
    let (a, b) = parts(raw, at, 4);
    let mut bytes = [0; 4];
    bytes[..a.len()].copy_from_slice(a);
    bytes[a.len()..].copy_from_slice(b);
    u32::from_le_bytes(bytes) as usize
}
pub(crate) struct View<'a> {
    pub h: Head,
    raw: &'a [u8],
    front: usize,
    back: usize,
    remaining: usize,
}
impl<'a> View<'a> {
    pub fn open(raw: Option<&'a [u8]>) -> io::Result<Self> {
        let h = Head::open(raw)?;
        Ok(Self {
            h,
            raw: raw.unwrap_or_default(),
            front: 0,
            back: h.used,
            remaining: h.count,
        })
    }
    #[inline]
    fn record_bounds(&self, left: bool) -> io::Result<(usize, usize, usize)> {
        if self.remaining == 0 || self.back - self.front < 8 {
            return Err(corrupt());
        }
        let n = if left {
            length(self.raw, self.h.position(self.front))
        } else {
            length(self.raw, self.h.position(self.back - 4))
        };
        let total = n
            .checked_add(8)
            .filter(|&n| n <= self.back - self.front)
            .ok_or_else(corrupt)?;
        let at = if left { self.front } else { self.back - total };
        if length(self.raw, self.h.position(at)) != n
            || length(self.raw, self.h.position(at + 4 + n)) != n
        {
            return Err(corrupt());
        }
        Ok((at, n, total))
    }
    #[inline]
    fn advance(&mut self, left: bool, total: usize) -> io::Result<()> {
        if left {
            self.front += total;
        } else {
            self.back -= total;
        }
        self.remaining -= 1;
        if self.remaining == 0 && self.front != self.back {
            return Err(corrupt());
        }
        Ok(())
    }
    // Skipping still validates both record lengths and the final cursor. It
    // does not need a contiguous payload, even when that payload wraps.
    #[inline]
    pub(super) fn skip(&mut self, left: bool) -> io::Result<()> {
        let (_, _, total) = self.record_bounds(left)?;
        self.advance(left, total)
    }
    pub(super) fn skip_many(&mut self, count: usize, left: bool) -> io::Result<()> {
        for _ in 0..count {
            self.skip(left)?;
        }
        Ok(())
    }
    pub fn one(&mut self, left: bool) -> io::Result<Cow<'a, [u8]>> {
        let (at, n, total) = self.record_bounds(left)?;
        let (a, b) = parts(self.raw, self.h.position(at + 4), n);
        let value = if b.is_empty() {
            Cow::Borrowed(a)
        } else {
            let mut out = Vec::with_capacity(n);
            out.extend(a);
            out.extend(b);
            Cow::Owned(out)
        };
        self.advance(left, total)?;
        Ok(value)
    }
    pub fn remaining_head(&self) -> Head {
        Head {
            head: if self.h.count == 0 {
                0
            } else {
                self.h.position(self.front)
            },
            used: self.back - self.front,
            count: self.remaining,
            ..self.h
        }
    }
    pub fn values(mut self) -> io::Result<Vec<Cow<'a, [u8]>>> {
        let mut out = Vec::with_capacity(self.h.count);
        while self.remaining != 0 {
            out.push(self.one(true)?);
        }
        Ok(out)
    }
}
fn record(out: &mut Vec<u8>, value: &[u8]) -> io::Result<()> {
    let n = u32::try_from(value.len())
        .map_err(|_| invalid("list element too large"))?
        .to_le_bytes();
    out.extend(n);
    out.extend_from_slice(value);
    out.extend(n);
    Ok(())
}
pub(crate) fn encode(values: &[impl AsRef<[u8]>]) -> io::Result<Vec<u8>> {
    let used = values.iter().try_fold(0usize, |n, v| {
        n.checked_add(v.as_ref().len())
            .and_then(|n| n.checked_add(8))
            .ok_or_else(|| invalid("list too large"))
    })?;
    let cap = capacity(used, 0)?;
    let mut out = allocate(HEADER + cap)?;
    let h = Head {
        count: values.len(),
        head: 0,
        used,
        capacity: cap,
    };
    out[..HEADER].copy_from_slice(&h.bytes());
    let mut at = HEADER;
    for value in values {
        let value = value.as_ref();
        let n = u32::try_from(value.len())
            .map_err(|_| invalid("list element too large"))?
            .to_le_bytes();
        out[at..at + 4].copy_from_slice(&n);
        out[at + 4..at + 4 + value.len()].copy_from_slice(value);
        out[at + 4 + value.len()..at + 8 + value.len()].copy_from_slice(&n);
        at += 8 + value.len();
    }
    Ok(out)
}
pub(super) fn push(
    raw: Option<&[u8]>,
    values: &[&[u8]],
    left: bool,
    exists: bool,
) -> io::Result<(ByteEdit, usize)> {
    let mut h = Head::open(raw)?;
    if exists && h.count == 0 {
        return Ok((Change::Keep.into(), 0));
    }
    if values.is_empty() {
        return Err(invalid("push requires at least one element"));
    }
    let count = h
        .count
        .checked_add(values.len())
        .ok_or_else(|| invalid("list too large"))?;
    let needed = values.iter().try_fold(0usize, |n, v| {
        n.checked_add(v.len())
            .and_then(|n| n.checked_add(8))
            .ok_or_else(|| invalid("list too large"))
    })?;
    let used = h
        .used
        .checked_add(needed)
        .ok_or_else(|| invalid("list too large"))?;
    let mut inserted = Vec::new();
    inserted
        .try_reserve_exact(needed)
        .map_err(|_| io::ErrorKind::OutOfMemory)?;
    if left {
        for v in values.iter().rev() {
            record(&mut inserted, v)?;
        }
    } else {
        for v in values {
            record(&mut inserted, v)?;
        }
    }
    if used > h.capacity {
        let cap = capacity(used, h.capacity)?;
        let mut out = allocate(HEADER + cap)?;
        let old_at = if left { needed } else { 0 };
        if let Some(raw) = raw {
            let (a, b) = parts(raw, h.head, h.used);
            out[HEADER + old_at..HEADER + old_at + a.len()].copy_from_slice(a);
            out[HEADER + old_at + a.len()..HEADER + old_at + h.used].copy_from_slice(b);
        }
        let at = if left { 0 } else { h.used };
        out[HEADER + at..HEADER + at + needed].copy_from_slice(&inserted);
        h = Head {
            count,
            head: 0,
            used,
            capacity: cap,
        };
        out[..HEADER].copy_from_slice(&h.bytes());
        return Ok((Change::set(out).into(), count));
    }
    let start = if left {
        (h.head + h.capacity - needed) % h.capacity
    } else {
        h.position(h.used)
    };
    if left {
        h.head = start;
    }
    h.count = count;
    h.used = used;
    let mut patch = BytePatch::new(HEADER + h.capacity);
    patch.replace(0, &h.bytes())?;
    let first = needed.min(h.capacity - start);
    patch.replace(HEADER + start, &inserted[..first])?;
    patch.replace(HEADER, &inserted[first..])?;
    Ok((ByteEdit::Patch(patch), count))
}
pub(super) fn retain(raw: &[u8], mut h: Head) -> io::Result<ByteEdit> {
    if h.count == 0 {
        return Ok(Change::Delete.into());
    }
    if h.capacity > MIN && h.used < h.capacity / 2 {
        let cap = capacity(h.used.checked_add(h.used / 2).ok_or_else(corrupt)?, 0)?;
        if cap < h.capacity {
            let mut out = allocate(HEADER + cap)?;
            let (a, b) = parts(raw, h.head, h.used);
            out[HEADER..HEADER + a.len()].copy_from_slice(a);
            out[HEADER + a.len()..HEADER + h.used].copy_from_slice(b);
            h.head = 0;
            h.capacity = cap;
            out[..HEADER].copy_from_slice(&h.bytes());
            return Ok(Change::set(out).into());
        }
    }
    let mut patch = BytePatch::new(raw.len());
    patch.replace(0, &h.bytes())?;
    Ok(ByteEdit::Patch(patch))
}

#[cfg(test)]
mod skip_tests {
    use super::*;
    use crate::{ByteStore, native::Native};
    use std::collections::VecDeque;

    fn rotate(raw: &mut [u8], head: usize) -> io::Result<()> {
        let mut h = Head::open(Some(raw))?;
        assert_eq!(h.head, 0);
        h.head = head;
        raw[HEADER..].rotate_right(head);
        raw[..HEADER].copy_from_slice(&h.bytes());
        Ok(())
    }

    #[test]
    fn skipped_records_follow_both_ends_at_every_wrap_offset() -> io::Result<()> {
        let long = [b'x'; 71];
        let values = [b"".as_slice(), b"abc", &long, b"tail"];
        let original = encode(&values)?;
        let capacity = Head::open(Some(&original))?.capacity;
        for head in 0..capacity {
            let mut raw = original.clone();
            rotate(&mut raw, head)?;
            for directions in [0u8, 0b1111, 0b0101, 0b1010] {
                for skips in [0b1111u8, 0b0101, 0b1010] {
                    let mut view = View::open(Some(&raw))?;
                    let mut expected = VecDeque::from(values);
                    for step in 0..values.len() {
                        let left = directions & (1 << step) != 0;
                        let value = if left {
                            expected.pop_front().unwrap()
                        } else {
                            expected.pop_back().unwrap()
                        };
                        if skips & (1 << step) != 0 {
                            view.skip(left)?;
                        } else {
                            assert_eq!(view.one(left)?.as_ref(), value);
                        }
                        let remaining = view.remaining_head();
                        assert_eq!(remaining.count, expected.len());
                        assert_eq!(
                            remaining.used,
                            expected.iter().map(|v| v.len() + 8).sum::<usize>()
                        );
                    }
                    assert_eq!(view.front, view.back);
                    assert!(view.skip(true).is_err());
                    assert!(view.skip(false).is_err());
                }
            }
        }
        Ok(())
    }

    #[test]
    fn range_and_trim_skip_wrapped_payloads_from_either_end() -> io::Result<()> {
        let store = ByteStore::new(1);
        let db = Native::new(&store);
        let large = vec![b'x'; 32 * 1024];
        for large_at in [0, 4] {
            let mut values = [b"a".as_slice(), b"b", b"c", b"d", b"e"];
            values[large_at] = &large;
            let mut raw = encode(&values)?;
            let capacity = Head::open(Some(&raw))?.capacity;
            let prefix: usize = values[..large_at].iter().map(|v| v.len() + 8).sum();
            let head = (capacity - (prefix + 4 + large.len() / 2) % capacity) % capacity;
            rotate(&mut raw, head)?;
            // The excluded element really crosses the physical boundary.
            let mut view = View::open(Some(&raw))?;
            assert!(matches!(view.one(large_at == 0)?, Cow::Owned(_)));
            store.set(b"list", &raw);
            let (first, last) = if large_at == 0 { (1, 2) } else { (2, 3) };
            assert_eq!(
                db.lrange(b"list", first, last)?,
                values[first as usize..=last as usize]
                    .iter()
                    .map(|v| v.to_vec())
                    .collect::<Vec<_>>()
            );
            assert_eq!(store.get_owned(b"list"), Some(raw));
            db.ltrim(b"list", 1, 3)?;
            assert_eq!(
                db.lrange(b"list", 0, -1)?,
                values[1..4].iter().map(|v| v.to_vec()).collect::<Vec<_>>()
            );
        }
        Ok(())
    }

    #[test]
    fn skipped_records_reject_bad_lengths_before_moving_the_cursor() -> io::Result<()> {
        let original = encode(&[b"payload"])?;
        let capacity = Head::open(Some(&original))?.capacity;
        for head in [0, capacity - 2, capacity - 12] {
            for offset in [0, 4 + b"payload".len()] {
                for bad_length in [0u32, u32::MAX] {
                    let mut raw = original.clone();
                    rotate(&mut raw, head)?;
                    for (i, byte) in bad_length.to_le_bytes().into_iter().enumerate() {
                        raw[HEADER + (head + offset + i) % capacity] = byte;
                    }
                    for left in [false, true] {
                        let mut view = View::open(Some(&raw))?;
                        assert!(view.skip(left).is_err());
                        assert_eq!((view.front, view.back, view.remaining), (0, 15, 1));
                        assert!(view.one(left).is_err());
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn skipped_records_require_count_and_final_cursor_to_agree() -> io::Result<()> {
        let original = encode(&[b"first-one", b"last-one!"])?;
        for count in [1, 3] {
            let mut raw = original.clone();
            let mut h = Head::open(Some(&raw))?;
            h.count = count;
            raw[..HEADER].copy_from_slice(&h.bytes());
            for left in [false, true] {
                let mut view = View::open(Some(&raw))?;
                if count == 1 {
                    assert!(view.skip(left).is_err());
                    assert_eq!(view.remaining, 0);
                    assert!(view.front < view.back);
                } else {
                    view.skip(left)?;
                    view.skip(!left)?;
                    assert_eq!(view.front, view.back);
                    assert_eq!(view.remaining, 1);
                    assert!(view.skip(left).is_err());
                }
            }
        }
        for left in [false, true] {
            assert!(View::open(None)?.skip(left).is_err());
        }
        Ok(())
    }
}
