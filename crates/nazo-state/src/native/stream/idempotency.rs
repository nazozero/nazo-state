//! Per-stream producer deduplication. Decode the optional directory only for
//! producer operations and XINFO. Other stream edits preserve it as bytes.
use super::{
    Change, Id, Pack, StreamConfig, StreamMeta, VecDeque, append, corrupt, groups, invalid, io,
    nodes, open, push_id, read_id, stream_header, take_array,
};
use std::{borrow::Cow, collections::BTreeMap};
use xxhash_rust::xxh3::Xxh3;

#[derive(Clone, Copy)]
pub struct StreamProducer<'a> {
    pub producer: &'a [u8],
    /// None requests a content-derived ID (IDMPAUTO).
    pub id: Option<&'a [u8]>,
}

impl<'a> StreamProducer<'a> {
    pub(super) fn validate(self) -> io::Result<()> {
        if self.producer.is_empty() {
            return Err(invalid("ERR producer ID must be non-empty"));
        }
        if self.id.is_some_and(<[u8]>::is_empty) {
            return Err(invalid("ERR idempotent ID must be non-empty"));
        }
        Ok(())
    }

    pub(super) fn token(self, fields: &[(&[u8], &[u8])]) -> io::Result<Cow<'a, [u8]>> {
        self.validate()?;
        if let Some(id) = self.id {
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

use crate::native::packed::take;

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
    pub fn decode(mut raw: &'a [u8]) -> io::Result<Self> {
        let mut state = Self::configured(StreamConfig::default());
        if raw.is_empty() {
            return Ok(state);
        }
        state.duration = u64::from(u32::from_le_bytes(take_array(&mut raw)?));
        state.max_size = u32::from_le_bytes(take_array(&mut raw)?) as usize;
        state.added = u64::from_le_bytes(take_array(&mut raw)?);
        state.duplicates = u64::from_le_bytes(take_array(&mut raw)?);
        if !StreamConfig::IDMP_DURATION.contains(&state.duration)
            || !StreamConfig::IDMP_MAX_SIZE.contains(&state.max_size)
        {
            return Err(corrupt());
        }
        while !raw.is_empty() {
            let producer = take(&mut raw)?;
            let n = u32::from_le_bytes(take_array(&mut raw)?) as usize;
            if producer.is_empty() || n > state.max_size {
                return Err(corrupt());
            }
            let mut entries = VecDeque::new();
            for _ in 0..n {
                let iid = take(&mut raw)?;
                let id = read_id(&mut raw)?;
                if iid.is_empty() {
                    return Err(corrupt());
                }
                entries.push_back((iid, id));
            }
            if !entries.is_empty() && state.producers.insert(producer, entries).is_some() {
                return Err(corrupt());
            }
        }
        Ok(state)
    }
    // IDMP expiry is an active maintenance operation, not a read-side lookup
    // filter. A newly recorded old stream ID remains visible until that cycle.
    pub fn expire(&mut self, now: u64) -> (bool, Option<u64>) {
        // XIDMPRECORD can register an older stream ID after a newer one.
        // Preserve insertion order for capacity eviction, but use each ID's
        // own timestamp for expiry and schedule the earliest surviving ID.
        let duration = self.duration * 1000;
        let mut next: Option<u64> = None;
        let mut removed = false;
        self.producers.retain(|_, entries| {
            entries.retain(|(_, id)| {
                let Some(at) = id.0.checked_add(duration) else {
                    return true;
                };
                if at <= now {
                    removed = true;
                    return false;
                }
                next = Some(next.map_or(at, |old| old.min(at)));
                true
            });
            !entries.is_empty()
        });
        (removed, next)
    }
    pub fn info(&self) -> StreamProducerInfo {
        StreamProducerInfo {
            duration: self.duration,
            max_size: self.max_size,
            added: self.added,
            duplicates: self.duplicates,
            producers: self.producers.len(),
            entries: self.producers.values().map(VecDeque::len).sum(),
        }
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
        .and_then(|image| nodes::split(image.records.data))
        .is_ok_and(|(_, registry)| registry_tracked(registry))
}

pub(in crate::native) fn expire(
    value: &[u8],
    now: u64,
) -> io::Result<(Change<Vec<u8>>, Option<u64>)> {
    let super::Opened {
        meta,
        records: pack,
        groups,
        ..
    } = open(Some(value))?;
    let mut registry = Registry::decode(nodes::split(pack.data)?.1)?;
    let (removed, next) = registry.expire(now);
    let change = if removed {
        Change::set(replace(meta, pack, groups, &registry)?)
    } else {
        Change::Keep
    };
    Ok((change, next))
}
