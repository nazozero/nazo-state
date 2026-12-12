use super::HashBytes;
use super::access::{self, Access};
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
type OverflowDeadlines = hashbrown::HashMap<Box<[u8]>, Instant, RandomState>;
struct Deadlines {
    slots: Vec<DeadlineSlot>,
    free: u32,
    live: u32,
    // Keep the overflow map header outside every ordinary shard.
    excess: Option<Box<OverflowDeadlines>>,
    // Installed slot capacity, overflow header/buckets and owned overflow keys.
    allocated_bytes: usize,
}
impl Default for Deadlines {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: PERMANENT,
            live: 0,
            excess: Default::default(),
            allocated_bytes: 0,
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
        self.excess.as_ref().is_some_and(|rows| !rows.is_empty())
    }
    fn sparse_excess(&self) -> bool {
        self.excess.as_ref().is_some_and(|rows| {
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
            BY_KEY => Some(self.excess.as_ref().unwrap()[key]),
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
            if self.slots.len() == self.slots.capacity() {
                let before = self.slots.capacity();
                self.slots.push(DeadlineSlot::Live(at));
                self.allocated_bytes +=
                    (self.slots.capacity() - before) * std::mem::size_of::<DeadlineSlot>();
            } else {
                self.slots.push(DeadlineSlot::Live(at));
            }
            self.live += 1;
            return id;
        }
        if self.excess.is_none() {
            self.excess = Some(Box::default());
            self.allocated_bytes += std::mem::size_of::<OverflowDeadlines>();
        }
        let rows = self.excess.as_mut().unwrap();
        let before = (rows.len() == rows.capacity()).then(|| rows.allocation_size());
        if rows.insert(key.into(), at).is_none() {
            self.allocated_bytes += key.len();
        }
        if let Some(before) = before {
            self.allocated_bytes = self.allocated_bytes - before + rows.allocation_size();
        }
        BY_KEY
    }
    fn assign(&mut self, id: &mut u32, key: &[u8], at: Option<Instant>, limit: u32) {
        if *id == PERMANENT && at.is_none() {
            return;
        }
        match (*id, at) {
            (PERMANENT, Some(at)) => *id = self.claim(key, at, limit),
            (BY_KEY, Some(at)) => *self.excess.as_mut().unwrap().get_mut(key).unwrap() = at,
            (BY_KEY, None) => {
                if self.excess.as_mut().unwrap().remove(key).is_some() {
                    self.allocated_bytes -= key.len();
                }
                *id = PERMANENT;
            }
            (i, Some(at)) => self.slots[i as usize] = DeadlineSlot::Live(at),
            (i, None) => {
                self.slots[i as usize] = DeadlineSlot::Free(self.free);
                self.free = i;
                self.live -= 1;
                if self.live == 0 {
                    // Refill contiguously after a burst. Maintenance gives the
                    // allocation back if it is still idle when visited.
                    self.slots.clear();
                    self.free = PERMANENT;
                }
                *id = PERMANENT;
            }
        }
    }

    fn replace_slots(&mut self, slots: Vec<DeadlineSlot>) {
        let before = self.slots.capacity() * std::mem::size_of::<DeadlineSlot>();
        let after = slots.capacity() * std::mem::size_of::<DeadlineSlot>();
        self.slots = slots;
        self.allocated_bytes = self.allocated_bytes - before + after;
    }

    fn release_empty_excess(&mut self) {
        if self.excess.as_ref().is_some_and(|rows| rows.is_empty()) {
            let rows = self.excess.take().unwrap();
            self.allocated_bytes -=
                std::mem::size_of::<OverflowDeadlines>() + rows.allocation_size();
        }
    }
}
trait Body: Sized + Storage {
    #[cfg(test)]
    fn physical_owned_bytes(&self) -> usize;
    const DEADLINE_LIMIT: u32 = BY_KEY;
    fn overwrite(&mut self, v: &[u8]);
    fn into_value(self) -> Vec<u8>;
    fn swap(&mut self, k: &[u8], v: &[u8]) -> Vec<u8> {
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
    #[cfg(test)]
    fn physical_owned_bytes(&self) -> usize {
        0
    }
    const DEADLINE_LIMIT: u32 = DEADLINE_ESCAPE - 1;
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
// The table holds the bounded lengths and expiry handle alongside the key.
// A borrow of the payload is needed only when the caller consumes its bytes.
struct Wide<const N: usize> {
    key: [u8; 16],
    data: Option<Box<[u8; N]>>,
    header: u32,
}
const WIDE_SHIFT: u32 = 12;
const WIDE_ESCAPE: u32 = (u32::MAX >> 1) >> WIDE_SHIFT;
impl<const N: usize> Wide<N> {
    fn data(v: &[u8]) -> Box<[u8; N]> {
        let mut bytes = Vec::with_capacity(N);
        bytes.extend_from_slice(v);
        bytes.resize(N, 0);
        bytes
            .into_boxed_slice()
            .try_into()
            .expect("fixed width allocation")
    }
    fn owned(bytes: Box<[u8; N]>, len: usize) -> Vec<u8> {
        let bytes: Box<[u8]> = bytes;
        let mut value = bytes.into_vec();
        value.truncate(len);
        value
    }
    fn len(&self) -> usize {
        ((self.header >> 5) & 127) as usize
    }
}
impl<const N: usize> Storage for Wide<N> {
    fn allocated_bytes(&self) -> usize {
        if self.data.is_some() { N } else { 0 }
    }
    fn no_evict(&self) -> bool {
        self.header & NO_EVICT != 0
    }
    fn set_no_evict(&mut self, enabled: bool) {
        self.header = (self.header & !NO_EVICT) | if enabled { NO_EVICT } else { 0 };
    }
    fn new(k: &[u8], v: &[u8]) -> Self {
        let mut key = [0; 16];
        key[..k.len()].copy_from_slice(k);
        let data = if let Some(tail) = key[k.len()..].get_mut(..v.len()) {
            tail.copy_from_slice(v);
            None
        } else {
            Some(Self::data(v))
        };
        Self {
            key,
            data,
            header: (k.len() as u32) | ((v.len() as u32) << 5),
        }
    }
    fn key(&self) -> &[u8] {
        &self.key[..(self.header & 31) as usize]
    }
    fn value(&self) -> &[u8] {
        let len = self.len();
        let start = (self.header & 31) as usize;
        match &self.data {
            Some(bytes) => &bytes[..len],
            None => &self.key[start..start + len],
        }
    }
    fn value_mut(&mut self) -> &mut [u8] {
        let len = self.len();
        let start = (self.header & 31) as usize;
        match &mut self.data {
            Some(bytes) => &mut bytes[..len],
            None => &mut self.key[start..start + len],
        }
    }
}
impl<const N: usize> Body for Wide<N> {
    #[cfg(test)]
    fn physical_owned_bytes(&self) -> usize {
        self.data
            .as_ref()
            .map_or(0, |bytes| std::mem::size_of_val(bytes.as_ref()))
    }
    const DEADLINE_LIMIT: u32 = WIDE_ESCAPE - 1;
    fn overwrite(&mut self, v: &[u8]) {
        let start = (self.header & 31) as usize;
        if let Some(bytes) = &mut self.data {
            // A borrowed rewrite may reuse this owner even when the new value is short.
            bytes[..v.len()].copy_from_slice(v);
        } else if let Some(tail) = self.key[start..].get_mut(..v.len()) {
            tail.copy_from_slice(v);
        } else {
            self.data = Some(Self::data(v));
        }
        self.header = (self.header & !(127 << 5)) | ((v.len() as u32) << 5);
    }
    fn into_value(self) -> Vec<u8> {
        let len = self.len();
        let start = (self.header & 31) as usize;
        match self.data {
            Some(bytes) => Self::owned(bytes, len),
            None => self.key[start..start + len].to_vec(),
        }
    }
    fn matches(&self, k: &[u8]) -> bool {
        if self.header & 31 != k.len() as u32 {
            return false;
        }
        if let Ok(full) = <&[u8; 16]>::try_from(k) {
            return &self.key == full;
        }
        self.key.get(..k.len()) == Some(k)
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
// A shard has exactly one inline table. Small tables can widen before a new key
// is inserted. Once populated, a wider value spills without moving its neighbours.
const REPACK_LIMIT: usize = 16;
pub(super) const MAX_VALUE: usize = 106;
pub(super) const INLINE_CAPACITY: usize = 52;
// The first three shapes budget key and value together. Wide shapes budget
// payload independently because the key is held directly in the hash table.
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
    W50:Wide<50>:|_|50,W66:Wide<66>:|_|66,W82:Wide<82>:|_|82,W98:Wide<98>:|_|98,W106:Wide<106>:|_|MAX_VALUE);
struct Bank<B: Body> {
    access: Option<Box<Access>>,
    rows: HashTable<Item<B>>,
    deadline_bucket: usize,
}
impl<B: Body> Default for Bank<B> {
    fn default() -> Self {
        Self {
            rows: HashTable::new(),
            access: None,
            deadline_bucket: usize::MAX,
        }
    }
}
impl<B: Body> Bank<B> {
    fn entry(
        &self,
        i: usize,
        time: &Deadlines,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        let mut row = self.rows.get_bucket(i).unwrap().entry(time, now);
        if let Some(row) = &mut row
            && let Some(access) = &self.access
        {
            access.observe(i);
            row.allocated_bytes += std::mem::size_of::<u32>();
            row.access_word = access.word(i);
            row.access = Some(access.reference(i));
        }
        row
    }
    fn finish_take(mut item: Item<B>, time: &mut Deadlines, live: bool) -> Option<Vec<u8>> {
        item.assign(time, None);
        live.then(|| item.body.into_value())
    }

    fn take_item(item: Item<B>, time: &mut Deadlines) -> Option<Vec<u8>> {
        let live = item.expiry(time).is_none_or(|at| Instant::now() < at);
        Self::finish_take(item, time, live)
    }

    fn take(
        &mut self,
        allocated: &mut super::Footprint,
        i: usize,
        time: &mut Deadlines,
    ) -> Option<Vec<u8>> {
        *allocated -= self.rows.get_bucket(i).unwrap().body.footprint();
        let row = self
            .rows
            .get_bucket_entry(i)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0;
        Self::take_item(row, time)
    }

    fn take_key(
        &mut self,
        allocated: &mut super::Footprint,
        h: u64,
        key: &[u8],
        time: &mut Deadlines,
    ) -> Option<Option<Vec<u8>>> {
        let entry = self.rows.find_entry(h, |r| r.body.matches(key)).ok()?;
        *allocated -= entry.get().body.footprint();
        Some(Self::take_item(entry.remove().0, time))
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
    fn overwrite(
        &mut self,
        allocated: &mut super::Footprint,
        h: u64,
        key: &[u8],
        value: &[u8],
        at: Option<Instant>,
        time: &mut Deadlines,
    ) -> bool {
        let Ok(mut entry) = self.rows.find_entry(h, |r| r.body.matches(key)) else {
            return false;
        };

        let row = entry.get_mut();
        if row.body.no_evict() && row.expiry(time).is_some_and(|at| at <= Instant::now()) {
            row.body.set_no_evict(false);
        }
        let before = row.body.footprint();
        row.body.overwrite(value);
        *allocated = *allocated - before + row.body.footprint();
        row.assign(time, at);
        if let Some(at) = at {
            let bucket = entry.bucket_index();
            self.remember_deadline(bucket, at, time);
        }
        true
    }
    fn move_to(
        &mut self,
        allocated: &mut super::Footprint,
        next: &mut Width,
        next_allocated: &mut super::Footprint,
        hasher: &RandomState,
        time: &mut Deadlines,
    ) {
        if let Some(access) = &self.access {
            visit!(next,b=> access::configure(&mut b.access, b.rows.num_buckets(), Some(access.settings.clone()), &mut next_allocated.allocated));
        }
        for index in 0..self.rows.num_buckets() {
            let Ok(entry) = self.rows.get_bucket_entry(index) else {
                continue;
            };
            *allocated -= entry.get().body.footprint();
            let mut item = entry.remove().0;
            let stamp = self.access.as_ref().map(|a| a.word(index));
            let at = item.expiry(time);
            let protected = item.body.no_evict();
            item.assign(time, None);
            let key = item.body.key();
            let hash = hasher.hash_bytes(key);
            visit!(next,bank=> {
                bank.put(next_allocated,hasher,hash,None,(key,item.body.value()),at,time);
                let target=bank.find(hash,key).unwrap();
                if protected{bank.rows.get_bucket_mut(target).unwrap().body.set_no_evict(true);}
                if let Some(stamp)=stamp{bank.access.as_ref().unwrap().set(target,stamp);}
            });
        }
    }
    fn remove(&mut self, allocated: &mut super::Footprint, index: usize, time: &mut Deadlines) {
        *allocated -= self.rows.get_bucket(index).unwrap().body.footprint();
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

        let old = entry.get().expiry(time);
        if old.is_some_and(|d| Instant::now() >= d) || !accept(old) {
            return Ok(false);
        }
        entry.get_mut().assign(time, at);
        if let Some(at) = at {
            let bucket = entry.bucket_index();
            self.remember_deadline(bucket, at, time);
        }
        Ok(true)
    }
    fn contains(&self, h: u64, k: &[u8], time: &Deadlines, permanent: bool) -> bool {
        if self.access.is_some() {
            return self
                .find(h, k)
                .and_then(|i| self.entry(i, time, Instant::now))
                .is_some();
        }
        let Some(row) = self.rows.find(h, |r| r.body.matches(k)) else {
            return false;
        };
        permanent || row.expiry(time).is_none_or(|d| Instant::now() < d)
    }
    fn replace_if_present(
        &mut self,
        allocated: &mut super::Footprint,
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
        *allocated = *allocated - before + row.body.footprint();
        row.assign(time, None);
        Some(true)
    }
    fn exchange(
        &mut self,
        allocated: &mut super::Footprint,
        h: u64,
        k: &[u8],
        v: &[u8],
        time: &mut Deadlines,
    ) -> Option<Option<Vec<u8>>> {
        let row = self.rows.find_mut(h, |r| r.body.matches(k))?;
        let mut id = row.body.stored_deadline();
        let live = if id == PERMANENT {
            true
        } else {
            let key = row.body.key();
            let live = time.get(id, key).is_none_or(|at| Instant::now() < at);
            time.assign(&mut id, key, None, B::DEADLINE_LIMIT);
            // swap installs a new permanent body, including its empty handle.
            live
        };
        if !live {
            row.body.set_no_evict(false);
        }
        let before = row.body.footprint();
        let old = row.body.swap(k, v);
        *allocated = *allocated - before + row.body.footprint();
        Some(live.then_some(old))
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
        if self.access.is_some() {
            return self
                .find(h, k)
                .and_then(|i| self.entry(i, time, now))
                .map(|row| row.value);
        }
        let row = self.rows.find(h, |r| r.body.matches(k))?;

        if row.body.stored_deadline() == PERMANENT {
            return Some(row.body.value());
        }
        row.entry(time, now).map(|e| e.value)
    }
    fn put(
        &mut self,
        allocated: &mut super::Footprint,
        hasher: &RandomState,
        h: u64,
        i: Option<usize>,
        kv: (&[u8], &[u8]),
        at: Option<Instant>,
        time: &mut Deadlines,
    ) {
        let (k, v) = kv;
        let bucket = if let Some(i) = i {
            let row = self.rows.get_bucket_mut(i).unwrap();
            if row.body.no_evict() && row.expiry(time).is_some_and(|at| at <= Instant::now()) {
                row.body.set_no_evict(false);
            }
            let before = row.body.footprint();
            row.body.overwrite(v);
            *allocated = *allocated - before + row.body.footprint();
            row.assign(time, at);
            i
        } else {
            let mut row = Item { body: B::new(k, v) };
            let body = row.body.footprint();
            row.assign(time, at);
            let bucket = access::insert(
                &mut self.rows,
                &mut self.access,
                &mut allocated.allocated,
                h,
                row,
                |r| hasher.hash_bytes(r.body.key()),
            );
            *allocated += body;
            bucket
        };
        if let Some(at) = at {
            self.remember_deadline(bucket, at, time);
        }
    }
    fn sweep(
        &mut self,
        allocated: &mut super::Footprint,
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
                        *allocated -= row.body.footprint();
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
            time.replace_slots(slots);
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
pub(super) struct Compact {
    // The active bank has one contribution, independent of its physical width.
    allocated: super::Footprint,
    width: Width,
    time: Deadlines,
}
impl Default for Compact {
    fn default() -> Self {
        Self {
            allocated: super::Footprint::default(),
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
            .saturating_add(time.excess.as_ref().map_or(0, |rows| rows.capacity()))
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
            if let Some(rows) = &time.excess {
                for &at in rows.values() {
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
        visit!(&mut self.width,bank=>access::configure(&mut bank.access, bank.rows.num_buckets(), settings, &mut self.allocated.allocated));
    }
    pub(super) fn access_word(&self, index: usize) -> u32 {
        visit!(&self.width,bank=>bank.access.as_ref().map_or(0,|a|a.word(index)))
    }
    pub(super) fn set_access_word(&self, index: usize, word: u32) {
        visit!(&self.width,bank=>if let Some(a)=&bank.access{a.set(index,word)});
    }
    pub(super) fn modified(&self, index: usize) {
        visit!(&self.width,bank=>if let Some(a)=&bank.access{a.modified(index)});
    }
    pub(super) fn key_memory(&self, index: usize) -> (usize, Option<(u64, u8)>, &'static str) {
        visit!(&self.width,bank=> {
            let row=bank.rows.get_bucket(index).unwrap();
            (row.allocated_bytes()+usize::from(bank.access.is_some())*std::mem::size_of::<u32>(),bank.access.as_ref().map(|a|a.summary(index)),"compact")
        })
    }
    #[inline]
    pub(super) fn memory_usage(&self) -> super::super::MemoryUsage {
        super::super::MemoryUsage {
            allocated_bytes: self.allocated.allocated + self.time.allocated_bytes,
            payload_bytes: self.allocated.payload,
            keys: self.len(),
            peak_bytes: 0,
        }
    }
    #[cfg(test)]
    pub(super) fn physical_layout() -> [usize; 5] {
        [
            std::mem::size_of::<Self>(),
            std::mem::size_of::<Deadlines>(),
            std::mem::size_of::<Width>(),
            std::mem::size_of::<Bank<Short<20>>>(),
            std::mem::size_of::<Bank<Wide<106>>>(),
        ]
    }
    #[cfg(test)]
    pub(super) fn physical_usage(&self) -> super::super::MemoryUsage {
        let mut expected = super::super::MemoryUsage::default();
        visit!(&self.width, bank => {
            expected.allocated_bytes += bank.rows.allocation_size();
            if let Some(access) = &bank.access {
                expected.allocated_bytes += std::mem::size_of::<Access>()
                    + access.physical_word_capacity() * std::mem::size_of::<u32>();
            }
            for row in &bank.rows {
                expected.allocated_bytes += row.body.physical_owned_bytes();
                expected.payload_bytes += row.body.key().len() + row.body.value().len();
                expected.keys += 1;
            }
        });
        expected.allocated_bytes +=
            self.time.slots.capacity() * std::mem::size_of::<DeadlineSlot>();
        if let Some(rows) = &self.time.excess {
            expected.allocated_bytes += std::mem::size_of::<OverflowDeadlines>()
                + rows.allocation_size()
                + rows.keys().map(|key| key.len()).sum::<usize>();
        }
        expected
    }

    #[cfg(test)]
    pub(super) fn assert_accounting(&self) {
        assert_eq!(
            self.memory_usage(),
            self.physical_usage(),
            "compact accounting differs from physical owners"
        );
        visit!(&self.width, bank => {
            let mut expected = super::Footprint::default();
            for row in &bank.rows {
                expected.allocated += row.body.physical_owned_bytes();
                expected.payload += row.body.key().len() + row.body.value().len();
            }
            expected.allocated += bank.rows.allocation_size();
            if let Some(access) = &bank.access {
                expected.allocated += std::mem::size_of::<Access>()
                    + access.physical_word_capacity() * std::mem::size_of::<u32>();
            }
            assert_eq!(self.allocated, expected, "compact bank contribution differs from physical owners");
            if let Some(access) = &bank.access {
                assert_eq!(access.buckets(), bank.rows.num_buckets());
            }
        });
        let expected = self.time.slots.capacity() * std::mem::size_of::<DeadlineSlot>()
            + self.time.excess.as_ref().map_or(0, |rows| {
                std::mem::size_of::<OverflowDeadlines>()
                    + rows.allocation_size()
                    + rows.keys().map(|key| key.len()).sum::<usize>()
            });
        assert_eq!(
            self.time.allocated_bytes, expected,
            "deadline contribution differs from physical owners"
        );
    }
    pub(super) fn is_empty(&self) -> bool {
        visit!(&self.width,b=>b.rows.is_empty())
    }
    pub(super) fn shrink_to_fit(&mut self, hash: &RandomState) {
        if self.is_empty() {
            let settings =
                visit!(&self.width,bank=>bank.access.as_ref().map(|a|a.settings.clone()));
            self.width = Width::B24(Bank::default());
            self.allocated = super::Footprint::default();
            self.configure_access(settings);
        } else {
            visit!(&mut self.width, bank => access::shrink(&mut bank.rows,&mut bank.access,&mut self.allocated.allocated,|row| hash.hash_bytes(row.body.key())));
        }
        if self.time.slots.is_empty() {
            self.time.replace_slots(Vec::new());
        }
        if !self.time.has_excess() {
            self.time.release_empty_excess();
        }
    }
    #[inline(always)]
    pub(super) fn contains(&self, h: u64, k: &[u8], permanent: bool) -> bool {
        visit!(&self.width,b=>b.contains(h,k,&self.time,permanent))
    }
    pub(super) fn replace_if_present(&mut self, h: u64, k: &[u8], v: &[u8]) -> Option<bool> {
        visit!(&mut self.width,b=>b.replace_if_present(&mut self.allocated,h,k,v,&mut self.time))
    }
    pub(super) fn exchange(&mut self, h: u64, k: &[u8], v: &[u8]) -> Option<Option<Vec<u8>>> {
        visit!(&mut self.width,b=>b.exchange(&mut self.allocated,h,k,v,&mut self.time))
    }
    pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<usize> {
        visit!(&self.width,b=>b.find(h,k))
    }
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
    pub(super) fn no_evict(&self, index: usize) -> bool {
        visit!(&self.width, bank => bank.rows.get_bucket(index).unwrap().body.no_evict())
    }
    pub(super) fn set_no_evict(&mut self, index: usize, enabled: bool) {
        visit!(&mut self.width, bank => bank.rows.get_bucket_mut(index).unwrap().body.set_no_evict(enabled))
    }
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
            EntryRef { allocated_bytes: row.allocated_bytes()+usize::from(bank.access.is_some())*std::mem::size_of::<u32>(), access: bank.access.as_ref().map(|a|a.reference(i)), access_word: bank.access.as_ref().map_or(0,|a|a.word(i)), value: row.body.value(), expires_at: row.expiry(&self.time), no_evict: row.body.no_evict() }
        })
    }
    pub(super) fn fits(&self, k: &[u8], v: &[u8]) -> bool {
        v.len() <= self.width.room(k.len())
    }
    pub(super) fn overwrite(&mut self, h: u64, k: &[u8], v: &[u8], at: Option<Instant>) -> bool {
        visit!(&mut self.width, bank => bank.overwrite(&mut self.allocated, h, k, v, at, &mut self.time))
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
        let mut next = Width::sized(
            k.len(),
            v.len(),
            visit!(&self.width,b=>b.rows.iter().map(|r|r.body.value().len()).max().unwrap_or(0)),
            visit!(&self.width,b=>b.rows.iter().map(|r|r.body.value().len()+r.body.key().len()).max().unwrap_or(0)),
        );
        let mut next_allocated = super::Footprint::default();
        visit!(&mut self.width, bank => bank.move_to(&mut self.allocated, &mut next, &mut next_allocated, h, &mut self.time));
        self.width = next;
        self.allocated = next_allocated;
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
        visit!(&mut self.width,b=>b.put(&mut self.allocated,hb,h,i,(k,v),at,&mut self.time))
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
            self.allocated = self.allocated - before + row.body.footprint();
            row.assign(&mut self.time, at);
            if let Some(at) = at { bank.remember_deadline(i, at, &self.time); }
            previous
        })
    }
    pub(super) fn take_live_at(&mut self, i: usize) -> Vec<u8> {
        visit!(&mut self.width, bank => {
            let mut row=bank.rows.get_bucket_entry(i).unwrap_or_else(|_| unreachable!("occupied bucket")).remove().0;
            self.allocated -= row.body.footprint();
            row.assign(&mut self.time,None);
            row.body.into_value()
        })
    }
    pub(super) fn take_key(&mut self, h: u64, key: &[u8]) -> Option<Option<Vec<u8>>> {
        visit!(&mut self.width, b => b.take_key(&mut self.allocated, h, key, &mut self.time))
    }
    pub(super) fn take(&mut self, i: usize) -> Option<Vec<u8>> {
        visit!(&mut self.width,b=>b.take(&mut self.allocated,i,&mut self.time))
    }
    pub(super) fn remove(&mut self, i: usize) {
        visit!(&mut self.width, bank => bank.remove(&mut self.allocated,i,&mut self.time))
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
            self.time.replace_slots(Vec::new());
        }
        if self
            .time
            .excess
            .as_ref()
            .is_some_and(|rows| rows.is_empty() && rows.capacity() > WARM_DEADLINES)
        {
            self.time.release_empty_excess();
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
                    self.allocated -= removed.body.footprint();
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
                visit!(&mut self.width,b=>b.sweep(&mut self.allocated,now,note,&mut self.time,retire));
                examined += rows;
            }
        }
        if self.time.sparse_excess() {
            let mut replacement = hashbrown::HashMap::with_hasher(RandomState::new());
            let rows = self.time.excess.as_deref_mut().unwrap();
            if replacement.try_reserve(rows.len()).is_ok() {
                let before = rows.allocation_size();
                replacement.extend(rows.drain());
                *rows = replacement;
                self.time.allocated_bytes =
                    self.time.allocated_bytes - before + rows.allocation_size();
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
    fn wide_key_tail_keeps_exact_boundaries_and_owners_across_promotion() {
        use std::time::Duration;

        assert_eq!(size_of::<Wide<106>>(), 32);
        let now = Instant::now();
        let deadline = now + Duration::from_secs(3600);
        for key_len in 0..=16 {
            let key = &b"\0one\0twostring!!"[..key_len];
            let inline = 16 - key_len;
            let mut row = Item {
                body: Wide::<106>::new(key, &[19; 16][..inline]),
            };
            assert!(row.body.data.is_none());
            let mut time = Deadlines::default();
            row.assign(&mut time, Some(deadline));
            assert_eq!(row.body.key(), key);
            assert_eq!(row.body.value(), &[19; 16][..inline]);
            row.body.value_mut().fill(71);
            assert_eq!(row.body.key(), key);
            assert_eq!(row.body.value(), &[71; 16][..inline]);

            row.body.overwrite(&[31; 17][..inline + 1]);
            let owner = row.body.value().as_ptr();
            assert!(row.body.data.is_some());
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
            assert!(row.body.data.is_none());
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
            compact.take_key(hash.hash_bytes(&keys[1023]), &keys[1023]),
            Some(Some(b"v".to_vec()))
        );
        assert_eq!(compact.time.live, 0);
        assert!(compact.time.slots.is_empty());
        assert_eq!(compact.time.claim(b"again", at, 1), 0);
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
                .is_none_or(|rows| rows.capacity() <= WARM_DEADLINES)
        );
    }
}

#[cfg(test)]
#[test]
fn physical_owners_follow_every_compact_width_and_access_transition() {
    use std::sync::Arc;
    use std::time::Duration;

    for tracked in [false, true] {
        let hash = RandomState::new();
        let settings = Arc::new(access::Settings::default());
        settings.set(crate::AccessConfig {
            mode: crate::AccessMode::Lrm,
            ..Default::default()
        });
        let mut compact = Compact::default();
        if tracked {
            compact.configure_access(Some(settings.clone()));
        }
        let key = b"stay";
        let h = hash.hash_bytes(key);
        let at = Instant::now() + Duration::from_secs(3600);
        // Four-byte keys give distinct admission boundaries for all eight banks.
        for length in [0, 17, 33, 49, 51, 67, 83, 99] {
            let value = vec![length as u8; length];
            assert!(compact.admit(&hash, key, &value, true));
            let index = compact.find(h, key);
            if let Some(index) = index {
                assert!(compact.physical_entry(index).no_evict);
                assert_eq!(compact.physical_entry(index).expires_at, Some(at));
                if tracked {
                    assert_eq!(compact.access_word(index), 0x1a2b3c42);
                }
            }
            compact.put(&hash, h, index, key, &value, Some(at));
            let index = compact.find(h, key).unwrap();
            compact.set_no_evict(index, true);
            if tracked {
                compact.set_access_word(index, 0x1a2b3c42);
            }
            compact.assert_accounting();
            assert_eq!(compact.physical_entry(index).value, value);
            assert_eq!(compact.physical_entry(index).expires_at, Some(at));
            assert!(compact.physical_entry(index).no_evict);
        }
        let keys: Vec<_> = (0..512u32).map(u32::to_be_bytes).collect();
        for (n, key) in keys.iter().enumerate() {
            compact.put(&hash, hash.hash_bytes(key), None, key, &[7; 60], Some(at));
            if n % 31 == 0 {
                compact.assert_accounting();
            }
        }
        compact.assert_accounting();
        let index = compact.find(h, key).unwrap();
        if tracked {
            assert_eq!(compact.access_word(index), 0x1a2b3c42);
        }
        // A borrowed short overwrite retains a wide owner; exchange retires it.
        assert!(compact.overwrite(h, key, b"s", Some(at)));
        compact.assert_accounting();
        assert_eq!(compact.exchange(h, key, b"x"), Some(Some(b"s".to_vec())));
        compact.assert_accounting();
        for key in &keys[..500] {
            compact.take_key(hash.hash_bytes(key), key).unwrap();
        }
        compact.assert_accounting();
        compact.shrink_to_fit(&hash);
        compact.assert_accounting();
        compact.configure_access(None);
        compact.assert_accounting();
        compact.configure_access(Some(settings));
        compact.assert_accounting();
        for key in &keys[500..] {
            compact.take_key(hash.hash_bytes(key), key).unwrap();
        }
        compact.take_key(h, key).unwrap();
        compact.shrink_to_fit(&hash);
        compact.assert_accounting();
        compact.configure_access(None);
        compact.assert_accounting();
        assert_eq!(compact.memory_usage(), super::super::MemoryUsage::default());
    }
}

#[cfg(test)]
#[test]
fn physical_deadline_owners_follow_normal_repack_and_reclaim() {
    use std::time::Duration;

    let hash = RandomState::new();
    let mut compact = Compact::default();
    let now = Instant::now();
    let at = now + Duration::from_secs(3600);
    let keys: Vec<_> = (0..512u32).map(u32::to_be_bytes).collect();
    for key in &keys {
        compact.put(&hash, hash.hash_bytes(key), None, key, b"v", Some(at));
    }
    compact.assert_accounting();
    for key in &keys[..508] {
        let index = compact.find(hash.hash_bytes(key), key).unwrap();
        compact.set_deadline(index, None);
    }
    compact.assert_accounting();
    assert!(compact.time.sparse());
    let mut next = None;
    compact.sweep(now, &mut |at| next = Some(at));
    assert_eq!(next, Some(at));
    compact.assert_accounting();
    assert!(compact.time.slots.capacity() < WARM_DEADLINES);
    for key in &keys[508..] {
        let index = compact.find(hash.hash_bytes(key), key).unwrap();
        assert_eq!(compact.physical_entry(index).expires_at, Some(at));
        compact.set_deadline(index, None);
    }
    compact.shrink_to_fit(&hash);
    compact.assert_accounting();
    assert_eq!(compact.time.slots.capacity(), 0);

    for key in &keys {
        let index = compact.find(hash.hash_bytes(key), key).unwrap();
        compact.set_deadline(index, Some(at));
    }
    compact.assert_accounting();
    assert!(compact.time.slots.capacity() > WARM_DEADLINES);
    for key in &keys {
        let index = compact.find(hash.hash_bytes(key), key).unwrap();
        compact.set_deadline(index, None);
    }
    compact.assert_accounting();
    assert!(!compact.reclaim_idle());
    compact.assert_accounting();
    assert_eq!(compact.time.slots.capacity(), 0);

    // Ordinary expiry retires live rows but keeps bucket capacity until reclaim.
    for key in &keys {
        let index = compact.find(hash.hash_bytes(key), key).unwrap();
        compact.set_deadline(index, Some(now));
    }
    compact.assert_accounting();
    next = None;
    compact.sweep(now, &mut |at| next = Some(at));
    assert_eq!(next, None);
    compact.assert_accounting();
    assert_eq!(compact.len(), 0);
    compact.shrink_to_fit(&hash);
    compact.assert_accounting();
    assert_eq!(compact.memory_usage(), super::super::MemoryUsage::default());
}
