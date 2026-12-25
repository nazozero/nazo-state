use super::{Change, Native, NativeBackend, invalid, packed::range};
use std::{borrow::Cow, io};
pub(crate) mod pages;
mod ring;
#[cfg(test)]
#[path = "../../tests/unit/native/list/tests.rs"]
mod tests;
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

/// LPOS search options and explicit execution limits. A zero count means
/// all matches; zero maxlen means no caller-imposed scan length.
pub struct ListPosition {
    pub rank: i64,
    pub count: Option<usize>,
    pub maxlen: usize,
    pub work_limit: usize,
    pub reply_limit: usize,
}

impl<B: NativeBackend> Native<B> {
    pub fn llen(&self, key: &[u8]) -> io::Result<usize> {
        self.0.native_set_read(key, |v| match v {
            super::SetView::List(x) => Ok(x.count()),
            super::SetView::Bytes(raw) => Ok(ring::Head::open(raw)?.count),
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
    pub fn lpositions(
        &self,
        key: &[u8],
        target: &[u8],
        options: ListPosition,
    ) -> io::Result<Vec<i64>> {
        if options.work_limit == usize::MAX && options.reply_limit == usize::MAX {
            self.lpositions_impl::<false>(key, target, options)
        } else {
            self.lpositions_impl::<true>(key, target, options)
        }
    }

    fn lpositions_impl<const BOUNDED: bool>(
        &self,
        key: &[u8],
        target: &[u8],
        options: ListPosition,
    ) -> io::Result<Vec<i64>> {
        if options.rank == 0 {
            return Err(invalid(
                "ERR RANK can't be zero: use 1 to start from the first match, 2 from the second ...",
            ));
        }
        self.0.native_set_read(key, |source| {
            let left = options.rank > 0;
            let mut found = Vec::new();
            let mut skip = options.rank.unsigned_abs() - 1;
            let mut work = 0usize;
            let mut visit = |index: usize, value: &[u8]| {
                if BOUNDED {
                    if work == options.work_limit {
                        return Err(crate::resource_limit("list search exceeds work budget"));
                    }
                    work += 1;
                }
                if value != target {
                    return Ok(true);
                }
                if skip > 0 {
                    skip -= 1;
                    return Ok(true);
                }
                if BOUNDED && found.len() == options.reply_limit {
                    return Err(crate::resource_limit("command reply exceeds budget"));
                }
                found.push(index as i64);
                Ok(options.count.is_some_and(|n| n == 0 || found.len() < n))
            };
            let max = if options.maxlen == 0 {
                usize::MAX
            } else {
                options.maxlen
            };
            match source {
                super::SetView::List(view) => view.visit_direction(left, max, &mut visit)?,
                super::SetView::Bytes(raw) => {
                    let mut view = ListView::open(raw)?;
                    let length = view.h.count;
                    for step in 0..length.min(max) {
                        let index = if left { step } else { length - 1 - step };
                        if !visit(index, &view.one(left)?)? {
                            break;
                        }
                    }
                }
                _ => return Err(super::wrong_type()),
            }
            Ok(found)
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
        mut reply_budget: usize,
    ) -> io::Result<Vec<Vec<u8>>> {
        if let Some(res) = self.pop_pages(key, left, count, item_max, reply_budget) {
            return res;
        }

        self.pop_list(key, count, |view, count| {
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                values.push(view.pop(left, item_max, &mut reply_budget)?);
            }
            Ok(values)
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
            if count == 0 {
                return Ok((Change::Keep.into(), R::default()));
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
