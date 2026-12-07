use super::{EntryRef, HashBytes, Instant, RandomState};
use crate::physical::Rows;

const PERMANENT: u32 = u32::MAX;
const BY_KEY: u32 = u32::MAX - 1;
enum DeadlineSlot {
    Live(Instant),
    Free(u32),
}
// A shard owns this typed slot arena. Handles can move during sweep because
// compact rows are their only owners, under the same exclusive guard.
const WARM_DEADLINES: usize = 128;
pub(crate) struct Deadlines {
    slots: Vec<DeadlineSlot>,
    free: [u32; 4],
    live: u32,
    excess: std::collections::HashMap<Box<[u8]>, Instant>,
}
impl Default for Deadlines {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: [PERMANENT; 4],
            live: 0,
            excess: Default::default(),
        }
    }
}
impl Deadlines {
    // Each list contains handles with the same minimum encoding width.
    // Prefer the largest eligible list so narrow rows can reuse low indices.
    fn class(id: u32) -> usize {
        if id < DIRECT_LIMIT {
            0
        } else if id < DIRECT_LIMIT << 8 {
            1
        } else if id < DIRECT_LIMIT << 16 {
            2
        } else {
            3
        }
    }
    fn sparse(&self) -> bool {
        self.live != 0
            && self.slots.capacity() > WARM_DEADLINES
            && self.live as usize <= self.slots.capacity() / 8
    }
    fn sparse_excess(&self) -> bool {
        !self.excess.is_empty()
            && self.excess.capacity() > WARM_DEADLINES
            && self.excess.len() <= self.excess.capacity() / 8
    }
    fn get(&self, id: u32, key: &[u8]) -> Option<Instant> {
        match id {
            PERMANENT => None,
            BY_KEY => Some(self.excess[key]),
            i => match self.slots[i as usize] {
                DeadlineSlot::Live(at) => Some(at),
                DeadlineSlot::Free(_) => unreachable!("occupied deadline slot"),
            },
        }
    }
    // The small handle is an optimization, not a limit on live deadlines.
    // A key outside its addressable range still carries the exact same Instant.
    fn claim(&mut self, key: &[u8], at: Instant, limit: u32) -> u32 {
        if let Some(head) = self.free[..=Self::class(limit - 1)]
            .iter_mut()
            .rev()
            .find(|head| **head != PERMANENT)
        {
            let id = *head;
            let slot = &mut self.slots[id as usize];
            let DeadlineSlot::Free(next) = *slot else {
                unreachable!("free deadline slot")
            };
            *head = next;
            *slot = DeadlineSlot::Live(at);
            self.live += 1;
            return id;
        }
        if self.slots.len() < limit as usize {
            let id = self.slots.len() as u32;
            self.slots.push(DeadlineSlot::Live(at));
            self.live += 1;
            return id;
        }
        self.excess.insert(key.into(), at);
        BY_KEY
    }
    fn assign(&mut self, id: &mut u32, key: &[u8], at: Option<Instant>, limit: u32) {
        if *id == PERMANENT && at.is_none() {
            return;
        }
        match (*id, at) {
            (PERMANENT, Some(at)) => *id = self.claim(key, at, limit),
            (BY_KEY, Some(at)) => *self.excess.get_mut(key).unwrap() = at,
            (BY_KEY, None) => {
                self.excess.remove(key);
                *id = PERMANENT;
            }
            (i, Some(at)) => self.slots[i as usize] = DeadlineSlot::Live(at),
            (i, None) => {
                let head = &mut self.free[Self::class(i)];
                self.slots[i as usize] = DeadlineSlot::Free(*head);
                *head = i;
                self.live -= 1;
                if self.live == 0 {
                    // Refill contiguously after a burst. Maintenance gives the
                    // allocation back if it is still idle when visited.
                    self.slots.clear();
                    self.free = [PERMANENT; 4];
                }
                *id = PERMANENT;
            }
        }
    }
}

