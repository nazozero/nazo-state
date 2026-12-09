//! Borrowed collection sorting and dynamic-key lookups under one transaction view.
use super::{
    Change, decode_string,
    hash::expiry,
    invalid,
    packed::{Pack, append, header},
    set_members_at, sorted_set_rows, value_type, wrong_type,
};
use crate::{TransactionEdit, TransactionRead};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    io,
};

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
    pub script: bool,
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
            script: false,
        }
    }
}

pub struct SortResult<'a> {
    /// Passive field expiration also commits when a numeric score is invalid.
    pub changes: Vec<(Vec<u8>, TransactionEdit)>,
    pub values: io::Result<Vec<Option<&'a [u8]>>>,
}

struct Element<'a> {
    member: &'a [u8],
    comparison: Option<&'a [u8]>,
    score: f64,
}

struct Lookup<'a> {
    read: &'a dyn TransactionRead,
    now: u64,
    reclaim: bool,
    expired: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>,
}

impl<'a> Lookup<'a> {
    fn get(&mut self, pattern: &[u8], member: &'a [u8]) -> io::Result<Option<&'a [u8]>> {
        let prefix = c_string(pattern);
        if prefix == b"#" {
            return Ok(Some(member));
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
            Ok(field.map(|field| field.value))
        } else {
            Ok(decode_string(entry.value).ok())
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
    let mut members = match kind {
        "list" => {
            let mut packed = Pack::open(raw, b'l')?;
            let mut members = Vec::with_capacity(packed.count);
            for _ in 0..packed.count {
                members.push(packed.one()?);
            }
            packed.done()?;
            members
        }
        "set" => set_members_at(raw, now)?.into_iter().collect(),
        "zset" => sorted_set_rows(raw)?
            .into_iter()
            .map(|(member, _)| member)
            .collect(),
        _ => return Err(wrong_type()),
    };
    if kind == "set" && options.skip_sort && (options.destination.is_some() || options.script) {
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
                Some(pattern) => lookup.get(pattern, member)?,
                None => Some(member),
            };
            let score = if options.alphabetic {
                0.0
            } else if let Some(value) = comparison {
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
                        .map(c_string)
                        .cmp(&right.comparison.map(c_string))
                }
            } else {
                left.score
                    .partial_cmp(&right.score)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| left.member.cmp(right.member))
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
    let mut values = Vec::new();
    if !invalid_score {
        for member in members.into_iter().skip(offset).take(count) {
            if options.get.is_empty() {
                values.push(Some(member));
            } else {
                for pattern in options.get {
                    values.push(lookup.get(pattern, member)?);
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
            let mut encoded = header(b'l', values.len())?;
            for value in &values {
                append(&mut encoded, value.unwrap_or_default())?;
            }
            Change::set(encoded)
        };
        changes.insert(destination.to_vec(), change.into());
    }
    Ok(SortResult {
        changes: changes.into_iter().collect(),
        values: Ok(values),
    })
}
