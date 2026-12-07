use super::{EntryRef, HashBytes, HashTable, Instant, RandomState};
use crate::Change;

const PERMANENT: u32 = u32::MAX;
const BY_KEY: u32 = u32::MAX - 1;
enum DeadlineSlot {
    Live(Instant),
    Free(u32),
}
// A shard owns this typed slot arena. Handles can move during sweep because
// compact rows are their only owners, under the same exclusive guard.
const WARM_DEADLINES: usize = 128;
struct Deadlines {
    slots: Vec<DeadlineSlot>,
    free: u32,
    live: u32,
    excess: std::collections::HashMap<Box<[u8]>, Instant>,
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
}
pub(super) const MAX_VALUE: usize = 52;
pub(super) const INLINE_CAPACITY: usize = 52;
const PAYLOAD: usize = 16;
const EXTERNAL: u32 = 1 << 31;
const SLOT_LIMIT: usize = 1 << 24;
const NO_SLOT: u32 = u32::MAX;
const CAPACITIES: [usize; 4] = [16, 24, 36, 52];
const EXP_ESCAPE: u32 = (1 << 21) - 1;
#[derive(Default)]
struct Pool {
    bytes: Vec<u8>,
    free: Option<u32>,
    live: usize,
}
impl Pool {
    fn room(&self, stride: usize) -> bool {
        self.free.is_some() || self.bytes.len() / stride < SLOT_LIMIT
    }
    fn alloc(&mut self, stride: usize) -> usize {
        let slot = if let Some(i) = self.free {
            let start = i as usize * stride;
            let next = u32::from_le_bytes(self.bytes[start..start + 4].try_into().unwrap());
            self.free = (next != NO_SLOT).then_some(next);
            i as usize
        } else {
            let i = self.bytes.len() / stride;
            assert!(i < SLOT_LIMIT);
            self.bytes.resize((i + 1) * stride, 0);
            i
        };
        self.live += 1;
        slot
    }
    fn release(&mut self, start: usize, stride: usize) {
        self.live -= 1;
        if self.live == 0 {
            *self = Self::default();
            return;
        }
        self.bytes[start..start + 4].copy_from_slice(&self.free.unwrap_or(NO_SLOT).to_le_bytes());
        self.free = Some((start / stride) as u32);
    }
}
type Pools = [Pool; 4];
struct Cell {
    bytes: [u8; PAYLOAD],
    meta: u32,
}
impl Cell {
    fn empty(key: &[u8]) -> Self {
        let mut own = Self {
            bytes: [0; PAYLOAD],
            meta: key.len() as u32,
        };
        own.bytes[..key.len()].copy_from_slice(key);
        own
    }
    fn key_len(&self) -> usize {
        (self.meta & 31) as usize
    }
    fn key(&self) -> &[u8] {
        &self.bytes[..self.key_len()]
    }
    fn matches(&self, k: &[u8]) -> bool {
        if let Ok(word) = <&[u8; 8]>::try_from(k) {
            self.key_len() == 8 && self.bytes[..8] == *word
        } else {
            self.key() == k
        }
    }
    fn pool_addr(&self) -> (usize, usize, usize) {
        let class = ((self.meta >> 5) & 3) as usize;
        let stride = CAPACITIES[class] + 5;
        let slot = ((self.meta & !EXTERNAL) >> 7) as usize;
        (class, slot * stride, stride)
    }
    fn value<'a>(&'a self, pools: &'a Pools) -> &'a [u8] {
        if self.meta & EXTERNAL == 0 {
            let k = self.key_len();
            let n = ((self.meta >> 5) & 31) as usize;
            return &self.bytes[k..k + n];
        }
        let (c, start, _) = self.pool_addr();
        let bytes = &pools[c].bytes;
        &bytes[start + 5..start + 5 + usize::from(bytes[start + 4])]
    }
    fn handle(&self, pools: &Pools) -> u32 {
        if self.meta & EXTERNAL != 0 {
            let (c, start, _) = self.pool_addr();
            return u32::from_le_bytes(pools[c].bytes[start..start + 4].try_into().unwrap());
        }
        match self.meta >> 10 {
            0 => PERMANENT,
            EXP_ESCAPE => BY_KEY,
            i => i - 1,
        }
    }
    fn set_handle(&mut self, pools: &mut Pools, id: u32) {
        if self.meta & EXTERNAL != 0 {
            let (c, start, _) = self.pool_addr();
            pools[c].bytes[start..start + 4].copy_from_slice(&id.to_le_bytes());
            return;
        }
        let encoded = match id {
            PERMANENT => 0,
            BY_KEY => EXP_ESCAPE,
            i => i + 1,
        };
        self.meta = (self.meta & 1023) | (encoded << 10)
    }
    fn expiry(&self, pools: &Pools, time: &Deadlines) -> Option<Instant> {
        let id = self.handle(pools);
        if id == PERMANENT {
            None
        } else {
            time.get(id, self.key())
        }
    }
    fn assign(&mut self, pools: &mut Pools, time: &mut Deadlines, at: Option<Instant>) {
        let mut id = self.handle(pools);
        if id == PERMANENT && at.is_none() {
            return;
        }
        time.assign(&mut id, self.key(), at, EXP_ESCAPE - 1);
        self.set_handle(pools, id);
    }
    fn release(&self, pools: &mut Pools) {
        if self.meta & EXTERNAL != 0 {
            let (c, start, stride) = self.pool_addr();
            pools[c].release(start, stride);
        }
    }
    fn install(&mut self, pools: &mut Pools, time: &mut Deadlines, v: &[u8], at: Option<Instant>) {
        let k = self.key_len();
        if k + v.len() <= PAYLOAD {
            if self.meta & EXTERNAL != 0 {
                self.assign(pools, time, None);
                self.release(pools);
                self.meta = k as u32;
            }
            self.meta = (self.meta & !(31 << 5)) | ((v.len() as u32) << 5);
            self.bytes[k..k + v.len()].copy_from_slice(v);
        } else {
            let class = CAPACITIES.iter().position(|&cap| v.len() <= cap).unwrap();
            let stride = CAPACITIES[class] + 5;
            let start = if self.meta & EXTERNAL != 0 && self.pool_addr().0 == class {
                self.pool_addr().1
            } else {
                self.assign(pools, time, None);
                self.release(pools);
                let slot = pools[class].alloc(stride);
                self.meta = EXTERNAL | ((slot as u32) << 7) | ((class as u32) << 5) | k as u32;
                let start = slot * stride;
                pools[class].bytes[start..start + 4].copy_from_slice(&PERMANENT.to_le_bytes());
                start
            };
            let bytes = &mut pools[class].bytes;
            bytes[start + 4] = v.len() as u8;
            bytes[start + 5..start + 5 + v.len()].copy_from_slice(v);
        }
        self.assign(pools, time, at)
    }
    fn entry<'a>(
        &'a self,
        pools: &'a Pools,
        time: &Deadlines,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'a, [u8]>> {
        let expires_at = self.expiry(pools, time);
        expires_at.is_none_or(|at| now() < at).then(|| EntryRef {
            value: self.value(pools),
            expires_at,
        })
    }
}

