use super::HashBytes;
use super::access::{self, Access};
use std::sync::atomic::AtomicU32;
#[derive(Clone, Copy)]
struct Short<const N: usize> {
    header: u32,
    data: [u8; N],
}
// The bounded key length and occupied byte count need 5 and 6 bits.
const END_SHIFT: u32 = 5;
const DEADLINE_SHIFT: u32 = 11;
const NO_EVICT: u32 = 1 << 31;
const DEADLINE_ESCAPE: u32 = (u32::MAX >> 1) >> DEADLINE_SHIFT;
impl<const N: usize> Short<N> {
    fn key_end(&self) -> usize {
        (self.header & 31) as usize
    }
    fn end(&self) -> usize {
        ((self.header >> END_SHIFT) & 63) as usize
    }
}
impl<const N: usize> Storage for Short<N> {
    fn footprint(&self) -> super::Footprint {
        super::Footprint {
            allocated: 0,
            payload: self.end(),
        }
    }
    fn no_evict(&self) -> bool {
        self.header & NO_EVICT != 0
    }
    fn set_no_evict(&mut self, enabled: bool) {
        self.header = (self.header & !NO_EVICT) | if enabled { NO_EVICT } else { 0 };
    }
    fn new(key: &[u8], value: &[u8]) -> Self {
        let end = key.len() + value.len();
        let mut data = [0; N];
        data[..key.len()].copy_from_slice(key);
        data[key.len()..end].copy_from_slice(value);
        Self {
            header: key.len() as u32 | ((end as u32) << END_SHIFT),
            data,
        }
    }
    fn key(&self) -> &[u8] {
        &self.data[..self.key_end()]
    }
    fn value(&self) -> &[u8] {
        &self.data[self.key_end()..self.end()]
    }
    fn value_mut(&mut self) -> &mut [u8] {
        let range = self.key_end()..self.end();
        &mut self.data[range]
    }
}
use super::{EntryRef, HashTable, Instant, RandomState, Storage};

pub(super) const PERMANENT: u32 = u32::MAX;
pub(super) const BY_KEY: u32 = u32::MAX - 1;
pub(super) enum DeadlineSlot {
    Live(Instant),
    Free(u32),
}
// A shard owns this typed slot arena. Handles can move during sweep because
// compact rows are their only owners, under the same exclusive guard.
pub(super) const WARM_DEADLINES: usize = 128;
// Only overflow owners need to count separately allocated keys.
#[derive(Default)]
struct OverflowDeadlines {
    rows: hashbrown::HashMap<Box<[u8]>, Instant, RandomState>,
    key_bytes: usize,
}
pub(super) struct Deadlines {
    pub(super) slots: Vec<DeadlineSlot>,
    pub(super) free: u32,
    pub(super) live: u32,
    // Keep the overflow map header outside every ordinary shard.
    excess: Option<Box<OverflowDeadlines>>,
}
impl Default for Deadlines {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: PERMANENT,
            live: 0,
            excess: Default::default(),
        }
    }
}
impl Deadlines {
    pub(super) fn is_empty(&self) -> bool {
        self.live == 0 && !self.has_excess()
    }
    pub(super) fn bytes(&self) -> usize {
        let deadlines = self.slots.capacity() * std::mem::size_of::<DeadlineSlot>();
        let excess = self.excess.as_ref().map_or(0, |x| {
            x.rows.allocation_size() + std::mem::size_of::<OverflowDeadlines>() + x.key_bytes
        });
        deadlines + excess
    }
    pub(super) fn slot_bytes(id: u32, key_len: usize) -> usize {
        match id {
            PERMANENT => 0,
            BY_KEY => std::mem::size_of::<(Box<[u8]>, Instant)>() + key_len + 1,
            _ => std::mem::size_of::<DeadlineSlot>(),
        }
    }
    pub(super) fn reclaim_idle(&mut self) -> bool {
        if self.slots.is_empty() && self.slots.capacity() > WARM_DEADLINES {
            self.slots = Vec::new();
        }
        if self
            .excess
            .as_ref()
            .is_some_and(|x| x.rows.is_empty() && x.rows.capacity() > WARM_DEADLINES)
        {
            self.excess = None;
        }
        self.sparse() || self.sparse_excess()
    }
    pub(super) fn shrink_excess_if_sparse(&mut self) {
        if self.sparse_excess() {
            let mut replacement = hashbrown::HashMap::with_hasher(RandomState::new());
            let rows = &mut self.excess.as_deref_mut().unwrap().rows;
            if replacement.try_reserve(rows.len()).is_ok() {
                replacement.extend(rows.drain());
                *rows = replacement;
            }
        }
    }
    pub(super) fn sparse(&self) -> bool {
        self.live != 0
            && self.slots.capacity() > WARM_DEADLINES
            && self.live as usize <= self.slots.capacity() / 8
    }
    fn has_excess(&self) -> bool {
        self.excess.as_ref().is_some_and(|x| !x.rows.is_empty())
    }
    pub(super) fn sparse_excess(&self) -> bool {
        self.excess.as_ref().is_some_and(|x| {
            let rows = &x.rows;
            !rows.is_empty()
                && rows.capacity() > WARM_DEADLINES
                && rows.len() <= rows.capacity() / 8
        })
    }
    // A short, complete directory can prove that at most one row is due,
    // and supplies the next wakeup even when the old deadline was cancelled.
    fn sparse_wakeup(&self, now: Instant, rows: usize) -> Option<(Option<u32>, Option<Instant>)> {
        if self.slots.len() > rows / 8 || self.has_excess() || self.sparse() {
            return None;
        }
        let mut next = None;
        let mut due = None;
        for (id, slot) in self.slots.iter().enumerate() {
            if let DeadlineSlot::Live(at) = *slot {
                if at <= now {
                    if due.replace(id as u32).is_some() {
                        return None;
                    }
                } else {
                    next = Some(next.map_or(at, |old: Instant| old.min(at)));
                }
            }
        }
        Some((due, next))
    }
    #[inline]
    pub(super) fn get(&self, id: u32, key: &[u8]) -> Option<Instant> {
        match id {
            PERMANENT => None,
            BY_KEY => Some(self.excess.as_ref().unwrap().rows[key]),
            i => match self.slots[i as usize] {
                DeadlineSlot::Live(at) => Some(at),
                DeadlineSlot::Free(_) => unreachable!("occupied deadline slot"),
            },
        }
    }
    // The small handle is an optimization, not a limit on live deadlines.
    // A key outside its addressable range still carries the exact same Instant.
    fn claim(&mut self, key: &[u8], at: Instant, limit: u32) -> u32 {
        if self.free < limit {
            let id = self.free;
            let slot = &mut self.slots[id as usize];
            let DeadlineSlot::Free(next) = *slot else {
                unreachable!("free deadline slot")
            };
            self.free = next;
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
        let excess = self.excess.get_or_insert_default();
        if excess.rows.insert(key.into(), at).is_none() {
            excess.key_bytes += key.len();
        }
        BY_KEY
    }
    pub(super) fn assign(&mut self, id: &mut u32, key: &[u8], at: Option<Instant>, limit: u32) {
        if *id == PERMANENT && at.is_none() {
            return;
        }
        match (*id, at) {
            (PERMANENT, Some(at)) => *id = self.claim(key, at, limit),
            (BY_KEY, Some(at)) => *self.excess.as_mut().unwrap().rows.get_mut(key).unwrap() = at,
            (i, Some(at)) => self.slots[i as usize] = DeadlineSlot::Live(at),
            (i, None) => {
                self.release(i, key);
                *id = PERMANENT;
            }
        }
    }
    // Exchange and removal need both liveness and retirement. Take the
    // deadline once, including when it is owned by the keyed overflow map.
    #[inline(never)]
    pub(super) fn release(&mut self, id: u32, key: &[u8]) -> Instant {
        if id == BY_KEY {
            let excess = self.excess.as_mut().unwrap();
            let at = excess.rows.remove(key).expect("occupied keyed deadline");
            excess.key_bytes -= key.len();
            return at;
        }
        let slot = &mut self.slots[id as usize];
        let DeadlineSlot::Live(at) = std::mem::replace(slot, DeadlineSlot::Free(self.free)) else {
            unreachable!("occupied deadline slot")
        };
        self.free = id;
        self.live -= 1;
        if self.live == 0 {
            self.slots.clear();
            self.free = PERMANENT;
        }
        at
    }
}
trait Body: Sized + Storage {
    const INLINE_ACCESS: bool = false;
    fn access<'a>(&'a self, a: &'a Access, index: usize) -> access::AccessRef<'a> {
        a.reference(index)
    }
    const DEADLINE_LIMIT: u32 = BY_KEY;
    fn reusable(&self, n: usize) -> bool;
    fn overwrite(&mut self, v: &[u8]);
    fn into_value(self) -> Vec<u8>;
    #[inline]
    fn overwrite_permanent_equal(&mut self, _: usize, _: &[u8]) -> bool {
        false
    }
    fn swap(&mut self, k: &[u8], v: &[u8]) -> Vec<u8> {
        self.replace_body(k, v)
    }
    fn replace_body(&mut self, k: &[u8], v: &[u8]) -> Vec<u8> {
        let mut next = Self::new(k, v);
        next.set_no_evict(self.no_evict());
        std::mem::replace(self, next).into_value()
    }
    fn matches(&self, k: &[u8]) -> bool {
        super::key_eq(self.key(), k)
    }
    fn stored_deadline(&self) -> u32;
    fn set_stored_deadline(&mut self, id: u32);
}
struct Item<B> {
    body: B,
}
impl<B: Body> Item<B> {
    // A mixed bank can have shorter owners than its nominal width.
    fn resize_resident(&mut self, old: usize, v: &[u8], allocated: &mut super::Footprint) {
        debug_assert!(self.body.reusable(v.len()));
        debug_assert_eq!(self.body.value().len(), old);
        self.body.overwrite(v);
        allocated.payload = allocated.payload - old + v.len();
    }
    fn allocated_bytes(&self) -> usize {
        std::mem::size_of_val(self)
            + self.body.allocated_bytes()
            + 1
            + match self.body.stored_deadline() {
                PERMANENT => 0,
                BY_KEY => std::mem::size_of::<(Box<[u8]>, Instant)>() + self.body.key().len() + 1,
                _ => std::mem::size_of::<DeadlineSlot>(),
            }
    }
    fn expiry(&self, time: &Deadlines) -> Option<Instant> {
        let id = self.body.stored_deadline();
        if id == PERMANENT {
            None
        } else {
            time.get(id, self.body.key())
        }
    }
    fn assign(&mut self, time: &mut Deadlines, at: Option<Instant>) {
        let mut id = self.body.stored_deadline();
        if id == PERMANENT && at.is_none() {
            return;
        }
        time.assign(&mut id, self.body.key(), at, B::DEADLINE_LIMIT);
        self.body.set_stored_deadline(id)
    }
    #[inline(always)]
    fn entry(&self, time: &Deadlines, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        let expires_at = self.expiry(time);
        if expires_at.is_some_and(|at| now() >= at) {
            return None;
        }
        Some(EntryRef {
            allocated_bytes: self.allocated_bytes(),
            access: None,
            access_word: 0,
            no_evict: self.body.no_evict(),
            value: self.body.value(),
            expires_at,
        })
    }
}
// Keep cache-line-sized copies inline. Unchanged bytes need no exclusive
// cache ownership, but the caller still observes every write.
#[inline]
fn overwrite_payload(dest: &mut [u8], value: &[u8]) {
    debug_assert_eq!(dest.len(), value.len());
    let (dest, value) = if let Some((bytes, tail)) = value.split_first_chunk::<64>() {
        let (slot, rest) = dest.split_first_chunk_mut::<64>().unwrap();
        // The prefix is normally on the key's already-read cache line. For
        // changing values avoid fetching the tail for comparison before stores.
        if slot[..8] != bytes[..8] || slot[8..] != bytes[8..] {
            *slot = *bytes;
        }
        (rest, tail)
    } else {
        (dest, value)
    };
    if !value.is_empty() && dest != value {
        dest.copy_from_slice(value);
    }
}

impl<const N: usize> Body for Short<N> {
    const DEADLINE_LIMIT: u32 = DEADLINE_ESCAPE - 1;
    fn reusable(&self, n: usize) -> bool {
        n <= N - self.key_end()
    }
    #[inline]
    fn overwrite_permanent_equal(&mut self, start: usize, v: &[u8]) -> bool {
        // The successful lookup already established the key length. A single
        // comparison checks both the extent and the absence of a deadline.
        // NO_EVICT is independent of the value and must survive the copy.
        let end = start + v.len();
        if end > N || self.header & !NO_EVICT != (start as u32 | ((end as u32) << END_SHIFT)) {
            return false;
        }
        overwrite_payload(&mut self.data[start..end], v);
        true
    }
    #[inline]
    fn matches(&self, k: &[u8]) -> bool {
        if let Ok(word) = <&[u8; 8]>::try_from(k) {
            return self.key_end() == 8 && self.data[..8] == *word;
        }
        super::key_eq(self.key(), k)
    }

