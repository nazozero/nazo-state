//! Per-stream producer deduplication. Decode the optional directory only for
//! producer operations and XINFO. Other stream edits preserve it as bytes.
use super::{
    Change, Id, Pack, StreamConfig, StreamMeta, VecDeque, append, corrupt, groups, invalid, io,
    nodes, open, push_id, read_id, stream_header, take_array,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};
use xxhash_rust::xxh3::Xxh3;

#[derive(Clone, Copy)]
pub struct StreamProducer<'a> {
    pub producer: &'a [u8],
    /// None requests a content-derived ID (IDMPAUTO).
    pub id: Option<&'a [u8]>,
}

impl<'a> StreamProducer<'a> {
    pub(super) fn token(self, fields: &[(&[u8], &[u8])]) -> io::Result<Cow<'a, [u8]>> {
        if self.producer.is_empty() {
            return Err(invalid("ERR producer ID must be non-empty"));
        }
        if let Some(id) = self.id {
            if id.is_empty() {
                return Err(invalid("ERR idempotent ID must be non-empty"));
            }
            return Ok(Cow::Borrowed(id));
        }
        // Redis combines 128-bit hashes of individual field/value pairs, so
        // field order is irrelevant and duplicate pairs retain multiplicity.
        let (mut sl, mut sh, mut xl, mut xh) = (0u64, 0u64, 0u64, 0u64);
        let mut hasher = Xxh3::new();
        for (field, value) in fields {
            hasher.reset();
            hasher.update(field);
            hasher.update(&(field.len() as u64).to_le_bytes());
            hasher.update(value);
            let hash = hasher.digest128();
            let (lo, hi) = (hash as u64, (hash >> 64) as u64);
            sl = sl.wrapping_add(lo);
            sh = sh.wrapping_add(hi);
            xl ^= lo;
            xh ^= hi;
        }
        let lo = sl ^ xh.rotate_left(1);
        let hi = sh ^ xl.rotate_left(1);
        Ok(Cow::Owned([lo.to_le_bytes(), hi.to_le_bytes()].concat()))
    }
}

pub struct StreamProducerInfo {
    pub duration: u64,
    pub max_size: usize,
    pub producers: usize,
    pub entries: usize,
    pub added: u64,
    pub duplicates: u64,
}
pub(super) struct Registry<'a> {
    pub duration: u64,
    pub max_size: usize,
    pub added: u64,
    pub duplicates: u64,
    pub producers: BTreeMap<&'a [u8], VecDeque<(&'a [u8], Id)>>,
}

fn take<'a>(input: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let size = u32::from_le_bytes(take_array(input)?) as usize;
    let (bytes, rest) = input.split_at_checked(size).ok_or_else(corrupt)?;
    *input = rest;
    Ok(bytes)
}

struct Entries<'a, 'r> {
    input: &'r mut &'a [u8],
    left: usize,
}

impl<'a> Iterator for Entries<'a, '_> {
    type Item = io::Result<(&'a [u8], Id)>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        Some((|| {
            let iid = take(self.input)?;
            let id = read_id(self.input)?;
            if iid.is_empty() {
                return Err(corrupt());
            }
            Ok((iid, id))
        })())
    }
}

/// One parser for both materialized dictionaries and borrowed diagnostics.
fn visit_producers<'a>(
    mut raw: &'a [u8],
    max_size: usize,
    mut visit: impl FnMut(&'a [u8], usize, &mut Entries<'a, '_>) -> io::Result<()>,
) -> io::Result<()> {
    while !raw.is_empty() {
        let producer = take(&mut raw)?;
        let n = u32::from_le_bytes(take_array(&mut raw)?) as usize;
        if producer.is_empty() || n > max_size {
            return Err(corrupt());
        }
        let mut entries = Entries {
            input: &mut raw,
            left: n,
        };
        visit(producer, n, &mut entries)?;
        // The consumer traverses this producer before the next header.
        debug_assert_eq!(entries.left, 0);
    }
    Ok(())
}

fn charge(remaining: &mut usize, entries: usize) -> io::Result<()> {
    *remaining = remaining
        .checked_sub(entries.saturating_add(1))
        .ok_or_else(|| crate::resource_limit("stream snapshot exceeds work budget"))?;
    Ok(())
}

impl<'a> Registry<'a> {
    pub fn configured(config: StreamConfig) -> Self {
        Self {
            duration: config.idmp_duration,
            max_size: config.idmp_max_size,
            added: 0,
            duplicates: 0,
            producers: BTreeMap::new(),
        }
    }
    pub fn decode(raw: &'a [u8]) -> io::Result<Self> {
        Self::decode_impl::<false>(raw, &mut 0)
    }
    pub(super) fn decode_with_remaining(raw: &'a [u8], remaining: &mut usize) -> io::Result<Self> {
        Self::decode_impl::<true>(raw, remaining)
    }
    pub(super) fn decode_with_work(raw: &'a [u8], work: &mut Option<usize>) -> io::Result<Self> {
        match work {
            Some(remaining) => Self::decode_with_remaining(raw, remaining),
            None => Self::decode(raw),
        }
    }
    fn decode_impl<const BOUNDED: bool>(
        mut raw: &'a [u8],
        remaining: &mut usize,
    ) -> io::Result<Self> {
        let mut state = Self::header(&mut raw)?;
        visit_producers(raw, state.max_size, |producer, n, rows| {
            if BOUNDED {
                charge(remaining, n)?;
            }
            let mut entries = VecDeque::new();
            for row in rows {
                entries.push_back(row?);
            }
            if !entries.is_empty() && state.producers.insert(producer, entries).is_some() {
                return Err(corrupt());
            }
            Ok(())
        })?;
        Ok(state)
    }

