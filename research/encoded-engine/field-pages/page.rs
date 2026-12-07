//! All keys are byte strings and all row contents are wire bytes. The page
//! stores its first W bytes per position separately from its variable suffix.
use ahash::RandomState;
use hashbrown::HashTable;
use parking_lot::RwLock;
const SLOTS: usize = 64;

#[derive(Clone, Copy, Default)]
struct Span {
    start: usize,
    len: usize,
}
struct Page<const W: usize> {
    heads: [[u8; W]; SLOTS],
    rows: [Span; SLOTS],
    used: u64,
    tail: Vec<u8>,
    live_tail: usize,
}
impl<const W: usize> Page<W> {
    fn new() -> Self {
        Self {
            heads: [[0; W]; SLOTS],
            rows: [Span::default(); SLOTS],
            used: 0,
            tail: Vec::new(),
            live_tail: 0,
        }
    }
    fn get(&self, s: usize) -> (&[u8], &[u8]) {
        let span = self.rows[s];
        let n = span.len.saturating_sub(W);
        (
            &self.heads[s][..span.len.min(W)],
            &self.tail[span.start..span.start + n],
        )
    }
    fn compact(&mut self) {
        let mut tail = Vec::with_capacity(self.live_tail);
        for s in 0..SLOTS {
            if self.used & (1u64 << s) == 0 {
                continue;
            }
            let span = &mut self.rows[s];
            let n = span.len.saturating_sub(W);
            let start = tail.len();
            tail.extend_from_slice(&self.tail[span.start..span.start + n]);
            span.start = start;
        }
        self.tail = tail;
    }
    fn set_parts(&mut self, s: usize, head: &[u8], a: &[u8], b: &[u8]) {
        assert!(head.len() <= W && (head.len() == W || (a.is_empty() && b.is_empty())));
        let size = a.len() + b.len();
        let old = self.rows[s];
        let n = old.len.saturating_sub(W);
        self.heads[s][..head.len()].copy_from_slice(head);
        self.live_tail = self.live_tail - n + size;
        let start = if n == size {
            self.tail[old.start..old.start + a.len()].copy_from_slice(a);
            self.tail[old.start + a.len()..old.start + n].copy_from_slice(b);
            old.start
        } else {
            let start = self.tail.len();
            self.tail.extend_from_slice(a);
            self.tail.extend_from_slice(b);
            start
        };
        self.rows[s] = Span {
            start,
            len: head.len() + size,
        };
        self.used |= 1u64 << s;
        if self.tail.len().saturating_sub(self.live_tail) > self.live_tail.max(4096) {
            self.compact();
        }
    }
    fn remove(&mut self, s: usize) {
        self.live_tail -= self.rows[s].len.saturating_sub(W);
        self.rows[s] = Span::default();
        self.used &= !(1u64 << s);
        if self.used != 0
            && self.tail.len().saturating_sub(self.live_tail) > self.live_tail.max(4096)
        {
            self.compact();
        }
    }
}
struct Position<const I: usize> {
    key: Box<[u8]>,
    address: usize,
    head: [u8; I],
}
impl<const I: usize> Position<I> {
    fn address(id: usize, length: usize) -> usize {
        if I == 0 {
            id
        } else {
            id.checked_mul(128).unwrap() | length
        }
    }
    fn id(&self) -> usize {
        if I == 0 {
            self.address
        } else {
            self.address >> 7
        }
    }
    fn field(&self) -> &[u8] {
        &self.head[..(self.address & 127)]
    }
    fn new(key: &[u8], id: usize, head: &[u8]) -> Self {
        let mut out = Self {
            key: key.into(),
            address: Self::address(id, 0),
            head: [0; I],
        };
        out.set_head(head);
        out
    }
    fn set_head(&mut self, value: &[u8]) {
        if I != 0 {
            self.head[..value.len()].copy_from_slice(value);
            self.address = Self::address(self.id(), value.len());
        }
    }
}
struct Shard<const W: usize, const I: usize> {
    index: HashTable<Position<I>>,
    pages: Vec<Option<Box<Page<W>>>>,
    free: Vec<usize>,
    next: usize,
}
impl<const W: usize, const I: usize> Shard<W, I> {
    fn page_mut(&mut self, id: usize) -> &mut Page<W> {
        self.pages[id / SLOTS].as_deref_mut().unwrap()
    }
    fn drop_slot(&mut self, id: usize) {
        let p = self.page_mut(id);
        p.remove(id % SLOTS);
        if p.used == 0 {
            self.pages[id / SLOTS] = None;
        }
        self.free.push(id);
    }
}
pub struct Pages<const W: usize, const I: usize = 0> {
    hash: RandomState,
    shards: Box<[RwLock<Shard<W, I>>]>,
}
impl<const W: usize, const I: usize> Pages<W, I> {
    pub fn new(count: usize) -> Self {
        assert!(count.is_power_of_two() && (W == 0 || I == 0) && I < 128);
        Self {
            hash: RandomState::new(),
            shards: (0..count)
                .map(|_| {
                    RwLock::new(Shard {
                        index: HashTable::new(),
                        pages: Vec::new(),
                        free: Vec::new(),
                        next: 0,
                    })
                })
                .collect(),
        }
    }
    fn route(&self, key: &[u8]) -> (u64, &RwLock<Shard<W, I>>) {
        let h = self.hash.hash_one(key);
        (
            h,
            &self.shards[(h >> 32) as usize & (self.shards.len() - 1)],
        )
    }
    #[cfg(test)]
    pub fn set(&self, key: &[u8], wire: &[u8]) {
        let (head, tail) = wire.split_at(wire.len().min(W.max(I)));
        self.set_parts(key, head, tail, &[]);
    }
    pub fn set_parts(&self, key: &[u8], head: &[u8], a: &[u8], b: &[u8]) {
        let (hash, shard) = self.route(key);
        let mut shard = shard.write();
        let id = if let Some(pos) = shard.index.find_mut(hash, |p| p.key.as_ref() == key) {
            pos.set_head(head);
            pos.id()
        } else {
            let id = shard.free.pop().unwrap_or_else(|| {
                let id = shard.next;
                shard.next += 1;
                id
            });
            if id / SLOTS == shard.pages.len() {
                shard.pages.push(None);
            }
            shard.pages[id / SLOTS].get_or_insert_with(|| Box::new(Page::new()));
            shard
                .index
                .insert_unique(hash, Position::new(key, id, head), |p| {
                    self.hash.hash_one(&*p.key)
                });
            id
        };
        shard
            .page_mut(id)
            .set_parts(id % SLOTS, if I == 0 { head } else { &[] }, a, b);
    }
    pub fn project<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        let (h, shard) = self.route(key);
        let shard = shard.read();
        f(shard.index.find(h, |p| p.key.as_ref() == key).map(|p| {
            if I != 0 {
                return p.field();
            }
            let page = shard.pages[p.id() / SLOTS].as_ref().unwrap();
            let s = p.id() % SLOTS;
            &page.heads[s][..W.min(page.rows[s].len)]
        }))
    }
    pub fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<(&[u8], &[u8])>) -> R) -> R {
        let (h, shard) = self.route(key);
        let shard = shard.read();
        f(shard.index.find(h, |p| p.key.as_ref() == key).map(|p| {
            let (head, tail) = shard.pages[p.id() / SLOTS]
                .as_ref()
                .unwrap()
                .get(p.id() % SLOTS);
            (if I == 0 { head } else { p.field() }, tail)
        }))
    }
    pub fn remove(&self, key: &[u8], take: bool) -> Option<Vec<u8>> {
        let (h, shard) = self.route(key);
        let mut shard = shard.write();
        let (position, _) = shard
            .index
            .find_entry(h, |p| p.key.as_ref() == key)
            .ok()?
            .remove();
        let id = position.id();
        let out = take.then(|| {
            let (a, b) = shard.page_mut(id).get(id % SLOTS);
            [if I == 0 { a } else { position.field() }, b].concat()
        });
        shard.drop_slot(id);
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arbitrary_bytes_and_resize_then_slot_reuse() {
        for_width::<0, 0>();
        for_width::<1, 0>();
        for_width::<0, 1>();
        for_width::<12, 0>();
        for_width::<0, 12>();
        for_width::<47, 0>();
        for_width::<0, 47>();
    }
    fn for_width<const W: usize, const I: usize>() {
        let db = Pages::<W, I>::new(1);
        let mut model = std::collections::HashMap::new();
        for round in 0..16 {
            for k in 0..137_u64 {
                let key = k.to_le_bytes();
                let len = [0, 1, 7, 12, 13, 211, 8191][(round + k as usize) % 7];
                let v = vec![(k as usize ^ round) as u8; len];
                db.set(&key, &v);
                model.insert(k, v);
            }
            for k in (0..137u64).step_by(3) {
                assert_eq!(db.remove(&k.to_le_bytes(), true), model.remove(&k));
            }
            for k in 0..137u64 {
                assert_eq!(
                    db.read(&k.to_le_bytes(), |r| r.map(|(a, b)| [a, b].concat())),
                    model.get(&k).cloned()
                );
            }
        }
    }
}