    fn stored_deadline(&self) -> u32 {
        match (self.header & !NO_EVICT) >> DEADLINE_SHIFT {
            0 => PERMANENT,
            DEADLINE_ESCAPE => BY_KEY,
            slot => slot - 1,
        }
    }
    fn set_stored_deadline(&mut self, id: u32) {
        let code = match id {
            PERMANENT => 0,
            BY_KEY => DEADLINE_ESCAPE,
            slot => slot + 1,
        };
        debug_assert!(code <= DEADLINE_ESCAPE);
        self.header =
            (self.header & (((1 << DEADLINE_SHIFT) - 1) | NO_EVICT)) | (code << DEADLINE_SHIFT);
    }
    fn into_value(self) -> Vec<u8> {
        self.value().to_vec()
    }
    fn overwrite(&mut self, v: &[u8]) {
        let start = self.key_end();
        self.header =
            (self.header & !(63 << END_SHIFT)) | (((start + v.len()) as u32) << END_SHIFT);
        self.data[start..start + v.len()].copy_from_slice(v);
    }
}
// Store value bytes first and the key at the end, so an owned removal
// transfers the allocation without moving the value. Uniform banks need
// only one thin pointer per bucket, independent of key and value width.
trait Backing: Sized {
    fn pack(key: &[u8], value: &[u8]) -> Self;
    fn bytes(&self) -> &[u8];
    fn bytes_mut(&mut self) -> &mut [u8];
    fn room(&self, key: usize) -> usize;
    fn allocated(&self) -> usize;
    fn into_vec(self) -> Vec<u8>;
}
impl<const N: usize> Backing for Box<[u8; N]> {
    fn pack(k: &[u8], v: &[u8]) -> Self {
        let mut data = Box::new([0; N]);
        data[..N - super::SHORT_KEY][..v.len()].copy_from_slice(v);
        data[N - k.len()..].copy_from_slice(k);
        data
    }
    fn bytes(&self) -> &[u8] {
        self.as_slice()
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        self.as_mut_slice()
    }
    fn room(&self, _: usize) -> usize {
        N - super::SHORT_KEY
    }
    fn allocated(&self) -> usize {
        N
    }
    fn into_vec(self) -> Vec<u8> {
        let bytes: Box<[u8]> = self;
        bytes.into_vec()
    }
}

// A shard initially sized for wide values can later fill with small
// counters or flags. Do not reserve a full box per flag in that case.
enum Mixed {
    Inline([u8; super::SHORT_KEY]),
    Owned(Box<[u8]>),
}
impl Backing for Mixed {
    fn pack(k: &[u8], v: &[u8]) -> Self {
        let n = k.len() + v.len();
        let mut data = if n <= super::SHORT_KEY {
            Self::Inline([0; super::SHORT_KEY])
        } else {
            Self::Owned(vec![0; n].into_boxed_slice())
        };
        let bytes = data.bytes_mut();
        let start = bytes.len() - k.len();
        bytes[..v.len()].copy_from_slice(v);
        bytes[start..].copy_from_slice(k);
        data
    }
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Inline(v) => v,
            Self::Owned(v) => v,
        }
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        match self {
            Self::Inline(v) => v,
            Self::Owned(v) => v,
        }
    }
    fn room(&self, key: usize) -> usize {
        self.bytes().len() - key
    }
    fn allocated(&self) -> usize {
        match self {
            Self::Inline(_) => 0,
            Self::Owned(v) => v.len(),
        }
    }
    fn into_vec(self) -> Vec<u8> {
        match self {
            Self::Inline(v) => v.to_vec(),
            Self::Owned(v) => v.into_vec(),
        }
    }
}
struct Wide<P> {
    data: P,
    stamp: AtomicU32,
    header: u32,
}
const WIDE_SHIFT: u32 = 13;
const WIDE_ESCAPE: u32 = (u32::MAX >> 1) >> WIDE_SHIFT;
impl<P> Wide<P> {
    fn len(&self) -> usize {
        ((self.header >> 5) & 255) as usize
    }
    fn key_len(&self) -> usize {
        (self.header & 31) as usize
    }
}
impl<P: Backing> Storage for Wide<P> {
    fn allocated_bytes(&self) -> usize {
        self.data.allocated()
    }
    fn footprint(&self) -> super::Footprint {
        super::Footprint {
            allocated: self.allocated_bytes(),
            payload: self.key_len() + self.len(),
        }
    }
    fn no_evict(&self) -> bool {
        self.header & NO_EVICT != 0
    }
    fn set_no_evict(&mut self, enabled: bool) {
        self.header = (self.header & !NO_EVICT) | if enabled { NO_EVICT } else { 0 };
    }
    fn new(k: &[u8], v: &[u8]) -> Self {
        Self {
            data: P::pack(k, v),
            stamp: AtomicU32::new(0),
            header: (k.len() as u32) | ((v.len() as u32) << 5),
        }
    }
    fn key(&self) -> &[u8] {
        let data = self.data.bytes();
        &data[data.len() - self.key_len()..]
    }
    fn value(&self) -> &[u8] {
        &self.data.bytes()[..self.len()]
    }
    fn value_mut(&mut self) -> &mut [u8] {
        let len = self.len();
        &mut self.data.bytes_mut()[..len]
    }
}
#[inline]
fn matches_suffix(bytes: &[u8], k: &[u8]) -> bool {
    let n = k.len();
    let stored = &bytes[bytes.len() - n..];
    // Two overlapping reads cover the entire short key without
    // touching a byte outside either slice.
    match n {
        0 => true,
        1 => stored[0] == k[0],
        2..=3 => stored[..2] == k[..2] && stored[n - 2..] == k[n - 2..],
        4..=7 => stored[..4] == k[..4] && stored[n - 4..] == k[n - 4..],
        16 => stored[..16] == k[..16],
        8..=15 => stored[..8] == k[..8] && stored[n - 8..] == k[n - 8..],
        _ => unreachable!(),
    }
}
impl<P: Backing> Body for Wide<P> {
    const INLINE_ACCESS: bool = true;
    fn access<'a>(&'a self, a: &'a Access, _: usize) -> access::AccessRef<'a> {
        a.inline(&self.stamp)
    }
    #[inline]
    fn matches(&self, k: &[u8]) -> bool {
        if self.key_len() != k.len() {
            return false;
        }
        let bytes = self.data.bytes();
        matches_suffix(bytes, k)
    }
    const DEADLINE_LIMIT: u32 = WIDE_ESCAPE - 1;
    fn reusable(&self, n: usize) -> bool {
        n <= self.data.room(self.key_len())
    }
    fn swap(&mut self, k: &[u8], v: &[u8]) -> Vec<u8> {
        let stamp = *self.stamp.get_mut();
        let old = self.replace_body(k, v);
        *self.stamp.get_mut() = stamp;
        old
    }
    fn overwrite(&mut self, v: &[u8]) {
        if self.reusable(v.len()) {
            self.data.bytes_mut()[..v.len()].copy_from_slice(v);
        } else {
            self.data = P::pack(self.key(), v);
        }
        self.header = (self.header & !(255 << 5)) | ((v.len() as u32) << 5);
    }
    fn into_value(self) -> Vec<u8> {
        let len = self.len();
        let mut data = self.data.into_vec();
        data.truncate(len);
        data
    }
    fn stored_deadline(&self) -> u32 {
        match (self.header & !NO_EVICT) >> WIDE_SHIFT {
            0 => PERMANENT,
            WIDE_ESCAPE => BY_KEY,
            n => n - 1,
        }
    }
    fn set_stored_deadline(&mut self, id: u32) {
        let tag = match id {
            PERMANENT => 0,
            BY_KEY => WIDE_ESCAPE,
            n => n + 1,
        };
        self.header = (self.header & (((1 << WIDE_SHIFT) - 1) | NO_EVICT)) | (tag << WIDE_SHIFT);
    }
}
// Fixed-width owners keep the descriptor after the key. Empty buckets
// cost only a pointer. The trailing descriptor is outside the returned
// vector length, so removal still transfers the original allocation.
struct Dense<const N: usize>(Box<[u8; N]>);
impl<const N: usize> Dense<N> {
    fn header(&self) -> u32 {
        u32::from_ne_bytes(self.0[N - 4..].try_into().unwrap())
    }
    fn set_header(&mut self, h: u32) {
        self.0[N - 4..].copy_from_slice(&h.to_ne_bytes());
    }
    fn len(&self) -> usize {
        ((self.header() >> 5) & 255) as usize
    }
}
impl<const N: usize> Storage for Dense<N> {
    fn allocated_bytes(&self) -> usize {
        N
    }
    fn footprint(&self) -> super::Footprint {
        super::Footprint {
            allocated: N,
            payload: self.len() + self.key().len(),
        }
    }
    fn no_evict(&self) -> bool {
        self.header() & NO_EVICT != 0
    }
    fn set_no_evict(&mut self, enabled: bool) {
        self.set_header((self.header() & !NO_EVICT) | if enabled { NO_EVICT } else { 0 })
    }
    fn new(k: &[u8], v: &[u8]) -> Self {
        let mut row = Self(Box::new([0; N]));
        row.0[..N - 4 - super::SHORT_KEY][..v.len()].copy_from_slice(v);
        row.0[N - 4 - k.len()..N - 4].copy_from_slice(k);
        row.set_header(k.len() as u32 | ((v.len() as u32) << 5));
        row
    }
    fn key(&self) -> &[u8] {
        &self.0[N - 4 - (self.header() & 31) as usize..N - 4]
    }
    fn value(&self) -> &[u8] {
        &self.0[..self.len()]
    }
    fn value_mut(&mut self) -> &mut [u8] {
        let n = self.len();
        &mut self.0[..n]
    }
}
impl<const N: usize> Body for Dense<N> {
    #[inline]
    fn matches(&self, k: &[u8]) -> bool {
        (self.header() & 31) as usize == k.len() && matches_suffix(&self.0[..N - 4], k)
    }
    #[inline]
    fn overwrite_permanent_equal(&mut self, key_len: usize, v: &[u8]) -> bool {
        if v.len() > N - 4 - super::SHORT_KEY
            || self.header() & !NO_EVICT != key_len as u32 | ((v.len() as u32) << 5)
        {
            return false;
        }
        overwrite_payload(&mut self.0[..v.len()], v);
        true
    }
    const DEADLINE_LIMIT: u32 = WIDE_ESCAPE - 1;
    fn reusable(&self, n: usize) -> bool {
        n <= N - 4 - super::SHORT_KEY
    }
    fn overwrite(&mut self, v: &[u8]) {
        self.0[..N - 4 - super::SHORT_KEY][..v.len()].copy_from_slice(v);
        self.set_header((self.header() & !(255 << 5)) | ((v.len() as u32) << 5));
    }
    fn into_value(self) -> Vec<u8> {
        let len = self.len();
        let bytes: Box<[u8]> = self.0;
        let mut data = bytes.into_vec();
        data.truncate(len);
        data
    }
    fn stored_deadline(&self) -> u32 {
        match (self.header() & !NO_EVICT) >> WIDE_SHIFT {
            0 => PERMANENT,
            WIDE_ESCAPE => BY_KEY,
            n => n - 1,
        }
    }
    fn set_stored_deadline(&mut self, id: u32) {
        let tag = match id {
            PERMANENT => 0,
            BY_KEY => WIDE_ESCAPE,
            n => n + 1,
        };
        self.set_header(
            (self.header() & (((1 << WIDE_SHIFT) - 1) | NO_EVICT)) | (tag << WIDE_SHIFT),
        );
    }
}
// A shard has exactly one inline table. Small tables can widen before a new key
// is inserted. Once populated, a wider value spills without moving its neighbours.
const REPACK_LIMIT: usize = 16;
pub(super) const MAX_VALUE: usize = 204;
pub(super) const INLINE_CAPACITY: usize = 52;
// The first three shapes budget key and value together. Wide shapes align to
// jemalloc size classes (80..=224 B) and budget payload independently,
// reserving a short key and 4-byte descriptor at the end of the allocation.
macro_rules! banks{
    ($($name:ident:$body:ty:$room:expr),+) => {
        enum Width{$($name(Bank<$body>)),+}
        impl Width{
            fn room(&self,k:usize)->usize{match self{$(Self::$name(_)=>($room)(k)),+}}
            fn sized(k:usize,v:usize,largest:usize,used:usize)->Self{
                $(if v<=($room)(k) && largest<=($room)(0) && (($room)(16)==($room)(0) || used<=($room)(0)){return Self::$name(Bank::default())})+
                unreachable!("oversized row")
            }
        }
        macro_rules! visit{($bank:expr,$b:ident=>$v:expr)=>{match $bank{$(Width::$name($b)=>$v),+}};}
    }
}
banks!(B24:Short<20>:|k:usize|20-k,B40:Short<36>:|k:usize|36-k,B56:Short<INLINE_CAPACITY>:|k:usize|INLINE_CAPACITY-k,
    W60:Dense<80>:|_|60,W76:Dense<96>:|_|76,W108:Dense<128>:|_|108,
    W140:Dense<160>:|_|140,W204:Dense<224>:|_|MAX_VALUE,
    Mixed:Wide<Mixed>:|_|MAX_VALUE);
