#[derive(Clone, Copy)]
struct Short<const N: usize> {
    key_end: u8,
    end: u8,
    data: [u8; N],
}
impl<const N: usize> Storage for Short<N> {
    fn new(key: &[u8], value: &[u8]) -> Self {
        let end = key.len() + value.len();
        let mut data = [0; N];
        data[..key.len()].copy_from_slice(key);
        data[key.len()..end].copy_from_slice(value);
        Self {
            key_end: key.len() as u8,
            end: end as u8,
            data,
        }
    }
    fn key(&self) -> &[u8] {
        &self.data[..self.key_end as usize]
    }
    fn value(&self) -> &[u8] {
        &self.data[self.key_end as usize..self.end as usize]
    }
    fn value_mut(&mut self) -> &mut [u8] {
        &mut self.data[self.key_end as usize..self.end as usize]
    }
}
use super::{EntryRef, HashTable, Instant, RandomState, Storage};

const PERMANENT: u32 = u32::MAX;
const BY_KEY: u32 = u32::MAX - 1;
enum DeadlineSlot {
    Live(Instant),
    Free(u32),
}
struct Deadlines {
    origin: Instant,
    slots: Vec<DeadlineSlot>,
    free: u32,
    excess: std::collections::HashMap<Box<[u8]>, Instant>,
}
impl Default for Deadlines {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
            slots: Vec::new(),
            free: PERMANENT,
            excess: Default::default(),
        }
    }
}
impl Deadlines {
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
        if self.free != PERMANENT {
            let id = self.free;
            let slot = &mut self.slots[id as usize];
            let DeadlineSlot::Free(next) = *slot else {
                unreachable!("free deadline slot")
            };
            self.free = next;
            *slot = DeadlineSlot::Live(at);
            return id;
        }
        if self.slots.len() < limit as usize {
            let id = self.slots.len() as u32;
            self.slots.push(DeadlineSlot::Live(at));
            return id;
        }
        self.excess.insert(key.into(), at);
        BY_KEY
    }
    fn assign(&mut self, id: &mut u32, key: &[u8], at: Option<Instant>) {
        if *id == PERMANENT && at.is_none() {
            return;
        }
        match (*id, at) {
            (PERMANENT, Some(at)) => *id = self.claim(key, at, BY_KEY),
            (BY_KEY, Some(at)) => *self.excess.get_mut(key).unwrap() = at,
            (BY_KEY, None) => {
                self.excess.remove(key);
                *id = PERMANENT;
            }
            (i, Some(at)) => self.slots[i as usize] = DeadlineSlot::Live(at),
            (i, None) => {
                self.slots[i as usize] = DeadlineSlot::Free(self.free);
                self.free = i;
                *id = PERMANENT;
            }
        }
    }
}
trait Expiry: Sized + Copy + PartialEq {
    const EMPTY: Self;
    const INDIRECT: bool;
    fn read(self, time: &Deadlines, k: &[u8]) -> Option<Instant>;
    fn assign(&mut self, time: &mut Deadlines, k: &[u8], at: Option<Instant>);
}
impl Expiry for u32 {
    const EMPTY: Self = PERMANENT;
    const INDIRECT: bool = true;
    fn read(self, time: &Deadlines, k: &[u8]) -> Option<Instant> {
        time.get(self, k)
    }
    fn assign(&mut self, time: &mut Deadlines, k: &[u8], at: Option<Instant>) {
        time.assign(self, k, at)
    }
}
// A finite offset round-trips exactly against this shard's monotonic origin.
// Unrepresentable deadlines retain their original Instant in the exception map.
impl Expiry for u64 {
    const EMPTY: Self = 0;
    const INDIRECT: bool = false;
    fn read(self, time: &Deadlines, k: &[u8]) -> Option<Instant> {
        match self {
            0 => None,
            u64::MAX => Some(time.excess[k]),
            n => Some(time.origin + std::time::Duration::from_nanos(n - 1)),
        }
    }
    fn assign(&mut self, time: &mut Deadlines, k: &[u8], at: Option<Instant>) {
        if *self == u64::MAX {
            time.excess.remove(k);
        }
        *self = match at {
            None => 0,
            Some(at) => match at
                .checked_duration_since(time.origin)
                .and_then(|d| u64::try_from(d.as_nanos()).ok())
                .filter(|n| *n < u64::MAX - 1)
            {
                Some(n) => n + 1,
                None => {
                    time.excess.insert(k.into(), at);
                    u64::MAX
                }
            },
        };
    }
}
trait Body: Storage {
    fn overwrite(&mut self, v: &[u8]);
    fn into_value(self) -> Vec<u8>;
}
struct Item<B, T> {
    body: B,
    deadline: T,
}
impl<B: Body, T: Expiry> Item<B, T> {
    fn entry(&self, time: &Deadlines, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        let expires_at = self.deadline.read(time, self.body.key());
        if expires_at.is_some_and(|at| now() >= at) {
            return None;
        }
        Some(EntryRef {
            value: self.body.value(),
            expires_at,
        })
    }
}
impl<const N: usize> Body for Short<N> {
    fn into_value(self) -> Vec<u8> {
        self.value().to_vec()
    }
    fn overwrite(&mut self, v: &[u8]) {
        let start = usize::from(self.key_end);
        self.end = (start + v.len()) as u8;
        self.data[start..start + v.len()].copy_from_slice(v);
    }
}
// Value starts at offset zero. The key is right aligned before the two lengths,
// so replacing a value leaves the key in place and removal can transfer the box.
struct Wide<const N: usize>(Box<[u8; N]>);
impl<const N: usize> Storage for Wide<N> {
    fn new(k: &[u8], v: &[u8]) -> Self {
        let mut b = Box::new([0; N]);
        b[..v.len()].copy_from_slice(v);
        b[N - 2 - k.len()..N - 2].copy_from_slice(k);
        b[N - 2] = k.len() as u8;
        b[N - 1] = v.len() as u8;
        Self(b)
    }
    fn key(&self) -> &[u8] {
        &self.0[N - 2 - usize::from(self.0[N - 2])..N - 2]
    }
    fn value(&self) -> &[u8] {
        &self.0[..usize::from(self.0[N - 1])]
    }
    fn value_mut(&mut self) -> &mut [u8] {
        let n = usize::from(self.0[N - 1]);
        &mut self.0[..n]
    }
}
impl<const N: usize> Body for Wide<N> {
    fn overwrite(&mut self, v: &[u8]) {
        self.0[..v.len()].copy_from_slice(v);
        self.0[N - 1] = v.len() as u8;
    }
    fn into_value(self) -> Vec<u8> {
        let n = usize::from(self.0[N - 1]);
        let b: Box<[u8]> = self.0;
        let mut v = b.into_vec();
        v.truncate(n);
        v
    }
}
// A shard has exactly one inline table. Small tables can widen before a new key
// is inserted. Once populated, a wider value spills without moving its neighbours.
const REPACK_LIMIT: usize = 16;
const HEADER_BYTES: usize = size_of::<u32>() + 2;
const MAX_STRIDE: usize = 112;

