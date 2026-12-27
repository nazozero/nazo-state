use super::HashBytes;
use super::access::{self, Access};
use super::{EntryRef, HashTable, Instant, RandomState};

// Small identifiers fit two machine words. Larger keys occupy a single allocation with the payload.
pub(super) const SHORT_KEY: usize = 16;
pub(super) const MAX_VALUE_SLACK: usize = 4096;
// Inline width is local to a shard; larger values keep a separate owned buffer.
mod compact;
pub(super) mod resident;
pub(super) use resident::Payload;
pub use resident::{ContainerDelta, NativeSet, ScopeEntry, ScopedSets};
#[cfg(feature = "persistence")]
pub(crate) use resident::{MemberEdit, MemberGroup};
pub(crate) type RetiredPayload = Payload<Vec<u8>>;
impl RetiredPayload {
    pub(crate) fn detached(self, key_len: usize) -> Vec<u8> {
        let mut bytes = self.into_vec();
        if key_len > SHORT_KEY {
            bytes.truncate(bytes.len() - key_len);
        }
        bytes
    }
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(
    size_of::<Heap>() == 48 && size_of::<Row<Heap, ()>>() == 48 && size_of::<Packed>() == 24
);
use compact::Compact;
use std::sync::atomic::AtomicU32;

#[inline]
fn key_eq(a: &[u8], b: &[u8]) -> bool {
    match (
        <&[u8; SHORT_KEY]>::try_from(a),
        <&[u8; SHORT_KEY]>::try_from(b),
    ) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}
fn direct_expiry(k: &[u8], v: &[u8], vacant: bool, at: Option<Instant>) -> bool {
    at.is_some() && vacant && v.len() > compact::INLINE_CAPACITY - k.len()
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Footprint {
    pub(super) allocated: usize,
    pub(super) payload: usize,
}
pub(super) type Taken = (RetiredPayload, Footprint);
// Previous buffer and its liveness at replacement. Retire expired owners after unlocking.
type Exchange = (Option<RetiredPayload>, bool);
impl std::ops::Add for Footprint {
    type Output = Self;
    fn add(self, r: Self) -> Self {
        Self {
            allocated: self.allocated + r.allocated,
            payload: self.payload + r.payload,
        }
    }
}
impl std::ops::Sub for Footprint {
    type Output = Self;
    fn sub(self, r: Self) -> Self {
        Self {
            allocated: self.allocated - r.allocated,
            payload: self.payload - r.payload,
        }
    }
}
impl std::ops::AddAssign for Footprint {
    fn add_assign(&mut self, r: Self) {
        *self = *self + r;
    }
}
impl std::ops::SubAssign for Footprint {
    fn sub_assign(&mut self, r: Self) {
        *self = *self - r;
    }
}

pub(crate) trait Storage {
    const INLINE_STAMP: bool = false;
    fn new(key: &[u8], value: &[u8]) -> Self;
    fn key(&self) -> &[u8];
    fn matches_key(&self, key: &[u8]) -> bool {
        key_eq(self.key(), key)
    }
    fn value(&self) -> &[u8];
    fn value_mut(&mut self) -> &mut [u8];
    fn stamp(&self) -> Option<&AtomicU32> {
        None
    }
    fn raw_storage(&self) -> bool {
        true
    }
    fn allocated_bytes(&self) -> usize {
        0
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            allocated: self.allocated_bytes(),
            payload: self.key().len() + self.value().len(),
        }
    }
    fn no_evict(&self) -> bool {
        false
    }
    fn set_no_evict(&mut self, enabled: bool) {
        assert!(
            !enabled,
            "key metadata is unavailable in this storage layout"
        );
    }
}

const PACKED_NO_EVICT: usize = 1usize << (usize::BITS - 1);

pub(crate) struct Packed {
    bytes: Payload<Box<[u8]>>,
    value_len: usize,
}
impl Packed {
    pub(super) fn from_value(key: &[u8], mut value: Vec<u8>) -> Self {
        let value_len = value.len();
        value.reserve_exact(key.len());
        value.extend_from_slice(key);
        Self {
            bytes: Payload::Raw(value.into_boxed_slice()),
            value_len,
        }
    }
}
// Only bytes about to be initialized are candidates for prefaulting. A
// replacement may reserve additional rebound capacity that stays untouched.
fn payload_buffer(capacity: usize, initialized: usize) -> Vec<u8> {
    #[cfg(target_os = "linux")]
    {
        if capacity >= nazo_linux_io::PREFAULT_MIN_BYTES
            && let Some(v) = super::reuse::take(capacity)
        {
            return v;
        }
        let mut data = Vec::with_capacity(capacity);
        nazo_linux_io::prefault_cold(&mut data.spare_capacity_mut()[..initialized]);
        data
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = initialized;
        Vec::with_capacity(capacity)
    }
}

pub(super) fn copy_payload(value: &[u8]) -> Vec<u8> {
    #[cfg(target_os = "linux")]
    if value.len() >= nazo_linux_io::PREFAULT_MIN_BYTES {
        let mut bytes = payload_buffer(value.len(), value.len());
        bytes.extend_from_slice(value);
        return bytes;
    }
    value.to_vec()
}

impl Storage for Packed {
    fn raw_storage(&self) -> bool {
        matches!(self.bytes, Payload::Raw(_))
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            allocated: self.bytes.capacity(),
            payload: self.bytes.len(),
        }
    }
    fn allocated_bytes(&self) -> usize {
        self.bytes.capacity()
    }
    fn no_evict(&self) -> bool {
        self.value_len & PACKED_NO_EVICT != 0
    }
    fn set_no_evict(&mut self, enabled: bool) {
        self.value_len =
            (self.value_len & !PACKED_NO_EVICT) | if enabled { PACKED_NO_EVICT } else { 0 };
    }
    fn new(key: &[u8], value: &[u8]) -> Self {
        let len = value
            .len()
            .checked_add(key.len())
            .expect("byte row exceeds address space");
        let mut data = payload_buffer(len, len);
        data.extend_from_slice(value);
        data.extend_from_slice(key);
        Self {
            bytes: Payload::Raw(data.into_boxed_slice()),
            value_len: value.len(),
        }
    }
    fn key(&self) -> &[u8] {
        match &self.bytes {
            Payload::Raw(b) => &b[self.value_len & !PACKED_NO_EVICT..],
            Payload::Native(s) => s.suffix(),
        }
    }
    fn value(&self) -> &[u8] {
        match &self.bytes {
            Payload::Raw(bytes) => &bytes[..self.value_len & !PACKED_NO_EVICT],
            Payload::Native(container) => {
                // A resident value can grow without updating the packed row.
                // Only the suffix is invariant across materializations.
                let image = &*self.bytes;
                &image[..image.len() - container.suffix().len()]
            }
        }
    }
    fn value_mut(&mut self) -> &mut [u8] {
        debug_assert!(
            self.raw_storage(),
            "native payload must be detached before patching"
        );
        &mut self.bytes[..self.value_len & !PACKED_NO_EVICT]
    }
}
const HEAP_DEADLINE_SHIFT: u32 = 5;
const HEAP_SMALL_SEEN: u32 = 1 << 30;
const HEAP_NO_EVICT: u32 = 1 << 31;
const HEAP_FLAGS: u32 = HEAP_NO_EVICT | HEAP_SMALL_SEEN;
const HEAP_DEADLINE_ESCAPE: u32 = (u32::MAX >> 2) >> HEAP_DEADLINE_SHIFT;
const HEAP_DEADLINE_LIMIT: u32 = HEAP_DEADLINE_ESCAPE - 1;