    fn header(raw: &mut &'a [u8]) -> io::Result<Self> {
        let mut state = Self::configured(StreamConfig::default());
        if raw.is_empty() {
            return Ok(state);
        }
        state.duration = u64::from(u32::from_le_bytes(take_array(raw)?));
        state.max_size = u32::from_le_bytes(take_array(raw)?) as usize;
        state.added = u64::from_le_bytes(take_array(raw)?);
        state.duplicates = u64::from_le_bytes(take_array(raw)?);
        if !(1..=86400).contains(&state.duration) || !(1..=10000).contains(&state.max_size) {
            return Err(corrupt());
        }
        Ok(state)
    }
    // IDMP expiry is an active maintenance operation, not a read-side lookup
    // filter. A newly recorded old stream ID remains visible until that cycle.
    pub fn expire(&mut self, now: u64) -> bool {
        let Some(before) = now.checked_sub(self.duration * 1000) else {
            return false;
        };
        let mut removed = false;
        self.producers.retain(|_, entries| {
            while entries.front().is_some_and(|(_, id)| id.0 <= before) {
                entries.pop_front();
                removed = true;
            }
            !entries.is_empty()
        });
        removed
    }

    pub fn next_expiration(&self) -> Option<u64> {
        self.producers
            .values()
            .filter_map(|entries| entries.front()?.1.0.checked_add(self.duration * 1000))
            .min()
    }
    pub(super) fn information(
        mut raw: &'a [u8],
        mut work: Option<usize>,
    ) -> io::Result<StreamProducerInfo> {
        let state = Self::header(&mut raw)?;
        let mut producers = BTreeSet::new();
        let mut entries = 0;
        visit_producers(raw, state.max_size, |producer, n, rows| {
            if let Some(remaining) = &mut work {
                charge(remaining, n)?;
            }
            // Validate every encoded row and duplicate producer name, but do
            // not allocate a dictionary or a queue of the idempotency records.
            for row in rows {
                row?;
            }
            if n != 0 && !producers.insert(producer) {
                return Err(corrupt());
            }
            entries += n;
            Ok(())
        })?;
        Ok(StreamProducerInfo {
            duration: state.duration,
            max_size: state.max_size,
            added: state.added,
            duplicates: state.duplicates,
            producers: producers.len(),
            entries,
        })
    }
    pub fn lookup(&self, producer: &[u8], iid: &[u8]) -> Option<Id> {
        self.producers
            .get(producer)?
            .iter()
            .find(|(token, _)| *token == iid)
            .map(|(_, id)| *id)
    }
    pub fn insert(&mut self, producer: &'a [u8], iid: &'a [u8], id: Id) {
        let entries = self.producers.entry(producer).or_default();
        if entries.len() == self.max_size {
            entries.pop_front();
        }
        entries.push_back((iid, id));
        self.added = self.added.saturating_add(1);
    }
    pub fn encode(&self, out: &mut Vec<u8>) -> io::Result<()> {
        let start = out.len();
        out.extend((self.duration as u32).to_le_bytes());
        out.extend((self.max_size as u32).to_le_bytes());
        out.extend(self.added.to_le_bytes());
        out.extend(self.duplicates.to_le_bytes());
        for (pid, entries) in &self.producers {
            append(out, pid)?;
            out.extend((entries.len() as u32).to_le_bytes());
            for &(iid, id) in entries {
                append(out, iid)?;
                push_id(out, id);
            }
        }
        nodes::finish(out, start)
    }
}

pub(super) fn replace(
    meta: StreamMeta,
    records: Pack<'_>,
    groups: &[u8],
    registry: &Registry<'_>,
) -> io::Result<Vec<u8>> {
    let (base, _) = nodes::split(records.data)?;
    let mut out = stream_header(records.count, meta, records.data.len())?;
    out.extend_from_slice(base);
    if base.is_empty() {
        nodes::finish(&mut out, super::HEADER)?;
    }
    registry.encode(&mut out)?;
    groups::suffix(&mut out, groups);
    Ok(out)
}

pub(super) fn registry_tracked(registry: &[u8]) -> bool {
    registry.len() > 24
}

// The scheduler routes only encoded streams here.
#[inline(never)]
pub(in crate::native) fn tracked(value: &[u8]) -> bool {
    open(Some(value))
        .and_then(|(_, pack)| nodes::split(pack.data))
        .is_ok_and(|(_, registry)| registry_tracked(registry))
}

pub(in crate::native) fn next_expiration(value: &[u8]) -> io::Result<Option<u64>> {
    let (_, pack) = open(Some(value))?;
    Ok(Registry::decode(nodes::split(pack.data)?.1)?.next_expiration())
}

pub(in crate::native) fn expire(value: &[u8], now: u64) -> io::Result<Change<Vec<u8>>> {
    let (meta, pack) = open(Some(value))?;
    let mut registry = Registry::decode(nodes::split(pack.data)?.1)?;
    if registry.expire(now) {
        Ok(Change::set(replace(
            meta,
            pack,
            groups::split(Some(value))?.1,
            &registry,
        )?))
    } else {
        Ok(Change::Keep)
    }
}
