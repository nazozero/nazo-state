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

const PERMANENT: u32 = u32::MAX;
const BY_KEY: u32 = u32::MAX - 1;
enum DeadlineSlot {
    Live(Instant),
    Free(u32),
}
// A shard owns this typed slot arena. Handles can move during sweep because
// compact rows are their only owners, under the same exclusive guard.
const WARM_DEADLINES: usize = 128;
// Only overflow owners need to count separately allocated keys.
#[derive(Default)]
struct OverflowDeadlines {
    rows: hashbrown::HashMap<Box<[u8]>, Instant, RandomState>,
    key_bytes: usize,
}
struct Deadlines {
    slots: Vec<DeadlineSlot>,
    free: u32,
    live: u32,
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
    fn sparse(&self) -> bool {
        self.live != 0
            && self.slots.capacity() > WARM_DEADLINES
            && self.live as usize <= self.slots.capacity() / 8
    }
    fn has_excess(&self) -> bool {
        self.excess.as_ref().is_some_and(|x| !x.rows.is_empty())
    }
    fn sparse_excess(&self) -> bool {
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
    fn get(&self, id: u32, key: &[u8]) -> Option<Instant> {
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
    fn assign(&mut self, id: &mut u32, key: &[u8], at: Option<Instant>, limit: u32) {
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
    fn release(&mut self, id: u32, key: &[u8]) -> Instant {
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
        self.data[start..end].copy_from_slice(v);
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
const WIDE_SHIFT: u32 = 12;
const WIDE_ESCAPE: u32 = (u32::MAX >> 1) >> WIDE_SHIFT;
impl<P> Wide<P> {
    fn len(&self) -> usize {
        ((self.header >> 5) & 127) as usize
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
        self.header = (self.header & !(127 << 5)) | ((v.len() as u32) << 5);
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
        ((self.header() >> 5) & 127) as usize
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
        self.0[..v.len()].copy_from_slice(v);
        true
    }
    const DEADLINE_LIMIT: u32 = WIDE_ESCAPE - 1;
    fn reusable(&self, n: usize) -> bool {
        n <= N - 4 - super::SHORT_KEY
    }
    fn overwrite(&mut self, v: &[u8]) {
        self.0[..N - 4 - super::SHORT_KEY][..v.len()].copy_from_slice(v);
        self.set_header((self.header() & !(127 << 5)) | ((v.len() as u32) << 5));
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
pub(super) const MAX_VALUE: usize = 106;
pub(super) const INLINE_CAPACITY: usize = 52;
// The first three shapes budget key and value together. Wide shapes budget
// payload independently, reserving a short key at the end of the allocation.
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
    W50:Dense<70>:|_|50,W66:Dense<86>:|_|66,W82:Dense<102>:|_|82,W98:Dense<118>:|_|98,W106:Wide<Box<[u8;122]>>:|_|MAX_VALUE,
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

    #[cfg(feature = "persistence")]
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
        let (table, payload) = visit!(&self.width, bank => (bank.rows.allocation_size()+bank.access.as_ref().map_or(0,|a|a.bytes()+std::mem::size_of::<Access>()), bank.allocated));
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
            EntryRef { allocated_bytes: row.allocated_bytes()+bank.access_bytes(), access: bank.cell(i), access_word: bank.cell(i).map_or(0,|a|a.word()), value: row.body.value(), expires_at: row.expiry(&self.time), no_evict: row.body.no_evict() }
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
            let mut row=bank.rows.get_bucket_entry(i).unwrap_or_else(|_| unreachable!("occupied bucket")).remove().0;
            bank.allocated -= row.body.footprint();
            row.assign(&mut self.time,None);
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
mod tests {
    use super::*;
    #[test]
    fn inline_overwrite_preserves_metadata_and_defers_structural_changes() {
        let hash = RandomState::new();
        for cap in [20, 36, INLINE_CAPACITY] {
            for len in 0..=super::super::SHORT_KEY {
                let key = &[0xff; 16][..len];
                let h = hash.hash_bytes(key);
                let mut bank = Compact::default();
                bank.configure_access(Some(Default::default()));
                let len = cap - key.len();
                let old = vec![1; len];
                let new = vec![2; len];
                assert!(bank.admit(&hash, key, &old, true));
                bank.put(&hash, h, None, key, &old, None);
                let i = bank.find(h, key).unwrap();
                bank.set_no_evict(i, true);
                bank.set_access_word(i, 0);
                assert_eq!(
                    bank.overwrite::<true>(h, key, &new, None, true),
                    Ok((len, false))
                );
                let row = bank.physical_entry(i);
                assert!(row.no_evict);
                assert_eq!(row.value, new);
                assert_eq!(row.expires_at, None);
                assert_eq!(
                    bank.overwrite::<true>(h, key, &vec![3; len + 64], None, true),
                    Err(Some(i))
                );
                assert_eq!(bank.physical_entry(i).value, new);
                let at = Instant::now();
                bank.set_deadline(i, Some(at));
                assert_eq!(
                    bank.overwrite::<true>(h, key, &old, None, true),
                    Ok((len, true))
                );
                let row = bank.physical_entry(i);
                assert!(!row.no_evict);
                assert_eq!(row.expires_at, None);
                assert_eq!(row.value, old);
                bank.assert_accounting();
            }
        }
    }

    #[test]
    fn small_first_insert_preserves_probe_metadata_and_growth() {
        let hash = RandomState::new();
        let at = Instant::now() + std::time::Duration::from_secs(60);
        for home in 0..4 {
            let key = (0..u64::MAX)
                .map(u64::to_be_bytes)
                .find(|k| hash.hash_bytes(k) & 3 == home)
                .unwrap();
            let h = hash.hash_bytes(&key);
            let mut t = Compact::default();
            t.configure_access(Some(Default::default()));
            let before = t.memory_usage().allocated_bytes;
            let delta = t.insert_resident(&hash, h, &key, b"v").unwrap();
            assert_eq!(t.memory_usage().allocated_bytes, before + delta);
            let i = t.find(h, &key).unwrap();
            assert!(i < 2);
            t.set_deadline(i, Some(at));
            assert_eq!(t.len(), 1);
            assert_eq!(t.deadline(h, &key), Some(Some(at)));
            if let Width::B24(bank) = &t.width {
                assert_eq!(bank.deadline_bucket, i);
            } else {
                unreachable!()
            }
            t.set_access_word(i, 0xabcdef05);
            t.set_no_evict(i, true);
            for j in 0..128u8 {
                let k = [j];
                t.put(&hash, hash.hash_bytes(&k), None, &k, b"x", None);
            }
            let i = t.find(h, &key).unwrap();
            assert_eq!(t.len(), 129);
            assert_eq!(t.access_word(i), 0xabcdef05);
            let row = t.physical_entry(i);
            assert!(row.no_evict);
            assert_eq!(row.value, b"v");
            assert_eq!(t.deadline(h, &key), Some(Some(at)));
            t.remove(i);
            assert!(t.find(h, &key).is_none());
            t.assert_accounting();
        }
    }

    #[test]
    fn mixed_growth_preserves_owners_deadlines_and_access() {
        let hash = RandomState::new();
        let mut t = Compact::default();
        t.configure_access(Some(Default::default()));
        let at = Instant::now() + std::time::Duration::from_secs(120);
        let key = b"first";
        let h = hash.hash_bytes(key);
        assert!(t.admit(&hash, key, &[7; 100], true));
        t.put(&hash, h, None, key, &[7; 100], Some(at));
        let i = t.find(h, key).unwrap();
        t.set_access_word(i, 0xabcdef05);
        t.set_no_evict(i, true);
        for j in 0..512u64 {
            let k = j.to_be_bytes();
            t.put(&hash, hash.hash_bytes(&k), None, &k, b"ab", None);
        }
        assert!(matches!(t.width, Width::Mixed(_)));
        let i = t.find(h, key).unwrap();
        let row = t.physical_entry(i);
        assert_eq!(
            (row.value, row.expires_at, row.no_evict, row.access_word),
            (&[7; 100][..], Some(at), true, 0xabcdef05)
        );
        for j in 0..512u64 {
            let k = j.to_be_bytes();
            let h = hash.hash_bytes(&k);
            let i = t.find(h, &k).unwrap();
            assert_eq!(t.physical_entry(i).value, b"ab");
            t.put(&hash, h, Some(i), &k, &[1; 106], None);
            assert_eq!(t.physical_entry(i).value, &[1; 106]);
        }
    }

    #[test]
    fn wide_key_tail_keeps_exact_boundaries_and_owners_across_exchange() {
        use std::time::Duration;

        assert_eq!(size_of::<Wide<Box<[u8; 122]>>>(), 16);
        assert_eq!(size_of::<Wide<Mixed>>(), 32);
        let now = Instant::now();
        let deadline = now + Duration::from_secs(3600);
        for key_len in 0..=16 {
            let key = &b"\0one\0twostring!!"[..key_len];
            let inline = 16 - key_len;
            let mut row = Item {
                body: Wide::<Box<[u8; 122]>>::new(key, &[19; 16][..inline]),
            };
            let mut time = Deadlines::default();
            row.assign(&mut time, Some(deadline));
            assert_eq!(row.body.key(), key);
            assert_eq!(row.body.value(), &[19; 16][..inline]);
            row.body.value_mut().fill(71);
            assert_eq!(row.body.key(), key);
            assert_eq!(row.body.value(), &[71; 16][..inline]);

            row.body.overwrite(&[31; 17][..inline + 1]);
            let owner = row.body.value().as_ptr();
            for _ in 0..8 {
                row.body.overwrite(&[41; 16][..inline]);
                row.body.overwrite(&[31; 17][..inline + 1]);
                assert_eq!(row.body.key(), key);
                assert_eq!(row.body.value().as_ptr(), owner);
                assert_eq!(row.expiry(&time), Some(deadline));
            }
            row.assign(&mut time, None);
            let previous = row.body.swap(key, &[83; 16][..inline]);
            assert_eq!(previous.as_ptr(), owner);
            assert_eq!(previous.as_slice(), &[31; 17][..inline + 1]);
            assert_eq!(row.body.key(), key);
            assert_eq!(row.body.into_value(), &[83; 16][..inline]);
        }
    }

    #[test]
    fn short_lengths_and_all_deadline_encodings_are_independent() {
        assert_eq!(std::mem::size_of::<Item<Short<20>>>(), 24);
        assert_eq!(std::mem::size_of::<Item<Short<36>>>(), 40);
        assert_eq!(std::mem::size_of::<Item<Short<52>>>(), 56);
        for k in 0..=16 {
            let key = &b"0123456789abcdef"[..k];
            let mut row = Short::<52>::new(key, &[0x71; 52][..52 - k]);
            for id in [0, 1, Short::<52>::DEADLINE_LIMIT - 1, BY_KEY, PERMANENT] {
                row.set_stored_deadline(id);
                for protected in [false, true] {
                    row.set_no_evict(protected);
                    for size in [0, 1, 52 - k] {
                        row.overwrite(&[0xb4; 52][..size]);
                        assert_eq!(row.key(), key);
                        assert_eq!(row.value(), &[0xb4; 52][..size]);
                        assert_eq!(row.stored_deadline(), id);
                        assert_eq!(row.no_evict(), protected);
                    }
                }
            }
        }
    }

    #[test]
    fn high_free_deadline_slot_is_not_truncated_into_a_smaller_handle() {
        let now = Instant::now();
        let mut d = Deadlines::default();
        assert_eq!(d.claim(b"a", now, BY_KEY), 0);
        let mut high = d.claim(b"b", now, BY_KEY);
        assert_eq!(high, 1);
        d.assign(&mut high, b"b", None, BY_KEY);
        let mut escaped = d.claim(b"c", now, 1);
        assert_eq!(escaped, BY_KEY);
        assert_eq!(d.get(escaped, b"c"), Some(now));
        d.assign(&mut escaped, b"c", None, 1);
        assert_eq!(d.claim(b"d", now, BY_KEY), 1);
    }

    #[test]
    fn sparse_sweep_checks_the_owner_before_removing_a_row() {
        let hash = RandomState::new();
        let mut compact = Compact::default();
        let now = Instant::now();
        let later = now + std::time::Duration::from_secs(60);
        for key in 0..256u32 {
            let key = key.to_le_bytes();
            compact.put(&hash, hash.hash_bytes(&key), None, &key, b"v", None);
        }
        let index = |compact: &Compact, key: u32| {
            let key = key.to_le_bytes();
            compact.find(hash.hash_bytes(&key), &key).unwrap()
        };
        let first = index(&compact, 1);
        let second = index(&compact, 2);
        compact.set_deadline(first, Some(now));
        compact.set_deadline(second, Some(later));
        // Force a stale hint as may occur after a grow or shrink.
        visit!(&mut compact.width, bank => bank.deadline_bucket = second);
        let mut next = None;
        compact.sweep(now, &mut |at| next = Some(at));
        assert_eq!(next, Some(later));
        let expired = 1u32.to_le_bytes();
        assert!(compact.find(hash.hash_bytes(&expired), &expired).is_none());
        let second = index(&compact, 2);
        assert_eq!(
            compact.entry(second, || now).unwrap().expires_at,
            Some(later)
        );
        let third = index(&compact, 3);
        compact.set_deadline(third, Some(now));
        assert_eq!(compact.sweep(now, &mut |at| assert_eq!(at, later)), 1);
        assert_eq!(compact.len(), 254);
    }

    #[test]
    fn full_deadline_directory_uses_the_key_and_recycles_freed_indices() {
        let mut deadlines = Deadlines::default();
        let now = Instant::now();
        let mut first = deadlines.claim(b"first", now, 1);
        let mut second = deadlines.claim(b"second", now, 1);
        assert_eq!(first, 0);
        assert_eq!(second, BY_KEY);
        assert_eq!(deadlines.get(second, b"second"), Some(now));
        let next = now + std::time::Duration::from_secs(7);
        deadlines.assign(&mut second, b"second", Some(next), 1);
        assert_eq!(deadlines.get(second, b"second"), Some(next));
        deadlines.assign(&mut first, b"first", None, 1);
        assert_eq!(deadlines.claim(b"replacement", next, 1), 0);
        deadlines.assign(&mut second, b"second", None, 1);
        assert!(!deadlines.has_excess());
    }
    #[test]
    fn compact_sweep_rebinds_exact_deadlines_and_preserves_keyed_escapes() {
        use std::time::Duration;

        let hash = RandomState::new();
        let mut compact = Compact::default();
        let now = Instant::now();
        let keys: Vec<_> = (0..1024u32).map(u32::to_be_bytes).collect();
        for (i, key) in keys.iter().enumerate() {
            let at = now + Duration::from_secs(i as u64 + 1);
            compact.put(&hash, hash.hash_bytes(key), None, key, b"v", Some(at));
        }
        for key in &keys[..1020] {
            assert!(
                compact
                    .expire_if(hash.hash_bytes(key), key, None, |_| true)
                    .is_ok()
            );
        }
        // Create the same escaped handle as when a bank's address space is exhausted.
        let key = &keys[1020];
        let at = now + Duration::from_secs(1021);
        let i = compact.find(hash.hash_bytes(key), key).unwrap();
        compact.set_deadline(i, None);
        visit!(&mut compact.width, bank => bank.rows.get_bucket_mut(i).unwrap().body.set_stored_deadline(BY_KEY));
        assert_eq!(compact.time.claim(key, at, 0), BY_KEY);

        #[cfg(feature = "persistence")]
        let check_snapshot_deadlines = |rows: &Compact| {
            let mut observed = Vec::new();
            rows.visit_deadlines(&mut |at| observed.push(at));
            observed.sort_unstable();
            let expected: Vec<_> = (1021..=1024)
                .map(|s| now + Duration::from_secs(s))
                .collect();
            assert_eq!(observed, expected);
        };
        #[cfg(feature = "persistence")]
        check_snapshot_deadlines(&compact);

        // Internal notification observes the completed transition. Even an
        // unwinding notification cannot leave partially rebound handles.
        let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            compact.sweep(now, &mut |_| panic!("interrupt notification"));
        }));
        assert!(unwind.is_err());
        let mut earliest = None;
        compact.sweep(now, &mut |at| earliest = Some(at));
        assert_eq!(earliest, Some(at));
        #[cfg(feature = "persistence")]
        check_snapshot_deadlines(&compact);
        assert_eq!(compact.time.slots.len(), 3);
        assert!(compact.time.slots.capacity() < WARM_DEADLINES);
        for (i, key) in keys.iter().enumerate() {
            let (_, entry) = compact.locate(hash.hash_bytes(key), key, || now).unwrap();
            let entry = entry.unwrap();
            assert_eq!(entry.value, b"v");
            assert_eq!(
                entry.expires_at,
                (i >= 1020).then(|| now + Duration::from_secs(i as u64 + 1))
            );
        }
        compact.sweep(now + Duration::from_secs(1023), &mut |_| {});
        assert_eq!(compact.time.live, 1);
        assert!(!compact.time.has_excess());
        assert_eq!(
            compact
                .take_key::<true>(hash.hash_bytes(&keys[1023]), &keys[1023])
                .map(|r| r.0),
            Some(Some(b"v".to_vec()))
        );
        assert_eq!(compact.time.live, 0);
        assert!(compact.time.slots.is_empty());
        assert_eq!(compact.time.claim(b"again", at, 1), 0);
    }

    #[test]
    fn exchange_releases_only_the_owned_deadline_key_and_filters_expired_values() {
        let hash = RandomState::new();
        let key = b"owner";
        let h = hash.hash_bytes(key);
        for overflow in [false, true] {
            for live in [false, true] {
                let mut compact = Compact::default();
                let at = Instant::now() + std::time::Duration::from_secs(if live { 60 } else { 0 });
                compact.put(&hash, h, None, key, b"old", (!overflow).then_some(at));
                if overflow {
                    assert_eq!(compact.time.claim(key, at, 0), BY_KEY);
                    let i = compact.find(h, key).unwrap();
                    visit!(&mut compact.width,bank=>bank.rows.get_bucket_mut(i).unwrap().body.set_stored_deadline(BY_KEY));
                }
                let before = compact.memory_usage();
                let mut released = None;
                let old = compact.exchange_resident::<true>(h, key, b"new", |a, b| {
                    assert_eq!(a.payload, b.payload);
                    released = Some(a.allocated - b.allocated);
                });
                assert_eq!(old, Some(live.then(|| b"old".to_vec())));
                let after = compact.memory_usage();
                assert_eq!(released, overflow.then_some(key.len()));
                assert_eq!(
                    before.allocated_bytes - after.allocated_bytes,
                    released.unwrap_or_default()
                );
                let row = compact
                    .entry(compact.find(h, key).unwrap(), Instant::now)
                    .unwrap();
                assert_eq!(row.value, b"new");
                assert!(row.expires_at.is_none());
                compact.assert_accounting();
            }
        }
    }

    #[test]
    fn sparse_keyed_overflow_returns_its_high_water_storage() {
        let mut compact = Compact::default();
        let hash = RandomState::new();
        let now = Instant::now();
        let later = now + std::time::Duration::from_secs(60);
        let keys: Vec<_> = (0..1024u32).map(u32::to_be_bytes).collect();
        for k in &keys {
            compact.put(&hash, hash.hash_bytes(k), None, k, b"v", None);
            assert_eq!(compact.time.claim(k, later, 0), BY_KEY);
            let i = compact.find(hash.hash_bytes(k), k).unwrap();
            visit!(&mut compact.width, bank => bank.rows.get_bucket_mut(i).unwrap().body.set_stored_deadline(BY_KEY));
        }
        for k in &keys[1..] {
            let i = compact.find(hash.hash_bytes(k), k).unwrap();
            compact.set_deadline(i, None);
        }
        assert!(compact.reclaim_idle());
        compact.sweep(now, &mut |_| {});
        assert_eq!(compact.time.get(BY_KEY, &keys[0]), Some(later));
        assert!(
            compact
                .time
                .excess
                .as_ref()
                .is_none_or(|x| x.rows.capacity() <= WARM_DEADLINES)
        );
    }
}
