//! Borrowed collection sorting and dynamic-key lookups under one transaction view.
use super::{
    Change, decode_string,
    hash::expiry,
    invalid,
    list::{ListView, encode_list},
    set_members_at, sorted_set_stream, value_type, wrong_type,
};
use crate::{TransactionEdit, TransactionRead};
use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    io,
};

#[cfg(test)]
#[path = "../../tests/unit/native/sort.rs"]
mod tests;

#[derive(Clone, Copy)]
pub struct SortOptions<'a> {
    pub descending: bool,
    pub alphabetic: bool,
    pub skip_sort: bool,
    pub offset: i64,
    pub count: i64,
    pub by: Option<&'a [u8]>,
    pub get: &'a [&'a [u8]],
    pub destination: Option<&'a [u8]>,
    /// Make the otherwise unspecified order of SORT BY nosort on a set canonical.
    pub canonical_set_order: bool,
    pub max_work: usize,
    pub max_results: usize,
    pub max_bytes: usize,
}

impl Default for SortOptions<'_> {
    fn default() -> Self {
        Self {
            descending: false,
            alphabetic: false,
            skip_sort: false,
            offset: 0,
            count: -1,
            by: None,
            get: &[],
            destination: None,
            canonical_set_order: false,
            max_work: usize::MAX,
            max_results: usize::MAX,
            max_bytes: usize::MAX,
        }
    }
}

pub struct SortResult<'a> {
    /// Passive field expiration also commits when a numeric score is invalid.
    pub changes: Vec<(Vec<u8>, TransactionEdit)>,
    pub values: io::Result<Vec<Option<Cow<'a, [u8]>>>>,
}

struct Element<'a> {
    member: Cow<'a, [u8]>,
    comparison: Option<Cow<'a, [u8]>>,
    score: f64,
}

struct Lookup<'a> {
    read: &'a dyn TransactionRead,
    now: u64,
    reclaim: bool,
    expired: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>,
}