const INLINE: usize = 20;
const DEADLINE_ESCAPE: u32 = (1 << 14) - 1;
const DIRECT_LIMIT: u32 = DEADLINE_ESCAPE - 1;

// On a 64-bit target the discriminant, these three header bytes and twenty
// data bytes occupy one 24-byte bucket. Larger deadlines use the keyed escape.
fn header_bits(header: &[u8; 3]) -> u32 {
    u32::from_le_bytes([header[0], header[1], header[2], 0])
}
fn header_bytes(bits: u32) -> [u8; 3] {
    [bits as u8, (bits >> 8) as u8, (bits >> 16) as u8]
}
const SHORT_KEY: usize = 16;
const OWNED_VALUE: usize = 106;

pub(crate) struct Heap {
    key_len: u8,
    key: [u8; SHORT_KEY],
    data: Vec<u8>,
}

pub(crate) enum Row {
    Inline {
        header: [u8; 3],
        bytes: [u8; INLINE],
    },
    Packed {
        deadline: u32,
        key_len: u16,
        bytes: Box<[u8]>,
    },
    LongKey {
        deadline: u32,
        packed: Box<(Box<[u8]>, usize)>,
    },
    Heap {
        deadline: u32,
        body: Box<Heap>,
    },
}

impl Row {
    fn new(key: &[u8], value: &[u8]) -> Self {
        if value.len() <= INLINE && key.len() <= INLINE - value.len() {
            let mut bytes = [0; INLINE];
            let used = key.len() + value.len();
            bytes[..key.len()].copy_from_slice(key);
            bytes[key.len()..used].copy_from_slice(value);
            Self::Inline {
                header: header_bytes((key.len() as u32) | ((used as u32) << 5)),
                bytes,
            }
        } else {
            let len = value.len().checked_add(key.len()).expect("row too large");
            let mut bytes = Vec::with_capacity(len);
            bytes.extend_from_slice(value);
            bytes.extend_from_slice(key);
            let bytes = bytes.into_boxed_slice();
            if let Ok(key_len) = u16::try_from(key.len()) {
                Self::Packed {
                    deadline: PERMANENT,
                    bytes,
                    key_len,
                }
            } else {
                Self::LongKey {
                    deadline: PERMANENT,
                    packed: Box::new((bytes, value.len())),
                }
            }
        }
    }

    fn owned(key: &[u8], value: Vec<u8>) -> Self {
        let mut short = [0; SHORT_KEY];
        short[..key.len()].copy_from_slice(key);
        Self::Heap {
            deadline: PERMANENT,
            body: Box::new(Heap {
                key_len: key.len() as u8,
                key: short,
                data: Heap::bounded(value),
            }),
        }
    }

    fn key(&self) -> &[u8] {
        match self {
            Self::Inline { header, bytes } => &bytes[..usize::from(header[0] & 31)],
            Self::Packed { bytes, key_len, .. } => &bytes[bytes.len() - usize::from(*key_len)..],
            Self::LongKey { packed, .. } => &packed.0[packed.1..],
            Self::Heap { body, .. } => &body.key[..usize::from(body.key_len)],
        }
    }

