//! Experimental raw-key page representation. Its semantic scope is point operations.
use ahash::RandomState;
use parking_lot::RwLock;
use std::{borrow::Cow, collections::HashMap, hash::BuildHasher, time::Instant};

enum Data {
    Word([u8; 8]),
    Bytes(Vec<u8>),
}

impl Data {
    fn new(bytes: Cow<'_, [u8]>) -> Self {
        match bytes.as_ref().try_into() {
            Ok(word) => Self::Word(word),
            Err(_) => Self::Bytes(bytes.into_owned()),
        }
    }

    fn bytes(&self) -> &[u8] {
        match self {
            Self::Word(word) => word,
            Self::Bytes(bytes) => bytes,
        }
    }

    fn owned(self) -> Vec<u8> {
        match self {
            Self::Word(word) => word.to_vec(),
            Self::Bytes(bytes) => bytes,
        }
    }
}

struct Page {
    words: [[u8; 8]; 256],
    present: [u64; 4],
    variable: HashMap<u8, Vec<u8>>,
    len: usize,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            words: [[0; 8]; 256],
            present: [0; 4],
            variable: HashMap::new(),
            len: 0,
        }
    }
}
impl Page {
    fn read(&self, offset: u8) -> Option<&[u8]> {
        let i = usize::from(offset);
        if self.present[i / 64] & (1 << (i % 64)) != 0 {
            Some(&self.words[i])
        } else {
            self.variable.get(&offset).map(Vec::as_slice)
        }
    }

    fn set(&mut self, offset: u8, input: Data) {
        let i = usize::from(offset);
        let mask = 1 << (i % 64);
        let word = &mut self.present[i / 64];
        let existed = *word & mask != 0;
        match input {
            Data::Word(bytes) => {
                self.words[i] = bytes;
                *word |= mask;
                self.len += usize::from(!existed && self.variable.remove(&offset).is_none());
            }
            Data::Bytes(bytes) => {
                *word &= !mask;
                let old = self.variable.insert(offset, bytes);
                self.len += usize::from(!existed && old.is_none());
            }
        }
    }

    fn take(&mut self, offset: u8) -> Option<Data> {
        let i = usize::from(offset);
        let mask = 1 << (i % 64);
        let removed = if self.present[i / 64] & mask != 0 {
            self.present[i / 64] &= !mask;
            Some(Data::Word(self.words[i]))
        } else {
            self.variable.remove(&offset).map(Data::Bytes)
        };
        self.len -= usize::from(removed.is_some());
        removed
    }
}

enum Leaf {
    One(u8, Data),
    Few(Vec<(u8, Data)>),
    Full(Box<Page>),
}

impl Leaf {
    fn read(&self, k: u8) -> Option<&[u8]> {
        match self {
            Self::One(off, v) => (*off == k).then(|| v.bytes()),
            Self::Few(vs) => vs.iter().find(|(off, _)| *off == k).map(|p| p.1.bytes()),
            Self::Full(page) => page.read(k),
        }
    }

    fn set(&mut self, k: u8, v: Data) {
        match self {
            Self::One(off, old) if *off == k => *old = v,
            Self::One(..) => {
                let Self::One(off, old) = std::mem::replace(self, Self::Few(Vec::new())) else {
                    unreachable!()
                };
                *self = Self::Few(vec![(off, old), (k, v)]);
            }
            Self::Few(vs) => {
                if let Some((_, old)) = vs.iter_mut().find(|(off, _)| *off == k) {
                    *old = v;
                } else if vs.len() == 31 {
                    let mut page = Box::<Page>::default();
                    for (off, old) in vs.drain(..) {
                        page.set(off, old);
                    }
                    page.set(k, v);
                    *self = Self::Full(page);
                } else {
                    vs.push((k, v));
                }
            }
            Self::Full(p) => p.set(k, v),
        }
    }

    // Caller removes the group after its last entry is consumed.
    fn take(&mut self, k: u8) -> Option<Data> {
        match self {
            Self::One(off, _) if *off == k => {
                let Self::One(_, old) = std::mem::replace(self, Self::Few(Vec::new())) else {
                    unreachable!()
                };
                Some(old)
            }
            Self::One(..) => None,
            Self::Few(vs) => {
                let i = vs.iter().position(|(off, _)| *off == k)?;
                let (_, old) = vs.swap_remove(i);
                if vs.len() == 1 {
                    let (off, v) = vs.pop().unwrap();
                    *self = Self::One(off, v);
                }
                Some(old)
            }
            Self::Full(p) => {
                let removed = p.take(k)?;
                if p.len == 8 {
                    let mut rest = Vec::with_capacity(8);
                    for off in 0..=255 {
                        if let Some(v) = p.take(off) {
                            rest.push((off, v));
                        }
                    }
                    *self = Self::Few(rest);
                }
                Some(removed)
            }
        }
    }
}

#[derive(Default)]
struct Shard {
    groups: HashMap<u64, Leaf, RandomState>,
    other: HashMap<Vec<u8>, Data, RandomState>,
    expiry: HashMap<Vec<u8>, Instant, RandomState>,
}

pub struct Pages {
    shards: Vec<RwLock<Shard>>,
    hash: RandomState,
}
impl Pages {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two());
        Self {
            shards: (0..n).map(|_| RwLock::new(Shard::default())).collect(),
            hash: RandomState::new(),
        }
    }

    fn route(&self, k: &[u8]) -> (&RwLock<Shard>, Option<(u64, u8)>) {
        let group = <[u8; 8]>::try_from(k)
            .ok()
            .map(|b| (u64::from_le_bytes(b) >> 8, b[0]));
        let h = group.map_or_else(|| self.hash.hash_one(k), |(p, _)| self.hash.hash_one(p));
        (&self.shards[h as usize & (self.shards.len() - 1)], group)
    }

    pub fn put(&self, k: &[u8], v: Cow<'_, [u8]>, at: Option<Instant>) {
        let (lock, group) = self.route(k);
        let v = Data::new(v);
        let mut s = lock.write();
        if let Some(at) = at {
            s.expiry.insert(k.to_vec(), at);
        } else if !s.expiry.is_empty() {
            s.expiry.remove(k);
        }
        if let Some((prefix, off)) = group {
            use std::collections::hash_map::Entry;
            match s.groups.entry(prefix) {
                Entry::Vacant(slot) => {
                    slot.insert(Leaf::One(off, v));
                }
                Entry::Occupied(mut slot) => slot.get_mut().set(off, v),
            }
        } else {
            s.other.insert(k.to_vec(), v);
        }
    }

    pub fn read<R>(&self, k: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        let (lock, group) = self.route(k);
        let s = lock.read();
        if !s.expiry.is_empty() && s.expiry.get(k).is_some_and(|at| *at <= Instant::now()) {
            return f(None);
        }
        f(match group {
            Some((p, off)) => s.groups.get(&p).and_then(|g| g.read(off)),
            None => s.other.get(k).map(Data::bytes),
        })
    }

    pub fn take(&self, k: &[u8]) -> Option<Vec<u8>> {
        let (lock, group) = self.route(k);
        let mut s = lock.write();
        let expired =
            !s.expiry.is_empty() && s.expiry.remove(k).is_some_and(|at| at <= Instant::now());
        let old = match group {
            Some((p, off)) => {
                let leaf = s.groups.get_mut(&p)?;
                let old = leaf.take(off);
                if matches!(leaf,Leaf::Few(vs) if vs.is_empty()) {
                    s.groups.remove(&p);
                }
                old
            }
            None => s.other.remove(k),
        };
        drop(s);
        old.filter(|_| !expired).map(Data::owned)
    }
}