pub(super) struct Heap {
    data: Payload<Vec<u8>>,
    key: [u8; SHORT_KEY],
    header: u32,
    pub(super) stamp: AtomicU32,
}
impl Storage for Heap {
    const INLINE_STAMP: bool = true;
    fn stamp(&self) -> Option<&AtomicU32> {
        Some(&self.stamp)
    }
    fn raw_storage(&self) -> bool {
        matches!(self.data, Payload::Raw(_))
    }
    fn footprint(&self) -> Footprint {
        Footprint {
            allocated: self.data.capacity(),
            payload: self.key().len() + self.data.len(),
        }
    }
    fn allocated_bytes(&self) -> usize {
        self.data.capacity()
    }
    fn no_evict(&self) -> bool {
        self.header & HEAP_NO_EVICT != 0
    }
    fn set_no_evict(&mut self, enabled: bool) {
        self.header = (self.header & !HEAP_NO_EVICT) | if enabled { HEAP_NO_EVICT } else { 0 };
    }
    fn new(key: &[u8], value: &[u8]) -> Self {
        Self::owned(key, copy_payload(value))
    }
    fn key(&self) -> &[u8] {
        &self.key[..(self.header & 31) as usize]
    }
    fn matches_key(&self, key: &[u8]) -> bool {
        if (self.header & 31) as usize != key.len() {
            return false;
        }
        if let Ok(full) = <&[u8; SHORT_KEY]>::try_from(key) {
            return &self.key == full;
        }
        self.key.get(..key.len()) == Some(key)
    }
    fn value(&self) -> &[u8] {
        &self.data
    }
    fn value_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }
}
impl Heap {
    #[inline]
    pub(super) fn is_permanent(&self) -> bool {
        (self.header & !HEAP_FLAGS) >> HEAP_DEADLINE_SHIFT == 0
    }
    #[inline]
    fn small_seen(&self) -> bool {
        self.header & HEAP_SMALL_SEEN != 0
    }
    #[inline]
    fn set_small_seen(&mut self, seen: bool) {
        self.header = (self.header & !HEAP_SMALL_SEEN) | if seen { HEAP_SMALL_SEEN } else { 0 };
    }
    #[inline]
    fn stored_deadline(&self) -> u32 {
        match (self.header & !HEAP_FLAGS) >> HEAP_DEADLINE_SHIFT {
            0 => compact::PERMANENT,
            HEAP_DEADLINE_ESCAPE => compact::BY_KEY,
            slot => slot - 1,
        }
    }
    #[inline]
    fn set_stored_deadline(&mut self, id: u32) {
        let code = match id {
            compact::PERMANENT => 0,
            compact::BY_KEY => HEAP_DEADLINE_ESCAPE,
            slot => slot + 1,
        };
        debug_assert!(code <= HEAP_DEADLINE_ESCAPE);
        self.header = (self.header & (((1 << HEAP_DEADLINE_SHIFT) - 1) | HEAP_FLAGS))
            | (code << HEAP_DEADLINE_SHIFT);
    }
    #[inline]
    fn deadline_bytes(&self) -> usize {
        compact::Deadlines::slot_bytes(self.stored_deadline(), self.key().len())
    }
    fn owned(key: &[u8], data: Vec<u8>) -> Self {
        let mut stored = [0; SHORT_KEY];
        stored[..key.len()].copy_from_slice(key);
        Self {
            data: Payload::Raw(data),
            key: stored,
            header: key.len() as u32,
            stamp: AtomicU32::new(0),
        }
    }
    pub(super) fn replace_owned(&mut self, value: Vec<u8>) -> Option<RetiredPayload> {
        Some(std::mem::replace(
            &mut self.data,
            Payload::Raw(Self::bounded(value)),
        ))
    }
    fn reusable(&self, len: usize) -> bool {
        if !matches!(self.data, Payload::Raw(_)) {
            return false;
        }
        let capacity = self.data.capacity();
        len <= capacity && capacity - len <= (len / 4).min(MAX_VALUE_SLACK)
    }
    pub(super) fn replace_value(&mut self, value: &[u8]) -> Option<RetiredPayload> {
        let capacity = self.data.capacity();
        let len = value.len();
        let slack = (len / 4).min(MAX_VALUE_SLACK);
        if self.reusable(len) {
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
        let mut next = payload_buffer(len + extra, len);
        next.extend_from_slice(value);
        Some(std::mem::replace(&mut self.data, Payload::Raw(next)))
    }
    // Avoid pinning an unrelated, oversized caller allocation for a small value.
    fn bounded(mut v: Vec<u8>) -> Vec<u8> {
        if v.capacity() - v.len() > (v.len() / 4).min(MAX_VALUE_SLACK) {
            v.shrink_to_fit();
        }
        v
    }
}
#[derive(Default)]
struct HeapDeadlines {
    earliest: Option<Instant>,
    time: compact::Deadlines,
}
pub(crate) trait StoredDeadline: Copy {
    fn store(deadline: Option<Instant>) -> Self;
    fn get(self) -> Option<Instant>;
}
impl StoredDeadline for () {
    fn store(deadline: Option<Instant>) -> Self {
        assert!(deadline.is_none());
    }
    fn get(self) -> Option<Instant> {
        None
    }
}
impl StoredDeadline for Option<Instant> {
    fn store(deadline: Option<Instant>) -> Self {
        deadline
    }
    fn get(self) -> Option<Instant> {
        self
    }
}
struct Row<B, D = Option<Instant>> {
    body: B,
    expires_at: D,
}
impl<B: Storage, D: StoredDeadline> Row<B, D> {
    fn new(key: &[u8], value: &[u8], expires_at: Option<Instant>) -> Self {
        Self {
            body: B::new(key, value),
            expires_at: D::store(expires_at),
        }
    }
    fn entry(&self, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        let expires_at = self.expires_at.get();
        expires_at.is_none_or(|d| now() < d).then(|| EntryRef {
            allocated_bytes: std::mem::size_of_val(self) + self.body.allocated_bytes() + 1,
            access: None,
            access_word: 0,
            no_evict: self.body.no_evict(),
            value: self.body.value(),
            expires_at,
        })
    }
}
#[repr(C)]
struct Rows<B, D = Option<Instant>> {
    allocated: Footprint,
    access: Option<Box<Access>>,
    rows: HashTable<Row<B, D>>,
}
impl<B: Storage, D: StoredDeadline> Rows<B, D> {
    fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        key: &[u8],
        at: Option<Instant>,
        accept: F,
    ) -> bool {
        let Ok(mut entry) = self.rows.find_entry(h, |row| row.body.matches_key(key)) else {
            return false;
        };
        let bucket = entry.bucket_index();
        let old = entry.get().expires_at.get();
        if old.is_some_and(|d| Instant::now() >= d) {
            return false;
        }
        if let Some(access) = &self.access {
            access.observe(bucket);
        }
        if !accept(old) {
            return false;
        }
        entry.get_mut().expires_at = D::store(at);
        if let Some(access) = &self.access {
            access.modified(bucket);
        }
        true
    }
    fn lookup<const VALUE: bool>(
        &self,
        h: u64,
        k: &[u8],
        now: impl FnOnce() -> Instant,
    ) -> Option<&[u8]> {
        let row = if let Some(access) = &self.access {
            let i = self.find(h, k)?;
            let row = self.rows.get_bucket(i).unwrap();
            if row.expires_at.get().is_some_and(|at| now() >= at) {
                return None;
            }
            access.observe(i);
            row
        } else {
            let row = self.rows.find(h, |r| r.body.matches_key(k))?;
            if row.expires_at.get().is_some_and(|at| now() >= at) {
                return None;
            }
            row
        };
        Some(if VALUE { row.body.value() } else { &[] })
    }
    fn remove_key(&mut self, hash: u64, key: &[u8]) -> Option<(Row<B, D>, Footprint)> {
        let entry = self
            .rows
            .find_entry(hash, |r| r.body.matches_key(key))
            .ok()?;
        let row = entry.remove().0;
        let charge = row.body.footprint();
        self.allocated -= charge;
        Some((row, charge))
    }
    fn find(&self, hash: u64, key: &[u8]) -> Option<usize> {
        self.rows
            .find_bucket_index(hash, |row| row.body.matches_key(key))
    }

    fn entry(&self, bucket: usize, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        let mut row = self.rows.get_bucket(bucket).unwrap().entry(now);
        if let Some(row) = &mut row
            && let Some(access) = &self.access
        {
            access.observe(bucket);
            row.allocated_bytes += std::mem::size_of::<u32>();
            row.access_word = access.word(bucket);
            row.access = Some(access.reference(bucket));
        }
        row
    }

    fn put(
        &mut self,
        hasher: &RandomState,
        hash: u64,
        bucket: Option<usize>,
        key: &[u8],
        value: &[u8],
        at: Option<Instant>,
    ) -> Option<Row<B, D>> {
        if let Some(i) = bucket {
            let row = self.rows.get_bucket_mut(i).unwrap();
            let protected =
                row.body.no_evict() && row.expires_at.get().is_none_or(|at| at > Instant::now());
            row.body.set_no_evict(protected);
            if row.body.raw_storage() && row.body.value().len() == value.len() {
                row.body.value_mut().copy_from_slice(value);
                row.expires_at = D::store(at);
                return None;
            }
            let mut next: Row<B, D> = Row::new(key, value, at);
            next.body.set_no_evict(protected);
            self.allocated = self.allocated - row.body.footprint() + next.body.footprint();
            return Some(std::mem::replace(row, next));
        }
        self.insert_body(hasher, hash, B::new(key, value), at);
        None
    }
    fn insert_body(&mut self, hasher: &RandomState, hash: u64, body: B, at: Option<Instant>) {
        let row = Row {
            body,
            expires_at: D::store(at),
        };
        self.allocated += row.body.footprint();
        if B::INLINE_STAMP {
            if let Some(access) = &self.access {
                access.inline(row.body.stamp().unwrap()).reset();
            }
            self.rows
                .insert_unique(hash, row, |r| hasher.hash_bytes(r.body.key()));
        } else {
            access::insert(&mut self.rows, &mut self.access, hash, row, |r| {
                hasher.hash_bytes(r.body.key())
            });
        }
    }

    fn remove(&mut self, bucket: usize) -> Row<B, D> {
        self.allocated -= self.rows.get_bucket(bucket).unwrap().body.footprint();
        self.rows
            .get_bucket_entry(bucket)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0
    }
}

