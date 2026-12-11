use super::{Change, Native, NativeBackend, invalid, packed::range};
use crate::ByteEdit;
use std::{borrow::Cow, io};
#[cfg(test)]
mod owned_index_tests;
mod ring;
#[cfg(test)]
mod single_read_tests;
#[cfg(test)]
mod tests;
pub(super) use ring::{View as ListView, encode as encode_list};

impl<B: NativeBackend> Native<B> {
    fn edit_list_bytes<R>(
        &self,
        key: &[u8],
        prepare: impl FnOnce(Option<&[u8]>) -> io::Result<(ByteEdit, R)>,
    ) -> io::Result<R> {
        self.0
            .native_indexed_byte_edit(key, super::WriteIntent::PreserveType, |entry| {
                let (mut edit, result) = prepare(entry.map(|entry| entry.value))?;
                if let ByteEdit::Value(Change::Put { expires_at, .. }) = &mut edit {
                    *expires_at = entry.and_then(|entry| entry.expires_at);
                }
                Ok((edit, result))
            })
    }
    pub fn llen(&self, key: &[u8]) -> io::Result<usize> {
        self.0
            .native_read(key, |raw| Ok(ring::Head::open(raw)?.count))?
    }
    pub fn lpush(&self, key: &[u8], values: &[&[u8]]) -> io::Result<usize> {
        self.edit_list_bytes(key, |raw| ring::push(raw, values, true, false))
    }
    pub fn rpush(&self, key: &[u8], values: &[&[u8]]) -> io::Result<usize> {
        self.edit_list_bytes(key, |raw| ring::push(raw, values, false, false))
    }
    pub fn lpush_exists(&self, key: &[u8], values: &[&[u8]], left: bool) -> io::Result<usize> {
        self.edit_list_bytes(key, |raw| ring::push(raw, values, left, true))
    }
    pub fn visit_lrange(
        &self,
        key: &[u8],
        start: i64,
        stop: i64,
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_read(key, |raw| {
            let mut view = ListView::open(raw)?;
            let bounds = range(view.h.count, start, stop);
            if bounds.start <= view.h.count - bounds.end {
                for _ in 0..bounds.start {
                    view.skip(true)?;
                }
                for _ in bounds.clone() {
                    visit(&view.one(true)?)?;
                }
            } else {
                for _ in bounds.end..view.h.count {
                    view.skip(false)?;
                }
                if bounds.len() == 1 {
                    visit(&view.one(false)?)?;
                } else {
                    let mut values = Vec::with_capacity(bounds.len());
                    for _ in bounds.clone() {
                        values.push(view.one(false)?);
                    }
                    for value in values.iter().rev() {
                        visit(value)?;
                    }
                }
            }
            Ok(bounds.len())
        })?
    }
    pub fn lrange(&self, key: &[u8], start: i64, stop: i64) -> io::Result<Vec<Vec<u8>>> {
        let mut values = Vec::new();
        self.visit_lrange(key, start, stop, |v| {
            values.push(v.to_vec());
            Ok(())
        })?;
        Ok(values)
    }
    pub fn lindex(&self, key: &[u8], index: i64) -> io::Result<Option<Vec<u8>>> {
        self.0.native_read(key, |raw| {
            let mut view = ListView::open(raw)?;
            let bounds = range(view.h.count, index, index);
            let left = bounds.start <= view.h.count - bounds.end;
            let skipped = if left {
                bounds.start
            } else {
                view.h.count - bounds.end
            };
            for _ in 0..skipped {
                view.skip(left)?;
            }
            if bounds.is_empty() {
                Ok(None)
            } else {
                Ok(Some(view.one(left)?.into_owned()))
            }
        })?
    }
    pub fn lpop(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.lpop_bounded(key, usize::MAX)
    }
    pub fn rpop(&self, key: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.rpop_bounded(key, usize::MAX)
    }
    pub fn lpop_bounded(&self, key: &[u8], max: usize) -> io::Result<Option<Vec<u8>>> {
        Ok(self.lmpop_bounded(key, true, 1, max, usize::MAX)?.pop())
    }
    pub fn rpop_bounded(&self, key: &[u8], max: usize) -> io::Result<Option<Vec<u8>>> {
        Ok(self.lmpop_bounded(key, false, 1, max, usize::MAX)?.pop())
    }
    pub fn lmpop_bounded(
        &self,
        key: &[u8],
        left: bool,
        count: usize,
        item_max: usize,
        mut reply_budget: usize,
    ) -> io::Result<Vec<Vec<u8>>> {
        self.edit_list_bytes(key, |raw| {
            let mut view = ListView::open(raw)?;
            let count = count.min(view.h.count);
            if count == 0 {
                return Ok((Change::Keep.into(), Vec::new()));
            }
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                let value = view.one(left)?;
                reply_budget = reply_budget
                    .checked_sub(value.len().saturating_add(32))
                    .filter(|_| value.len() <= item_max)
                    .ok_or_else(|| invalid("ERR response exceeds configured limit"))?;
                values.push(value.into_owned());
            }
            Ok((ring::retain(raw.unwrap(), view.remaining_head())?, values))
        })
    }
    pub fn ltrim(&self, key: &[u8], first: i64, last: i64) -> io::Result<()> {
        self.edit_list_bytes(key, |raw| {
            let mut view = ListView::open(raw)?;
            let keep = range(view.h.count, first, last);
            if view.h.count == 0 {
                return Ok((Change::Keep.into(), ()));
            }
            if keep.is_empty() {
                return Ok((Change::Delete.into(), ()));
            }
            for _ in 0..keep.start {
                view.skip(true)?;
            }
            for _ in keep.end..view.h.count {
                view.skip(false)?;
            }
            Ok((ring::retain(raw.unwrap(), view.remaining_head())?, ()))
        })
    }
    pub fn lrem(&self, key: &[u8], count: i64, needle: &[u8]) -> io::Result<usize> {
        self.edit(key, |raw| {
            let mut values = ListView::open(raw)?.values()?;
            if count < 0 {
                values.reverse();
            }
            let limit = if count == 0 {
                u64::MAX
            } else {
                count.unsigned_abs()
            };
            let mut removed = 0u64;
            values.retain(|v| {
                if removed < limit && v.as_ref() == needle {
                    removed += 1;
                    false
                } else {
                    true
                }
            });
            if count < 0 {
                values.reverse();
            }
            let change = if removed == 0 {
                Change::Keep
            } else if values.is_empty() {
                Change::Delete
            } else {
                Change::set(encode_list(&values)?)
            };
            Ok((change, removed as usize))
        })
    }
    pub fn lset(&self, key: &[u8], index: i64, value: &[u8]) -> io::Result<()> {
        self.edit(key, |raw| {
            let raw = raw.ok_or_else(|| invalid("ERR no such key"))?;
            let mut values = ListView::open(Some(raw))?.values()?;
            let at = if index < 0 {
                values.len() as i128 + i128::from(index)
            } else {
                i128::from(index)
            };
            if at < 0 || at >= values.len() as i128 {
                return Err(invalid("ERR index out of range"));
            }
            values[at as usize] = Cow::Borrowed(value);
            Ok((Change::set(encode_list(&values)?), ()))
        })
    }
    pub fn linsert(&self, key: &[u8], pivot: &[u8], value: &[u8], before: bool) -> io::Result<i64> {
        self.edit(key, |raw| {
            let mut values = ListView::open(raw)?.values()?;
            if values.is_empty() {
                return Ok((Change::Keep, 0));
            }
            let Some(at) = values.iter().position(|old| old.as_ref() == pivot) else {
                return Ok((Change::Keep, -1));
            };
            values.insert(at + usize::from(!before), Cow::Borrowed(value));
            Ok((Change::set(encode_list(&values)?), values.len() as i64))
        })
    }
}
