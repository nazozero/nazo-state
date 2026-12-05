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
    slots: Vec<DeadlineSlot>,
    free: u32,
    excess: std::collections::HashMap<Box<[u8]>, Instant>,
}
impl Default for Deadlines {
    fn default() -> Self {
        Self {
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
struct Item<const N: usize> {
    body: Short<N>,
    deadline: u32,
}
impl<const N: usize> Item<N> {
    fn entry(&self, time: &Deadlines, now: impl FnOnce() -> Instant) -> Option<EntryRef<'_, [u8]>> {
        let expires_at = time.get(self.deadline, self.body.key());
        if expires_at.is_some_and(|at| now() >= at) {
            return None;
        }
        Some(EntryRef {
            value: self.body.value(),
            expires_at,
        })
    }
}
impl<const N: usize> Short<N> {
    fn overwrite(&mut self, v: &[u8]) {
        let start = usize::from(self.key_end);
        self.end = (start + v.len()) as u8;
        self.data[start..start + v.len()].copy_from_slice(v);
    }
}
// A shard has exactly one inline table. Small tables can widen before a new key
// is inserted. Once populated, a wider value spills without moving its neighbours.
const REPACK_LIMIT: usize = 16;
const HEADER_BYTES: usize = size_of::<u32>() + 2;
const MAX_STRIDE: usize = 112;
use std::borrow::{Borrow, BorrowMut};
type Inline<T> = T;
macro_rules! banks {
    ($($name:ident:$width:literal:$row:ident),+) => {
        enum Width{$($name(Bank<{$width-HEADER_BYTES},$row<Item<{$width-HEADER_BYTES}>>>)),+}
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
banks!(B24:24:Inline,B40:40:Inline,B56:56:Inline,B72:72:Box,B88:88:Box,B104:104:Box,B112:112:Box);
struct Bank<const N: usize, R> {
    rows: HashTable<R>,
}
impl<const N: usize, R> Default for Bank<N, R> {
    fn default() -> Self {
        Self {
            rows: HashTable::new(),
        }
    }
}
impl<const N: usize, R: Borrow<Item<N>> + BorrowMut<Item<N>> + From<Item<N>>> Bank<N, R> {
    fn entry(
        &self,
        i: usize,
        time: &Deadlines,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        self.rows.get_bucket(i).unwrap().borrow().entry(time, now)
    }
    fn take(&mut self, i: usize, time: &mut Deadlines) -> Option<Vec<u8>> {
        let mut stored = self
            .rows
            .get_bucket_entry(i)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0;
        let row = stored.borrow_mut();
        let live = time
            .get(row.deadline, row.body.key())
            .is_none_or(|d| Instant::now() < d);
        time.assign(&mut row.deadline, row.body.key(), None);
        live.then(|| row.body.value().to_vec())
    }

    fn overwrite(
        &mut self,
        h: u64,
        key: &[u8],
        value: &[u8],
        at: Option<Instant>,
        time: &mut Deadlines,
    ) -> bool {
        let Some(row) = self.rows.find_mut(h, |r| r.borrow().body.key() == key) else {
            return false;
        };
        let row = row.borrow_mut();
        row.body.overwrite(value);
        time.assign(&mut row.deadline, key, at);
        true
    }
    fn insert_located(
        &mut self,
        hasher: &RandomState,
        hash: u64,
        key: &[u8],
        value: &[u8],
        deadline: u32,
    ) {
        self.rows.insert_unique(
            hash,
            Item {
                body: Short::new(key, value),
                deadline,
            }
            .into(),
            |r| hasher.hash_one(r.borrow().body.key()),
        );
    }
    fn move_to(&mut self, next: &mut Width, hasher: &RandomState) {
        for stored in self.rows.drain() {
            let item = stored.borrow();
            let key = item.body.key();
            let hash = hasher.hash_one(key);
            // Moving the handle does not free or duplicate the owned deadline.
            visit!(next, dst => dst.insert_located(hasher, hash, key, item.body.value(), item.deadline));
        }
    }
    fn remove(&mut self, index: usize, time: &mut Deadlines) {
        let mut row = self
            .rows
            .get_bucket_entry(index)
            .unwrap_or_else(|_| unreachable!("occupied bucket"))
            .remove()
            .0;
        let row = row.borrow_mut();
        time.assign(&mut row.deadline, row.body.key(), None);
    }
    fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        k: &[u8],
        at: Option<Instant>,
        accept: F,
        time: &mut Deadlines,
    ) -> Result<bool, F> {
        let Some(row) = self.rows.find_mut(h, |r| r.borrow().body.key() == k) else {
            return Err(accept);
        };
        let row = row.borrow_mut();
        let old = time.get(row.deadline, k);
        if old.is_some_and(|d| Instant::now() >= d) || !accept(old) {
            return Ok(false);
        }
        time.assign(&mut row.deadline, k, at);
        Ok(true)
    }
    fn find(&self, h: u64, k: &[u8]) -> Option<usize> {
        self.rows
            .find_bucket_index(h, |r| r.borrow().body.key() == k)
    }
    fn lookup(&self, h: u64, k: &[u8], time: &Deadlines) -> Option<&[u8]> {
        let row = self.rows.find(h, |r| r.borrow().body.key() == k)?;
        let row = row.borrow();
        if row.deadline == PERMANENT {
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
            let row = self.rows.get_bucket_mut(i).unwrap().borrow_mut();
            row.body.overwrite(v);
            time.assign(&mut row.deadline, k, at);
        } else {
            let mut deadline = PERMANENT;
            time.assign(&mut deadline, k, at);
            self.rows.insert_unique(
                h,
                Item {
                    body: Short::new(k, v),
                    deadline,
                }
                .into(),
                |r| hasher.hash_one(r.borrow().body.key()),
            );
        }
    }
    fn sweep(&mut self, now: Instant, note: &mut impl FnMut(Instant), time: &mut Deadlines) {
        self.rows
            .extract_if(|stored| {
                let row = stored.borrow_mut();
                if let Some(at) = time.get(row.deadline, row.body.key()) {
                    if at <= now {
                        time.assign(&mut row.deadline, row.body.key(), None);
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
        visit!(&mut self.width, bank => bank.move_to(&mut next,h));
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
        if !self.time.slots.is_empty() || !self.time.excess.is_empty() {
            visit!(&mut self.width,b=>b.sweep(now,note,&mut self.time))
        }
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