macro_rules! banks {
    ($($name:ident:$width:literal:$body:ty:$row:ident),+) => {
        enum Width{$($name(Bank<$body,$row>)),+}
        impl Width{
            fn capacity(&self)->usize{match self{$(Self::$name(_)=>$width-HEADER_BYTES),+}}
            fn sized(need:usize)->Self{
                $(if need<=$width-HEADER_BYTES{return Self::$name(Bank::default())})+
                unreachable!("oversized inline row")
            }
        }
        macro_rules! visit{($bank:expr,$b:ident=>$v:expr)=>{match $bank{$(Width::$name($b)=>$v),+}};}
    }
}
// Start at the space for a short key and its header; advance by two machine words.
// Wide records occupy a single box per live key. Empty buckets then cost one pointer.
banks!(B24:24:Short<18>:u32,B40:40:Short<34>:u32,B56:56:Short<50>:u32,B72:72:Wide<68>:u64,B88:88:Wide<84>:u64,B104:104:Wide<100>:u64,B112:112:Wide<108>:u64);
struct Bank<B: Body, T: Expiry> {
    rows: HashTable<Item<B, T>>,
}
impl<B: Body, T: Expiry> Default for Bank<B, T> {
    fn default() -> Self {
        Self {
            rows: HashTable::new(),
        }
    }
}
impl<B: Body, T: Expiry> Bank<B, T> {
    fn entry(
        &self,
        i: usize,
        time: &Deadlines,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        self.rows.get_bucket(i).unwrap().entry(time, now)
    }
    fn take(&mut self, i: usize, time: &mut Deadlines) -> Option<Vec<u8>> {
        let mut stored = self
            .rows
            .get_bucket_entry(i)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0;
        let row = &mut stored;
        let live = row
            .deadline
            .read(time, row.body.key())
            .is_none_or(|d| Instant::now() < d);
        row.deadline.assign(time, row.body.key(), None);
        live.then(|| stored.body.into_value())
    }