    fn value(&self) -> &[u8] {
        match self {
            Self::Inline { header, bytes } => {
                &bytes[usize::from(header[0] & 31)..((header_bits(header) >> 5) & 31) as usize]
            }
            Self::Packed { bytes, key_len, .. } => &bytes[..bytes.len() - usize::from(*key_len)],
            Self::LongKey { packed, .. } => &packed.0[..packed.1],
            Self::Heap { body, .. } => &body.data,
        }
    }
    fn extra_bytes(header: &[u8; 3]) -> usize {
        let used = ((header_bits(header) >> 5) & 31) as usize;
        (INLINE - used).min(3)
    }
    fn deadline(&self) -> u32 {
        match self {
            Self::Inline { header, bytes } => match header_bits(header) >> 10 {
                0 => PERMANENT,
                DEADLINE_ESCAPE => BY_KEY,
                tag => {
                    let n = Self::extra_bytes(header);
                    let mut high = [0_u8; 4];
                    high[..n].copy_from_slice(&bytes[INLINE - n..]);
                    u32::from_le_bytes(high) * DIRECT_LIMIT + (tag - 1)
                }
            },
            Self::Packed { deadline, .. }
            | Self::LongKey { deadline, .. }
            | Self::Heap { deadline, .. } => *deadline,
        }
    }
    fn set_id(&mut self, next: u32) {
        match self {
            Self::Inline { header, bytes } => {
                let tag = match next {
                    PERMANENT => 0,
                    BY_KEY => DEADLINE_ESCAPE,
                    id => {
                        let n = Self::extra_bytes(header);
                        let high = (id / DIRECT_LIMIT).to_le_bytes();
                        debug_assert!(high[n..].iter().all(|&b| b == 0));
                        bytes[INLINE - n..].copy_from_slice(&high[..n]);
                        (id % DIRECT_LIMIT) + 1
                    }
                };
                *header = header_bytes((header_bits(header) & 1023) | (tag << 10));
            }
            Self::Packed { deadline, .. }
            | Self::LongKey { deadline, .. }
            | Self::Heap { deadline, .. } => *deadline = next,
        }
    }
    fn expiry(&self, time: &Deadlines) -> Option<Instant> {
        if self.deadline() == PERMANENT {
            None
        } else {
            time.get(self.deadline(), self.key())
        }
    }
    fn direct_limit(&self) -> u32 {
        if let Self::Inline { header, .. } = self {
            let n = Self::extra_bytes(header);
            ((u64::from(DIRECT_LIMIT) << (8 * n)).min(u64::from(BY_KEY))) as u32
        } else {
            BY_KEY
        }
    }
    fn assign(&mut self, time: &mut Deadlines, at: Option<Instant>) {
        let mut id = self.deadline();
        if id == PERMANENT && at.is_none() {
            return;
        }
        time.assign(&mut id, self.key(), at, self.direct_limit());
        self.set_id(id);
    }
    fn view(&self, time: &Deadlines, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        let expires_at = self.expiry(time);
        if expires_at.is_some_and(|at| now() >= at) {
            return None;
        }
        Some(EntryRef {
            value: self.value(),
            expires_at,
        })
    }
    fn take_value(self) -> Vec<u8> {
        match self {
            Self::Heap { body, .. } => body.data,
            Self::Packed { key_len, bytes, .. } => {
                let value_len = bytes.len() - usize::from(key_len);
                let mut buffer = bytes.into_vec();
                buffer.truncate(value_len);
                buffer
            }
            Self::LongKey { packed, .. } => {
                let (bytes, len) = *packed;
                let mut v = bytes.into_vec();
                v.truncate(len);
                v
            }
            _ => self.value().to_vec(),
        }
    }
    fn retire(self) -> Option<Vec<u8>> {
        match self {
            Self::Inline { .. } => None,
            _ => Some(self.take_value()),
        }
    }
}
impl Heap {
    pub(super) fn replace_value(&mut self, value: &[u8]) -> Option<Vec<u8>> {
        let capacity = self.data.capacity();
        let len = value.len();
        let slack = (len / 4).min(4096);
        if len <= capacity && capacity - len <= slack {
            self.data.clear();
            self.data.extend_from_slice(value);
            return None;
        }
        let extra = if len > capacity && len - capacity <= slack {
            slack.min(usize::MAX - len)
        } else {
            // Accommodate a small rebound without retaining a size-class-sized
            // reserve after a shrink.
            let previous_extra = self.data.len().saturating_sub(len);
            if previous_extra <= slack.min(size_of::<usize>()) {
                previous_extra
            } else {
                0
            }
        };
        let mut next = Vec::with_capacity(len + extra);
        next.extend_from_slice(value);
        Some(std::mem::replace(&mut self.data, next))
    }
    // Avoid pinning an unrelated, oversized caller allocation for a small value.
    fn bounded(mut v: Vec<u8>) -> Vec<u8> {
        if v.capacity() - v.len() > (v.len() / 4).min(4096) {
            v.shrink_to_fit();
        }
        v
    }
}

