use super::{
    Change, Native, NativeBackend, invalid,
    packed::{Pack, append, header, range},
};
use std::io;
const LIST: u8 = b'l';

impl<B: NativeBackend> Native<B> {
    pub fn llen(&self, key: &[u8]) -> io::Result<usize> {
        self.0
            .native_read(key, |v| Ok(Pack::open(v, LIST)?.count))?
    }
    pub fn lpush(&self, key: &[u8], values: &[&[u8]]) -> io::Result<usize> {
        self.push(key, values, true)
    }
    pub fn rpush(&self, key: &[u8], values: &[&[u8]]) -> io::Result<usize> {
        self.push(key, values, false)
    }
    fn push(&self, key: &[u8], values: &[&[u8]], left: bool) -> io::Result<usize> {
        if values.is_empty() {
            return Err(invalid("push requires at least one element"));
        }
        self.edit(key, |v| {
            let data = Pack::open(v, LIST)?;
            let count = data
                .count
                .checked_add(values.len())
                .ok_or_else(|| invalid("list too large"))?;
            let mut out = header(LIST, count)?;
            if left {
                for value in values.iter().rev() {
                    append(&mut out, value)?;
                }
                out.extend_from_slice(data.data);
            } else {
                out.extend_from_slice(data.data);
                for value in values {
                    append(&mut out, value)?;
                }
            }
            Ok((Change::set(out), count))
        })
    }
    pub fn visit_lrange(
        &self,
        key: &[u8],
        start: i64,
        stop: i64,
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_read(key, |v| {
            let mut data = Pack::open(v, LIST)?;
            let bounds = range(data.count, start, stop);
            if !bounds.is_empty() {
                for i in 0..bounds.end {
                    let value = data.one()?;
                    if i >= bounds.start {
                        visit(value)?;
                    }
                }
            }
            Ok(bounds.len())
        })?
    }
    pub fn lrange(&self, key: &[u8], start: i64, stop: i64) -> io::Result<Vec<Vec<u8>>> {
        let mut items = Vec::new();
        self.visit_lrange(key, start, stop, |v| {
            items.push(v.to_vec());
            Ok(())
        })?;
        Ok(items)
    }
    pub fn lindex(&self, key: &[u8], index: i64) -> io::Result<Option<Vec<u8>>> {
        Ok(self.lrange(key, index, index)?.pop())
    }
    pub fn lpop(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.lpop_bounded(key, usize::MAX)
    }
    pub fn rpop(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.rpop_bounded(key, usize::MAX)
    }
    pub fn lpop_bounded(&self, key: &[u8], max: usize) -> io::Result<Option<Vec<u8>>> {
        self.pop(key, true, max)
    }
    pub fn rpop_bounded(&self, key: &[u8], max: usize) -> io::Result<Option<Vec<u8>>> {
        self.pop(key, false, max)
    }
    /// Remove up to count items in reply order, rejecting an oversized reply
    /// before mutating the list. The remainder is copied only once.
    pub fn lmpop_bounded(
        &self,
        key: &[u8],
        left: bool,
        count: usize,
        item_max: usize,
        mut reply_budget: usize,
    ) -> io::Result<Vec<Vec<u8>>> {
        self.edit(key, |v| {
            let mut data = Pack::open(v, LIST)?;
            let count = count.min(data.count);
            if count == 0 {
                return Ok((Change::Keep, Vec::new()));
            }
            let sequence = data.data;
            let skip = if left { 0 } else { data.count - count };
            for _ in 0..skip {
                data.one()?;
            }
            let prefix_len = sequence.len() - data.data.len();
            let mut items = Vec::new();
            for _ in 0..count {
                let value = data.one()?;
                // A bulk header and trailing CRLF fit in 32 bytes.
                reply_budget = reply_budget
                    .checked_sub(value.len().saturating_add(32))
                    .filter(|_| value.len() <= item_max)
                    .ok_or_else(|| invalid("ERR response exceeds configured limit"))?;
                items.push(value.to_vec());
            }
            if !left {
                items.reverse();
            }
            if count == data.count {
                return Ok((Change::Delete, items));
            }
            let mut out = header(LIST, data.count - count)?;
            out.extend_from_slice(if left {
                data.data
            } else {
                &sequence[..prefix_len]
            });
            Ok((Change::set(out), items))
        })
    }
    fn pop(&self, key: &[u8], left: bool, max: usize) -> io::Result<Option<Vec<u8>>> {
        self.edit(key, |v| {
            let mut data = Pack::open(v, LIST)?;
            if data.count == 0 {
                return Ok((Change::Keep, None));
            }
            let sequence = data.data;
            if !left {
                for _ in 1..data.count {
                    data.one()?;
                }
            }
            let remaining_len = sequence.len() - data.data.len();
            let element = data.one()?;
            if element.len() > max {
                return Err(invalid("ERR response exceeds configured limit"));
            }
            let element = element.to_vec();
            if data.count == 1 {
                return Ok((Change::Delete, Some(element)));
            }
            let mut out = header(LIST, data.count - 1)?;
            out.extend_from_slice(if left {
                data.data
            } else {
                &sequence[..remaining_len]
            });
            Ok((Change::set(out), Some(element)))
        })
    }
}

