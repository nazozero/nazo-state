use super::{EntryRef, HashBytes, Instant, RandomState};
use crate::physical::Rows;
use crate::physical::time::Difference;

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
    clock: Option<Box<TimeWords>>,
    excess: std::collections::HashMap<Box<[u8]>, Instant>,
}
impl Default for Deadlines {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: [PERMANENT; 4],
            live: 0,
            clock: None,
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

type Owners = (Box<[u8]>, Vec<u8>);

// A returned Vec can outlive the store. A separate value allocation avoids
// pinning a much larger key, and owned large payloads can keep their buffer.
fn key_dominates(key_len: usize, value_len: usize) -> bool {
    key_len.saturating_sub(value_len) > size_of::<Owners>()
}
pub(super) fn separate_owned(key_len: usize, value_len: usize) -> bool {
    key_len > SHORT_KEY
        && (key_dominates(key_len, value_len)
            || value_len / 4 > key_len.saturating_add(size_of::<Owners>()))
}
pub(crate) enum Body<const INLINE: usize> {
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
    Separate {
        deadline: u32,
        owners: Box<Owners>,
    },
    Heap {
        deadline: u32,
        body: Box<Heap>,
    },
}

impl<const INLINE: usize> Body<INLINE> {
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
        } else if key.len() > SHORT_KEY && key_dominates(key.len(), value.len()) {
            Self::Separate {
                deadline: PERMANENT,
                owners: Box::new((key.into(), value.into())),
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
            Self::Separate { owners, .. } => &owners.0,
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
            Self::Separate { owners, .. } => &owners.1,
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
            | Self::Separate { deadline, .. }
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
            | Self::Separate { deadline, .. }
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
    fn take_value(self) -> Vec<u8> {
        match self {
            Self::Separate { owners, .. } => owners.1,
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
    pub(super) fn bounded(mut v: Vec<u8>) -> Vec<u8> {
        if v.capacity() - v.len() > (v.len() / 4).min(4096) {
            v.shrink_to_fit();
        }
        v
    }
}

// At least 2^60 disjoint IDs remain for exceptional timestamps. On supported
// platforms a Vec of non-zero-sized Instants cannot contain that many slots.
const SECOND_ORIGIN: u64 = 15 << 60;
// Reserve only the codes needed for every far slot that fits this address space.
const FAR: u64 = u64::MAX - (isize::MAX as u64 / size_of::<FarSlot>() as u64) - 1;
const _: () = assert!((isize::MAX as u64) / (size_of::<FarSlot>() as u64) < u64::MAX - FAR);
enum FarSlot {
    Live(Instant),
    Free(Option<usize>),
}

#[derive(Default)]
struct TimeWords {
    alternate: Option<Instant>,
    live: usize,
    origin: Option<Instant>,
    far: Vec<FarSlot>,
    free: Option<usize>,
    count: usize,
}
impl TimeWords {
    fn near(&mut self, at: Instant) -> Option<u64> {
        fn relative(origin: Instant, at: Instant) -> u128 {
            let delta = Difference::between(origin, at);
            delta.duration.as_nanos() * 2 + u128::from(!delta.before)
        }
        let origin = *self.origin.get_or_insert_with(Instant::now);
        let code = relative(origin, at);
        if code < SECOND_ORIGIN as u128 {
            return Some(code as u64);
        }
        let other = *self.alternate.get_or_insert(at);
        let second = relative(other, at);
        (second < u128::from(FAR - SECOND_ORIGIN)).then(|| SECOND_ORIGIN + second as u64)
    }
    fn get(&self, code: u64) -> Option<Instant> {
        if code == 0 {
            return None;
        }
        if code >= FAR {
            let FarSlot::Live(at) = self.far[(code - FAR) as usize] else {
                unreachable!("claimed far timestamp")
            };
            return Some(at);
        }
        let (origin, code) = if code >= SECOND_ORIGIN {
            (
                self.alternate.expect("second time origin"),
                code - SECOND_ORIGIN,
            )
        } else {
            (self.origin.expect("first time origin"), code)
        };
        let delta = Difference {
            duration: std::time::Duration::from_nanos(code >> 1),
            before: code & 1 == 0,
        };
        Some(delta.resolve(origin))
    }
    fn assign(&mut self, code: &mut u64, at: Option<Instant>) {
        if *code == 0 && at.is_none() {
            return;
        }
        match (*code == 0, at.is_some()) {
            (true, true) => self.live += 1,
            (false, false) => self.live -= 1,
            _ => {}
        }
        let next = at.map(|at| (at, self.near(at)));
        let new = match next {
            None => 0,
            Some((_, Some(near))) => near,
            Some((at, None)) => {
                if *code >= FAR {
                    self.far[(*code - FAR) as usize] = FarSlot::Live(at);
                    return;
                }
                let i = if let Some(i) = self.free {
                    let FarSlot::Free(next) = self.far[i] else {
                        unreachable!("free far timestamp")
                    };
                    self.free = next;
                    self.far[i] = FarSlot::Live(at);
                    i
                } else {
                    let i = self.far.len();
                    self.far.push(FarSlot::Live(at));
                    i
                };
                self.count += 1;
                FAR + i as u64
            }
        };
        if *code >= FAR {
            let i = (*code - FAR) as usize;
            self.far[i] = FarSlot::Free(self.free);
            self.count -= 1;
            self.free = Some(i);
            if self.count == 0 {
                self.far.clear();
                self.free = None;
            }
        }
        *code = new;
    }
    fn sparse(&self) -> bool {
        self.count != 0 && self.far.capacity() > 128 && self.count <= self.far.capacity() / 8
    }
}

pub(super) trait Clock: Copy + Default {
    const DIRECT: bool;
    fn bits(self) -> u64;
    fn from_bits(bits: u64) -> Self;
}
impl Clock for () {
    const DIRECT: bool = false;
    fn bits(self) -> u64 {
        0
    }
    fn from_bits(_: u64) -> Self {}
}
#[derive(Clone, Copy)]
pub(super) struct Stamp(u64);
impl Default for Stamp {
    fn default() -> Self {
        Self(0)
    }
}
impl Clock for Stamp {
    const DIRECT: bool = true;
    fn bits(self) -> u64 {
        self.0
    }
    fn from_bits(n: u64) -> Self {
        Self(n)
    }
}
struct Record<const N: usize, C: Clock> {
    body: Body<N>,
    when: C,
}
impl<const N: usize, C: Clock> std::ops::Deref for Record<N, C> {
    type Target = Body<N>;
    fn deref(&self) -> &Self::Target {
        &self.body
    }
}
impl<const N: usize, C: Clock> std::ops::DerefMut for Record<N, C> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.body
    }
}
impl<const N: usize, C: Clock> Record<N, C> {
    fn new(k: &[u8], v: &[u8]) -> Self {
        Self {
            body: Body::new(k, v),
            when: C::default(),
        }
    }
    fn owned(k: &[u8], v: Vec<u8>) -> Self {
        Self {
            body: Body::owned(k, v),
            when: C::default(),
        }
    }
    fn into_width<const D: usize>(self, time: &mut Deadlines) -> Record<D, C> {
        Record {
            body: self.body.into_width(time),
            when: self.when,
        }
    }
    fn retire(self) -> Option<Vec<u8>> {
        self.body.retire()
    }
    fn external(self) -> Option<Retired> {
        self.body.external()
    }
    fn take_value(self) -> Vec<u8> {
        self.body.take_value()
    }
    fn expiry(&self, m: &Deadlines) -> Option<Instant> {
        if !C::DIRECT {
            return self.body.expiry(m);
        }
        let encoded = self.when.bits();
        if encoded == 0 {
            return None;
        }
        m.clock.as_ref().unwrap().get(encoded)
    }
    fn assign(&mut self, m: &mut Deadlines, at: Option<Instant>) {
        if !C::DIRECT {
            return self.body.assign(m, at);
        }
        let mut word = self.when.bits();
        if word == 0 && at.is_none() {
            return;
        }
        m.clock
            .get_or_insert_with(Box::default)
            .assign(&mut word, at);
        self.when = C::from_bits(word);
    }
    fn view(&self, m: &Deadlines, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        let at = self.expiry(m);
        if at.is_some_and(|d| now() >= d) {
            return None;
        }
        Some(EntryRef {
            value: self.value(),
            expires_at: at,
        })
    }
}
type Bank<const N: usize, C> = Rows<Record<N, C>, Deadlines>;

impl<const INLINE: usize, C: Clock> Bank<INLINE, C> {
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
        mut new: Record<INLINE, C>,
        at: Option<Instant>,
    ) -> Option<Record<INLINE, C>> {
        if let Some(i) = i {
            let old = self.entries.get_bucket_mut(i).unwrap();
            // A wide source handle may not fit inside the destination header.
            new.when = old.when;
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
            match &mut row.body {
                Body::Inline { bytes, header }
                    if key.len() + value.len() == ((header_bits(header) >> 5) & 31) as usize =>
                {
                    let end = key.len() + value.len();
                    bytes[key.len()..end].copy_from_slice(value);
                    // Equal-length replacement leaves the deadline bytes beyond the payload intact.
                }
                Body::Separate { owners, .. } if owners.1.len() == value.len() => {
                    owners.1.copy_from_slice(value);
                }
                Body::Packed { key_len, bytes, .. }
                    if bytes.len() - usize::from(*key_len) == value.len() =>
                {
                    bytes[..value.len()].copy_from_slice(value);
                }
                Body::LongKey { packed, .. } if packed.1 == value.len() => {
                    packed.0[..value.len()].copy_from_slice(value);
                }
                Body::Heap { body, .. } if value.len() > INLINE.saturating_sub(key.len()) => {
                    let retired = body.replace_value(value);
                    row.assign(&mut self.metadata, at);
                    return retired;
                }
                Body::Packed { .. }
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
                        .install(hasher, h, Some(i), Record::owned(key, data), at)
                        .and_then(Record::retire);
                }
                _ => {
                    return self
                        .install(hasher, h, Some(i), Record::new(key, value), at)
                        .and_then(Record::retire);
                }
            }
            row.assign(&mut self.metadata, at);
            None
        } else {
            self.install(hasher, h, None, Record::new(key, value), at);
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
            && let Body::Heap { body, .. } = &mut row.body
        {
            let old = std::mem::replace(&mut body.data, Heap::bounded(v));
            row.assign(&mut self.metadata, at);
            return Some(old);
        }
        if key.len() > SHORT_KEY || v.len() <= INLINE.saturating_sub(key.len()) {
            return self.put(hasher, h, i, key, &v, at);
        }
        self.install(hasher, h, i, Record::owned(key, v), at)
            .and_then(Record::retire)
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
    fn exchange_separate(
        &mut self,
        hasher: &RandomState,
        h: u64,
        pos: Option<usize>,
        key: &mut Vec<u8>,
        value: Vec<u8>,
    ) -> (Option<Vec<u8>>, bool) {
        let live = pos.is_some_and(|i| self.entry(i, Instant::now).is_some());
        if let Some(i) = pos
            && let row = self.entries.get_bucket_mut(i).unwrap()
            && let Body::Separate { owners, .. } = &mut row.body
        {
            let old = std::mem::replace(&mut owners.1, value);
            row.assign(&mut self.metadata, None);
            return (Some(old), live);
        }
        let new = Record {
            body: Body::Separate {
                deadline: PERMANENT,
                owners: Box::new((std::mem::take(key).into_boxed_slice(), value)),
            },
            when: C::default(),
        };
        let old = self.install(hasher, h, pos, new, None);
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
    pub(super) fn exchange_heap(
        &mut self,
        hasher: &RandomState,
        h: u64,
        pos: Option<usize>,
        key: &[u8],
        v: Vec<u8>,
    ) -> (Option<Vec<u8>>, bool) {
        let live = pos.is_some_and(|i| self.entry(i, Instant::now).is_some());
        if let Some(i) = pos
            && let row = self.entries.get_bucket_mut(i).unwrap()
            && let Body::Heap { body, .. } = &mut row.body
        {
            let old = std::mem::replace(&mut body.data, Heap::bounded(v));
            row.assign(&mut self.metadata, None);
            return (Some(old), live);
        }
        let old = self.install(hasher, h, pos, Record::owned(key, v), None);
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
        pos: Option<usize>,
        key: &[u8],
        v: &[u8],
    ) -> Option<Vec<u8>> {
        let live = pos.is_some_and(|i| self.entry(i, Instant::now).is_some());
        let old = self.install(hasher, h, pos, Record::new(key, v), None);
        old.and_then(|row| live.then(|| row.take_value()))
    }
    fn extract(&mut self, i: usize) -> Record<INLINE, C> {
        let mut row = self.entries.get_bucket_entry(i).ok().unwrap().remove().0;
        row.assign(&mut self.metadata, None);
        row
    }
    pub(super) fn take_live_at(&mut self, i: usize) -> Body<INLINE> {
        self.extract(i).body
    }
    pub(super) fn remove(&mut self, i: usize) -> Option<Record<INLINE, C>> {
        let row = self.extract(i);
        (!matches!(row.body, Body::Inline { .. })).then_some(row)
    }
    pub(super) fn take(
        &mut self,
        h: u64,
        key: &[u8],
    ) -> (Option<Body<INLINE>>, Option<Record<INLINE, C>>) {
        let Some((i, entry)) = self.locate(h, key, Instant::now) else {
            return (None, None);
        };
        if entry.is_some() {
            (Some(self.take_live_at(i)), None)
        } else {
            (None, self.remove(i))
        }
    }
    fn repack_far(&mut self) {
        let Some(clock) = &mut self.metadata.clock else {
            return;
        };
        if clock.count == 0 {
            if clock.far.capacity() > 128 {
                clock.far = Vec::new();
            }
            return;
        }
        if !clock.sparse() {
            return;
        }
        let mut next = Vec::new();
        if next.try_reserve_exact(clock.count).is_err() {
            return;
        }
        for r in &mut self.entries {
            let code = r.when.bits();
            if code >= FAR {
                let at = clock.get(code).unwrap();
                r.when = C::from_bits(FAR + next.len() as u64);
                next.push(FarSlot::Live(at));
            }
        }
        clock.far = next;
        clock.free = None;
    }
    pub(super) fn shrink_to_fit(&mut self, h: &RandomState) {
        self.repack_far();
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
        if let Some(clock) = &mut m.clock
            && clock.count == 0
            && clock.far.capacity() > 128
        {
            clock.far = Vec::new();
        }
        m.clock.as_ref().is_some_and(|clock| clock.sparse())
            || (C::DIRECT
                && self.entries.capacity() > 128
                && self.entries.len() <= self.entries.capacity() / 8)
            || m.sparse()
            || m.sparse_excess()
    }
    pub(super) fn reap(
        &mut self,
        hash: &RandomState,
        now: Instant,
        mut note: impl FnMut(Instant),
    ) -> Vec<Vec<u8>> {
        if C::DIRECT {
            self.repack_far();
            let sparse_before =
                self.entries.capacity() > 128 && self.entries.len() <= self.entries.capacity() / 8;
            if sparse_before {
                self.entries.shrink_to_fit(|r| hash.hash_bytes(r.key()));
            }
            let time = &mut self.metadata;
            let mut first = None::<Instant>;
            let expired = self
                .entries
                .extract_if(|r| {
                    if let Some(at) = r.expiry(time) {
                        if at <= now {
                            r.assign(time, None);
                            return true;
                        }
                        first = Some(first.map_or(at, |old| old.min(at)));
                    }
                    false
                })
                .filter_map(Record::retire)
                .collect();
            if let Some(at) = first {
                note(at);
            }
            if !sparse_before
                && self.entries.capacity() > 128
                && self.entries.len() <= self.entries.capacity() / 8
            {
                note(now);
            }
            if self.metadata.clock.as_ref().is_some_and(|c| c.sparse()) {
                note(now);
            }
            return expired;
        }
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
            .filter_map(Record::retire)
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

const LEAN: usize = 20;
const WIDE: usize = 28;
const PAGE_BITS: usize = 0;
const PAGE_COUNT: usize = 1 << PAGE_BITS;
type Retired = Body<LEAN>;
pub(super) enum Taken {
    Lean(Body<LEAN>),
    Wide(Body<WIDE>),
}
impl Taken {
    pub(super) fn into_value(self) -> Vec<u8> {
        match self {
            Self::Lean(row) => row.take_value(),
            Self::Wide(row) => row.take_value(),
        }
    }
}

// Hash bits 32.. belong to the public shard selector. Bits 24..26 select
// the group, keeping both the low bucket range and high SIMD tags independent.
fn page_id(hash: u64) -> usize {
    (hash >> 24) as usize & (PAGE_COUNT - 1)
}
fn position(page: usize, index: usize) -> usize {
    (index << PAGE_BITS) | page
}

impl<const N: usize> Body<N> {
    fn into_width<const D: usize>(self, time: &mut Deadlines) -> Body<D> {
        let old = self.deadline();
        let old_limit = self.direct_limit();
        let at = self.expiry(time);
        let mut next = match self {
            Self::Separate { owners, .. } => Body::Separate {
                owners,
                deadline: PERMANENT,
            },
            Self::Heap { body, .. } => Body::Heap {
                body,
                deadline: PERMANENT,
            },
            Self::LongKey { packed, .. } => Body::LongKey {
                packed,
                deadline: PERMANENT,
            },
            Self::Packed { key_len, bytes, .. } if bytes.len() > D => Body::Packed {
                key_len,
                bytes,
                deadline: PERMANENT,
            },
            row => Body::<D>::new(row.key(), row.value()),
        };
        if old == PERMANENT {
            return next;
        }
        let limit = next.direct_limit();
        if old < limit || (old == BY_KEY && limit <= old_limit) {
            next.set_id(old);
        } else {
            let mut id = old;
            time.assign(&mut id, next.key(), None, old_limit);
            next.assign(time, at);
        }
        next
    }
    fn external(self) -> Option<Retired> {
        match self {
            Self::Inline { .. } => None,
            Self::Packed {
                bytes,
                key_len,
                deadline,
            } => Some(Body::Packed {
                bytes,
                key_len,
                deadline,
            }),
            Self::Separate { owners, deadline } => Some(Body::Separate { owners, deadline }),
            Self::LongKey { packed, deadline } => Some(Body::LongKey { packed, deadline }),
            Self::Heap { body, deadline } => Some(Body::Heap { body, deadline }),
        }
    }
}
impl<const N: usize, C: Clock> Bank<N, C> {
    fn wider_saves_bytes(&self, incoming: Option<usize>) -> bool {
        if self.entries.is_empty() {
            return incoming.is_some_and(|n| (LEAN + 1..=WIDE).contains(&n));
        }
        let mut medium_bytes = incoming
            .filter(|n| (LEAN + 1..=WIDE).contains(n))
            .unwrap_or(0);
        for row in &self.entries {
            if matches!(
                row.body,
                Body::Heap { .. } | Body::LongKey { .. } | Body::Separate { .. }
            ) {
                continue;
            }
            let bytes = row.key().len() + row.value().len();
            if (LEAN + 1..=WIDE).contains(&bytes) {
                medium_bytes += bytes as usize;
            }
        }
        let target_len = self.entries.len() + usize::from(incoming.is_some());
        let buckets = target_len
            .saturating_mul(8)
            .div_ceil(7)
            .max(4)
            .next_power_of_two();
        medium_bytes > buckets * (size_of::<Record<WIDE, C>>() - size_of::<Record<LEAN, C>>())
    }
    fn into_bank<const D: usize>(&mut self, hash: &RandomState, capacity: usize) -> Bank<D, C> {
        let mut next: Bank<D, C> = Bank::with_capacity(capacity);
        next.metadata = std::mem::take(&mut self.metadata);
        for row in self.entries.drain() {
            let h = hash.hash_bytes(row.key());
            let row = row.into_width(&mut next.metadata);
            next.entries
                .insert_unique(h, row, |r| hash.hash_bytes(r.key()));
        }
        next
    }
}
enum Page<C: Clock> {
    Lean(Bank<LEAN, C>),
    Wide(Bank<WIDE, C>),
}
impl<C: Clock> Default for Page<C> {
    fn default() -> Self {
        Self::Lean(Bank::with_capacity(0))
    }
}
macro_rules! visit {
    ($page:expr, $bank:ident => $op:expr) => {
        match $page {
            Page::Lean($bank) => $op,
            Page::Wide($bank) => $op,
        }
    };
}
impl<C: Clock> Page<C> {
    fn choose(&mut self, hash: &RandomState, incoming: Option<usize>) {
        match self {
            Self::Lean(bank) if bank.wider_saves_bytes(incoming) => {
                *self = Self::Wide(
                    bank.into_bank(hash, bank.entries.len() + usize::from(incoming.is_some())),
                );
            }
            Self::Wide(bank) if !bank.wider_saves_bytes(incoming) => {
                *self = Self::Lean(
                    bank.into_bank(hash, bank.entries.len() + usize::from(incoming.is_some())),
                );
            }
            _ => {}
        }
    }
    fn may_grow(&self) -> bool {
        visit!(self,b=>b.entries.len()==b.entries.capacity())
    }
    fn on_vacancy(&mut self, hash: &RandomState, len: usize) {
        if self.may_grow() {
            self.choose(hash, Some(len));
        }
    }
}
#[derive(Default)]
pub(super) struct Groups<C: Clock> {
    pages: [Page<C>; PAGE_COUNT],
}
impl<C: Clock> Groups<C> {
    fn page(&self, h: u64) -> &Page<C> {
        &self.pages[page_id(h)]
    }
    pub(super) fn needs_heap(key: &[u8], len: usize) -> bool {
        Bank::<LEAN, C>::needs_heap(key, len)
    }
    pub(super) fn read(&self, h: u64, k: &[u8]) -> Option<&[u8]> {
        visit!(self.page(h),b=>b.read(h,k))
    }
    pub(super) fn contains(&self, h: u64, k: &[u8], permanent: bool) -> bool {
        visit!(self.page(h),b=>b.contains(h,k,permanent))
    }
    pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<usize> {
        let p = page_id(h);
        visit!(&self.pages[p],b=>b.find(h,k)).map(|i| position(p, i))
    }
    pub(super) fn entry(
        &self,
        index: usize,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        visit!(&self.pages[index&(PAGE_COUNT-1)],b=>b.entry(index>>PAGE_BITS,now))
    }
    pub(super) fn deadline(&self, h: u64, k: &[u8]) -> Option<Option<Instant>> {
        visit!(self.page(h),b=>b.deadline(h,k))
    }
    pub(super) fn set_deadline(&mut self, index: usize, at: Option<Instant>) {
        visit!(&mut self.pages[index&(PAGE_COUNT-1)],b=>b.set_deadline(index>>PAGE_BITS,at))
    }
    pub(super) fn expire_if(
        &mut self,
        h: u64,
        k: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> bool {
        visit!(&mut self.pages[page_id(h)],b=>b.expire_if(h,k,at,accept))
    }
    pub(super) fn put(
        &mut self,
        hash: &RandomState,
        h: u64,
        idx: Option<usize>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<Vec<u8>> {
        let p = &mut self.pages[page_id(h)];
        visit!(p,b=>b.put(hash,h,idx.map(|i|i>>PAGE_BITS),k,v,at))
    }
    pub(super) fn put_owned(
        &mut self,
        hash: &RandomState,
        h: u64,
        idx: Option<usize>,
        k: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) -> Option<Vec<u8>> {
        let p = &mut self.pages[page_id(h)];
        visit!(p,b=>b.put_owned(hash,h,idx.map(|i|i>>PAGE_BITS),k,v,at))
    }
    pub(super) fn replace_if_present(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
    ) -> (bool, Option<Vec<u8>>) {
        visit!(&mut self.pages[page_id(h)],b=>b.replace_if_present(hash,h,k,v))
    }
    fn exchange_separate(
        &mut self,
        hash: &RandomState,
        h: u64,
        pos: Option<usize>,
        k: &mut Vec<u8>,
        v: Vec<u8>,
    ) -> (Option<Vec<u8>>, bool) {
        visit!(&mut self.pages[page_id(h)],b=>b.exchange_separate(hash,h,pos.map(|i|i>>PAGE_BITS),k,v))
    }
    pub(super) fn exchange_heap(
        &mut self,
        hash: &RandomState,
        h: u64,
        pos: Option<usize>,
        k: &[u8],
        v: Vec<u8>,
    ) -> (Option<Vec<u8>>, bool) {
        visit!(&mut self.pages[page_id(h)],b=>b.exchange_heap(hash,h,pos.map(|i|i>>PAGE_BITS),k,v))
    }
    pub(super) fn exchange(
        &mut self,
        hash: &RandomState,
        h: u64,
        pos: Option<usize>,
        k: &[u8],
        v: &[u8],
    ) -> Option<Vec<u8>> {
        visit!(&mut self.pages[page_id(h)],b=>b.exchange(hash,h,pos.map(|i|i>>PAGE_BITS),k,v))
    }
    pub(super) fn take_live_at(&mut self, i: usize) -> Taken {
        match &mut self.pages[i & (PAGE_COUNT - 1)] {
            Page::Lean(b) => Taken::Lean(b.take_live_at(i >> PAGE_BITS)),
            Page::Wide(b) => Taken::Wide(b.take_live_at(i >> PAGE_BITS)),
        }
    }
    pub(super) fn remove(&mut self, i: usize) -> Option<Retired> {
        visit!(&mut self.pages[i&(PAGE_COUNT-1)],b=>b.remove(i>>PAGE_BITS).and_then(Record::external))
    }
    pub(super) fn take(&mut self, h: u64, k: &[u8]) -> (Option<Taken>, Option<Retired>) {
        match &mut self.pages[page_id(h)] {
            Page::Lean(b) => {
                let (v, r) = b.take(h, k);
                (v.map(Taken::Lean), r.and_then(Record::external))
            }
            Page::Wide(b) => {
                let (v, r) = b.take(h, k);
                (v.map(Taken::Wide), r.and_then(Record::external))
            }
        }
    }
    pub(super) fn shrink_to_fit(&mut self, hash: &RandomState) {
        for p in &mut self.pages {
            p.choose(hash, None);
            visit!(p,b=>b.shrink_to_fit(hash));
        }
    }
    pub(super) fn reclaim_idle_deadlines(&mut self) -> bool {
        let mut sparse = false;
        for p in &mut self.pages {
            sparse |= visit!(p,b=>b.reclaim_idle_deadlines());
        }
        sparse
    }
    pub(super) fn reap(
        &mut self,
        hash: &RandomState,
        now: Instant,
        mut note: impl FnMut(Instant),
    ) -> Vec<Vec<u8>> {
        let mut expired = Vec::new();
        for p in &mut self.pages {
            expired.append(&mut visit!(p,b=>b.reap(hash,now,&mut note)));
        }
        expired
    }
}

// Selection only occurs when the key first becomes resident. Keeping a row in
// its original leaf lets an expiry-only update preserve even an inline address.
// Exactly one time representation is active per shard, across all of its width groups.
// A point read picks one group and probes one primary table.
pub(super) enum Table {
    Plain(Groups<()>),
    Direct(Groups<Stamp>),
}
impl Default for Table {
    fn default() -> Self {
        Self::Plain(Groups::default())
    }
}
macro_rules! selected {
    ($s:expr,$g:ident=>$e:expr) => {
        match $s {
            Table::Plain($g) => $e,
            Table::Direct($g) => $e,
        }
    };
}
impl<const N: usize, C: Clock> Bank<N, C> {
    fn convert_clock<D: Clock>(&mut self, s: &RandomState) -> Bank<N, D> {
        let mut next = Bank::with_capacity(self.entries.len());
        for old in self.entries.drain() {
            let at = old.expiry(&self.metadata);
            let mut row = Record {
                body: old.body,
                when: D::default(),
            };
            row.body.set_id(PERMANENT);
            row.assign(&mut next.metadata, at);
            let h = s.hash_bytes(row.key());
            next.entries
                .insert_unique(h, row, |r| s.hash_bytes(r.key()));
        }
        next
    }
    fn counts(&self) -> (usize, usize, usize) {
        let live = if C::DIRECT {
            self.metadata.clock.as_ref().map_or(0, |time| time.live)
        } else {
            self.metadata.live as usize + self.metadata.excess.len()
        };
        (self.entries.len(), self.entries.capacity(), live)
    }
}
impl<C: Clock> Groups<C> {
    fn counts(&self) -> (usize, usize, usize) {
        self.pages
            .iter()
            .map(|p| visit!(p,b=>b.counts()))
            .fold((0, 0, 0), |(n, c, t), (nn, cc, tt)| {
                (n + nn, c + cc, t + tt)
            })
    }
    fn convert<D: Clock>(&mut self, s: &RandomState) -> Groups<D> {
        Groups {
            pages: std::array::from_fn(|i| match &mut self.pages[i] {
                Page::Lean(b) => Page::Lean(b.convert_clock(s)),
                Page::Wide(b) => Page::Wide(b.convert_clock(s)),
            }),
        }
    }
}
impl Groups<()> {
    fn escape_entry_bytes(&self) -> u128 {
        let entries = self
            .pages
            .iter()
            .map(|p| visit!(p,b=>b.metadata.excess.len()))
            .sum::<usize>();
        entries as u128
            * size_of::<(Box<[u8]>, Instant)>().saturating_sub(size_of::<DeadlineSlot>()) as u128
    }
}
impl Groups<Stamp> {
    // Replay handle claims in the source iteration order used by convert_clock.
    // The sparse projection already charges every timed row for one arena slot.
    // An escaped row instead owns a hash-map entry and a copy of its whole key.
    fn escape_bytes_cover(&self, mut savings: u128) -> bool {
        for page in &self.pages {
            let mut next_slot = 0;
            let covered = visit!(page, bank => {
                bank.entries.iter().filter(|row| row.when.bits() != 0).any(|row| {
                    if next_slot < row.direct_limit() {
                        next_slot += 1;
                        return false;
                    }
                    let extra = size_of::<(Box<[u8]>, Instant)>()
                        .saturating_sub(size_of::<DeadlineSlot>()) as u128
                        + row.key().len() as u128;
                    savings = savings.saturating_sub(extra);
                    savings == 0
                })
            });
            if covered {
                return true;
            }
        }
        false
    }
}
impl Table {
    fn rebalance(&mut self, s: &RandomState, incoming: Option<bool>) {
        let (len, cap, timed) = selected!(&*self,g=>g.counts());
        let extras = usize::from(incoming.is_some());
        let active = timed + usize::from(incoming == Some(true));
        let slot_bytes = active as u128 * size_of::<DeadlineSlot>() as u128;
        let word_bytes = (cap.max(len + extras) as u128 * 8).div_ceil(7) * size_of::<u64>() as u128;
        let direct = if len == 0 {
            active != 0
        } else if let Self::Direct(groups) = self {
            slot_bytes >= word_bytes
                || (active > DIRECT_LIMIT as usize
                    && groups.escape_bytes_cover(word_bytes - slot_bytes))
        } else {
            let Self::Plain(groups) = self else {
                unreachable!()
            };
            slot_bytes + groups.escape_entry_bytes() > word_bytes
        };
        match self {
            Self::Plain(g) if direct => *self = Self::Direct(g.convert(s)),
            Self::Direct(g) if !direct => *self = Self::Plain(g.convert(s)),
            _ => {}
        }
    }
    // Rebalancing may move every bucket. Run it only after establishing
    // vacancy, so each occupied index remains valid until the operation ends.
    fn before_new(&mut self, s: &RandomState, h: u64, len: usize, timed: bool) {
        if selected!(&*self,g=>g.page(h).may_grow()) {
            self.rebalance(s, Some(timed));
            selected!(self,g=>g.pages[page_id(h)].on_vacancy(s,len));
        }
    }
    pub(super) fn needs_heap(k: &[u8], n: usize) -> bool {
        Groups::<()>::needs_heap(k, n)
    }
    pub(super) fn read(&self, h: u64, k: &[u8]) -> Option<&[u8]> {
        selected!(self,g=>g.read(h,k))
    }
    pub(super) fn contains(&self, h: u64, k: &[u8], permanent: bool) -> bool {
        selected!(self,g=>g.contains(h,k,permanent))
    }
    pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<usize> {
        selected!(self,g=>g.find(h,k))
    }
    pub(super) fn entry(
        &self,
        i: usize,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        selected!(self,g=>g.entry(i,now))
    }
    pub(super) fn locate(
        &self,
        h: u64,
        k: &[u8],
        now: impl FnOnce() -> Instant,
    ) -> Option<(usize, Option<EntryRef<'_, [u8]>>)> {
        self.find(h, k).map(|i| (i, self.entry(i, now)))
    }
    pub(super) fn deadline(&self, h: u64, k: &[u8]) -> Option<Option<Instant>> {
        selected!(self,g=>g.deadline(h,k))
    }
    pub(super) fn set_deadline(&mut self, i: usize, at: Option<Instant>) {
        selected!(self,g=>g.set_deadline(i,at))
    }
    pub(super) fn expire_if(
        &mut self,
        h: u64,
        k: &[u8],
        at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> bool {
        selected!(self,g=>g.expire_if(h,k,at,accept))
    }
    pub(super) fn put(
        &mut self,
        s: &RandomState,
        h: u64,
        i: Option<usize>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<Vec<u8>> {
        if i.is_none() {
            self.before_new(s, h, k.len() + v.len(), at.is_some());
        }
        selected!(self,g=>g.put(s,h,i,k,v,at))
    }
    pub(super) fn put_owned(
        &mut self,
        s: &RandomState,
        h: u64,
        i: Option<usize>,
        k: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) -> Option<Vec<u8>> {
        if i.is_none() {
            self.before_new(s, h, k.len() + v.len(), at.is_some());
        }
        selected!(self,g=>g.put_owned(s,h,i,k,v,at))
    }
    pub(super) fn upsert(
        &mut self,
        s: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<Vec<u8>> {
        let i = self.find(h, k);
        self.put(s, h, i, k, v, at)
    }
    pub(super) fn replace_if_present(
        &mut self,
        s: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
    ) -> (bool, Option<Vec<u8>>) {
        selected!(self,g=>g.replace_if_present(s,h,k,v))
    }
    pub(super) fn exchange_separate(
        &mut self,
        s: &RandomState,
        h: u64,
        k: &mut Vec<u8>,
        value: Vec<u8>,
    ) -> (Option<Vec<u8>>, bool) {
        let i = self.find(h, k);
        if i.is_none() {
            self.before_new(s, h, k.len() + value.len(), false);
        }
        selected!(self,g=>g.exchange_separate(s,h,i,k,value))
    }
    pub(super) fn exchange_heap(
        &mut self,
        s: &RandomState,
        h: u64,
        k: &[u8],
        v: Vec<u8>,
    ) -> (Option<Vec<u8>>, bool) {
        let i = self.find(h, k);
        if i.is_none() {
            self.before_new(s, h, k.len() + v.len(), false);
        }
        selected!(self,g=>g.exchange_heap(s,h,i,k,v))
    }
    pub(super) fn exchange(
        &mut self,
        s: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
    ) -> Option<Vec<u8>> {
        let i = self.find(h, k);
        if i.is_none() {
            self.before_new(s, h, k.len() + v.len(), false);
        }
        selected!(self,g=>g.exchange(s,h,i,k,v))
    }
    pub(super) fn take_live_at(&mut self, i: usize) -> Taken {
        selected!(self,g=>g.take_live_at(i))
    }
    pub(super) fn remove(&mut self, i: usize) -> Option<Retired> {
        selected!(self,g=>g.remove(i))
    }
    pub(super) fn take(&mut self, h: u64, k: &[u8]) -> (Option<Taken>, Option<Retired>) {
        selected!(self,g=>g.take(h,k))
    }
    pub(super) fn shrink_to_fit(&mut self, s: &RandomState) {
        self.rebalance(s, None);
        selected!(self,g=>g.shrink_to_fit(s))
    }
    pub(super) fn reclaim_idle_deadlines(&mut self) -> bool {
        let thin = match self {
            Self::Direct(g) => {
                let (_, c, t) = g.counts();
                c > WARM_DEADLINES && t <= c / 8
            }
            Self::Plain(g) => {
                let (_, c, t) = g.counts();
                c > WARM_DEADLINES
                    && t as u128 * size_of::<DeadlineSlot>() as u128 + g.escape_entry_bytes()
                        > (c as u128 * 8).div_ceil(7) * 8
            }
        };
        selected!(self,g=>g.reclaim_idle_deadlines()) || thin
    }
    pub(super) fn reap(
        &mut self,
        s: &RandomState,
        now: Instant,
        note: impl FnMut(Instant),
    ) -> Vec<Vec<u8>> {
        let retired = selected!(&mut *self,g=>g.reap(s,now,note));
        self.rebalance(s, None);
        retired
    }
}