impl<'a> Lookup<'a> {
    fn get(&mut self, pattern: &[u8], member: &Cow<'a, [u8]>) -> io::Result<Option<Cow<'a, [u8]>>> {
        let prefix = c_string(pattern);
        if prefix == b"#" {
            return Ok(Some(member.clone()));
        }
        let Some(star) = prefix.iter().position(|byte| *byte == b'*') else {
            return Ok(None);
        };
        let arrow = prefix[star + 1..]
            .windows(2)
            .position(|bytes| bytes == b"->")
            .map(|position| star + 1 + position)
            .filter(|position| position + 2 < prefix.len());
        let end = arrow.unwrap_or(pattern.len());
        let mut key = Vec::with_capacity(end - 1 + member.len());
        key.extend_from_slice(&pattern[..star]);
        key.extend_from_slice(member);
        key.extend_from_slice(&pattern[star + 1..end]);
        let Some(entry) = self.read.entry(&key) else {
            return Ok(None);
        };
        if let Some(position) = arrow {
            if value_type(entry.value)? != "hash" {
                return Ok(None);
            }
            let field_name = &pattern[position + 2..];
            let field = expiry::find_raw(Some(entry.value), field_name)?;
            if field.is_some_and(|field| field.expired(self.now)) {
                if self.reclaim {
                    self.expired
                        .entry(key)
                        .or_default()
                        .insert(field_name.to_vec());
                }
                return Ok(None);
            }
            Ok(field.map(|field| Cow::Borrowed(field.value)))
        } else {
            Ok(decode_string(entry.value).ok().map(Cow::Borrowed))
        }
    }

    fn changes(self) -> io::Result<BTreeMap<Vec<u8>, TransactionEdit>> {
        self.expired
            .into_iter()
            .map(|(key, removed)| {
                let entry = self
                    .read
                    .entry(&key)
                    .expect("borrowed hash remains present");
                let mut fields = expiry::fields(Some(entry.value))?;
                fields.retain(|name, _| !removed.contains(*name));
                let mut change = expiry::write_fields(fields)?;
                if let Change::Put { expires_at, .. } = &mut change {
                    *expires_at = entry.expires_at;
                }
                Ok((key, change.into()))
            })
            .collect()
    }
}

fn c_string(value: &[u8]) -> &[u8] {
    &value[..value
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(value.len())]
}

/// Sort borrowed members and return all writes for the caller's atomic commit.
/// The read view must remain alive until the borrowed result is consumed.
pub fn sort_changes<'a>(
    read: &'a dyn TransactionRead,
    source: &[u8],
    mut options: SortOptions<'_>,
    now: u64,
    lazy_expiry: bool,
) -> io::Result<SortResult<'a>> {
    let raw = read.entry(source).map(|entry| entry.value);
    let kind = raw.map_or(Ok("list"), value_type)?;
    let max_members = options.max_work / (1 + usize::from(options.by.is_some()));
    let check_len = |len| {
        if len > max_members {
            Err(crate::resource_limit("sort exceeds work budget"))
        } else {
            Ok(())
        }
    };
    // Charge work before allocating or walking the full collection. The
    // unbounded caller keeps the same representation and native iterators.
    let mut members = match kind {
        "list" => {
            let view = ListView::open(raw)?;
            check_len(view.h.count)?;
            view.values()?
        }
        "set" => if options.max_work == usize::MAX {
            set_members_at(raw, now)?
        } else {
            super::set::expiry::set_members_at_bounded(raw, now, max_members)?
        }
        .into_iter()
        .map(Cow::Borrowed)
        .collect(),
        "zset" => {
            let mut data = sorted_set_stream(raw)?;
            check_len(data.len())?;
            let mut members = Vec::with_capacity(data.len());
            while let Some((member, _)) = data.next_entry()? {
                members.push(Cow::Borrowed(member));
            }
            data.finish()?;
            members
        }
        _ => return Err(wrong_type()),
    };
    if kind == "set"
        && options.skip_sort
        && (options.destination.is_some() || options.canonical_set_order)
    {
        options.skip_sort = false;
        options.alphabetic = true;
        options.by = None;
    }
    let mut lookup = Lookup {
        read,
        now,
        reclaim: lazy_expiry,
        expired: BTreeMap::new(),
    };
    let mut invalid_score = false;
    if options.skip_sort {
        if options.descending && kind != "set" {
            members.reverse();
        }
    } else {
        let mut elements = Vec::with_capacity(members.len());
        for member in members {
            let comparison = match options.by {
                Some(pattern) => lookup.get(pattern, &member)?,
                None => Some(member.clone()),
            };
            let score = if options.alphabetic {
                0.0
            } else if let Some(value) = comparison.as_deref() {
                match super::parse_float(value) {
                    Ok(score) => score,
                    Err(_) => {
                        invalid_score = true;
                        0.0
                    }
                }
            } else {
                0.0
            };
            elements.push(Element {
                member,
                comparison,
                score,
            });
        }
        elements.sort_by(|left, right| {
            let order = if options.alphabetic {
                if options.destination.is_some() {
                    left.comparison.cmp(&right.comparison)
                } else {
                    left.comparison
                        .as_deref()
                        .map(c_string)
                        .cmp(&right.comparison.as_deref().map(c_string))
                }
            } else {
                left.score
                    .partial_cmp(&right.score)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| left.member.cmp(&right.member))
            };
            if options.descending {
                order.reverse()
            } else {
                order
            }
        });
        members = elements.into_iter().map(|element| element.member).collect();
    }
    let offset = usize::try_from(options.offset.max(0)).unwrap_or(usize::MAX);
    let count = if options.count < 0 {
        usize::MAX
    } else {
        usize::try_from(options.count).unwrap_or(usize::MAX)
    };
    let selected = members.len().saturating_sub(offset).min(count);
    let width = options.get.len().max(1);
    let results = selected.saturating_mul(width);
    if !invalid_score
        && (results > options.max_results
            || results.saturating_add(
                members
                    .len()
                    .saturating_mul(1 + usize::from(options.by.is_some())),
            ) > options.max_work)
    {
        return Err(crate::resource_limit("sort exceeds work or reply budget"));
    }
    let mut values = Vec::new();
    let mut bytes = 0usize;
    let mut push = |value: Option<Cow<'a, [u8]>>| {
        if options.max_bytes != usize::MAX {
            bytes =
                bytes.saturating_add(value.as_deref().map_or(0, <[u8]>::len).saturating_add(32));
            if bytes > options.max_bytes {
                return Err(crate::resource_limit("sort exceeds reply budget"));
            }
        }
        values.push(value);
        Ok(())
    };
    if !invalid_score {
        for member in members.into_iter().skip(offset).take(count) {
            if options.get.is_empty() {
                push(Some(member))?;
            } else {
                for pattern in options.get {
                    push(lookup.get(pattern, &member)?)?;
                }
            }
        }
    }
    let mut changes = lookup.changes()?;
    if invalid_score {
        return Ok(SortResult {
            changes: changes.into_iter().collect(),
            values: Err(invalid(
                "ERR One or more scores can't be converted into double",
            )),
        });
    }
    if let Some(destination) = options.destination {
        let change = if values.is_empty() {
            if read.entry(destination).is_some() {
                Change::Delete
            } else {
                Change::Keep
            }
        } else {
            let values: Vec<_> = values
                .iter()
                .map(|value| value.as_deref().unwrap_or_default())
                .collect();
            Change::set(encode_list(&values)?)
        };
        changes.insert(destination.to_vec(), change.into());
    }
    Ok(SortResult {
        changes: changes.into_iter().collect(),
        values: Ok(values),
    })
}
