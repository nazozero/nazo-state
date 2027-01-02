use super::{Change, Native, NativeBackend, invalid, packed::range};
use std::{borrow::Cow, io};
pub(crate) mod pages;
mod ring;
#[cfg(test)]
#[path = "../../tests/unit/native/list/tests.rs"]
mod tests;
pub use ring::encode_new_list;
pub(super) use ring::{View as ListView, encode as encode_list};

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PushCondition {
    CreateIfMissing,
    RequireExisting,
}

/// Number of items in an encoded list, without traversing its records.
pub fn list_len(raw: Option<&[u8]>) -> io::Result<usize> {
    Ok(ring::Head::open(raw)?.count)
}

/// Visit a complete encoded list in logical order, including wrapped records.
pub fn visit_list(raw: &[u8], visit: impl FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let mut view = ListView::open(Some(raw))?;
    view.visit_forward(view.h.count, visit)
}

impl<B: NativeBackend> Native<B> {
    pub fn llen(&self, key: &[u8]) -> io::Result<usize> {
        self.0.native_set_read(key, |v| match v {
            super::SetView::List(x) => Ok(x.count()),
            super::SetView::Bytes(raw) => list_len(raw),
            _ => Err(super::wrong_type()),
        })
    }
    pub fn lpush(&self, key: &[u8], values: &[&[u8]]) -> io::Result<usize> {
        self.push(key, values, End::Left, PushCondition::CreateIfMissing)
    }
    pub fn rpush(&self, key: &[u8], values: &[&[u8]]) -> io::Result<usize> {
        self.push(key, values, End::Right, PushCondition::CreateIfMissing)
    }
    pub fn lpush_exists(&self, key: &[u8], values: &[&[u8]], left: bool) -> io::Result<usize> {
        let end = if left { End::Left } else { End::Right };
        self.push(key, values, end, PushCondition::RequireExisting)
    }
    fn push(
        &self,
        key: &[u8],
        values: &[&[u8]],
        end: End,
        condition: PushCondition,
    ) -> io::Result<usize> {
        if let Some(result) = self.push_pages(key, values, end, condition) {
            return result;
        }
        self.edit_bytes(key, super::WriteIntent::PreserveType, |raw| {
            ring::push(raw, values, end, condition)
        })
    }
    pub fn visit_lrange(
        &self,
        key: &[u8],
        start: i64,
        stop: i64,
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.0.native_set_read(key, |v| {
            let raw = match v {
                super::SetView::List(x) => return x.visit(start, stop, &mut visit),
                super::SetView::Bytes(raw) => raw,
                _ => return Err(super::wrong_type()),
            };
            let mut view = ListView::open(raw)?;
            let bounds = range(view.h.count, start, stop);
            if bounds.is_empty() {
                return Ok(0);
            }
            if bounds.start <= view.h.count - bounds.end {
                view.skip_n(true, bounds.start)?;
                view.visit_forward(bounds.len(), &mut visit)?;
            } else {
                view.skip_n(false, view.h.count - bounds.end)?;
                if bounds.len() == 1 {
                    visit(&view.one(false)?)?;
                } else {
                    view.narrow_tail(bounds.len())?;
                    view.visit_forward(bounds.len(), &mut visit)?;
                }
            }
            Ok(bounds.len())
        })
    }
    pub fn lrange(&self, key: &[u8], start: i64, stop: i64) -> io::Result<Vec<Vec<u8>>> {
        let mut values = Vec::new();
        self.visit_lrange(key, start, stop, |v| {
            values.push(v.to_vec());
            Ok(())
        })?;
        Ok(values)
    }
    /// Search from the end selected by rank. Zero count or maxlen means unlimited.
    pub fn lpos(
        &self,
        key: &[u8],
        needle: &[u8],
        rank: i64,
        count: Option<usize>,
        maxlen: usize,
    ) -> io::Result<Vec<usize>> {
        if rank == 0 {
            return Err(invalid("ERR rank must not be zero"));
        }
        self.0.native_set_read(key, |view| {
            let (len, mut ring, pages) = match view {
                super::SetView::List(view) => (view.count(), None, Some(view)),
                super::SetView::Bytes(raw) => {
                    let view = ListView::open(raw)?;
                    (view.h.count, Some(view), None)
                }
                _ => return Err(super::wrong_type()),
            };
            let mut skip = rank.unsigned_abs() - 1;
            let limit = count.unwrap_or(1);
            let mut hits = Vec::new();
            for offset in 0..if maxlen == 0 { len } else { len.min(maxlen) } {
                let index = if rank > 0 { offset } else { len - 1 - offset };
                let matches = if let Some(view) = pages {
                    view.at(index) == needle
                } else {
                    ring.as_mut().unwrap().one(rank > 0)?.as_ref() == needle
                };
                if matches {
                    if skip != 0 {
                        skip -= 1;
                    } else {
                        hits.push(index);
                        if hits.len() == limit {
                            break;
                        }
                    }
                }
            }
            Ok(hits)
        })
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
        self.pop_one(key, true, max)
    }
    pub fn rpop_bounded(&self, key: &[u8], max: usize) -> io::Result<Option<Vec<u8>>> {
        self.pop_one(key, false, max)
    }
    fn pop_one(&self, key: &[u8], left: bool, max: usize) -> io::Result<Option<Vec<u8>>> {
        if let Some(res) = self.pop_page(key, left, max) {
            return res;
        }

        self.pop_list(key, 1, |view, _| {
            let mut budget = usize::MAX;
            view.pop(left, max, &mut budget).map(Some)
        })
    }
    pub fn lmpop_bounded(
        &self,
        key: &[u8],
        left: bool,
        count: usize,
        item_max: usize,
        reply_budget: usize,
    ) -> io::Result<Vec<Vec<u8>>> {
        self.lmpop_existing_bounded(key, left, count, item_max, reply_budget)
            .map(Option::unwrap_or_default)
    }
    /// Distinguish a missing list from an existing list and a zero count
    /// under the same guard as the pop.
    pub fn lmpop_existing_bounded(
        &self,
        key: &[u8],
        left: bool,
        count: usize,
        item_max: usize,
        mut reply_budget: usize,
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        if let Some(res) = self.pop_pages(key, left, count, item_max, reply_budget) {
            return res;
        }

        self.pop_list(key, count, |view, count| {
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                values.push(view.pop(left, item_max, &mut reply_budget)?);
            }
            Ok(Some(values))
        })
    }
    fn pop_list<R: Default>(
        &self,
        key: &[u8],
        count: usize,
        take: impl FnOnce(&mut ListView<'_>, usize) -> io::Result<R>,
    ) -> io::Result<R> {
        self.edit_bytes(key, super::WriteIntent::PreserveType, |raw| {
            let mut view = ListView::open(raw)?;
            let count = count.min(view.h.count);
            if view.h.count == 0 {
                return Ok((Change::Keep.into(), R::default()));
            }
            if count == 0 {
                return Ok((Change::Keep.into(), take(&mut view, 0)?));
            }
            let value = take(&mut view, count)?;
            Ok((ring::retain(raw.unwrap(), view.remaining_head())?, value))
        })
    }
    pub fn ltrim(&self, key: &[u8], first: i64, last: i64) -> io::Result<()> {
        if let Some(res) = self.trim_pages(key, first, last) {
            return res;
        }

        self.edit_bytes(key, super::WriteIntent::PreserveType, |raw| {
            let mut view = ListView::open(raw)?;
            let keep = range(view.h.count, first, last);
            if view.h.count == 0 {
                return Ok((Change::Keep.into(), ()));
            }
            if keep.is_empty() {
                return Ok((Change::Delete.into(), ()));
            }
            view.skip_n(true, keep.start)?;
            view.skip_n(false, view.h.count - keep.end)?;
            Ok((ring::retain(raw.unwrap(), view.remaining_head())?, ()))
        })
    }
    pub fn lrem(&self, key: &[u8], count: i64, needle: &[u8]) -> io::Result<usize> {
        if let Some(res) = self.remove_pages(key, count, needle) {
            return res;
        }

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
        if let Some(res) = self.set_page(key, index, value) {
            return res;
        }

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
        if let Some(res) = self.insert_page(key, pivot, value, before) {
            return res;
        }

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