impl Width {
    // Share destination dispatch across source widths. Insertion already
    // returns the final bucket, including after table growth.
    #[inline(never)]
    fn repack(
        &mut self,
        hasher: &RandomState,
        kv: (&[u8], &[u8]),
        at: Option<Instant>,
        time: &mut Deadlines,
        protected: bool,
        stamp: Option<u32>,
    ) {
        let hash = hasher.hash_bytes(kv.0);
        visit!(self,bank=> {
            let target = bank.put(hasher, hash, None, kv, at, time);
            if protected { bank.rows.get_bucket_mut(target).unwrap().body.set_no_evict(true); }
            if let Some(stamp) = stamp { bank.cell(target).unwrap().set(stamp); }
        });
    }
}
#[repr(C)]
struct Bank<B: Body> {
    allocated: super::Footprint,
    deadline_bucket: usize,
    rows: HashTable<Item<B>>,
    access: Option<Box<Access>>,
}
impl<B: Body> Default for Bank<B> {
    fn default() -> Self {
        Self {
            rows: HashTable::new(),
            allocated: super::Footprint::default(),
            access: None,
            deadline_bucket: usize::MAX,
        }
    }
}
impl Bank<Short<20>> {
    // hashbrown 0.17 lays out four buckets in reverse order for the first allocation.
    // On consecutive small allocations the low-address end can share a
    // cache line with the previous shard's control bytes. Advance only
    // the first insertion within its existing probe group. Use the real
    // hash throughout, so lookups, scans and growth need no adjustment.
    // The row is Copy. At most two temporary slots are occupied under the
    // same write guard, within the existing capacity of three. No observers
    // or deadline updates run until there is exactly one live copy again.
    #[cold]
    fn place_first(&mut self, h: u64, at: usize) {
        let body = self.rows.get_bucket(at).unwrap().body;
        let mut next = self
            .rows
            .insert_unique(h, Item { body }, |_| h)
            .bucket_index();
        if next >= 2 {
            let prev = next;
            next = self
                .rows
                .insert_unique(h, Item { body }, |_| h)
                .bucket_index();
            self.rows
                .get_bucket_entry(prev)
                .unwrap_or_else(|_| unreachable!())
                .remove();
        }
        self.rows
            .get_bucket_entry(at)
            .unwrap_or_else(|_| unreachable!())
            .remove();
        if let Some(access) = &self.access {
            access.set(next, access.word(at));
        }
    }
}
impl<B: Body> Bank<B> {
    fn enable_access(&mut self, settings: std::sync::Arc<access::Settings>) {
        if self.access.is_some() {
            return;
        }
        let slots = if B::INLINE_ACCESS {
            0
        } else {
            self.rows.num_buckets()
        };
        let a = Box::new(Access::new(settings, slots));
        if B::INLINE_ACCESS {
            for row in &self.rows {
                row.body.access(&a, 0).reset();
            }
        }
        self.access = Some(a);
    }
    #[inline]
    fn cell(&self, i: usize) -> Option<access::AccessRef<'_>> {
        self.access
            .as_ref()
            .map(|a| self.rows.get_bucket(i).unwrap().body.access(a, i))
    }
    fn access_bytes(&self) -> usize {
        usize::from(!B::INLINE_ACCESS && self.access.is_some()) * size_of::<u32>()
    }
    fn shrink(&mut self, hash: &RandomState) {
        if B::INLINE_ACCESS {
            self.rows
                .shrink_to_fit(|row| hash.hash_bytes(row.body.key()));
        } else {
            access::shrink(&mut self.rows, &mut self.access, |row| {
                hash.hash_bytes(row.body.key())
            });
        }
    }
    #[inline(always)]
    fn entry(
        &self,
        i: usize,
        time: &Deadlines,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        let mut row = self.rows.get_bucket(i).unwrap().entry(time, now);
        if let Some(row) = &mut row
            && let Some(cell) = self.cell(i)
        {
            cell.read_touch();
            row.allocated_bytes += self.access_bytes();
            row.access_word = cell.word();
            row.access = Some(cell);
        }
        row
    }
    fn take_item(item: Item<B>, time: &mut Deadlines) -> Option<Vec<u8>> {
        let id = item.body.stored_deadline();
        if id != PERMANENT {
            let at = time.release(id, item.body.key());
            if Instant::now() >= at {
                return None;
            }
        }
        Some(item.body.into_value())
    }

    fn take(&mut self, i: usize, time: &mut Deadlines) -> Option<Vec<u8>> {
        self.allocated -= self.rows.get_bucket(i).unwrap().body.footprint();
        let row = self
            .rows
            .get_bucket_entry(i)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0;
        Self::take_item(row, time)
    }

    #[inline(always)]
    fn take_key<const RETURN: bool>(
        &mut self,
        h: u64,
        key: &[u8],
        time: &mut Deadlines,
    ) -> Option<(Option<Vec<u8>>, super::Footprint)> {
        let entry = self.rows.find_entry(h, |r| r.body.matches(key)).ok()?;
        let row = entry.remove().0;
        let mut charge = row.body.footprint();
        self.allocated -= charge;
        // Slot recycling retains capacity. Only the overflow map drops a key.
        let id = row.body.stored_deadline();
        if id != PERMANENT {
            if id == BY_KEY {
                charge.allocated += key.len();
            }
            let at = time.release(id, key);
            if Instant::now() >= at {
                return Some((None, charge));
            }
        }
        // DEL can release an existing allocation after unlocking, just
        // like GETDEL. Never allocate a return buffer for an inline DEL.
        let data = Some(if RETURN || row.body.allocated_bytes() != 0 {
            row.body.into_value()
        } else {
            Vec::new()
        });
        Some((data, charge))
    }

    fn remember_deadline(&mut self, bucket: usize, at: Instant, time: &Deadlines) {
        if bucket == self.deadline_bucket {
            return;
        }
        // A later write need not displace the only hint for an earlier live
        // deadline. Dense directories are always reaped by scanning the bank.
        if time.live > 1
            && time.slots.len() <= self.rows.len() / 8
            && self
                .rows
                .get_bucket(self.deadline_bucket)
                .and_then(|row| row.expiry(time))
                .is_some_and(|earlier| earlier <= at)
        {
            return;
        }
        self.deadline_bucket = bucket;
    }
    // In-place publication cannot grow the owner or change the deadline
    // directory's charge. Return the located bucket for a structural write.
    #[inline]
    fn overwrite<const REUSE: bool>(
        &mut self,
        h: u64,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
        time: &mut Deadlines,
        check_expiry: bool,
    ) -> Result<(usize, bool), Option<usize>> {
        let Ok(mut entry) = self.rows.find_entry(h, |r| r.body.matches(k)) else {
            return Err(None);
        };
        let bucket = entry.bucket_index();
        let row = entry.get_mut();
        if REUSE && at.is_none() && row.body.overwrite_permanent_equal(k.len(), v) {
            if let Some(access) = &self.access {
                row.body.access(access, bucket).on_overwrite();
            }
            return Ok((v.len(), false));
        }
        let old = row.body.value().len();
        let deadline = row.body.stored_deadline();
        if REUSE
            && (!row.body.reusable(v.len())
                // Claiming a free or already reserved slot leaves the allocation
                // unchanged. Growth and overflow keys require the accounting guard.
                || (deadline == PERMANENT && at.is_some()
                    && time.free >= B::DEADLINE_LIMIT
                    && time.slots.len() >= time.slots.capacity().min(B::DEADLINE_LIMIT as usize))
                || (deadline == BY_KEY && at.is_none()))
        {
            return Err(Some(bucket));
        }
        let expired = deadline != PERMANENT
            && (row.body.no_evict()
                || check_expiry
                || (REUSE
                    && self.access.as_ref().is_some_and(|a| {
                        a.is_lfu() || (row.body.access(a, bucket).word() & 0xff) != 5
                    })))
            && row.expiry(time).is_some_and(|t| t <= Instant::now());
        if expired {
            row.body.set_no_evict(false);
        }
        if old == v.len() {
            row.body.value_mut().copy_from_slice(v);
        } else if REUSE {
            // The owner already fits. Only the logical length can change.
            row.resize_resident(old, v, &mut self.allocated);
        } else {
            let before = row.body.footprint();
            row.body.overwrite(v);
            self.allocated = self.allocated - before + row.body.footprint();
        }
        if deadline != PERMANENT || at.is_some() {
            row.assign(time, at);
            if let Some(at) = at {
                self.remember_deadline(bucket, at, time);
            }
        }
        if REUSE && let Some(access) = self.cell(bucket) {
            if expired {
                access.reset();
            } else {
                access.on_overwrite();
            }
        }
        Ok((old, expired))
    }
    // Only reconsider layout when insertion already requires rehashing.
    // Compare existing slack against the additional bucket storage after
    // growth. The mixed bank is terminal, so this never oscillates.
    fn mixed_on_growth(&self) -> bool {
        if size_of::<B>() >= size_of::<Wide<Mixed>>()
            || self.rows.len() < REPACK_LIMIT
            || self.rows.len() != self.rows.capacity()
        {
            return false;
        }
        let extra = 2 * self.rows.num_buckets() * (size_of::<Wide<Mixed>>() - size_of::<B>());
        self.allocated
            .allocated
            .saturating_sub(self.allocated.payload)
            > extra
    }
    fn move_to(&mut self, next: &mut Width, hasher: &RandomState, time: &mut Deadlines) {
        self.allocated = super::Footprint::default();
        if let Some(access) = &self.access {
            visit!(next,b=> {b.enable_access(access.settings.clone())});
        }
        for index in 0..self.rows.num_buckets() {
            let Ok(entry) = self.rows.get_bucket_entry(index) else {
                continue;
            };
            let mut item = entry.remove().0;
            let stamp = self
                .access
                .as_ref()
                .map(|a| item.body.access(a, index).word());
            let at = item.expiry(time);
            let protected = item.body.no_evict();
            item.assign(time, None);
            next.repack(
                hasher,
                (item.body.key(), item.body.value()),
                at,
                time,
                protected,
                stamp,
            );
        }
    }
    fn remove(&mut self, index: usize, time: &mut Deadlines) {
        self.allocated -= self.rows.get_bucket(index).unwrap().body.footprint();
        let mut row = self
            .rows
            .get_bucket_entry(index)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0;

        row.assign(time, None);
    }
    fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        k: &[u8],
        at: Option<Instant>,
        accept: F,
        time: &mut Deadlines,
    ) -> Result<bool, F> {
        let Ok(mut entry) = self.rows.find_entry(h, |r| r.body.matches(k)) else {
            return Err(accept);
        };
        let bucket = entry.bucket_index();
        let old = entry.get().expiry(time);
        if old.is_some_and(|d| Instant::now() >= d) {
            return Ok(false);
        }
        if let Some(access) = &self.access {
            entry.get().body.access(access, bucket).read_touch();
        }
        if !accept(old) {
            return Ok(false);
        }
        entry.get_mut().assign(time, at);
        if let Some(at) = at {
            self.remember_deadline(bucket, at, time);
        }
        if let Some(cell) = self.cell(bucket) {
            cell.modified();
        }
        Ok(true)
    }
    fn contains(&self, h: u64, k: &[u8], time: &Deadlines, permanent: bool) -> bool {
        if let Some(access) = &self.access {
            let Some(i) = self.find(h, k) else {
                return false;
            };
            let row = self.rows.get_bucket(i).unwrap();
            if !permanent
                && row.body.stored_deadline() != PERMANENT
                && row.expiry(time).is_some_and(|d| Instant::now() >= d)
            {
                return false;
            }
            row.body.access(access, i).read_touch();
            return true;
        }
        let Some(row) = self.rows.find(h, |r| r.body.matches(k)) else {
            return false;
        };
        permanent || row.expiry(time).is_none_or(|d| Instant::now() < d)
    }
    fn replace_if_present(
        &mut self,
        h: u64,
        k: &[u8],
        v: &[u8],
        time: &mut Deadlines,
    ) -> Option<bool> {
        let row = self.rows.find_mut(h, |r| r.body.matches(k))?;
        if row.body.stored_deadline() != PERMANENT
            && row.expiry(time).is_some_and(|d| Instant::now() >= d)
        {
            return Some(false);
        }
        let before = row.body.footprint();
        row.body.overwrite(v);
        self.allocated = self.allocated - before + row.body.footprint();
        row.assign(time, None);
        Some(true)
    }
    fn exchange<const RETURN_OLD: bool, const TRACK_ACCESS: bool>(
        &mut self,
        h: u64,
        k: &[u8],
        v: &[u8],
        time: &mut Deadlines,
        changed: impl FnOnce(super::Footprint, super::Footprint),
    ) -> Option<Option<Vec<u8>>> {
        let Ok(mut entry) = self.rows.find_entry(h, |r| r.body.matches(k)) else {
            return None;
        };
        let bucket = entry.bucket_index();
        let row = entry.get_mut();
        let mut before = row.body.footprint();
        let mut released = 0;
        let mut live = true;
        let old = if RETURN_OLD {
            let id = row.body.stored_deadline();
            live = if id == PERMANENT {
                true
            } else {
                // Only a keyed deadline drops a separate allocation.
                if id == BY_KEY {
                    released = k.len();
                }
                let at = time.release(id, k);
                Instant::now() < at
            };
            if !live {
                row.body.set_no_evict(false);
            }
            live.then_some(row.body.swap(k, v))
        } else {
            debug_assert_eq!(row.body.stored_deadline(), PERMANENT);
            row.body.overwrite(v);
            None
        };
        let after = row.body.footprint();
        if before != after {
            self.allocated = self.allocated - before + after;
        }
        before.allocated += released;
        if before != after {
            changed(before, after);
        }
        if TRACK_ACCESS && let Some(access) = self.cell(bucket) {
            if live {
                access.on_overwrite();
            } else {
                access.reset();
            }
        }
        Some(old)
    }
    fn find(&self, h: u64, k: &[u8]) -> Option<usize> {
        self.rows.find_bucket_index(h, |r| r.body.matches(k))
    }
    fn lookup(
        &self,
        h: u64,
        k: &[u8],
        time: &Deadlines,
        now: impl FnOnce() -> Instant,
    ) -> Option<&[u8]> {
        // For an embedded access word the matching row itself is
        // sufficient. No bucket index or second table access is needed.
        if B::INLINE_ACCESS {
            let row = self.rows.find(h, |r| r.body.matches(k))?;
            if row.body.stored_deadline() != PERMANENT
                && row.expiry(time).is_some_and(|at| now() >= at)
            {
                return None;
            }
            if let Some(access) = &self.access {
                row.body.access(access, 0).read_touch();
            }
            return Some(row.body.value());
        }
        if let Some(access) = &self.access {
            let i = self.find(h, k)?;
            let row = self.rows.get_bucket(i).unwrap();
            if row.body.stored_deadline() != PERMANENT
                && row.expiry(time).is_some_and(|at| now() >= at)
            {
                return None;
            }
            row.body.access(access, i).read_touch();
            return Some(row.body.value());
        }
        let row = self.rows.find(h, |r| r.body.matches(k))?;

        if row.body.stored_deadline() == PERMANENT {
            return Some(row.body.value());
        }
        row.entry(time, now).map(|e| e.value)
    }
    fn put(
        &mut self,
        hasher: &RandomState,
        h: u64,
        i: Option<usize>,
        kv: (&[u8], &[u8]),
        at: Option<Instant>,
        time: &mut Deadlines,
    ) -> usize {
        let (k, v) = kv;
        let bucket = if let Some(i) = i {
            let row = self.rows.get_bucket_mut(i).unwrap();
            if row.body.no_evict() && row.expiry(time).is_some_and(|at| at <= Instant::now()) {
                row.body.set_no_evict(false);
            }
            let before = row.body.footprint();
            row.body.overwrite(v);
            self.allocated = self.allocated - before + row.body.footprint();
            row.assign(time, at);
            i
        } else {
            // Allocate the first bucket group before its out-of-line value.
            // Otherwise consecutive shard initializations can place a hot
            // value beside the preceding shard's read-mostly control bytes.
            if B::INLINE_ACCESS && self.rows.capacity() == 0 {
                self.rows.reserve(1, |_| unreachable!());
            }
            let mut row = Item { body: B::new(k, v) };
            self.allocated += row.body.footprint();
            row.assign(time, at);
            let hash_row = |r: &Item<B>| hasher.hash_bytes(r.body.key());
            if B::INLINE_ACCESS {
                if let Some(a) = &self.access {
                    row.body.access(a, 0).reset();
                }
                self.rows.insert_unique(h, row, hash_row).bucket_index()
            } else {
                access::insert(&mut self.rows, &mut self.access, h, row, hash_row)
            }
        };
        if let Some(at) = at {
            self.remember_deadline(bucket, at, time);
        }
        bucket
    }
    fn sweep(
        &mut self,
        now: Instant,
        note: &mut impl FnMut(Instant),
        time: &mut Deadlines,
        retire: &mut impl FnMut(&[u8]),
    ) {
        let compact = time.sparse();
        // Rebind handles in the bank's regular maintenance scan.
        // A replacement fits in at most one eighth of the existing capacity.
        // BY_KEY rows remain in their own hash table.
        let mut packed = if compact {
            let mut slots = Vec::new();
            // Repacking is optional when the host is under memory pressure.
            slots
                .try_reserve_exact(time.live as usize)
                .ok()
                .map(|_| slots)
        } else {
            None
        };
        let mut earliest = None;
        self.rows
            .extract_if(|row| {
                if let Some(at) = row.expiry(time) {
                    if at <= now {
                        row.assign(time, None);
                        self.allocated -= row.body.footprint();
                        return true;
                    }
                    earliest = Some(earliest.map_or(at, |old: Instant| old.min(at)));
                    if let Some(slots) = &mut packed
                        && row.body.stored_deadline() != BY_KEY
                    {
                        // Every current row uses this bank's encoding. Reordering
                        // its live handles cannot exceed its addressable range.
                        row.body.set_stored_deadline(slots.len() as u32);
                        slots.push(DeadlineSlot::Live(at));
                    }
                }
                false
            })
            .for_each(|row| retire(row.body.key()));
        if let Some(slots) = packed {
            debug_assert_eq!(slots.len(), time.live as usize);
            time.slots = slots;
            time.free = PERMANENT;
        } else if !compact && time.sparse() {
            // A dense arena became sparse in this scan. Arrange one more
            // maintenance visit instead of scanning the bank twice under lock.
            earliest = Some(now);
        }
        if let Some(at) = earliest {
            note(at);
        }
    }
}
#[repr(C)]
pub(super) struct Compact {
    width: Width,
    time: Deadlines,
}
impl Default for Compact {
    fn default() -> Self {
        Self {
            width: Width::B24(Bank::default()),
            time: Deadlines::default(),
        }
    }
}
impl Compact {
    pub(super) fn len(&self) -> usize {
        visit!(&self.width, bank => bank.rows.len())
    }