impl<B: NativeBackend> Native<B> {
    /// Transform one packed list while retaining borrowed elements until their final encoding.
    fn edit_list<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(&mut Vec<&[u8]>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.edit(key, |raw| {
            let mut pack = Pack::open(raw, LIST)?;
            let mut values = Vec::with_capacity(pack.count);
            for _ in 0..pack.count {
                values.push(pack.one()?)
            }
            pack.done()?;
            let result = edit(&mut values)?;
            let change = if values.is_empty() {
                Change::Delete
            } else {
                let mut out = header(LIST, values.len())?;
                for value in values {
                    append(&mut out, value)?;
                }
                if raw == Some(&out) {
                    Change::Keep
                } else {
                    Change::set(out)
                }
            };
            Ok((change, result))
        })
    }
    pub fn ltrim(&self, key: &[u8], first: i64, last: i64) -> io::Result<()> {
        self.edit(key, |raw| {
            let mut pack = Pack::open(raw, LIST)?;
            if pack.count == 0 {
                return Ok((Change::Keep, ()));
            }
            let keep = range(pack.count, first, last);
            let mut out = header(LIST, keep.len())?;
            for i in 0..pack.count {
                let value = pack.one()?;
                if keep.contains(&i) {
                    append(&mut out, value)?
                }
            }
            pack.done()?;
            Ok((
                if keep.is_empty() {
                    Change::Delete
                } else {
                    Change::set(out)
                },
                (),
            ))
        })
    }
    pub fn lrem(&self, key: &[u8], count: i64, needle: &[u8]) -> io::Result<usize> {
        self.edit_list(key, |values| {
            if count < 0 {
                values.reverse()
            }
            let limit = if count == 0 {
                u64::MAX
            } else {
                count.unsigned_abs()
            };
            let mut removed = 0u64;
            values.retain(|v| {
                if removed < limit && *v == needle {
                    removed += 1;
                    false
                } else {
                    true
                }
            });
            if count < 0 {
                values.reverse()
            }
            Ok(removed as usize)
        })
    }
    pub fn lset(&self, key: &[u8], index: i64, value: &[u8]) -> io::Result<()> {
        self.edit(key, |raw| {
            let raw = raw.ok_or_else(|| invalid("ERR no such key"))?;
            let mut pack = Pack::open(Some(raw), LIST)?;
            let at = if index < 0 {
                pack.count as i128 + i128::from(index)
            } else {
                i128::from(index)
            };
            if at < 0 || at >= pack.count as i128 {
                return Err(invalid("ERR index out of range"));
            }
            let mut out = header(LIST, pack.count)?;
            for i in 0..pack.count {
                let old = pack.one()?;
                append(&mut out, if i == at as usize { value } else { old })?;
            }
            pack.done()?;
            Ok((Change::set(out), ()))
        })
    }
    pub fn linsert(&self, key: &[u8], pivot: &[u8], value: &[u8], before: bool) -> io::Result<i64> {
        self.edit(key, |raw| {
            let mut pack = Pack::open(raw, LIST)?;
            if pack.count == 0 {
                return Ok((Change::Keep, 0));
            }
            let mut out = header(LIST, pack.count + 1)?;
            let mut inserted = false;
            for _ in 0..pack.count {
                let old = pack.one()?;
                let hit = !inserted && old == pivot;
                if hit && before {
                    append(&mut out, value)?
                }
                append(&mut out, old)?;
                if hit && !before {
                    append(&mut out, value)?
                }
                inserted |= hit;
            }
            pack.done()?;
            Ok(if inserted {
                (Change::set(out), pack.count as i64 + 1)
            } else {
                (Change::Keep, -1)
            })
        })
    }
    pub fn lpush_exists(&self, key: &[u8], values: &[&[u8]], left: bool) -> io::Result<usize> {
        self.edit(key, |raw| {
            let pack = Pack::open(raw, LIST)?;
            if pack.count == 0 {
                return Ok((Change::Keep, 0));
            }
            let count = pack
                .count
                .checked_add(values.len())
                .ok_or_else(|| invalid("ERR list too large"))?;
            let mut out = header(LIST, count)?;
            if left {
                for value in values.iter().rev() {
                    append(&mut out, value)?
                }
            }
            out.extend_from_slice(pack.data);
            if !left {
                for value in values {
                    append(&mut out, value)?
                }
            }
            Ok((Change::set(out), count))
        })
    }
}