pub(super) type Table = Rows<Row, Deadlines>;

impl Table {
    pub(super) fn find(&self, hash: u64, key: &[u8]) -> Option<usize> {
        self.entries.find_bucket_index(hash, |r| r.key() == key)
    }
    pub(super) fn entry(
        &self,
        i: usize,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        self.entries
            .get_bucket(i)
            .unwrap()
            .view(&self.metadata, now)
    }
    pub(super) fn locate(
        &self,
        hash: u64,
        key: &[u8],
        now: impl FnOnce() -> Instant,
    ) -> Option<(usize, Option<EntryRef<'_, [u8]>>)> {
        self.find(hash, key).map(|i| (i, self.entry(i, now)))
    }
    pub(super) fn read(&self, hash: u64, key: &[u8]) -> Option<&[u8]> {
        let row = self.lookup(hash, |r| r.key() == key)?;
        row.view(&self.metadata, Instant::now).map(|e| e.value)
    }
    pub(super) fn contains(&self, hash: u64, key: &[u8], permanent: bool) -> bool {
        self.lookup(hash, |r| r.key() == key).is_some_and(|r| {
            permanent
                || r.expiry(&self.metadata)
                    .is_none_or(|at| Instant::now() < at)
        })
    }
    pub(super) fn deadline(&self, hash: u64, key: &[u8]) -> Option<Option<Instant>> {
        self.lookup(hash, |r| r.key() == key)
            .map(|r| r.expiry(&self.metadata))
    }
    pub(super) fn set_deadline(&mut self, i: usize, at: Option<Instant>) {
        self.entries
            .get_bucket_mut(i)
            .unwrap()
            .assign(&mut self.metadata, at);
    }
    pub(super) fn expire_if(
        &mut self,
        hash: u64,
        key: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> bool {
        let Some(row) = self.entries.find_mut(hash, |r| r.key() == key) else {
            return false;
        };
        let old = row.expiry(&self.metadata);
        if old.is_some_and(|d| Instant::now() >= d) || !accept(old) {
            return false;
        }
        row.assign(&mut self.metadata, at);
        true
    }
    pub(super) fn needs_heap(key: &[u8], len: usize) -> bool {
        key.len() <= SHORT_KEY && len > OWNED_VALUE
    }
    fn install(
        &mut self,
        hasher: &RandomState,
        h: u64,
        i: Option<usize>,
        mut new: Row,
        at: Option<Instant>,
    ) -> Option<Row> {
        if let Some(i) = i {
            let old = self.entries.get_bucket_mut(i).unwrap();
            // A wide source handle may not fit inside the destination header.
            let old_id = old.deadline();
            let limit = new.direct_limit();
            if old_id < limit
                || old_id == PERMANENT
                || (old_id == BY_KEY && limit <= old.direct_limit())
            {
                new.set_id(old_id);
            } else {
                old.assign(&mut self.metadata, None);
            }
            new.assign(&mut self.metadata, at);
            Some(std::mem::replace(old, new))
        } else {
            new.assign(&mut self.metadata, at);
            self.entries
                .insert_unique(h, new, |r| hasher.hash_bytes(r.key()));
            None
        }
    }
    pub(super) fn put(
        &mut self,
        hasher: &RandomState,
        h: u64,
        i: Option<usize>,
        key: &[u8],
        value: &[u8],
        at: Option<Instant>,
    ) -> Option<Vec<u8>> {
        if let Some(i) = i {
            let row = self.entries.get_bucket_mut(i).unwrap();
            match row {
                Row::Inline { bytes, header }
                    if key.len() + value.len() == ((header_bits(header) >> 5) & 31) as usize =>
                {
                    let end = key.len() + value.len();
                    bytes[key.len()..end].copy_from_slice(value);
                    // Equal-length replacement leaves the deadline bytes beyond the payload intact.
                }
                Row::Packed { key_len, bytes, .. }
                    if bytes.len() - usize::from(*key_len) == value.len() =>
                {
                    bytes[..value.len()].copy_from_slice(value);
                }
                Row::LongKey { packed, .. } if packed.1 == value.len() => {
                    packed.0[..value.len()].copy_from_slice(value);
                }
                Row::Heap { body, .. } if value.len() > INLINE.saturating_sub(key.len()) => {
                    let retired = body.replace_value(value);
                    row.assign(&mut self.metadata, at);
                    return retired;
                }
                Row::Packed { .. }
                    if key.len() <= SHORT_KEY && value.len() > INLINE.saturating_sub(key.len()) =>
                {
                    // The first size change justifies a separate, reusable owner.
                    // Budget growth as if the original bytes had their own buffer.
                    let old_len = row.value().len();
                    let slack = (value.len() / 4).min(4096);
                    let extra = if value.len() > old_len && value.len() - old_len <= slack {
                        slack
                    } else if old_len.saturating_sub(value.len()) <= slack.min(size_of::<usize>()) {
                        old_len.saturating_sub(value.len())
                    } else {
                        0
                    };
                    let mut data = Vec::with_capacity(value.len().saturating_add(extra));
                    data.extend_from_slice(value);
                    return self
                        .install(hasher, h, Some(i), Row::owned(key, data), at)
                        .and_then(Row::retire);
                }
                _ => {
                    return self
                        .install(hasher, h, Some(i), Row::new(key, value), at)
                        .and_then(Row::retire);
                }
            }
            row.assign(&mut self.metadata, at);
            None
        } else {
            self.install(hasher, h, None, Row::new(key, value), at);
            None
        }
    }
    pub(super) fn put_owned(
        &mut self,
        hasher: &RandomState,
        h: u64,
        i: Option<usize>,
        key: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) -> Option<Vec<u8>> {
        if let Some(i) = i
            && let row = self.entries.get_bucket_mut(i).unwrap()
            && let Row::Heap { body, .. } = row
        {
            let old = std::mem::replace(&mut body.data, Heap::bounded(v));
            row.assign(&mut self.metadata, at);
            return Some(old);
        }
        if key.len() > SHORT_KEY || v.len() <= INLINE.saturating_sub(key.len()) {
            return self.put(hasher, h, i, key, &v, at);
        }
        self.install(hasher, h, i, Row::owned(key, v), at)
            .and_then(Row::retire)
    }
    pub(super) fn upsert(
        &mut self,
        hasher: &RandomState,
        h: u64,
        key: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<Vec<u8>> {
        let i = self.find(h, key);
        self.put(hasher, h, i, key, v, at)
    }
    pub(super) fn replace_if_present(
        &mut self,
        hasher: &RandomState,
        h: u64,
        key: &[u8],
        v: &[u8],
    ) -> (bool, Option<Vec<u8>>) {
        match self.locate(h, key, Instant::now) {
            Some((i, Some(_))) => (true, self.put(hasher, h, Some(i), key, v, None)),
            _ => (false, None),
        }
    }
    pub(super) fn exchange_heap(
        &mut self,
        hasher: &RandomState,
        h: u64,
        key: &[u8],
        v: Vec<u8>,
    ) -> (Option<Vec<u8>>, bool) {
        let entry = self.locate(h, key, Instant::now);
        let live = entry.is_some_and(|(_, e)| e.is_some());
        let pos = entry.map(|(i, _)| i);
        if let Some(i) = pos
            && let row = self.entries.get_bucket_mut(i).unwrap()
            && let Row::Heap { body, .. } = row
        {
            let old = std::mem::replace(&mut body.data, Heap::bounded(v));
            row.assign(&mut self.metadata, None);
            return (Some(old), live);
        }
        let old = self.install(hasher, h, pos, Row::owned(key, v), None);
        (
            old.and_then(|row| {
                if live {
                    Some(row.take_value())
                } else {
                    row.retire()
                }
            }),
            live,
        )
    }
    pub(super) fn exchange(
        &mut self,
        hasher: &RandomState,
        h: u64,
        key: &[u8],
        v: &[u8],
    ) -> Option<Vec<u8>> {
        let entry = self.locate(h, key, Instant::now);
        let live = entry.is_some_and(|(_, e)| e.is_some());
        let pos = entry.map(|(i, _)| i);
        let old = self.install(hasher, h, pos, Row::new(key, v), None);
        old.and_then(|row| live.then(|| row.take_value()))
    }
    fn extract(&mut self, i: usize) -> Row {
        let mut row = self.entries.get_bucket_entry(i).ok().unwrap().remove().0;
        row.assign(&mut self.metadata, None);
        row
    }
    pub(super) fn take_live_at(&mut self, i: usize) -> Vec<u8> {
        self.extract(i).take_value()
    }
    pub(super) fn remove(&mut self, i: usize) -> Option<Row> {
        let row = self.extract(i);
        (!matches!(row, Row::Inline { .. })).then_some(row)
    }
    pub(super) fn take(&mut self, h: u64, key: &[u8]) -> (Option<Vec<u8>>, Option<Row>) {
        let Some((i, entry)) = self.locate(h, key, Instant::now) else {
            return (None, None);
        };
        if entry.is_some() {
            (Some(self.take_live_at(i)), None)
        } else {
            (None, self.remove(i))
        }
    }
    pub(super) fn shrink_to_fit(&mut self, h: &RandomState) {
        self.entries.shrink_to_fit(|r| h.hash_bytes(r.key()));
    }
    pub(super) fn reclaim_idle_deadlines(&mut self) -> bool {
        let m = &mut self.metadata;
        if m.slots.is_empty() && m.slots.capacity() > WARM_DEADLINES {
            m.slots = Vec::new();
        }
        if m.excess.is_empty() && m.excess.capacity() > WARM_DEADLINES {
            m.excess = Default::default();
        }
        m.sparse() || m.sparse_excess()
    }
    pub(super) fn reap(&mut self, now: Instant, mut note: impl FnMut(Instant)) -> Vec<Vec<u8>> {
        let m = &mut self.metadata;
        let was_sparse = m.sparse();
        let mut old_slots = None;
        if was_sparse {
            let mut live = Vec::new();
            if live.try_reserve_exact(m.live as usize).is_ok() {
                // Number live slots in their previous order. The new handle is
                // never greater than the old one, regardless of the row shape.
                // The old allocation holds the forwarding index during this scan.
                for slot in &mut m.slots {
                    if let DeadlineSlot::Live(at) = *slot {
                        *slot = DeadlineSlot::Free(live.len() as u32);
                        live.push(DeadlineSlot::Live(at));
                    }
                }
                old_slots = Some(std::mem::replace(&mut m.slots, live));
                m.free = [PERMANENT; 4];
            }
        }
        let mut next = None;
        let expired = self
            .entries
            .extract_if(|r| {
                if let Some(old) = &old_slots
                    && r.deadline() < BY_KEY
                {
                    let DeadlineSlot::Free(new) = old[r.deadline() as usize] else {
                        unreachable!("untranslated slot")
                    };
                    r.set_id(new);
                }
                if let Some(at) = r.expiry(m) {
                    if at <= now {
                        r.assign(m, None);
                        return true;
                    }
                    next = Some(next.map_or(at, |old: Instant| old.min(at)));
                }
                false
            })
            .filter_map(Row::retire)
            .collect();
        if !was_sparse && m.sparse() {
            next = Some(now);
        }
        if m.sparse_excess() {
            let mut next = std::collections::HashMap::new();
            if next.try_reserve(m.excess.len()).is_ok() {
                next.extend(m.excess.drain());
                m.excess = next;
            }
        }
        self.reclaim_idle_deadlines();
        if let Some(at) = next {
            note(at)
        }
        expired
    }
}
