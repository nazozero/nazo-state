//! A sorted byte dictionary with independently owned values and optional leaf-local key factoring.
use std::{
    collections::BTreeMap,
    ops::Bound::{Excluded, Included, Unbounded},
};

type Value = Box<[u8]>;
fn common(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

#[derive(Default)]
struct Leaf {
    prefix: Vec<u8>,
    suffixes: Vec<u8>,
    ends: Vec<usize>,
    values: Vec<Value>,
}
impl Leaf {
    fn start(&self, i: usize) -> usize {
        if i == 0 { 0 } else { self.ends[i - 1] }
    }
    fn suffix(&self, i: usize) -> &[u8] {
        &self.suffixes[self.start(i)..self.ends[i]]
    }
    fn locate(&self, k: &[u8]) -> Result<usize, usize> {
        let Some(rest) = k.strip_prefix(self.prefix.as_slice()) else {
            return Err(if k < self.prefix.as_slice() {
                0
            } else {
                self.ends.len()
            });
        };
        let mut lo = 0;
        let mut hi = self.ends.len();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.suffix(mid).cmp(rest) {
                std::cmp::Ordering::Equal => return Ok(mid),
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        Err(lo)
    }
    // Shrinking the common prefix expands each suffix, right to left without a second page.
    fn admit(&mut self, k: &[u8]) {
        let keep = common(k, &self.prefix);
        let extra = &self.prefix[keep..];
        if extra.is_empty() {
            return;
        }
        let n = self.ends.len();
        self.suffixes
            .resize(self.suffixes.len() + extra.len() * n, 0);
        for i in (0..n).rev() {
            let start = self.start(i);
            let dest = start + extra.len() * i;
            self.suffixes
                .copy_within(start..self.ends[i], dest + extra.len());
            self.suffixes[dest..dest + extra.len()].copy_from_slice(extra);
            self.ends[i] += extra.len() * (i + 1);
        }
        self.prefix.truncate(keep);
    }
    fn factor(&mut self) {
        if self.ends.is_empty() {
            return;
        }
        let added = common(self.suffix(0), self.suffix(self.ends.len() - 1));
        if added == 0 {
            return;
        }
        self.prefix.extend_from_slice(&self.suffixes[..added]);
        let mut start = 0;
        for (i, end) in self.ends.iter_mut().enumerate() {
            self.suffixes
                .copy_within(start + added..*end, start - added * i);
            start = *end;
            *end -= added * (i + 1);
        }
        self.suffixes
            .truncate(self.ends.last().copied().unwrap_or(0));
    }
    fn put<const FACTOR: bool>(&mut self, k: &[u8], v: Value) {
        let i = match self.locate(k) {
            Ok(i) => {
                self.values[i] = v;
                return;
            }
            Err(i) => i,
        };
        if FACTOR {
            if self.ends.is_empty() {
                self.prefix = k.to_vec();
            } else {
                self.admit(k);
            }
        }
        let tail = &k[self.prefix.len()..];
        let start = self.start(i);
        let old_len = self.suffixes.len();
        self.suffixes.resize(old_len + tail.len(), 0);
        self.suffixes
            .copy_within(start..old_len, start + tail.len());
        self.suffixes[start..start + tail.len()].copy_from_slice(tail);
        for end in &mut self.ends[i..] {
            *end += tail.len();
        }
        self.ends.insert(i, start + tail.len());
        self.values.insert(i, v);
    }
    fn remove(&mut self, k: &[u8]) -> Option<Value> {
        let i = self.locate(k).ok()?;
        let start = self.start(i);
        let end = self.ends.remove(i);
        self.suffixes.drain(start..end);
        for x in &mut self.ends[i..] {
            *x -= end - start;
        }
        Some(self.values.remove(i))
    }
    fn split<const FACTOR: bool>(&mut self) -> (Vec<u8>, Self) {
        let at = self.ends.len() / 2;
        let delim = common(self.suffix(at - 1), self.suffix(at)) + 1;
        let fence = [&self.prefix, &self.suffix(at)[..delim]].concat();
        let base = self.start(at);
        let mut right = Self {
            prefix: self.prefix.clone(),
            suffixes: self.suffixes.split_off(base),
            ends: self.ends.split_off(at),
            values: self.values.split_off(at),
        };
        for end in &mut right.ends {
            *end -= base;
        }
        if FACTOR {
            self.factor();
            right.factor();
        }
        // Apply identical capacity policy to both leaf layouts.
        self.suffixes.shrink_to_fit();
        right.suffixes.shrink_to_fit();
        (fence, right)
    }
    fn append<const FACTOR: bool>(&mut self, mut right: Self) {
        if self.ends.is_empty() {
            *self = right;
            return;
        }
        if right.ends.is_empty() {
            return;
        }
        if FACTOR {
            let keep = common(&self.prefix, &right.prefix);
            self.admit(&right.prefix[..keep]);
            right.admit(&self.prefix);
        }
        let base = self.suffixes.len();
        self.suffixes.append(&mut right.suffixes);
        self.ends.extend(right.ends.into_iter().map(|x| x + base));
        self.values.append(&mut right.values);
    }
}

// Extra suffix bytes needed if two prefix quotients share one page. A separate
// page duplicates their common bytes and requires a fence plus a descriptor.
fn pays_for_separator(
    nl: usize,
    pl: usize,
    nr: usize,
    pr: usize,
    common: usize,
    fence: usize,
) -> bool {
    let gross = nl
        .saturating_sub(1)
        .saturating_mul(pl - common)
        .saturating_add(nr.saturating_sub(1).saturating_mul(pr - common));
    gross
        > common
            .saturating_add(fence)
            .saturating_add(size_of::<Leaf>() + size_of::<Vec<u8>>())
}

pub struct Pages<const FACTOR: bool, const BYTE_CUT: bool = false> {
    dir: BTreeMap<Vec<u8>, Leaf>,
    cap: usize,
}
impl<const F: bool, const CUT: bool> Pages<F, CUT> {
    pub fn new(cap: usize) -> Self {
        assert!(cap >= 4);
        Self {
            dir: BTreeMap::from([(vec![], Leaf::default())]),
            cap,
        }
    }
    pub fn get(&self, k: &[u8]) -> Option<&[u8]> {
        let p = self
            .dir
            .range::<[u8], _>((Unbounded, Included(k)))
            .next_back()?
            .1;
        p.locate(k).ok().map(|i| p.values[i].as_ref())
    }
    pub fn put(&mut self, k: &[u8], v: Value) {
        let p = self
            .dir
            .range_mut::<[u8], _>((Unbounded, Included(k)))
            .next_back()
            .unwrap()
            .1;
        if CUT && p.ends.len() > 1 && !k.starts_with(&p.prefix) {
            let shared = common(k, &p.prefix);
            if pays_for_separator(p.ends.len(), p.prefix.len(), 1, k.len(), shared, shared + 1) {
                let mut singleton = Leaf::default();
                singleton.put::<F>(k, v);
                let (fence, right) = if k < p.prefix.as_slice() {
                    let fence = p.prefix[..shared + 1].to_vec();
                    (fence, std::mem::replace(p, singleton))
                } else {
                    (k[..shared + 1].to_vec(), singleton)
                };
                assert!(self.dir.insert(fence, right).is_none());
                return;
            }
        }
        p.put::<F>(k, v);
        if p.ends.len() > self.cap {
            let (fence, right) = p.split::<F>();
            assert!(self.dir.insert(fence, right).is_none());
        }
    }
    pub fn remove(&mut self, k: &[u8]) -> Option<Value> {
        let (fence, p) = self
            .dir
            .range_mut::<[u8], _>((Unbounded, Included(k)))
            .next_back()?;
        let value = p.remove(k)?;
        let n = p.ends.len();
        if n >= self.cap / 4 {
            return Some(value);
        }
        let current = fence.clone();
        let neighbor = self
            .dir
            .range::<[u8], _>((Excluded(current.as_slice()), Unbounded))
            .next()
            .or_else(|| {
                self.dir
                    .range::<[u8], _>((Unbounded, Excluded(current.as_slice())))
                    .next_back()
            });
        if let Some((other, page)) = neighbor
            && n + page.ends.len() <= self.cap
        {
            if CUT && n > 0 && !page.ends.is_empty() {
                let p = &self.dir[&current];
                let shared = common(&p.prefix, &page.prefix);
                let fence = if current.as_slice() < other.as_slice() {
                    other.len()
                } else {
                    current.len()
                };
                if pays_for_separator(
                    n,
                    p.prefix.len(),
                    page.ends.len(),
                    page.prefix.len(),
                    shared,
                    fence,
                ) {
                    return Some(value);
                }
            }
            let other = other.clone();
            let (left, right) = if current < other {
                (current, other)
            } else {
                (other, current)
            };
            let right_page = self.dir.remove(&right).unwrap();
            self.dir.get_mut(&left).unwrap().append::<F>(right_page);
        }
        Some(value)
    }
    pub fn key_storage(&self) -> (usize, usize, usize) {
        let len = self
            .dir
            .iter()
            .map(|(k, l)| k.len() + l.prefix.len() + l.suffixes.len())
            .sum();
        let allocated = self
            .dir
            .iter()
            .map(|(k, l)| k.capacity() + l.prefix.capacity() + l.suffixes.capacity())
            .sum();
        (len, allocated, self.dir.len())
    }
}