    #[cfg(all(test, feature = "persistence"))]
    pub(super) fn visit_deadlines(&self, visit: &mut impl FnMut(Instant)) {
        let time = &self.time;
        // After a large removal the deadline directory can have more holes than
        // there are remaining rows. Walk the smaller representation in that case.
        if time
            .slots
            .len()
            .saturating_add(time.excess.as_ref().map_or(0, |x| x.rows.capacity()))
            > self.len()
        {
            visit!(&self.width, bank => {
                for row in &bank.rows {
                    if let Some(at) = row.expiry(time) {
                        visit(at);
                    }
                }
            });
        } else {
            for slot in &time.slots {
                if let DeadlineSlot::Live(at) = *slot {
                    visit(at);
                }
            }
            if let Some(excess) = &time.excess {
                for &at in excess.rows.values() {
                    visit(at);
                }
            }
        }
    }

    pub(super) fn visit_rows(
        &self,
        visit: &mut impl FnMut(super::super::transaction::SnapshotRow<'_>) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        visit!(&self.width, bank => {
            for row in &bank.rows {
                visit((row.body.key(), row.body.value(), row.expiry(&self.time), row.body.no_evict()))?;
            }
        });
        Ok(())
    }

    pub(super) fn sparse_for_reclaim(&self) -> bool {
        visit!(&self.width, bank => {
            let buckets = bank.rows.num_buckets();
            buckets >= 256 && bank.rows.len() <= buckets / 8
        })
    }

    pub(super) fn scan_buckets(&self) -> usize {
        visit!(&self.width, b => if b.rows.is_empty() { 1 } else { b.rows.num_buckets() })
    }

    pub(super) fn scan_home(
        &self,
        hash: &RandomState,
        home: u64,
        mask: u64,
        visit: &mut impl FnMut(super::super::scan::ScanRow<'_>) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        visit!(&self.width, bank => super::super::scan::visit_home(
            &bank.rows, hash, home, mask,
            |row| (row.body.key(), row.body.value(), row.expiry(&self.time)), visit
        ))
    }

    pub(super) fn configure_access(&mut self, settings: Option<std::sync::Arc<access::Settings>>) {
        visit!(&mut self.width,bank=>match settings {None=>bank.access=None,Some(settings)=>bank.enable_access(settings)});
    }
    pub(super) fn access_word(&self, index: usize) -> u32 {
        visit!(&self.width,bank=>bank.cell(index).map_or(0,|a|a.word()))
    }
    pub(super) fn set_access_word(&self, index: usize, word: u32) {
        visit!(&self.width,bank=>if let Some(a)=bank.cell(index){a.set(word)});
    }
    pub(super) fn modified(&self, index: usize) {
        visit!(&self.width,bank=>if let Some(a)=bank.cell(index){a.modified()});
    }
    pub(super) fn key_memory(&self, index: usize) -> (usize, Option<(u64, u8)>, &'static str) {
        visit!(&self.width,bank=> {
            let row=bank.rows.get_bucket(index).unwrap();
            (row.allocated_bytes()+bank.access_bytes(),bank.cell(index).map(|a|a.summary()),"compact")
        })
    }
    pub(super) fn exchange_resident<const RETURN_OLD: bool>(
        &mut self,
        h: u64,
        k: &[u8],
        v: &[u8],
        changed: impl FnOnce(super::Footprint, super::Footprint),
    ) -> Option<Option<Vec<u8>>> {
        if !self.fits(k, v) {
            return None;
        }
        visit!(&mut self.width, bank => bank.exchange::<RETURN_OLD, true>(h,k,v,&mut self.time,changed))
    }
    pub(super) fn memory_usage(&self) -> super::super::MemoryUsage {
        let (table, payload) = visit!(&self.width, bank => {
            let row_bytes = bank.rows.allocation_size();
            let access_bytes = bank.access.as_ref().map_or(0, |a| a.bytes() + size_of::<Access>());
            (row_bytes + access_bytes, bank.allocated)
        });
        super::super::MemoryUsage {
            allocated_bytes: table + payload.allocated + self.deadline_bytes(),
            payload_bytes: payload.payload,
            keys: self.len(),
            peak_bytes: 0,
        }
    }
    pub(super) fn deadline_bytes(&self) -> usize {
        let deadlines = self.time.slots.capacity() * std::mem::size_of::<DeadlineSlot>();
        let excess = self.time.excess.as_ref().map_or(0, |x| {
            x.rows.allocation_size() + std::mem::size_of::<OverflowDeadlines>() + x.key_bytes
        });
        deadlines + excess
    }
    #[cfg(test)]
    pub(super) fn assert_accounting(&self) {
        visit!(&self.width,bank=>{
            assert_eq!(bank.allocated,bank.rows.iter().fold(super::Footprint::default(),|sum,row|sum+row.body.footprint()));
            if let Some(access)=&bank.access{assert_eq!(access.buckets(),if bank.access_bytes()==0 {0} else {bank.rows.num_buckets()});}
        });
        if let Some(x) = &self.time.excess {
            assert_eq!(
                x.key_bytes,
                x.rows.keys().map(|key| key.len()).sum::<usize>()
            );
        }
    }
    pub(super) fn is_empty(&self) -> bool {
        visit!(&self.width,b=>b.rows.is_empty())
    }
    pub(super) fn shrink_to_fit(&mut self, hash: &RandomState) {
        if self.is_empty() {
            let settings =
                visit!(&self.width,bank=>bank.access.as_ref().map(|a|a.settings.clone()));
            self.width = Width::B24(Bank::default());
            self.configure_access(settings);
        } else {
            visit!(&mut self.width, bank => bank.shrink(hash));
        }
        if self.time.slots.is_empty() {
            self.time.slots.shrink_to_fit();
        }
        if !self.time.has_excess() {
            self.time.excess = None;
        }
    }
    #[inline(always)]
    pub(super) fn contains(&self, h: u64, k: &[u8], permanent: bool) -> bool {
        visit!(&self.width,b=>b.contains(h,k,&self.time,permanent))
    }
    pub(super) fn replace_if_present(&mut self, h: u64, k: &[u8], v: &[u8]) -> Option<bool> {
        visit!(&mut self.width,b=>b.replace_if_present(h,k,v,&mut self.time))
    }
    pub(super) fn exchange(&mut self, h: u64, k: &[u8], v: &[u8]) -> Option<Option<Vec<u8>>> {
        visit!(&mut self.width,b=>b.exchange::<true, false>(h,k,v,&mut self.time,|_,_|{}))
    }
    pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<usize> {
        visit!(&self.width,b=>b.find(h,k))
    }
    #[inline(always)]
    pub(super) fn locate(
        &self,
        h: u64,
        k: &[u8],
        now: impl FnOnce() -> Instant,
    ) -> Option<(usize, Option<EntryRef<'_, [u8]>>)> {
        visit!(&self.width, b => b.find(h, k).map(|i| (i, b.entry(i, &self.time, now))))
    }
    pub(super) fn deadline(&self, h: u64, key: &[u8]) -> Option<Option<Instant>> {
        visit!(&self.width, bank => bank.rows.find(h, |row| row.body.matches(key)).map(|row| row.expiry(&self.time)))
    }
    #[cfg(feature = "persistence")]
    pub(super) fn no_evict(&self, index: usize) -> bool {
        visit!(&self.width, bank => bank.rows.get_bucket(index).unwrap().body.no_evict())
    }
    pub(super) fn set_no_evict(&mut self, index: usize, enabled: bool) {
        visit!(&mut self.width, bank => bank.rows.get_bucket_mut(index).unwrap().body.set_no_evict(enabled))
    }
    pub(super) fn reusable(&self, i: usize, len: usize) -> bool {
        visit!(&self.width, b => b.rows.get_bucket(i).unwrap().body.reusable(len))
    }
    pub(super) fn resize_resident(&mut self, i: usize, old: usize, v: &[u8]) {
        visit!(&mut self.width, b => b.rows.get_bucket_mut(i).unwrap().resize_resident(old, v, &mut b.allocated));
    }
    #[inline(always)]
    pub(super) fn value_mut(&mut self, index: usize) -> &mut [u8] {
        visit!(&mut self.width, bank => bank.rows.get_bucket_mut(index).unwrap().body.value_mut())
    }
    pub(super) fn set_deadline(&mut self, i: usize, at: Option<Instant>) {
        visit!(&mut self.width, b => {
            b.rows.get_bucket_mut(i).unwrap().assign(&mut self.time, at);
            if let Some(at) = at { b.remember_deadline(i, at, &self.time); }
        });
    }
    pub(super) fn lookup(&self, h: u64, k: &[u8], now: impl FnOnce() -> Instant) -> Option<&[u8]> {
        visit!(&self.width,b=>b.lookup(h,k,&self.time,now))
    }
    pub(super) fn entry(
        &self,
        i: usize,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        visit!(&self.width,b=>b.entry(i,&self.time,now))
    }
    pub(super) fn physical_entry(&self, i: usize) -> EntryRef<'_, [u8]> {
        visit!(&self.width, bank => {
            let row = bank.rows.get_bucket(i).unwrap();
            let access = bank.cell(i);
            EntryRef {
                allocated_bytes: row.allocated_bytes() + bank.access_bytes(),
                access,
                access_word: access.map_or(0, access::AccessRef::word),
                value: row.body.value(),
                expires_at: row.expiry(&self.time),
                no_evict: row.body.no_evict(),
            }
        })
    }
    // For an empty short bank the first group and any access words are
    // the entire allocation change. Once populated, stay below capacity
    // so only a new out-of-line owner can allocate.
    pub(super) fn insert_resident(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        v: &[u8],
    ) -> Option<usize> {
        if !self.fits(k, v) {
            return None;
        }
        if let Width::B24(bank) = &mut self.width
            && bank.rows.allocation_size() == 0
        {
            let access_bytes = |b: &Bank<Short<20>>| b.access.as_ref().map_or(0, |a| a.bytes());
            let before = access_bytes(bank);
            let target = bank.put(hash, h, None, (k, v), None, &mut self.time);
            if target >= 2 && bank.rows.num_buckets() == 4 {
                bank.place_first(h, target);
            }
            return Some(bank.rows.allocation_size() + access_bytes(bank) - before);
        }
        visit!(&mut self.width, bank => {
            if bank.rows.len() == bank.rows.capacity() {return None;}
            let before = bank.allocated.allocated;
            bank.put(hash, h, None, (k,v), None, &mut self.time);
            Some(bank.allocated.allocated - before)
        })
    }
    pub(super) fn fits(&self, k: &[u8], v: &[u8]) -> bool {
        v.len() <= self.width.room(k.len())
    }
    #[inline]
    pub(super) fn overwrite<const REUSE: bool>(
        &mut self,
        h: u64,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
        check_expiry: bool,
    ) -> Result<(usize, bool), Option<usize>> {
        visit!(&mut self.width, bank => bank.overwrite::<REUSE>(h, k, v, at, &mut self.time, check_expiry))
    }
    pub(super) fn admit(&mut self, h: &RandomState, k: &[u8], v: &[u8], can_widen: bool) -> bool {
        let room = self.width.room(k.len());
        if v.len() <= room {
            return true;
        }
        if !can_widen || v.len() > MAX_VALUE {
            return false;
        }
        self.widen(h, k, v)
    }
    #[cold]
    fn widen(&mut self, h: &RandomState, k: &[u8], v: &[u8]) -> bool {
        if visit!(&self.width,b=>b.rows.len()) > REPACK_LIMIT {
            return false;
        }
        let (largest, used) = visit!(&self.width, bank => bank.rows.iter().fold(
        (0,0), |(largest, used), row| {
            let n = row.body.value().len();
            (largest.max(n), used.max(n + row.body.key().len()))
        }));
        let mut next = Width::sized(k.len(), v.len(), largest, used);
        visit!(&mut self.width, bank => bank.move_to(&mut next,h,&mut self.time));
        self.width = next;
        true
    }
    pub(super) fn put(
        &mut self,
        hb: &RandomState,
        h: u64,
        i: Option<usize>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) {
        if i.is_none() && visit!(&self.width, b=>b.mixed_on_growth()) {
            self.repack_mixed(hb);
        }
        visit!(&mut self.width,b=>b.put(hb,h,i,(k,v),at,&mut self.time));
    }
    #[cold]
    fn repack_mixed(&mut self, h: &RandomState) {
        let mut dest = Bank::default();
        dest.rows.reserve(self.len() + 1, |_| unreachable!());
        let mut next = Width::Mixed(dest);
        visit!(&mut self.width, bank=>bank.move_to(&mut next,h,&mut self.time));
        self.width = next;
    }
    #[cfg(feature = "persistence")]
    pub(super) fn swap_at(
        &mut self,
        i: usize,
        key: &[u8],
        value: &[u8],
        at: Option<Instant>,
    ) -> Vec<u8> {
        visit!(&mut self.width, bank => {
            let row = bank.rows.get_bucket_mut(i).unwrap();
            // Some bodies replace the entire header when swapping. Release the old
            // deadline handle while its key and handle are still available.
            row.assign(&mut self.time, None);
            let before = row.body.footprint();
            let previous = row.body.swap(key, value);
            bank.allocated = bank.allocated - before + row.body.footprint();
            row.assign(&mut self.time, at);
            if let Some(at) = at { bank.remember_deadline(i, at, &self.time); }
            previous
        })
    }
    pub(super) fn permanent(&self) -> bool {
        self.time.live == 0 && !self.time.has_excess()
    }

    pub(super) fn take_checked<E>(
        &mut self,
        h: u64,
        key: &[u8],
        validate: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<Option<super::Taken>, E> {
        visit!(&mut self.width, bank => {
            let Ok(entry) = bank.rows.find_entry(h, |r| r.body.matches(key)) else {
                return Ok(None);
            };
            if let Err(err) = validate(entry.get().body.value()) {
                if let Some(access) = &bank.access {
                    entry.get().body.access(access,entry.bucket_index()).read_touch();
                }
                return Err(err);
            }
            let body = entry.remove().0.body;
            let charge = body.footprint();
            bank.allocated -= charge;
            Ok(Some((super::Payload::Raw(body.into_value()), charge)))
        })
    }
    pub(super) fn take_live_at(&mut self, i: usize) -> Vec<u8> {
        visit!(&mut self.width, bank => {
            let mut row = bank.rows.get_bucket_entry(i)
                .unwrap_or_else(|_| unreachable!("occupied bucket"))
                .remove().0;
            bank.allocated -= row.body.footprint();
            row.assign(&mut self.time, None);
            row.body.into_value()
        })
    }
    #[inline(always)]
    pub(super) fn take_key<const RETURN: bool>(
        &mut self,
        h: u64,
        key: &[u8],
    ) -> Option<(Option<Vec<u8>>, super::Footprint)> {
        visit!(&mut self.width, b => b.take_key::<RETURN>(h, key, &mut self.time))
    }
    pub(super) fn take(&mut self, i: usize) -> Option<Vec<u8>> {
        visit!(&mut self.width,b=>b.take(i,&mut self.time))
    }
    pub(super) fn remove_permanent(&mut self, i: usize) -> super::Footprint {
        visit!(&mut self.width, bank => {
            let before = bank.allocated;
            bank.remove(i, &mut self.time);
            before - bank.allocated
        })
    }
    pub(super) fn remove(&mut self, i: usize) {
        visit!(&mut self.width, bank => bank.remove(i,&mut self.time))
    }
    pub(super) fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        k: &[u8],
        at: Option<Instant>,
        accept: F,
    ) -> Result<bool, F> {
        visit!(&mut self.width,b=>b.expire_if(h,k,at,accept,&mut self.time))
    }
    pub(super) fn reclaim_idle(&mut self) -> bool {
        if self.time.slots.is_empty() && self.time.slots.capacity() > WARM_DEADLINES {
            self.time.slots = Vec::new();
        }
        if self
            .time
            .excess
            .as_ref()
            .is_some_and(|x| x.rows.is_empty() && x.rows.capacity() > WARM_DEADLINES)
        {
            self.time.excess = None;
        }
        self.time.sparse() || self.time.sparse_excess()
    }
    fn sweep_sparse(
        &mut self,
        now: Instant,
        rows: usize,
        note: &mut impl FnMut(Instant),
        checked: &mut usize,
        retire: &mut impl FnMut(&[u8]),
    ) -> bool {
        let Some((due, next)) = self.time.sparse_wakeup(now, rows) else {
            return false;
        };
        if let Some(id) = due {
            // Growth or key replacement may have changed this bucket. A live
            // directory slot has exactly one owner while this guard is held.
            let removed = visit!(&mut self.width, bank => {
                bank.rows.get_bucket_entry(bank.deadline_bucket).is_ok_and(|entry| {
                    *checked += 1;
                    if entry.get().body.stored_deadline() != id {
                        return false;
                    }
                    let mut removed = entry.remove().0;
                    bank.allocated -= removed.body.footprint();
                    removed.assign(&mut self.time, None);
                    retire(removed.body.key());
                    true
                })
            });
            if !removed {
                return false;
            }
        }
        if self.time.sparse() {
            note(now);
        } else if let Some(at) = next {
            note(at);
        }
        true
    }
    #[cfg(test)]
    pub(super) fn sweep(&mut self, now: Instant, note: &mut impl FnMut(Instant)) -> usize {
        self.sweep_notifying(now, note, &mut |_| {})
    }
    pub(super) fn sweep_notifying(
        &mut self,
        now: Instant,
        note: &mut impl FnMut(Instant),
        retire: &mut impl FnMut(&[u8]),
    ) -> usize {
        let mut examined = 0;
        if !self.time.slots.is_empty() || self.time.has_excess() {
            let rows = self.len();
            if !self.sweep_sparse(now, rows, note, &mut examined, retire) {
                visit!(&mut self.width,b=>b.sweep(now,note,&mut self.time,retire));
                examined += rows;
            }
        }
        if self.time.sparse_excess() {
            let mut replacement = hashbrown::HashMap::with_hasher(RandomState::new());
            let rows = &mut self.time.excess.as_deref_mut().unwrap().rows;
            if replacement.try_reserve(rows.len()).is_ok() {
                replacement.extend(rows.drain());
                *rows = replacement;
            }
        }
        self.reclaim_idle();
        examined
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/byte_memory/table/compact.rs"]
mod tests;
