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
        // A validated record, boundary or cursor lies within one turn.
        debug_assert!(n <= self.capacity && self.head < self.capacity);
        let at = self.head + n;
        if at >= self.capacity {
            at - self.capacity
        } else {
            at
        }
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
    pub fn skip_n(&mut self, left: bool, count: usize) -> io::Result<()> {
        if count == 0 {
            return Ok(());
        }
        if count > self.remaining {
            return Err(corrupt());
        }
        let body = &self.raw[HEADER..];
        let cap = self.h.capacity;
        let head = self.h.head;
        let mut front = self.front;
        let mut back = self.back;
        if head + back <= cap {
            let mut slice = &body[head + front..head + back];
            if left {
                for _ in 0..count {
                    if slice.len() < 8 {
                        return Err(corrupt());
                    }
                    let n = u32::from_le_bytes(slice[..4].try_into().unwrap()) as usize;
                    if n > slice.len() - 8 {
                        return Err(corrupt());
                    }
                    let total = n + 8;
                    let far =
                        u32::from_le_bytes(slice[total - 4..total].try_into().unwrap()) as usize;
                    if far != n {
                        return Err(corrupt());
                    }
                    slice = &slice[total..];
                }
                front = back - slice.len();
            } else {
                for _ in 0..count {
                    let len = slice.len();
                    if len < 8 {
                        return Err(corrupt());
                    }
                    let n = u32::from_le_bytes(slice[len - 4..len].try_into().unwrap()) as usize;
                    if n > len - 8 {
                        return Err(corrupt());
                    }
                    let start = len - (n + 8);
                    let far =
                        u32::from_le_bytes(slice[start..start + 4].try_into().unwrap()) as usize;
                    if far != n {
                        return Err(corrupt());
                    }
                    slice = &slice[..start];
                }
                back = front + slice.len();
            }
            self.front = front;
            self.back = back;
            self.remaining -= count;
            if self.remaining == 0 && self.front != self.back {
                return Err(corrupt());
            }
            return Ok(());
        }
        for _ in 0..count {
            let avail = back - front;
            if avail < 8 {
                return Err(corrupt());
            }
            let pos = {
                let off = if left { front } else { back - 4 };
                let at = head + off;
                if at >= cap { at - cap } else { at }
            };
            let n = if pos + 4 <= cap {
                u32::from_le_bytes(body[pos..pos + 4].try_into().unwrap()) as usize
            } else {
                length(self.raw, pos)
            };
            let total = n
                .checked_add(8)
                .filter(|&t| t <= avail)
                .ok_or_else(corrupt)?;
            let at = if left { front } else { back - total };
            let other_off = if left { at + 4 + n } else { at };
            let other_pos = {
                let p = head + other_off;
                if p >= cap { p - cap } else { p }
            };
            let far = if other_pos + 4 <= cap {
                u32::from_le_bytes(body[other_pos..other_pos + 4].try_into().unwrap()) as usize
            } else {
                length(self.raw, other_pos)
            };
            if far != n {
                return Err(corrupt());
            }
            if left {
                front += total;
            } else {
                back -= total;
            }
        }
        self.front = front;
        self.back = back;
        self.remaining -= count;
        if self.remaining == 0 && self.front != self.back {
            return Err(corrupt());
        }
        Ok(())
    }

    /// Narrow the view to the last `count` remaining elements so callers can
    /// emit tail ranges in forward order without allocating an intermediate Vec.
    #[inline]
    pub fn narrow_tail(&mut self, count: usize) -> io::Result<()> {
        if count == 0 {
            self.front = self.back;
            self.remaining = 0;
            return Ok(());
        }
        let end = self.back;
        self.skip_n(false, count)?;
        self.front = self.back;
        self.back = end;
        self.remaining = count;
        Ok(())
    }

    /// Visit the next `count` elements from the front in ascending order,
    /// avoiding wrap math and `Cow` wrapping in the contiguous case.
    #[inline]
    pub fn visit_forward(
        &mut self,
        count: usize,
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        if count == 0 {
            return Ok(());
        }
        if count > self.remaining {
            return Err(corrupt());
        }
        let body = &self.raw[HEADER..];
        if self.h.head + self.back <= self.h.capacity {
            let mut slice = &body[self.h.head + self.front..self.h.head + self.back];
            for _ in 0..count {
                if slice.len() < 8 {
                    return Err(corrupt());
                }
                let n = u32::from_le_bytes(slice[..4].try_into().unwrap()) as usize;
                if n > slice.len() - 8 {
                    return Err(corrupt());
                }
                let total = n + 8;
                let far = u32::from_le_bytes(slice[total - 4..total].try_into().unwrap()) as usize;
                if far != n {
                    return Err(corrupt());
                }
                visit(&slice[4..4 + n])?;
                slice = &slice[total..];
            }
            self.front = self.back - slice.len();
            self.remaining -= count;
            if self.remaining == 0 && self.front != self.back {
                return Err(corrupt());
            }
            return Ok(());
        }
        for _ in 0..count {
            visit(&self.one(true)?)?;
        }
        Ok(())
    }

    pub fn one(&mut self, left: bool) -> io::Result<Cow<'a, [u8]>> {
        if self.remaining == 0 || self.back - self.front < 8 {
            return Err(corrupt());
        }
        let body = &self.raw[HEADER..];
        let cap = self.h.capacity;
        let near_pos = self
            .h
            .position(if left { self.front } else { self.back - 4 });
        let n = if near_pos + 4 <= cap {
            u32::from_le_bytes(body[near_pos..near_pos + 4].try_into().unwrap()) as usize
        } else {
            length(self.raw, near_pos)
        };
        let total = n
            .checked_add(8)
            .filter(|&n| n <= self.back - self.front)
            .ok_or_else(corrupt)?;
        let at = if left { self.front } else { self.back - total };
        // The length was read from the near end. Validate the far end.
        let other_pos = self.h.position(if left { at + 4 + n } else { at });
        let far = if other_pos + 4 <= cap {
            u32::from_le_bytes(body[other_pos..other_pos + 4].try_into().unwrap()) as usize
        } else {
            length(self.raw, other_pos)
        };
        if far != n {
            return Err(corrupt());
        }
        let data_pos = self.h.position(at + 4);
        let value = if data_pos + n <= cap {
            Cow::Borrowed(&body[data_pos..data_pos + n])
        } else {
            let (a, b) = parts(self.raw, data_pos, n);
            let mut out = Vec::with_capacity(n);
            out.extend(a);
            out.extend(b);
            Cow::Owned(out)
        };
        if left {
            self.front += total;
        } else {
            self.back -= total;
        }
        self.remaining -= 1;
        if self.remaining == 0 && self.front != self.back {
            return Err(corrupt());
        }
        Ok(value)
    }
    pub(super) fn pop(
        &mut self,
        left: bool,
        max: usize,
        budget: &mut usize,
    ) -> io::Result<Vec<u8>> {
        let value = self.one(left)?;
        *budget = budget
            .checked_sub(value.len().saturating_add(32))
            .filter(|_| value.len() <= max)
            .ok_or_else(|| invalid("ERR response exceeds configured limit"))?;
        Ok(value.into_owned())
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
fn records<V: AsRef<[u8]>>(out: &mut [u8], values: impl IntoIterator<Item = V>) -> io::Result<()> {
    let mut at = 0;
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
    records(&mut out[HEADER..], values)?;
    Ok(out)
}
pub(super) fn push(
    raw: Option<&[u8]>,
    values: &[&[u8]],
    end: super::End,
    condition: super::PushCondition,
) -> io::Result<(ByteEdit, usize)> {
    let mut h = Head::open(raw)?;
    let left = end == super::End::Left;
    if condition == super::PushCondition::RequireExisting && h.count == 0 {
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
    let insert = |out: &mut [u8]| {
        if left {
            records(out, values.iter().rev())
        } else {
            records(out, values)
        }
    };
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
        insert(&mut out[HEADER + at..HEADER + at + needed])?;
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
        h.position(h.capacity - needed)
    } else {
        h.position(h.used)
    };
    if left {
        h.head = start;
    }
    h.count = count;
    h.used = used;
    let mut bytes = smallvec::SmallVec::<[u8; 48]>::new();
    bytes
        .try_reserve_exact(HEADER + needed)
        .map_err(|_| io::ErrorKind::OutOfMemory)?;
    bytes.extend_from_slice(&h.bytes());
    bytes.resize(HEADER + needed, 0);
    insert(&mut bytes[HEADER..])?;
    let first = needed.min(h.capacity - start);
    let patch = BytePatch::from_buffer(
        HEADER + h.capacity,
        bytes,
        &[
            (0, HEADER),
            (HEADER + start, first),
            (HEADER, needed - first),
        ],
    )?;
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