pub(super) struct Spill<V> {
    pub(super) index: Option<usize>,
    pub(super) value: V,
}
#[derive(Default)]
pub(super) struct Compact {
    rows: HashTable<Cell>,
    pools: Pools,
    time: Deadlines,
}
impl Compact {
    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }
    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub(super) fn find(&self, h: u64, k: &[u8]) -> Option<usize> {
        self.rows.find_bucket_index(h, |r| r.matches(k))
    }
    pub(super) fn locate(
        &self,
        h: u64,
        k: &[u8],
        now: impl FnOnce() -> Instant,
    ) -> Option<(usize, Option<EntryRef<'_, [u8]>>)> {
        self.find(h, k).map(|i| (i, self.entry(i, now)))
    }
    pub(super) fn entry(
        &self,
        i: usize,
        now: impl FnOnce() -> Instant,
    ) -> Option<EntryRef<'_, [u8]>> {
        self.rows
            .get_bucket(i)
            .unwrap()
            .entry(&self.pools, &self.time, now)
    }
    pub(super) fn deadline(&self, h: u64, k: &[u8]) -> Option<Option<Instant>> {
        self.rows
            .find(h, |r| r.matches(k))
            .map(|r| r.expiry(&self.pools, &self.time))
    }
    pub(super) fn set_deadline(&mut self, i: usize, at: Option<Instant>) {
        self.rows
            .get_bucket_mut(i)
            .unwrap()
            .assign(&mut self.pools, &mut self.time, at)
    }
    pub(super) fn lookup(&self, h: u64, k: &[u8]) -> Option<&[u8]> {
        let r = self.rows.find(h, |r| r.matches(k))?;
        r.entry(&self.pools, &self.time, Instant::now)
            .map(|e| e.value)
    }
    pub(super) fn contains(&self, h: u64, k: &[u8], permanent: bool) -> bool {
        self.rows.find(h, |r| r.matches(k)).is_some_and(|r| {
            permanent
                || r.expiry(&self.pools, &self.time)
                    .is_none_or(|at| Instant::now() < at)
        })
    }
    pub(super) fn fits(&self, k: &[u8], v: &[u8]) -> bool {
        if k.len() + v.len() > INLINE_CAPACITY {
            return false;
        }
        if k.len() + v.len() <= PAYLOAD {
            return true;
        }
        CAPACITIES
            .iter()
            .position(|&n| v.len() <= n)
            .is_some_and(|c| self.pools[c].room(CAPACITIES[c] + 5))
    }
    pub(super) fn admit(&mut self, _: &RandomState, k: &[u8], v: &[u8], _: bool) -> bool {
        self.fits(k, v)
    }
    pub(super) fn overwrite(&mut self, h: u64, k: &[u8], v: &[u8], at: Option<Instant>) -> bool {
        let Some(r) = self.rows.find_mut(h, |r| r.matches(k)) else {
            return false;
        };
        r.install(&mut self.pools, &mut self.time, v, at);
        true
    }
    pub(super) fn put(
        &mut self,
        hash: &RandomState,
        h: u64,
        i: Option<usize>,
        k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) {
        if let Some(i) = i {
            self.rows
                .get_bucket_mut(i)
                .unwrap()
                .install(&mut self.pools, &mut self.time, v, at);
            return;
        }
        let mut row = Cell::empty(k);
        row.install(&mut self.pools, &mut self.time, v, at);
        self.rows
            .insert_unique(h, row, |r| hash.hash_bytes(r.key()));
    }
    pub(super) fn replace_if_present(&mut self, h: u64, k: &[u8], v: &[u8]) -> Option<bool> {
        let r = self.rows.find_mut(h, |r| r.matches(k))?;
        if r.expiry(&self.pools, &self.time)
            .is_some_and(|at| Instant::now() >= at)
        {
            return Some(false);
        }
        r.install(&mut self.pools, &mut self.time, v, None);
        Some(true)
    }
    pub(super) fn exchange(&mut self, h: u64, k: &[u8], v: &[u8]) -> Option<Option<Vec<u8>>> {
        let r = self.rows.find_mut(h, |r| r.matches(k))?;
        let old = r
            .entry(&self.pools, &self.time, Instant::now)
            .map(|v| v.value.to_vec());
        r.install(&mut self.pools, &mut self.time, v, None);
        Some(old)
    }
    #[cfg(feature = "persistence")]
    pub(super) fn swap_at(
        &mut self,
        i: usize,
        _k: &[u8],
        v: &[u8],
        at: Option<Instant>,
    ) -> Vec<u8> {
        let r = self.rows.get_bucket_mut(i).unwrap();
        let old = r.value(&self.pools).to_vec();
        r.install(&mut self.pools, &mut self.time, v, at);
        old
    }
    pub(super) fn remove(&mut self, i: usize) {
        let mut r = self
            .rows
            .get_bucket_entry(i)
            .unwrap_or_else(|_| unreachable!())
            .remove()
            .0;
        r.assign(&mut self.pools, &mut self.time, None);
        r.release(&mut self.pools);
    }
    pub(super) fn take_live_at(&mut self, i: usize) -> Vec<u8> {
        let old = self.rows.get_bucket(i).unwrap().value(&self.pools).to_vec();
        self.remove(i);
        old
    }
    pub(super) fn take(&mut self, i: usize) -> Option<Vec<u8>> {
        let old = self.entry(i, Instant::now).map(|e| e.value.to_vec());
        self.remove(i);
        old
    }
    pub(super) fn take_key(&mut self, h: u64, k: &[u8]) -> Option<Option<Vec<u8>>> {
        self.find(h, k).map(|i| self.take(i))
    }
    pub(super) fn update<R, V: AsRef<[u8]>>(
        &mut self,
        hash: &RandomState,
        h: u64,
        k: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<V>, R),
    ) -> (R, Option<Instant>, Option<Spill<V>>) {
        let index = self.find(h, k);
        let (c, out) = edit(index.and_then(|i| self.entry(i, Instant::now)));
        match c {
            Change::Keep => (out, None, None),
            Change::Delete => {
                if let Some(i) = index {
                    self.remove(i)
                }
                (out, None, None)
            }
            Change::Put { value, expires_at } => {
                if !self.fits(k, value.as_ref())
                    || super::direct_expiry(k, value.as_ref(), index.is_none(), expires_at)
                {
                    return (out, expires_at, Some(Spill { index, value }));
                }
                self.put(hash, h, index, k, value.as_ref(), expires_at);
                (out, expires_at, None)
            }
        }
    }
    pub(super) fn expire_if<F: FnOnce(Option<Instant>) -> bool>(
        &mut self,
        h: u64,
        k: &[u8],
        at: Option<Instant>,
        accept: F,
    ) -> Result<bool, F> {
        let Some(r) = self.rows.find_mut(h, |r| r.matches(k)) else {
            return Err(accept);
        };
        let old = r.expiry(&self.pools, &self.time);
        if old.is_some_and(|at| Instant::now() >= at) || !accept(old) {
            return Ok(false);
        }
        r.assign(&mut self.pools, &mut self.time, at);
        Ok(true)
    }
    pub(super) fn shrink_to_fit(&mut self, hash: &RandomState) {
        self.rows.shrink_to_fit(|r| hash.hash_bytes(r.key()));
    }
    pub(super) fn reclaim_idle(&mut self) -> bool {
        if self.time.slots.is_empty() && self.time.slots.capacity() > WARM_DEADLINES {
            self.time.slots = Vec::new();
        }
        if self.time.excess.is_empty() && self.time.excess.capacity() > WARM_DEADLINES {
            self.time.excess = Default::default();
        }
        self.time.sparse() || self.time.sparse_excess()
    }
    pub(super) fn sweep(&mut self, now: Instant, note: &mut impl FnMut(Instant)) {
        if self.time.slots.is_empty() && self.time.excess.is_empty() {
            return;
        }
        let sparse = self.time.sparse() || self.time.sparse_excess();
        let mut earliest = None;
        self.rows
            .extract_if(|r| {
                let Some(at) = r.expiry(&self.pools, &self.time) else {
                    return false;
                };
                if at <= now {
                    r.assign(&mut self.pools, &mut self.time, None);
                    r.release(&mut self.pools);
                    true
                } else {
                    earliest = Some(earliest.map_or(at, |old: Instant| old.min(at)));
                    false
                }
            })
            .for_each(drop);
        if sparse {
            let old = std::mem::take(&mut self.time);
            for r in self.rows.iter_mut() {
                let at = r.expiry(&self.pools, &old);
                r.set_handle(&mut self.pools, PERMANENT);
                r.assign(&mut self.pools, &mut self.time, at);
            }
        }
        if !sparse && (self.time.sparse() || self.time.sparse_excess()) {
            earliest = Some(now);
        }
        self.reclaim_idle();
        if let Some(at) = earliest {
            note(at)
        }
    }
    #[cfg(feature = "persistence")]
    pub(super) fn visit_rows(
        &self,
        visit: &mut impl FnMut(super::super::transaction::SnapshotRow<'_>) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        for r in &self.rows {
            visit((
                r.key(),
                r.value(&self.pools),
                r.expiry(&self.pools, &self.time),
            ))?;
        }
        Ok(())
    }
}