    fn overwrite(
        &mut self,
        h: u64,
        key: &[u8],
        value: &[u8],
        at: Option<Instant>,
        time: &mut Deadlines,
    ) -> bool {
        let Some(row) = self.rows.find_mut(h, |r| super::key_eq(r.body.key(), key)) else {
            return false;
        };

        row.body.overwrite(value);
        row.deadline.assign(time, key, at);
        true
    }
    fn move_to(&mut self, next: &mut Width, hasher: &RandomState, time: &mut Deadlines) {
        for mut item in self.rows.drain() {
            let k = item.body.key();
            let at = item.deadline.read(time, k);
            item.deadline.assign(time, k, None);
            let h = hasher.hash_one(k);
            visit!(next,b=>b.put(hasher,h,None,(k,item.body.value()),at,time));
        }
    }
    fn remove(&mut self, index: usize, time: &mut Deadlines) {
        let mut row = self
            .rows
            .get_bucket_entry(index)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0;

        row.deadline.assign(time, row.body.key(), None);
    }
    fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        k: &[u8],
        at: Option<Instant>,
        accept: F,
        time: &mut Deadlines,
    ) -> Result<bool, F> {
        let Some(row) = self.rows.find_mut(h, |r| super::key_eq(r.body.key(), k)) else {
            return Err(accept);
        };

        let old = row.deadline.read(time, k);
        if old.is_some_and(|d| Instant::now() >= d) || !accept(old) {
            return Ok(false);
        }
        row.deadline.assign(time, k, at);
        Ok(true)
    }
    fn contains(&self, h: u64, k: &[u8], time: &Deadlines) -> bool {
        self.rows
            .find(h, |r| super::key_eq(r.body.key(), k))
            .is_some_and(|r| {
                r.deadline == T::EMPTY
                    || r.deadline.read(time, k).is_none_or(|d| Instant::now() < d)
            })
    }
    fn replace_if_present(
        &mut self,
        h: u64,
        k: &[u8],
        v: &[u8],
        time: &mut Deadlines,
    ) -> Option<bool> {
        let row = self.rows.find_mut(h, |r| super::key_eq(r.body.key(), k))?;
        if row.deadline != T::EMPTY
            && row
                .deadline
                .read(time, k)
                .is_some_and(|d| Instant::now() >= d)
        {
            return Some(false);
        }
        row.body.overwrite(v);
        row.deadline.assign(time, k, None);
        Some(true)
    }
    fn exchange(&mut self, i: usize, k: &[u8], v: &[u8], time: &mut Deadlines) -> Option<Vec<u8>> {
        let row = self.rows.get_bucket_mut(i).unwrap();
        let live = row.deadline == T::EMPTY
            || row
                .deadline
                .read(time, k)
                .is_none_or(|d| Instant::now() < d);
        let old = std::mem::replace(&mut row.body, B::new(k, v));
        row.deadline.assign(time, k, None);
        live.then(|| old.into_value())
    }
    fn find(&self, h: u64, k: &[u8]) -> Option<usize> {
        self.rows
            .find_bucket_index(h, |r| super::key_eq(r.body.key(), k))
    }
    fn lookup(&self, h: u64, k: &[u8], time: &Deadlines) -> Option<&[u8]> {
        let row = self.rows.find(h, |r| super::key_eq(r.body.key(), k))?;

        if row.deadline == T::EMPTY {
            return Some(row.body.value());
        }
        row.entry(time, Instant::now).map(|e| e.value)
    }
    fn put(
        &mut self,
        hasher: &RandomState,
        h: u64,
        i: Option<usize>,
        kv: (&[u8], &[u8]),
        at: Option<Instant>,
        time: &mut Deadlines,
    ) {
        let (k, v) = kv;
        if let Some(i) = i {
            let row = self.rows.get_bucket_mut(i).unwrap();
            row.body.overwrite(v);
            row.deadline.assign(time, k, at);
        } else {
            let mut deadline = T::EMPTY;
            deadline.assign(time, k, at);
            self.rows.insert_unique(
                h,
                Item {
                    body: B::new(k, v),
                    deadline,
                },
                |r| hasher.hash_one(r.body.key()),
            );
        }
    }
    fn sweep(&mut self, now: Instant, note: &mut impl FnMut(Instant), time: &mut Deadlines) {
        if T::INDIRECT && time.slots.is_empty() && time.excess.is_empty() {
            return;
        }
        self.rows
            .extract_if(|row| {
                if let Some(at) = row.deadline.read(time, row.body.key()) {
                    if at <= now {
                        row.deadline.assign(time, row.body.key(), None);
                        return true;
                    }
                    note(at);
                }
                false
            })
            .for_each(drop);
    }
}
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
    pub(super) fn is_empty(&self) -> bool {
        visit!(&self.width,b=>b.rows.is_empty())
    }
    pub(super) fn contains(&self, h: u64, k: &[u8]) -> bool {
        visit!(&self.width,b=>b.contains(h,k,&self.time))
    }
    pub(super) fn replace_if_present(&mut self, h: u64, k: &[u8], v: &[u8]) -> Option<bool> {
        visit!(&mut self.width,b=>b.replace_if_present(h,k,v,&mut self.time))
    }
    pub(super) fn exchange(&mut self, i: usize, k: &[u8], v: &[u8]) -> Option<Vec<u8>> {
        visit!(&mut self.width,b=>b.exchange(i,k,v,&mut self.time))
    }
    pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<usize> {
        visit!(&self.width,b=>b.find(h,k))
    }
    pub(super) fn lookup(&self, h: u64, k: &[u8]) -> Option<&[u8]> {
        visit!(&self.width,b=>b.lookup(h,k,&self.time))
    }
    pub(super) fn entry(
        &self,
        i: usize,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        visit!(&self.width,b=>b.entry(i,&self.time,now))
    }
    pub(super) fn fits(&self, k: &[u8], v: &[u8]) -> bool {
        v.len() <= self.width.capacity() - k.len()
    }
    pub(super) fn overwrite(&mut self, h: u64, k: &[u8], v: &[u8], at: Option<Instant>) -> bool {
        visit!(&mut self.width, bank => bank.overwrite(h, k, v, at, &mut self.time))
    }
    pub(super) fn admit(&mut self, h: &RandomState, k: &[u8], v: &[u8], can_widen: bool) -> bool {
        let room = self.width.capacity() - k.len();
        if v.len() <= room {
            return true;
        }
        if !can_widen || v.len() > MAX_STRIDE - HEADER_BYTES - k.len() {
            return false;
        }
        self.widen(h, k.len() + v.len())
    }
    #[cold]
    fn widen(&mut self, h: &RandomState, need: usize) -> bool {
        if visit!(&self.width,b=>b.rows.len()) > REPACK_LIMIT {
            return false;
        }
        let mut next = Width::sized(need);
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
        visit!(&mut self.width,b=>b.put(hb,h,i,(k,v),at,&mut self.time))
    }
    pub(super) fn take(&mut self, i: usize) -> Option<Vec<u8>> {
        visit!(&mut self.width,b=>b.take(i,&mut self.time))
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
    pub(super) fn sweep(&mut self, now: Instant, note: &mut impl FnMut(Instant)) {
        visit!(&mut self.width,b=>b.sweep(now,note,&mut self.time))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        deadlines.assign(&mut second, b"second", Some(next));
        assert_eq!(deadlines.get(second, b"second"), Some(next));
        deadlines.assign(&mut first, b"first", None);
        assert_eq!(deadlines.claim(b"replacement", next, 1), 0);
        deadlines.assign(&mut second, b"second", None);
        assert!(deadlines.excess.is_empty());
    }
}