impl<B, D> Default for Rows<B, D> {
    fn default() -> Self {
        Self {
            rows: HashTable::new(),
            allocated: Footprint::default(),
            access: None,
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Bucket {
    Short(usize),
    Heap(usize),
    Long(usize),
}
/// All deployments use these physical banks. Long keys can share the WAL's
/// existing owner when the snapshot contract requires one.
#[repr(C)]
pub(crate) struct Table<L: LongStorage = Packed> {
    pub(super) signals: super::signals::Signals,
    heap: Rows<Heap, ()>,
    short: Compact,
    // On-demand deadline directory for heap rows. Permanent shards pay zero bytes.
    heap_deadlines: Option<Box<HeapDeadlines>>,
    long: Rows<L, L::Deadline>,
    #[cfg(feature = "key-watch")]
    pub(super) watches: super::watch::Watches,
}
impl<L: LongStorage> Default for Table<L> {
    fn default() -> Self {
        Self {
            short: Compact::default(),
            heap: Rows::default(),
            heap_deadlines: None,
            long: Rows::default(),
            signals: Default::default(),
            #[cfg(feature = "key-watch")]
            watches: Default::default(),
        }
    }
}

pub(crate) trait LongStorage: Storage {
    type Deadline: StoredDeadline;
    fn retire(self) -> Option<RetiredPayload>;
}
impl LongStorage for Packed {
    type Deadline = Option<Instant>;
    fn retire(self) -> Option<RetiredPayload> {
        Some(self.bytes.into_owner())
    }
}

fn note_earlier(bound: &mut Option<Instant>, deadline: Option<Instant>) {
    if let Some(deadline) = deadline
        && bound.is_none_or(|old| deadline < old)
    {
        *bound = Some(deadline);
    }
}

impl<L: LongStorage> Table<L> {
    #[inline]
    fn heap_expiry(&self, row: &Row<Heap, ()>) -> Option<Instant> {
        let id = row.body.stored_deadline();
        if id == compact::PERMANENT {
            None
        } else {
            self.heap_deadlines
                .as_ref()
                .unwrap()
                .time
                .get(id, row.body.key())
        }
    }
    #[inline]
    pub(super) fn heap_bucket_expiry(&self, i: usize) -> Option<Instant> {
        self.heap_expiry(self.heap.rows.get_bucket(i)?)
    }
    #[inline]
    fn assign_heap_deadline(&mut self, i: usize, at: Option<Instant>) {
        let row = self.heap.rows.get_bucket_mut(i).unwrap();
        if at.is_some() && row.body.small_seen() {
            row.body.set_small_seen(false);
        }
        let mut id = row.body.stored_deadline();
        if id == compact::PERMANENT && at.is_none() {
            return;
        }
        let hd = self.heap_deadlines.get_or_insert_default();
        hd.time
            .assign(&mut id, row.body.key(), at, HEAP_DEADLINE_LIMIT);
        row.body.set_stored_deadline(id);
        note_earlier(&mut hd.earliest, at);
    }
    fn release_heap_deadline(&mut self, body: &mut Heap) -> (Option<Instant>, usize) {
        let id = body.stored_deadline();
        if id == compact::PERMANENT {
            return (None, 0);
        }
        let released = if id == compact::BY_KEY {
            body.key().len()
        } else {
            0
        };
        let hd = self.heap_deadlines.as_mut().unwrap();
        let at = hd.time.release(id, body.key());
        body.set_stored_deadline(compact::PERMANENT);
        (Some(at), released)
    }
    fn heap_deadline_bytes(&self) -> usize {
        self.heap_deadlines.as_ref().map_or(0, |hd| {
            std::mem::size_of::<HeapDeadlines>() + hd.time.bytes()
        })
    }
    #[inline]
    fn heap_entry(&self, i: usize, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        let row = self.heap.rows.get_bucket(i).unwrap();
        let (expires_at, deadline_bytes) = if row.body.is_permanent() {
            (None, 0)
        } else {
            let at = self.heap_expiry(row);
            if at.is_some_and(|d| now() >= d) {
                return None;
            }
            (at, row.body.deadline_bytes())
        };
        let mut entry = EntryRef {
            allocated_bytes: std::mem::size_of_val(row)
                + row.body.allocated_bytes()
                + 1
                + deadline_bytes,
            access: None,
            access_word: 0,
            no_evict: row.body.no_evict(),
            value: row.body.value(),
            expires_at,
        };
        if let Some(access) = &self.heap.access {
            let cell = access.inline(&row.body.stamp);
            cell.read_touch();
            entry.access_word = cell.word();
            entry.access = Some(cell);
        }
        Some(entry)
    }
    #[inline]
    fn heap_lookup<const VALUE: bool>(
        &self,
        h: u64,
        k: &[u8],
        now: impl FnOnce() -> Instant,
    ) -> Option<&[u8]> {
        let row = self.heap.rows.find(h, |r| r.body.matches_key(k))?;
        if !row.body.is_permanent() && self.heap_expiry(row).is_some_and(|at| now() >= at) {
            return None;
        }
        if let Some(access) = &self.heap.access {
            access.inline(&row.body.stamp).read_touch();
        }
        Some(if VALUE { row.body.value() } else { &[] })
    }
    #[inline]
    fn compact_fits_for_demotion(&self, k: &[u8], v: &[u8], at: Option<Instant>) -> bool {
        at.is_none()
            && (self.short.fits(k, v) || (self.short.is_empty() && v.len() <= compact::MAX_VALUE))
    }
    fn check_heap_demote(
        &mut self,
        i: usize,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
        direct_expiry: bool,
    ) -> bool {
        let fits = !direct_expiry && self.compact_fits_for_demotion(k, v, at);
        let row = self.heap.rows.get_bucket_mut(i).unwrap();
        if fits && row.body.raw_storage() {
            if row.body.small_seen() {
                true
            } else {
                row.body.set_small_seen(true);
                false
            }
        } else {
            if row.body.small_seen() {
                row.body.set_small_seen(false);
            }
            false
        }
    }
    fn set_heap_row(
        &mut self,
        hasher: &RandomState,
        h: u64,
        i: Option<usize>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        if let Some(i) = i {
            let expired = {
                let row = self.heap.rows.get_bucket(i).unwrap();
                row.body.no_evict()
                    && !row.body.is_permanent()
                    && self.heap_expiry(row).is_some_and(|t| t <= Instant::now())
            };
            if expired {
                self.heap
                    .rows
                    .get_bucket_mut(i)
                    .unwrap()
                    .body
                    .set_no_evict(false);
            }
            self.assign_heap_deadline(i, at);
            let row = self.heap.rows.get_bucket_mut(i).unwrap();
            if (at.is_some() || v.len() > compact::MAX_VALUE) && row.body.small_seen() {
                row.body.set_small_seen(false);
            }
            let before = row.body.footprint();
            let retired = row.body.replace_value(v);
            self.heap.allocated = self.heap.allocated - before + row.body.footprint();
            retired
        } else {
            let body = Heap::new(k, v);
            if let Some(access) = &self.heap.access {
                access.inline(&body.stamp).reset();
            }
            self.heap.allocated += body.footprint();
            let idx = self
                .heap
                .rows
                .insert_unique(
                    h,
                    Row {
                        body,
                        expires_at: (),
                    },
                    |r| hasher.hash_bytes(r.body.key()),
                )
                .bucket_index();
            if at.is_some() {
                self.assign_heap_deadline(idx, at);
            }
            None
        }
    }
    fn access_word(&self, bucket: Bucket) -> u32 {
        match bucket {
            Bucket::Short(i) => self.short.access_word(i),
            Bucket::Heap(i) => self.heap.access.as_ref().map_or(0, |a| {
                a.inline(&self.heap.rows.get_bucket(i).unwrap().body.stamp)
                    .word()
            }),
            Bucket::Long(i) => self.long.access.as_ref().map_or(0, |a| a.word(i)),
        }
    }
    pub(super) fn set_access_word(&self, bucket: Bucket, word: u32) {
        match bucket {
            Bucket::Short(i) => self.short.set_access_word(i, word),
            Bucket::Heap(i) => {
                if let Some(a) = &self.heap.access {
                    a.inline(&self.heap.rows.get_bucket(i).unwrap().body.stamp)
                        .set(word);
                }
            }
            Bucket::Long(i) => {
                if let Some(a) = &self.long.access {
                    a.set(i, word)
                }
            }
        }
    }
    pub(super) fn modified(&self, bucket: Bucket) {
        match bucket {
            Bucket::Short(i) => self.short.modified(i),
            Bucket::Heap(i) => {
                if let Some(a) = &self.heap.access {
                    a.inline(&self.heap.rows.get_bucket(i).unwrap().body.stamp)
                        .modified();
                }
            }
            Bucket::Long(i) => {
                if let Some(a) = &self.long.access {
                    a.modified(i)
                }
            }
        }
    }
    fn observe_access(&self, h: u64, key: &[u8]) -> Option<u32> {
        self.heap.access.as_ref()?;
        let bucket = self.locate(h, key, Instant::now).map(|(bucket, _)| bucket);
        self.capture_access(bucket)
    }
    fn capture_access(&self, bucket: Option<Bucket>) -> Option<u32> {
        self.heap.access.as_ref()?;
        Some(bucket.map_or(0, |bucket| {
            let live = match bucket {
                Bucket::Short(i) => self
                    .short
                    .physical_entry(i)
                    .expires_at
                    .is_none_or(|at| at > Instant::now()),
                Bucket::Heap(i) => self
                    .heap_expiry(self.heap.rows.get_bucket(i).unwrap())
                    .is_none_or(|at| at > Instant::now()),
                Bucket::Long(i) => self
                    .long
                    .rows
                    .get_bucket(i)
                    .unwrap()
                    .expires_at
                    .get()
                    .is_none_or(|at| at > Instant::now()),
            };
            if live { self.access_word(bucket) } else { 0 }
        }))
    }
    fn finish_access(&self, hash: u64, key: &[u8], word: Option<u32>, logical: bool) {
        if let Some(word) = word
            && let Some(bucket) = self.find(hash, key)
        {
            self.finish_access_at(bucket, word, logical);
        }
    }
    pub(super) fn finish_access_at(&self, bucket: Bucket, word: u32, logical: bool) {
        self.set_access_word(
            bucket,
            if word == 0 {
                crate::AccessConfig::modified_word(0)
            } else {
                word
            },
        );
        if logical {
            self.modified(bucket);
        }
    }
}

impl<L: LongStorage> Table<L> {
    #[inline]
    pub(super) fn touch(&mut self, _key: &[u8]) {
        self.signals.touch(_key);
        #[cfg(feature = "key-watch")]
        self.watches.touch(_key);
    }

    #[inline]
    pub(super) fn invalidate(&mut self, _key: &[u8]) {
        self.signals.touch(_key);
        #[cfg(feature = "key-watch")]
        self.watches
            .publish(_key, super::watch::KeyPublication::Invalidate);
    }
}

impl Table {
    pub(super) fn configure_access(&mut self, settings: Option<std::sync::Arc<access::Settings>>) {
        self.short.configure_access(settings.clone());
        match &settings {
            None => self.heap.access = None,
            Some(settings) if self.heap.access.is_none() => {
                let a = Box::new(Access::new(settings.clone(), 0));
                for row in &self.heap.rows {
                    a.inline(&row.body.stamp).reset();
                }
                self.heap.access = Some(a);
            }
            _ => {}
        }
        match &settings {
            None => self.long.access = None,
            Some(settings) if self.long.access.is_none() => {
                self.long.access = Some(Box::new(Access::new(
                    settings.clone(),
                    self.long.rows.num_buckets(),
                )));
            }
            _ => {}
        }
    }
    pub(super) fn key_memory(&self, bucket: Bucket) -> super::KeyMemory {
        let resident_info = self
            .resident(bucket)
            .map(|s| (s.allocated(), "set", "native-set"))
            .or_else(|| {
                self.resident_hash(bucket)
                    .map(|s| (s.allocated(), "hash", "native-hash"))
            });
        #[cfg(feature = "vector")]
        let resident_info = resident_info.or_else(|| {
            self.resident_vector(bucket)
                .map(|v| (v.allocated(), "vectorset", "native-vector"))
        });
        if let Some((allocated, value_type, encoding)) = resident_info {
            let (stamp, expires_at, no_evict, size, extra) = match bucket {
                Bucket::Heap(i) => {
                    let row = self.heap.rows.get_bucket(i).unwrap();
                    (
                        self.heap
                            .access
                            .as_ref()
                            .map(|a| a.inline(&row.body.stamp).summary()),
                        self.heap_expiry(row),
                        row.body.no_evict(),
                        size_of_val(row),
                        row.body.deadline_bytes(),
                    )
                }
                Bucket::Long(i) => {
                    let row = self.long.rows.get_bucket(i).unwrap();
                    (
                        self.long.access.as_ref().map(|a| a.summary(i)),
                        row.expires_at,
                        row.body.no_evict(),
                        size_of_val(row),
                        usize::from(self.long.access.is_some()) * 4,
                    )
                }
                Bucket::Short(_) => unreachable!(),
            };
            let (idle_seconds, frequency) = stamp.unwrap_or_default();
            return super::KeyMemory {
                allocated_bytes: size + 1 + allocated + extra,
                idle_seconds,
                frequency,
                no_evict,
                expires_at,
                value_type,
                encoding,
            };
        }
        let row = self.physical_entry(bucket);
        let (stamp, encoding) = match bucket {
            Bucket::Short(i) => {
                let (_, stamp, encoding) = self.short.key_memory(i);
                (stamp, encoding)
            }
            Bucket::Heap(i) => (
                self.heap.access.as_ref().map(|a| {
                    a.inline(&self.heap.rows.get_bucket(i).unwrap().body.stamp)
                        .summary()
                }),
                "heap",
            ),
            Bucket::Long(i) => (self.long.access.as_ref().map(|a| a.summary(i)), "packed"),
        };
        let allocated_bytes = row.allocated_bytes;
        let (idle_seconds, frequency) = stamp.unwrap_or((0, 0));
        super::KeyMemory {
            allocated_bytes,
            idle_seconds,
            frequency,
            no_evict: row.no_evict,
            expires_at: row.expires_at,
            value_type: crate::native::value_type(row.value).unwrap_or("string"),
            encoding,
        }
    }
    pub(super) fn memory_usage(&self) -> super::MemoryUsage {
        let short = self.short.memory_usage();
        let payload =
            short.payload_bytes + self.heap.allocated.payload + self.long.allocated.payload;
        super::MemoryUsage {
            allocated_bytes: short.allocated_bytes
                + self.heap.allocated.allocated
                + self.long.allocated.allocated
                + self.heap.rows.allocation_size()
                + self.long.rows.allocation_size()
                + self.heap_deadline_bytes()
                + self
                    .heap
                    .access
                    .as_ref()
                    .map_or(0, |a| a.bytes() + std::mem::size_of::<Access>())
                + self
                    .long
                    .access
                    .as_ref()
                    .map_or(0, |a| a.bytes() + std::mem::size_of::<Access>()),
            payload_bytes: payload,
            keys: self.len(),
            peak_bytes: 0,
        }
    }
    pub(super) fn scan_buckets(&self) -> usize {
        self.short
            .scan_buckets()
            .max(if self.heap.rows.is_empty() {
                1
            } else {
                self.heap.rows.num_buckets()
            })
            .max(if self.long.rows.is_empty() {
                1
            } else {
                self.long.rows.num_buckets()
            })
    }

    pub(super) fn scan_home<const VALUE: bool>(
        &self,
        hash: &RandomState,
        home: u64,
        mask: u64,
        mut visit: impl FnMut(super::scan::ScanRow<'_>) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        use super::scan::visit_home;
        self.short.scan_home(hash, home, mask, &mut visit)?;
        visit_home(
            &self.heap.rows,
            hash,
            home,
            mask,
            |row| {
                (
                    row.body.key(),
                    if VALUE { row.body.value() } else { &[] },
                    self.heap_expiry(row),
                )
            },
            &mut visit,
        )?;
        visit_home(
            &self.long.rows,
            hash,
            home,
            mask,
            |row| {
                (
                    row.body.key(),
                    if VALUE { row.body.value() } else { &[] },
                    row.expires_at,
                )
            },
            visit,
        )
    }

    pub(crate) fn len(&self) -> usize {
        self.short.len() + self.heap.rows.len() + self.long.rows.len()
    }

    #[cfg(all(feature = "persistence", target_os = "linux"))]
    pub(crate) fn predecessor(&self, hash: u64, key: &[u8]) -> (Option<Bucket>, bool) {
        self.locate(hash, key, Instant::now)
            .map_or((None, false), |(bucket, entry)| {
                (Some(bucket), entry.is_some())
            })
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn protected_at(&self, hash: u64, key: &[u8], now: Instant) -> bool {
        let Some(bucket) = self.find(hash, key) else {
            return false;
        };
        match bucket {
            Bucket::Short(i) => {
                let row = self.short.physical_entry(i);
                row.no_evict && row.expires_at.is_none_or(|at| at > now)
            }
            Bucket::Heap(i) => {
                let row = self.heap.rows.get_bucket(i).unwrap();
                row.body.no_evict() && self.heap_expiry(row).is_none_or(|at| at > now)
            }
            Bucket::Long(i) => {
                let row = self.long.rows.get_bucket(i).unwrap();
                row.body.no_evict() && row.expires_at.is_none_or(|at| at > now)
            }
        }
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn overwrite_metadata(&mut self, hash: u64, key: &[u8], no_evict: bool) {
        let bucket = self.find(hash, key).expect("published row");
        self.set_no_evict(bucket, no_evict);
    }
    #[cfg(any(test, feature = "search"))]
    pub(crate) fn visit_rows(
        &self,
        mut visit: impl FnMut(super::transaction::SnapshotRow<'_>) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        self.visit_payloads(|key, value, at, protected| {
            visit((key, value.as_bytes(), at, protected))
        })
    }
    pub(crate) fn visit_payloads(
        &self,
        mut visit: impl FnMut(
            &[u8],
            super::SnapshotValue<'_>,
            Option<Instant>,
            bool,
        ) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        use super::SnapshotValue;
        self.short
            .visit_rows(&mut |(k, v, at, p)| visit(k, SnapshotValue::Bytes(v), at, p))?;
        for row in &self.heap.rows {
            let value = match &row.body.data {
                Payload::Raw(v) => SnapshotValue::Bytes(v),
                Payload::Native(s) => s.snapshot(),
            };
            visit(
                row.body.key(),
                value,
                self.heap_expiry(row),
                row.body.no_evict(),
            )?;
        }
        for row in &self.long.rows {
            let value = match &row.body.bytes {
                Payload::Raw(_) => SnapshotValue::Bytes(row.body.value()),
                Payload::Native(s) => s.snapshot(),
            };
            visit(row.body.key(), value, row.expires_at, row.body.no_evict())?;
        }
        Ok(())
    }

    pub(super) fn shrink_to_fit(&mut self, hash: &RandomState) {
        self.short.shrink_to_fit(hash);
        self.heap
            .rows
            .shrink_to_fit(|row| hash.hash_bytes(row.body.key()));
        if let Some(hd) = &mut self.heap_deadlines
            && hd.time.is_empty()
        {
            self.heap_deadlines = None;
        }
        access::shrink(&mut self.long.rows, &mut self.long.access, |row| {
            hash.hash_bytes(row.body.key())
        });
    }

    pub(super) fn reclaim_sparse_short(&mut self, hash: &RandomState) {
        if self.short.sparse_for_reclaim() {
            self.short.shrink_to_fit(hash);
        }
        let hb = self.heap.rows.num_buckets();
        if (self.heap.rows.is_empty() && hb > 1) || (hb >= 64 && self.heap.rows.len() <= hb / 8) {
            self.heap
                .rows
                .shrink_to_fit(|row| hash.hash_bytes(row.body.key()));
        }
    }

    pub(super) fn reclaim_idle_deadlines(&mut self) -> bool {
        let mut sparse = self.short.reclaim_idle();
        if let Some(hd) = &mut self.heap_deadlines {
            if hd.time.is_empty() {
                self.heap_deadlines = None;
            } else if hd.time.reclaim_idle() {
                sparse = true;
            }
        }
        sparse
    }

    #[inline]
    pub(super) fn has_access(&self) -> bool {
        self.heap.access.is_some()
    }
    #[inline]
    pub(super) fn needs_external_observation(&self) -> bool {
        #[cfg(feature = "key-watch")]
        if self.watches.has_listeners() {
            return true;
        }
        !self.signals.is_empty()
    }
    #[inline]
    pub(super) fn needs_write_observation(&self) -> bool {
        self.heap.access.is_some() || self.needs_external_observation()
    }
    #[inline]
    pub(super) fn insert_resident(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<usize> {
        if k.len() > SHORT_KEY || at.is_some() {
            return None;
        }
        self.short.insert_resident(hash, h, k, v)
    }
    #[inline]
    pub(super) fn overwrite_in_place(
        &mut self,
        h: u64,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
        check_expiry: bool,
    ) -> Result<(usize, bool), Option<Bucket>> {
        if k.len() <= SHORT_KEY {
            if !self.short.is_empty() {
                match self.short.overwrite::<true>(h, k, v, at, check_expiry) {
                    Ok(res) => return Ok(res),
                    Err(Some(i)) => return Err(Some(Bucket::Short(i))),
                    Err(None) => {}
                }
            }
            let Ok(mut e) = self.heap.rows.find_entry(h, |r| r.body.matches_key(k)) else {
                return Err(None);
            };
            let bucket = e.bucket_index();
            let fits_short = at.is_none()
                && (self.short.fits(k, v)
                    || (self.short.is_empty() && v.len() <= compact::MAX_VALUE));
            let row = e.get_mut();
            let deadline = row.body.stored_deadline();
            if (fits_short && row.body.small_seen())
                || !row.body.reusable(v.len())
                || (deadline == compact::PERMANENT && at.is_some())
                || (deadline == compact::BY_KEY && at.is_none())
                || (deadline != compact::PERMANENT
                    && at.is_none()
                    && self
                        .heap_deadlines
                        .as_ref()
                        .is_some_and(|hd| hd.time.live == 1))
            {
                return Err(Some(Bucket::Heap(bucket)));
            }
            if fits_short != row.body.small_seen() {
                row.body.set_small_seen(fits_short);
            }
            let len = row.body.data.len();
            let expired = deadline != compact::PERMANENT
                && (row.body.no_evict()
                    || check_expiry
                    || self.heap.access.as_ref().is_some_and(|a| {
                        a.is_lfu() || (a.inline(&row.body.stamp).word() & 0xff) != 5
                    }))
                && self
                    .heap_deadlines
                    .as_ref()
                    .unwrap()
                    .time
                    .get(deadline, row.body.key())
                    .is_some_and(|t| t <= Instant::now());
            if expired {
                row.body.set_no_evict(false);
            }
            if len == v.len() {
                row.body.data.copy_from_slice(v);
            } else {
                row.body.data.clear();
                row.body.data.extend_from_slice(v);
                self.heap.allocated.payload = self.heap.allocated.payload - len + v.len();
            }
            if let Some(access) = &self.heap.access {
                let cell = access.inline(&row.body.stamp);
                if expired {
                    cell.reset();
                } else {
                    cell.on_overwrite();
                }
            }
            if deadline != compact::PERMANENT || at.is_some() {
                if deadline != compact::PERMANENT
                    && deadline != compact::BY_KEY
                    && let Some(at) = at
                {
                    let hd = self.heap_deadlines.as_deref_mut().unwrap();
                    hd.time.slots[deadline as usize] = compact::DeadlineSlot::Live(at);
                    note_earlier(&mut hd.earliest, Some(at));
                } else {
                    self.assign_heap_deadline(bucket, at);
                }
            }
            Ok((len, expired))
        } else {
            let Ok(mut e) = self.long.rows.find_entry(h, |r| r.body.matches_key(k)) else {
                return Err(None);
            };
            let bucket = e.bucket_index();
            let row = e.get_mut();
            if row.expires_at.is_some()
                || at.is_some()
                || !row.body.raw_storage()
                || row.body.value().len() != v.len()
            {
                return Err(Some(Bucket::Long(bucket)));
            }
            row.body.value_mut().copy_from_slice(v);
            if let Some(access) = &self.long.access {
                access.on_overwrite(bucket);
            }
            Ok((v.len(), false))
        }
    }

    // Preserve the heap-only update view (including its row-only allocation
    // charge). Access tracking still observes the lookup on a rejected write.
    pub(super) fn locate_update(
        &self,
        h: u64,
        key: &[u8],
    ) -> Option<(Bucket, Option<EntryRef<'_, [u8]>>)> {
        if key.len() > SHORT_KEY || !self.short.is_empty() {
            return self.locate(h, key, Instant::now);
        }
        let i = self.heap.find(h, key)?;
        Some((Bucket::Heap(i), self.heap_entry(i, Instant::now)))
    }

    // No row, bucket or access directory can move during update_heap.
    pub(super) fn heap_values(&self) -> super::MemoryUsage {
        super::MemoryUsage {
            allocated_bytes: self.heap.allocated.allocated + self.heap_deadline_bytes(),
            payload_bytes: self.heap.allocated.payload,
            ..Default::default()
        }
    }
    pub(super) fn update_heap(
        &mut self,
        i: usize,
        key: &[u8],
        protected: bool,
        expires_at: Option<Instant>,
        replace: impl FnOnce(&mut Heap) -> Option<RetiredPayload>,
    ) -> (Option<Instant>, Option<RetiredPayload>) {
        self.touch(key);
        if let Some(access) = &self.heap.access {
            access
                .inline(&self.heap.rows.get_bucket(i).unwrap().body.stamp)
                .modified();
        }
        let old = self.heap_expiry(self.heap.rows.get_bucket(i).unwrap());
        self.heap
            .rows
            .get_bucket_mut(i)
            .unwrap()
            .body
            .set_no_evict(protected);
        self.assign_heap_deadline(i, expires_at);
        // A later deadline is already covered by the shard's lower bound.
        let earlier = expires_at.filter(|next| old.is_none_or(|old| *next < old));
        let row = self.heap.rows.get_bucket_mut(i).unwrap();
        let before = row.body.footprint();
        let retired = replace(&mut row.body);
        if (expires_at.is_some() || row.body.value().len() > compact::MAX_VALUE)
            && row.body.small_seen()
        {
            row.body.set_small_seen(false);
        }
        self.heap.allocated = self.heap.allocated - before + row.body.footprint();
        (earlier, retired)
    }

    pub(super) fn heap_only(&self) -> bool {
        self.short.is_empty()
    }
    #[inline]
    pub(super) fn deadline(&self, h: u64, key: &[u8]) -> Option<Option<Instant>> {
        if key.len() > SHORT_KEY {
            return self
                .long
                .rows
                .find(h, |row| row.body.matches_key(key))
                .map(|row| row.expires_at);
        }
        if !self.short.is_empty()
            && let Some(deadline) = self.short.deadline(h, key)
        {
            return Some(deadline);
        }
        self.heap
            .rows
            .find(h, |row| row.body.matches_key(key))
            .map(|row| self.heap_expiry(row))
    }

    pub(super) fn entry(
        &self,
        b: Bucket,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        match b {
            Bucket::Short(i) => self.short.entry(i, now),
            Bucket::Heap(i) => self.heap_entry(i, now),
            Bucket::Long(i) => self.long.entry(i, now),
        }
    }
    /// Borrow a physically occupied row for replication replay. This bypasses
    /// deadline visibility without changing the stored deadline or value.
    pub(super) fn physical_entry(&self, b: Bucket) -> EntryRef<'_, [u8]> {
        match b {
            Bucket::Short(i) => self.short.physical_entry(i),
            Bucket::Heap(i) => {
                let row = self.heap.rows.get_bucket(i).unwrap();
                let access = self.heap.access.as_ref().map(|a| a.inline(&row.body.stamp));
                EntryRef {
                    allocated_bytes: std::mem::size_of_val(row)
                        + row.body.allocated_bytes()
                        + 1
                        + row.body.deadline_bytes(),
                    access,
                    access_word: access.map_or(0, access::AccessRef::word),
                    no_evict: row.body.no_evict(),
                    value: row.body.value(),
                    expires_at: self.heap_expiry(row),
                }
            }
            Bucket::Long(i) => {
                let row = self.long.rows.get_bucket(i).unwrap();
                EntryRef {
                    allocated_bytes: std::mem::size_of_val(row)
                        + row.body.allocated_bytes()
                        + 1
                        + usize::from(self.long.access.is_some()) * std::mem::size_of::<u32>(),
                    access: self.long.access.as_ref().map(|a| a.reference(i)),
                    access_word: self.long.access.as_ref().map_or(0, |a| a.word(i)),
                    no_evict: row.body.no_evict(),
                    value: row.body.value(),
                    expires_at: row.expires_at,
                }
            }
        }
    }
    pub(super) fn set_no_evict(&mut self, bucket: Bucket, enabled: bool) {
        self.modified(bucket);
        match bucket {
            Bucket::Short(i) => self.short.set_no_evict(i, enabled),
            Bucket::Heap(i) => self
                .heap
                .rows
                .get_bucket_mut(i)
                .unwrap()
                .body
                .set_no_evict(enabled),
            Bucket::Long(i) => self
                .long
                .rows
                .get_bucket_mut(i)
                .unwrap()
                .body
                .set_no_evict(enabled),
        }
    }
    pub(super) fn reusable_compact(&self, i: usize, len: usize) -> bool {
        self.short.reusable(i, len)
    }
    pub(super) fn resize_compact(&mut self, i: usize, old: usize, v: &[u8]) {
        self.short.resize_resident(i, old, v);
    }
    #[inline(always)]
    // Only the owner changes. Length, reserved bytes and deadline stay fixed.
    pub(super) fn exchange_equal(&mut self, i: usize, value: &mut Vec<u8>) {
        let data = &mut self.heap.rows.get_bucket_mut(i).unwrap().body.data;
        debug_assert_eq!(data.len(), value.len());
        debug_assert_eq!(data.capacity(), value.capacity());
        std::mem::swap(data.raw_mut(), value);
    }
    pub(super) fn heap_capacity(&self, i: usize) -> usize {
        self.heap.rows.get_bucket(i).unwrap().body.data.capacity()
    }
    pub(super) fn value_mut(&mut self, bucket: Bucket) -> &mut [u8] {
        match bucket {
            Bucket::Short(i) => self.short.value_mut(i),
            Bucket::Heap(i) => self.heap.rows.get_bucket_mut(i).unwrap().body.value_mut(),
            Bucket::Long(i) => self.long.rows.get_bucket_mut(i).unwrap().body.value_mut(),
        }
    }
    pub(super) fn set_deadline(&mut self, b: Bucket, at: Option<Instant>) {
        self.modified(b);
        match b {
            Bucket::Short(i) => self.short.set_deadline(i, at),
            Bucket::Heap(i) => {
                if at.is_some() {
                    let row = self.heap.rows.get_bucket_mut(i).unwrap();
                    if row.body.small_seen() {
                        row.body.set_small_seen(false);
                    }
                }
                self.assign_heap_deadline(i, at);
            }
            Bucket::Long(i) => self.long.rows.get_bucket_mut(i).unwrap().expires_at = at,
        }
    }
    #[inline]
    pub(super) fn contains(&self, h: u64, k: &[u8], permanent: bool) -> bool {
        if k.len() > SHORT_KEY {
            return self.long.lookup::<false>(h, k, Instant::now).is_some();
        }
        if self.heap.rows.is_empty() {
            return self.short.contains(h, k, permanent);
        }
        (!self.short.is_empty() && self.short.contains(h, k, permanent))
            || self.heap_lookup::<false>(h, k, Instant::now).is_some()
    }
    pub(super) fn replace_if_present(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
        expire: impl FnOnce() -> bool,
    ) -> (bool, Option<RetiredPayload>) {
        let i = if k.len() <= SHORT_KEY && self.short.fits(k, v) {
            if let Some(changed) = self.short.replace_if_present(h, k, v) {
                if changed {
                    self.touch(k);
                    if self.heap.access.is_some() {
                        self.short.modified(self.short.find(h, k).unwrap());
                    }
                } else if expire() {
                    let bucket = self.short.find(h, k).expect("expired compact row exists");
                    self.touch(k);
                    return (false, self.remove(Bucket::Short(bucket)));
                }
                return (changed, None);
            }
            self.heap.find(h, k).map(Bucket::Heap)
        } else {
            self.find(h, k)
        };
        let Some(i) = i else { return (false, None) };
        if self.entry(i, Instant::now).is_none() {
            let retired = if expire() {
                self.touch(k);
                self.remove(i)
            } else {
                None
            };
            return (false, retired);
        }
        (true, self.put(hash, h, Some(i), k, v, None))
    }
    pub(super) fn needs_heap(k: &[u8], len: usize) -> bool {
        k.len() <= SHORT_KEY && len > compact::MAX_VALUE
    }

    // The caller already holds the shard write guard. Install the new allocation
    // before retiring a possible compact row; both representations use this lock.
    fn install_heap(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) {
        self.heap.allocated += Footprint {
            allocated: v.capacity(),
            payload: k.len() + v.len(),
        };
        let body = Heap::owned(k, v);
        if let Some(access) = &self.heap.access {
            access.inline(&body.stamp).reset();
        }
        let idx = self
            .heap
            .rows
            .insert_unique(
                h,
                Row {
                    body,
                    expires_at: (),
                },
                |row| hash.hash_bytes(row.body.key()),
            )
            .bucket_index();
        if at.is_some() {
            self.assign_heap_deadline(idx, at);
        }
    }
    fn swap_heap_at(
        &mut self,
        i: usize,
        value: Vec<u8>,
        changed: impl FnOnce(Footprint, Footprint),
    ) -> Exchange {
        let before_deadlines = self.heap_deadline_bytes();
        let (at, _) = {
            let row = self.heap.rows.get_bucket_mut(i).unwrap();
            let id = row.body.stored_deadline();
            if id == compact::PERMANENT {
                (None, 0)
            } else {
                let hd = self.heap_deadlines.as_mut().unwrap();
                let at = hd.time.release(id, row.body.key());
                row.body.set_stored_deadline(compact::PERMANENT);
                (Some(at), 0)
            }
        };
        let after_deadlines = self.heap_deadline_bytes();
        let live = at.is_none_or(|at| Instant::now() < at);
        let row = self.heap.rows.get_bucket_mut(i).unwrap();
        if !live {
            row.body.set_no_evict(false);
        }
        if value.len() > compact::MAX_VALUE && row.body.small_seen() {
            row.body.set_small_seen(false);
        }
        let old = std::mem::replace(&mut row.body.data, Payload::Raw(value));
        let new = &row.body.data;
        let before = Footprint {
            allocated: old.capacity(),
            payload: old.len(),
        };
        let after = Footprint {
            allocated: new.capacity(),
            payload: new.len(),
        };
        if before != after {
            self.heap.allocated = self.heap.allocated - before + after;
        }
        let before_total = Footprint {
            allocated: before.allocated + before_deadlines,
            payload: before.payload,
        };
        let after_total = Footprint {
            allocated: after.allocated + after_deadlines,
            payload: after.payload,
        };
        if before_total != after_total {
            changed(before_total, after_total);
        }
        (Some(old), live)
    }

    pub(super) fn swap_resident_heap<'a>(
        &mut self,
        h: u64,
        key: &[u8],
        value: std::borrow::Cow<'a, [u8]>,
        changed: impl FnOnce(Footprint, Footprint),
    ) -> Result<Exchange, std::borrow::Cow<'a, [u8]>> {
        let Some(bucket) = self.heap.find(h, key) else {
            return Err(value);
        };
        let res = self.swap_heap_at(bucket, Heap::bounded(value.into_owned()), changed);
        if let Some(access) = &self.heap.access {
            let cell = access.inline(&self.heap.rows.get_bucket(bucket).unwrap().body.stamp);
            if res.1 {
                cell.on_overwrite();
            } else {
                cell.reset();
            }
        }
        Ok(res)
    }

    pub(super) fn exchange_heap(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: Vec<u8>,
    ) -> Exchange {
        let word = self.observe_access(h, k);
        let result = self.exchange_heap_inner(hash, h, k, v);
        self.finish_access(h, k, word, true);
        result
    }
    pub(super) fn exchange_heap_inner(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: Vec<u8>,
    ) -> Exchange {
        self.touch(k);
        let v = Heap::bounded(v);
        if let Some(i) = self.heap.find(h, k) {
            return self.swap_heap_at(i, v, |_, _| {});
        }
        let old = self.short.find(h, k);
        let protected = old
            .and_then(|i| self.short.entry(i, Instant::now))
            .is_some_and(|e| e.no_evict);
        self.install_heap(hash, h, k, v, None);
        if protected {
            self.heap
                .rows
                .find_mut(h, |r| r.body.matches_key(k))
                .unwrap()
                .body
                .set_no_evict(true);
        }
        (old.and_then(|i| self.short.take(i)).map(Payload::Raw), true)
    }
    pub(super) fn exchange_packed(
        &mut self,
        hash: &RandomState,
        h: u64,
        key: &[u8],
        value: Packed,
    ) -> Exchange {
        let word = self.observe_access(h, key);
        let result = self.exchange_packed_inner(hash, h, key, value);
        self.finish_access(h, key, word, true);
        result
    }
    pub(super) fn exchange_packed_inner(
        &mut self,
        hash: &RandomState,
        h: u64,
        key: &[u8],
        value: Packed,
    ) -> Exchange {
        self.touch(key);
        let bucket = self.long.find(h, key);
        let Some(old) = self.put_packed(hash, h, bucket, value, None) else {
            return (None, false);
        };
        let live = old.expires_at.is_none_or(|at| Instant::now() < at);
        (Some(old.body.bytes.into_owner()), live)
    }

    fn put_packed(
        &mut self,
        hash: &RandomState,
        h: u64,
        bucket: Option<usize>,
        body: Packed,
        expires_at: Option<Instant>,
    ) -> Option<Row<Packed>> {
        let mut row = Row { body, expires_at };
        if let Some(i) = bucket {
            let old = self.long.rows.get_bucket(i).unwrap();
            row.body.set_no_evict(
                old.body.no_evict() && old.expires_at.is_none_or(|at| at > Instant::now()),
            );
            self.long.allocated = self.long.allocated - old.body.footprint() + row.body.footprint();
            return Some(std::mem::replace(
                self.long.rows.get_bucket_mut(i).unwrap(),
                row,
            ));
        }
        self.long.allocated += row.body.footprint();
        access::insert(&mut self.long.rows, &mut self.long.access, h, row, |r| {
            hash.hash_bytes(r.body.key())
        });
        None
    }

    pub(super) fn put_owned(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        self.put_owned_tracking::<true>(hash, h, b, k, v, at)
    }

    pub(super) fn put_representation(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        self.put_owned_tracking::<false>(hash, h, b, k, v, at)
    }

    fn put_owned_tracking<const NOTIFY: bool>(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        let word = self.capture_access(b);
        let result = self.put_owned_tracking_inner::<NOTIFY>(hash, h, b, k, v, at);
        self.finish_access(h, k, word, NOTIFY);
        result
    }
    fn put_owned_tracking_inner<const NOTIFY: bool>(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        if k.len() > SHORT_KEY {
            if NOTIFY {
                self.touch(k);
            }
            let bucket = match b {
                Some(Bucket::Long(i)) => Some(i),
                None => None,
                _ => unreachable!(),
            };
            return self
                .put_packed(hash, h, bucket, Packed::from_value(k, v), at)
                .map(|prior| prior.body.bytes.into_owner());
        }
        if let Some(Bucket::Heap(i)) = b {
            if !Self::needs_heap(k, v.len()) && self.check_heap_demote(i, k, &v, at, false) {
                return self.put_tracking_inner::<NOTIFY>(hash, h, b, k, &v, at);
            }
            if NOTIFY {
                self.touch(k);
            }
            let expired = {
                let row = self.heap.rows.get_bucket(i).unwrap();
                row.body.no_evict()
                    && !row.body.is_permanent()
                    && self.heap_expiry(row).is_some_and(|t| t <= Instant::now())
            };
            if expired {
                self.heap
                    .rows
                    .get_bucket_mut(i)
                    .unwrap()
                    .body
                    .set_no_evict(false);
            }
            self.assign_heap_deadline(i, at);
            let row = self.heap.rows.get_bucket_mut(i).unwrap();
            if Self::needs_heap(k, v.len()) && row.body.small_seen() {
                row.body.set_small_seen(false);
            }
            let before = row.body.footprint();
            let old = std::mem::replace(&mut row.body.data, Payload::Raw(Heap::bounded(v)));
            self.heap.allocated = self.heap.allocated - before + row.body.footprint();
            return Some(old);
        }
        if !Self::needs_heap(k, v.len()) {
            return self.put_tracking::<NOTIFY>(hash, h, b, k, &v, at);
        }
        if NOTIFY {
            self.touch(k);
        }
        let v = Heap::bounded(v);
        let protected = b
            .and_then(|pos| self.entry(pos, Instant::now))
            .is_some_and(|e| e.no_evict);
        self.install_heap(hash, h, k, v, at);
        if protected {
            self.heap
                .rows
                .find_mut(h, |r| r.body.matches_key(k))
                .unwrap()
                .body
                .set_no_evict(true);
        }
        b.and_then(|pos| self.remove(pos))
    }
    /// Return the predecessor observed under this guard before the journal append.
    /// Heap and long rows can exchange owners without erasing or reinserting their bucket.
    #[cfg(feature = "persistence")]
    pub(super) fn exchange_at(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: Vec<u8>,
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        match b {
            Some(Bucket::Short(i)) if self.short.fits(k, &v) => {
                self.touch(k);
                self.short.modified(i);
                Some(Payload::Raw(self.short.swap_at(i, k, &v, at)))
            }
            Some(Bucket::Short(i)) => {
                // The guard prevents observation of the layout change.
                let protected = self.short.no_evict(i);
                let access = self.capture_access(Some(Bucket::Short(i)));
                let old = self.short.take_live_at(i);
                self.put_owned(hash, h, None, k, v, at);
                if protected {
                    self.set_no_evict(self.find(h, k).unwrap(), true);
                }
                self.finish_access(h, k, access, true);
                Some(Payload::Raw(old))
            }
            other => self.put_owned(hash, h, other, k, v, at),
        }
    }

    pub(super) fn exchange_resident<const RETURN_OLD: bool>(
        &mut self,
        h: u64,
        k: &[u8],
        v: &[u8],
        changed: impl FnOnce(Footprint, Footprint),
    ) -> Option<Option<Vec<u8>>> {
        self.short.exchange_resident::<RETURN_OLD>(h, k, v, changed)
    }
    pub(super) fn exchange(&mut self, hash: &RandomState, h: u64, k: &[u8], v: &[u8]) -> Exchange {
        let word = self.observe_access(h, k);
        let result = self.exchange_inner(hash, h, k, v);
        self.finish_access(h, k, word, true);
        result
    }
    pub(super) fn exchange_inner(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
    ) -> Exchange {
        self.touch(k);
        let pos = if k.len() <= SHORT_KEY && self.short.fits(k, v) {
            if let Some(old) = self.short.exchange(h, k, v) {
                return (old.map(Payload::Raw), true);
            }
            self.heap.find(h, k).map(Bucket::Heap)
        } else {
            self.find(h, k)
        };
        match pos {
            Some(Bucket::Heap(i)) => self.swap_heap_at(i, v.into(), |_, _| {}),
            Some(Bucket::Long(i)) => {
                let row = self.long.rows.get_bucket_mut(i).unwrap();
                let live = row.expires_at.take().is_none_or(|at| Instant::now() < at);
                let mut next = Packed::new(k, v);
                next.set_no_evict(live && row.body.no_evict());
                self.long.allocated = self.long.allocated - row.body.footprint() + next.footprint();
                let old = std::mem::replace(&mut row.body, next);
                (Some(old.bytes.into_owner()), live)
            }
            Some(Bucket::Short(i)) => {
                let protected = self
                    .short
                    .entry(i, Instant::now)
                    .is_some_and(|e| e.no_evict);
                self.set_heap_row(hash, h, None, k, v, None);
                if protected {
                    self.heap
                        .rows
                        .find_mut(h, |r| r.body.matches_key(k))
                        .unwrap()
                        .body
                        .set_no_evict(true);
                }
                (self.short.take(i).map(Payload::Raw), true)
            }
            None => {
                self.put(hash, h, None, k, v, None);
                (None, false)
            }
        }
    }

    pub(super) fn take_live_at(&mut self, bucket: Bucket) -> RetiredPayload {
        match bucket {
            Bucket::Short(i) => Payload::Raw(self.short.take_live_at(i)),
            _ => self.remove(bucket).expect("resident owner"),
        }
    }
    #[inline(always)]
    pub(super) fn take<const RETURN: bool>(
        &mut self,
        h: u64,
        key: &[u8],
        removed: impl FnOnce(Footprint),
    ) -> (Option<RetiredPayload>, Option<RetiredPayload>) {
        // DEL enters this path only after excluding external observers under this guard.
        debug_assert!(RETURN || !self.needs_external_observation());
        let (bytes, value_len, at) = if key.len() <= SHORT_KEY {
            if !self.short.is_empty()
                && let Some((old, charge)) = self.short.take_key::<RETURN>(h, key)
            {
                removed(charge);
                if RETURN && old.is_some() {
                    self.touch(key);
                }
                return (old.map(Payload::Raw), None);
            }
            let Some((mut row, mut charge)) = self.heap.remove_key(h, key) else {
                return (None, None);
            };
            let before_deadlines = self.heap_deadline_bytes();
            let (at, _) = self.release_heap_deadline(&mut row.body);
            charge.allocated += before_deadlines - self.heap_deadline_bytes();
            removed(charge);
            let len = row.body.data.len();
            (row.body.data, len, at)
        } else {
            let Some((row, charge)) = self.long.remove_key(h, key) else {
                return (None, None);
            };
            removed(charge);
            (
                row.body.bytes.into_owner(),
                row.body.value_len & !PACKED_NO_EVICT,
                row.expires_at,
            )
        };
        if at.is_some_and(|t| Instant::now() >= t) {
            return (None, Some(bytes));
        }
        if RETURN {
            self.touch(key);
            debug_assert_eq!(
                bytes.len(),
                value_len + if key.len() > SHORT_KEY { key.len() } else { 0 }
            );
            return (Some(bytes), None);
        }
        (Some(Payload::Raw(Vec::new())), Some(bytes))
    }
    pub(super) fn deadline_bytes(&self) -> usize {
        self.short.deadline_bytes() + self.heap_deadline_bytes()
    }
    pub(super) fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        key: &[u8],
        at: Option<Instant>,
        accept: F,
    ) -> bool {
        if key.len() > SHORT_KEY {
            return self.long.expire_if(h, key, at, accept);
        }
        let accept = if !self.short.is_empty() {
            match self.short.expire_if(h, key, at, accept) {
                Ok(changed) => return changed,
                Err(f) => f,
            }
        } else {
            accept
        };
        let Some(bucket) = self.heap.find(h, key) else {
            return false;
        };
        let row = self.heap.rows.get_bucket(bucket).unwrap();
        let old = self.heap_expiry(row);
        if old.is_some_and(|d| Instant::now() >= d) {
            return false;
        }
        if let Some(access) = &self.heap.access {
            access.inline(&row.body.stamp).read_touch();
        }
        if !accept(old) {
            return false;
        }
        self.assign_heap_deadline(bucket, at);
        if let Some(access) = &self.heap.access {
            access
                .inline(&self.heap.rows.get_bucket(bucket).unwrap().body.stamp)
                .modified();
        }
        true
    }
}

impl<B: Storage> Rows<B> {
    fn sweep(&mut self, now: Instant, note: &mut impl FnMut(Instant), retire: impl FnMut(Row<B>)) {
        self.rows
            .extract_if(|row| {
                if let Some(at) = row.expires_at {
                    if at <= now {
                        self.allocated -= row.body.footprint();
                        return true;
                    }
                    note(at);
                }
                false
            })
            .for_each(retire)
    }
}
impl Table {
    pub(super) fn reap(
        &mut self,
        long: bool,
        now: Instant,
        mut note: impl FnMut(Instant),
        expired: &mut Vec<RetiredPayload>,
        mut removed: impl FnMut(&[u8]),
    ) -> usize {
        let signals = &mut self.signals;
        #[cfg(feature = "key-watch")]
        let watches = &mut self.watches;
        let mut notify = |key: &[u8]| {
            signals.touch(key);
            #[cfg(feature = "key-watch")]
            watches.touch(key);
            removed(key);
        };
        if long {
            let examined = self.long.rows.len();
            self.long.sweep(now, &mut note, |row| {
                notify(row.body.key());
                expired.push(row.body.bytes.into_owner())
            });
            examined
        } else {
            let mut examined = self.short.sweep_notifying(now, &mut note, &mut notify);
            if let Some(hd) = self.heap_deadlines.as_mut() {
                if hd.earliest.is_some_and(|at| at <= now)
                    || hd.time.sparse()
                    || hd.time.sparse_excess()
                {
                    examined += self.heap.rows.len();
                    hd.earliest = None;
                    let compact = hd.time.sparse();
                    let mut packed = if compact {
                        let mut slots = Vec::new();
                        slots
                            .try_reserve_exact(hd.time.live as usize)
                            .ok()
                            .map(|_| slots)
                    } else {
                        None
                    };
                    let mut earliest = None;
                    let time = &mut hd.time;
                    let allocated = &mut self.heap.allocated;
                    self.heap
                        .rows
                        .extract_if(|row| {
                            let id = row.body.stored_deadline();
                            if id == compact::PERMANENT {
                                return false;
                            }
                            let at = time.get(id, row.body.key()).unwrap();
                            if at <= now {
                                time.release(id, row.body.key());
                                row.body.set_stored_deadline(compact::PERMANENT);
                                *allocated -= row.body.footprint();
                                return true;
                            }
                            note_earlier(&mut earliest, Some(at));
                            if let Some(slots) = &mut packed
                                && id != compact::BY_KEY
                            {
                                row.body.set_stored_deadline(slots.len() as u32);
                                slots.push(compact::DeadlineSlot::Live(at));
                            }
                            false
                        })
                        .for_each(|row| {
                            notify(row.body.key());
                            expired.push(row.body.data);
                        });
                    if let Some(slots) = packed {
                        debug_assert_eq!(slots.len(), hd.time.live as usize);
                        hd.time.slots = slots;
                        hd.time.free = compact::PERMANENT;
                    } else if !compact && hd.time.sparse() {
                        note_earlier(&mut earliest, Some(now));
                    }
                    hd.time.shrink_excess_if_sparse();
                    hd.time.reclaim_idle();
                    hd.earliest = earliest;
                }
                if hd.time.is_empty() {
                    self.heap_deadlines = None;
                } else if let Some(at) = hd.earliest {
                    note(at);
                }
            }
            examined
        }
    }
}

impl<L: LongStorage> Table<L> {
    pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<Bucket> {
        if k.len() <= SHORT_KEY {
            if self.short.is_empty() {
                self.heap.find(h, k).map(Bucket::Heap)
            } else {
                self.short
                    .find(h, k)
                    .map(Bucket::Short)
                    .or_else(|| self.heap.find(h, k).map(Bucket::Heap))
            }
        } else {
            self.long.find(h, k).map(Bucket::Long)
        }
    }
    // Ask the selected compact bank for the physical bucket and its live view
    // together. An expired bucket is still needed when applying a replacement.
    #[inline(always)]
    pub(super) fn locate(
        &self,
        h: u64,
        k: &[u8],
        mut now: impl FnMut() -> Instant,
    ) -> Option<(Bucket, Option<EntryRef<'_, [u8]>>)> {
        if k.len() > SHORT_KEY {
            return self
                .long
                .find(h, k)
                .map(|i| (Bucket::Long(i), self.long.entry(i, now)));
        }
        if (self.heap.rows.is_empty() || !self.short.is_empty())
            && let Some((i, v)) = self.short.locate(h, k, &mut now)
        {
            return Some((Bucket::Short(i), v));
        }
        self.heap
            .find(h, k)
            .map(|i| (Bucket::Heap(i), self.heap_entry(i, now)))
    }
    pub(super) fn read(&self, h: u64, k: &[u8]) -> Option<&[u8]> {
        self.read_at(h, k, Instant::now)
    }

    pub(crate) fn read_at(&self, h: u64, k: &[u8], now: impl FnMut() -> Instant) -> Option<&[u8]> {
        self.lookup_at::<true>(h, k, now)
    }
    // Presence probes preserve expiry and access tracking without encoding a resident value.
    pub(crate) fn lookup_at<const VALUE: bool>(
        &self,
        h: u64,
        k: &[u8],
        mut now: impl FnMut() -> Instant,
    ) -> Option<&[u8]> {
        if k.len() > SHORT_KEY {
            return self.long.lookup::<VALUE>(h, k, now);
        }
        if !self.short.is_empty()
            && let Some(value) = self.short.lookup(h, k, &mut now)
        {
            return Some(value);
        }
        if self.heap.rows.is_empty() {
            return None;
        }
        self.heap_lookup::<VALUE>(h, k, now)
    }
    pub(super) fn upsert(
        &mut self,
        hasher: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        let word = self.observe_access(h, k);
        let result = self.upsert_inner(hasher, h, k, v, at);
        self.finish_access(h, k, word, true);
        result
    }
    pub(super) fn upsert_inner(
        &mut self,
        hasher: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        if k.len() <= SHORT_KEY && !self.heap.rows.is_empty() && self.short.is_empty() {
            if let Some(i) = self.heap.find(h, k) {
                if at.is_none() && v.len() <= compact::MAX_VALUE {
                    return self.put(hasher, h, Some(Bucket::Heap(i)), k, v, at);
                }
                let old = self.set_heap_row(hasher, h, Some(i), k, v, at);
                self.touch(k);
                return old;
            }
            return self.put(hasher, h, None, k, v, at);
        }
        if k.len() <= SHORT_KEY && self.short.fits(k, v) {
            if self.short.overwrite::<false>(h, k, v, at, false).is_ok() {
                self.touch(k);
                return None;
            }
            let old = self.heap.find(h, k).map(Bucket::Heap);
            return self.put(hasher, h, old, k, v, at);
        }
        let old = self.find(h, k);
        self.put(hasher, h, old, k, v, at)
    }
    pub(super) fn put(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        self.put_tracking::<true>(hash, h, b, k, v, at)
    }

    fn put_tracking<const NOTIFY: bool>(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        let word = self.capture_access(b);
        let result = self.put_tracking_inner::<NOTIFY>(hash, h, b, k, v, at);
        self.finish_access(h, k, word, NOTIFY);
        result
    }
    fn put_tracking_inner<const NOTIFY: bool>(
        &mut self,
        hash: &RandomState,
        h: u64,
        b: Option<Bucket>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Option<RetiredPayload> {
        if NOTIFY {
            self.touch(k);
        }
        if k.len() > SHORT_KEY {
            let idx = match b {
                Some(Bucket::Long(i)) => Some(i),
                None => None,
                _ => unreachable!(),
            };
            return self
                .long
                .put(hash, h, idx, k, v, at)
                .and_then(|r| r.body.retire());
        }
        // Insert into the destination before retiring the old row. Both tables share this shard lock.
        // A new, out-of-line value with an expiry can keep its timestamp in
        // the existing heap row instead of allocating an indirect deadline.
        let direct_expiry = direct_expiry(k, v, b.is_none(), at);
        let demote_heap = if let Some(Bucket::Heap(i)) = b {
            self.check_heap_demote(i, k, v, at, direct_expiry)
                && self.short.admit(hash, k, v, self.short.is_empty())
        } else {
            false
        };
        let short = !direct_expiry
            && (demote_heap
                || (!matches!(b, Some(Bucket::Heap(_)))
                    && self.short.admit(hash, k, v, b.is_none())));
        match (short, b) {
            (true, Some(Bucket::Short(i))) => {
                self.short.put(hash, h, Some(i), k, v, at);
                None
            }
            (false, Some(Bucket::Heap(i))) => self.set_heap_row(hash, h, Some(i), k, v, at),
            (true, old) => {
                let protected = old
                    .and_then(|b| match b {
                        Bucket::Short(i) => self.short.entry(i, Instant::now),
                        Bucket::Heap(i) => self.heap_entry(i, Instant::now),
                        Bucket::Long(_) => unreachable!(),
                    })
                    .is_some_and(|e| e.no_evict);
                self.short.put(hash, h, None, k, v, at);
                if protected {
                    self.short
                        .set_no_evict(self.short.find(h, k).unwrap(), true);
                }
                old.and_then(|b| self.remove(b))
            }
            (false, old) => {
                let protected = old
                    .and_then(|b| match b {
                        Bucket::Short(i) => self.short.entry(i, Instant::now),
                        Bucket::Heap(i) => self.heap_entry(i, Instant::now),
                        Bucket::Long(_) => unreachable!(),
                    })
                    .is_some_and(|e| e.no_evict);
                self.set_heap_row(hash, h, None, k, v, at);
                if protected {
                    self.heap
                        .rows
                        .find_mut(h, |r| r.body.matches_key(k))
                        .unwrap()
                        .body
                        .set_no_evict(true);
                }
                old.and_then(|b| self.remove(b))
            }
        }
    }
    // No deadline metadata can change during removal.
    pub(super) fn plain_short(&self, key: &[u8]) -> bool {
        key.len() <= SHORT_KEY && self.heap_deadlines.is_none() && self.short.permanent()
    }

    pub(super) fn take_checked<E>(
        &mut self,
        h: u64,
        key: &[u8],
        validate: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<Option<Taken>, E> {
        if !self.heap.rows.is_empty()
            && let Ok(entry) = self.heap.rows.find_entry(h, |r| r.body.matches_key(key))
        {
            debug_assert!(entry.get().body.is_permanent());
            if let Err(err) = validate(&entry.get().body.data) {
                if let Some(access) = &self.heap.access {
                    access.inline(&entry.get().body.stamp).read_touch();
                }
                return Err(err);
            }
            let body = entry.remove().0.body;
            let charge = body.footprint();
            self.heap.allocated -= charge;
            return Ok(Some((body.data, charge)));
        }
        self.short.take_checked(h, key, validate)
    }

    pub(super) fn remove_permanent(&mut self, i: usize) -> (usize, usize) {
        let removed = self.short.remove_permanent(i);
        (removed.allocated, removed.payload)
    }
    pub(super) fn remove(&mut self, b: Bucket) -> Option<RetiredPayload> {
        match b {
            Bucket::Short(i) => {
                self.short.remove(i);
                None
            }
            Bucket::Heap(i) => {
                let mut body = self.heap.remove(i).body;
                self.release_heap_deadline(&mut body);
                Some(body.data)
            }
            Bucket::Long(i) => self.long.remove(i).body.retire(),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/byte_memory/table/memory_tests.rs"]
mod memory_tests;
