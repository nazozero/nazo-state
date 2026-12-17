//! Two orderings share one dense arena. Each subtree caches its row count
//! and allocated bytes. Moving the final row into a hole renumbers only
//! that member in each ordering; a split moves ids, never member bytes.
use std::cmp::Ordering;
type Link = Option<Box<Node>>;

// A run costs no heap allocation. Bulk loading creates ordered member ids,
// and append-only portions of either directory can keep that representation.
// An out-of-order edit expands just the affected block.
pub(crate) enum Ids {
    Run(std::ops::Range<u32>),
    Explicit(Vec<u32>),
}
impl Default for Ids {
    fn default() -> Self {
        Self::Run(0..0)
    }
}
impl Ids {
    #[inline]
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Run(r) => r.len(),
            Self::Explicit(v) => v.len(),
        }
    }
    #[inline]
    pub(crate) fn at(&self, i: usize) -> u32 {
        match self {
            Self::Run(r) => r.start + i as u32,
            Self::Explicit(v) => v[i],
        }
    }
    fn capacity(&self) -> usize {
        match self {
            Self::Run(_) => 0,
            Self::Explicit(v) => v.capacity(),
        }
    }
    fn expand(&mut self) -> &mut Vec<u32> {
        if let Self::Run(r) = self {
            *self = Self::Explicit(r.clone().collect());
        }
        let Self::Explicit(v) = self else {
            unreachable!()
        };
        v
    }
    fn insert(&mut self, i: usize, id: u32) {
        if let Self::Run(r) = self {
            if r.start == r.end {
                *r = id..id + 1;
                return;
            }
            if i == r.len() && r.end == id {
                r.end += 1;
                return;
            }
            if i == 0 && id + 1 == r.start {
                r.start = id;
                return;
            }
        }
        let v = self.expand();
        if v.len() == v.capacity() {
            v.reserve_exact(8)
        }
        v.insert(i, id)
    }
    fn split_off(&mut self, at: usize) -> Self {
        match self {
            Self::Run(r) => {
                let end = r.end;
                r.end = r.start + at as u32;
                Self::Run(r.end..end)
            }
            Self::Explicit(v) => {
                let tail = v.split_off(at);
                v.shrink_to(at + 8);
                Self::Explicit(tail)
            }
        }
    }
    fn remove(&mut self, i: usize) {
        if let Self::Run(r) = self {
            if i == 0 {
                r.start += 1;
                return;
            }
            if i + 1 == r.len() {
                r.end -= 1;
                return;
            }
        }
        let v = self.expand();
        v.remove(i);
        if !v.is_empty() && v.len() * 4 < v.capacity() && v.capacity() > 16 {
            v.shrink_to(v.len() * 2);
        }
    }
}

#[derive(Default)]
struct Node {
    left: Link,
    right: Link,
    rows: Ids,
    size: usize,
    height: i16,
    allocated: usize,
}
fn len(t: &Link) -> usize {
    t.as_ref().map_or(0, |x| x.size)
}
fn height(t: &Link) -> i16 {
    t.as_ref().map_or(0, |x| x.height)
}
fn mem(x: &Link) -> usize {
    x.as_ref().map_or(0, |x| x.allocated)
}
fn fix(n: &mut Node) {
    n.allocated = size_of::<Node>() + n.rows.capacity() * 4 + mem(&n.left) + mem(&n.right);
    n.height = height(&n.left).max(height(&n.right)) + 1;
    n.size = len(&n.left) + len(&n.right) + n.rows.len();
}
fn left(root: &mut Link) {
    let mut a = root.take().unwrap();
    let mut b = a.right.take().unwrap();
    a.right = b.left.take();
    fix(&mut a);
    b.left = Some(a);
    fix(&mut b);
    *root = Some(b);
}
fn right(root: &mut Link) {
    let mut a = root.take().unwrap();
    let mut b = a.left.take().unwrap();
    a.left = b.right.take();
    fix(&mut a);
    b.right = Some(a);
    fix(&mut b);
    *root = Some(b);
}
fn balance(root: &mut Link) {
    let n = root.as_mut().unwrap();
    fix(n);
    let d = height(&n.left) - height(&n.right);
    if d > 1 {
        let x = n.left.as_ref().unwrap();
        if height(&x.left) < height(&x.right) {
            left(&mut n.left);
        }
        right(root);
    } else if d < -1 {
        let x = n.right.as_ref().unwrap();
        if height(&x.left) > height(&x.right) {
            right(&mut n.right);
        }
        left(root);
    }
}
fn push_front(t: &mut Link, v: Ids) {
    if let Some(x) = t {
        push_front(&mut x.left, v);
        balance(t);
    } else {
        *t = Some(Box::new(Node {
            allocated: size_of::<Node>() + v.capacity() * 4,
            size: v.len(),
            rows: v,
            height: 1,
            ..Node::default()
        }));
    }
}
fn pop_front(t: &mut Link) -> Ids {
    let n = t.as_mut().unwrap();
    if n.left.is_some() {
        let v = pop_front(&mut n.left);
        balance(t);
        v
    } else {
        let n = t.take().unwrap();
        *t = n.right;
        n.rows
    }
}
fn insert<const B: usize>(t: &mut Link, i: usize, id: u32) {
    let Some(x) = t else {
        push_front(t, Ids::Run(id..id + 1));
        return;
    };
    let l = len(&x.left);
    let end = l + x.rows.len();
    if i < l {
        insert::<B>(&mut x.left, i, id);
    } else if i > end {
        insert::<B>(&mut x.right, i - end, id);
    } else {
        if x.rows.len() == B && i == end && x.right.is_none() {
            push_front(&mut x.right, Ids::Run(id..id + 1));
        } else if x.rows.len() == B {
            let mut tail = x.rows.split_off(B / 2);

            if i - l < B / 2 {
                x.rows.insert(i - l, id)
            } else {
                tail.insert(i - l - B / 2, id)
            }
            push_front(&mut x.right, tail);
        } else {
            x.rows.insert(i - l, id);
        }
    }
    balance(t);
}
fn remove(t: &mut Link, i: usize) {
    let x = t.as_mut().unwrap();
    let l = len(&x.left);
    let end = l + x.rows.len();
    if i < l {
        remove(&mut x.left, i);
    } else if i >= end {
        remove(&mut x.right, i - end);
    } else {
        x.rows.remove(i - l);
        if x.rows.len() == 0 {
            if x.right.is_none() {
                *t = x.left.take();
                return;
            }
            x.rows = pop_front(&mut x.right);
        }
    }
    balance(t);
}
fn block(t: &Link, mut i: usize) -> (usize, &Ids) {
    let index = i;
    let mut p = t.as_ref().unwrap();
    loop {
        let l = len(&p.left);
        if i < l {
            p = p.left.as_ref().unwrap();
        } else if i < l + p.rows.len() {
            return (index - (i - l), &p.rows);
        } else {
            i -= l + p.rows.len();
            p = p.right.as_ref().unwrap();
        }
    }
}
fn rank(t: &Link, cmp: impl Fn(u32) -> Ordering) -> usize {
    let mut i = 0;
    let mut x = t.as_ref();
    while let Some(n) = x {
        if cmp(n.rows.at(0)).is_gt() {
            x = n.left.as_ref();
            continue;
        }
        i += len(&n.left);
        if !cmp(n.rows.at(n.rows.len() - 1)).is_lt() {
            // Each member occurs exactly once. A successful probe needs
            // neither the rest of a lower-bound search nor a second lookup.
            let (mut lo, mut hi) = (0, n.rows.len());
            while lo < hi {
                let mid = lo.midpoint(hi);
                match cmp(n.rows.at(mid)) {
                    Ordering::Less => lo = mid + 1,
                    Ordering::Greater => hi = mid,
                    Ordering::Equal => return i + mid,
                }
            }
            return i + lo;
        }
        i += n.rows.len();
        x = n.right.as_ref();
    }
    i
}
fn rename(tree: &mut Link, r: usize, id: u32) {
    let n = tree.as_mut().unwrap();
    let l = len(&n.left);
    if r < l {
        rename(&mut n.left, r, id)
    } else if r < l + n.rows.len() {
        n.rows.expand()[r - l] = id
    } else {
        rename(&mut n.right, r - l - n.rows.len(), id)
    }
    fix(n);
}
const LIMIT: usize = 256;
fn prefix(k: &[u8]) -> u64 {
    if let Some(b) = k.first_chunk() {
        return u64::from_be_bytes(*b);
    }
    let mut b = [0; 8];
    b[..k.len()].copy_from_slice(k);
    u64::from_be_bytes(b)
}
// Equal-sized rows are addressed by multiplication. Mixed pages only
// need offsets within a single page, never offsets into the entire set.
enum Layout {
    Fixed(usize),
    Small(Box<[u16; LIMIT]>),
    Large(Box<[usize; LIMIT]>),
}
struct Page {
    data: Vec<u8>,
    layout: Layout,
    count: usize,
}
impl Default for Page {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            layout: Layout::Fixed(0),
            count: 0,
        }
    }
}
impl Page {
    fn bytes(&self) -> usize {
        self.data.capacity()
            + match self.layout {
                Layout::Fixed(_) => 0,
                Layout::Small(_) => size_of::<[u16; LIMIT]>(),
                Layout::Large(_) => size_of::<[usize; LIMIT]>(),
            }
    }
    #[inline]
    fn start(&self, i: usize) -> usize {
        if i == 0 {
            return 0;
        }
        match &self.layout {
            Layout::Fixed(w) => w * i,
            Layout::Small(v) => v[i - 1] as usize,
            Layout::Large(v) => v[i - 1],
        }
    }
    fn resize_slot(&mut self, i: usize, previous: usize, width: usize) {
        if matches!(self.layout, Layout::Fixed(w) if w==width) {
            return;
        }
        let total = self.data.len() - previous + width;
        if total.max(self.data.len()) > u16::MAX as usize
            && !matches!(self.layout, Layout::Large(_))
        {
            let mut v = Box::new([0; LIMIT]);
            for (j, b) in v.iter_mut().take(self.count).enumerate() {
                *b = self.start(j + 1)
            }
            self.layout = Layout::Large(v);
        } else if let Layout::Fixed(w) = self.layout {
            let mut v = Box::new([0; LIMIT]);
            for (j, b) in v.iter_mut().take(self.count).enumerate() {
                *b = ((j + 1) * w) as u16
            }
            self.layout = Layout::Small(v);
        }
        match &mut self.layout {
            Layout::Fixed(_) => unreachable!(),
            Layout::Small(v) => {
                if i == self.count {
                    v[i] = total as u16
                } else {
                    for p in &mut v[i..self.count] {
                        *p = (*p as usize - previous + width) as u16
                    }
                }
            }
            Layout::Large(v) => {
                if i == self.count {
                    v[i] = total
                } else {
                    for p in &mut v[i..self.count] {
                        *p = *p - previous + width
                    }
                }
            }
        }
    }
    fn entry(&self, i: usize) -> (&[u8], f64) {
        let row = &self.data[self.start(i)..self.start(i + 1)];
        let (score, k) = row.split_first_chunk().unwrap();
        (k, f64::from_le_bytes(*score))
    }
    fn add(&mut self, k: &[u8], s: f64) {
        let n = self.count;
        let w = k.len() + 8;
        if n == 0 {
            self.layout = Layout::Fixed(w);
            if self.data.capacity() == 0 {
                self.data.reserve_exact((LIMIT * w).min(4096))
            }
        } else {
            self.resize_slot(n, 0, w)
        }
        if self.data.len() + w > self.data.capacity() {
            self.data.reserve_exact(w.max(128))
        }
        self.data.extend_from_slice(&s.to_le_bytes());
        self.data.extend_from_slice(k);

        self.count += 1;
    }
    fn remove(&mut self, i: usize) {
        self.count -= 1;
        let b = self.start(i);
        self.data.truncate(b);
    }
    fn replace(&mut self, i: usize, k: &[u8], s: f64) {
        let a = self.start(i);
        let b = self.start(i + 1);
        let w = k.len() + 8;
        if b - a != w {
            self.resize_slot(i, b - a, w);
            // A swap removal can grow a full page by just one byte. Keep the
            // same bounded reserve as appends instead of doubling the page.
            if w > b - a && self.data.capacity() - self.data.len() < w - (b - a) {
                self.data.reserve_exact((w - (b - a)).max(128));
            }
            self.data.splice(a + 8..b, k.iter().copied());
            if self.data.capacity() > self.data.len() * 2 + 256 {
                self.data.shrink_to_fit()
            }
        } else {
            self.data[a + 8..b].copy_from_slice(k)
        }
        self.data[a..a + 8].copy_from_slice(&s.to_le_bytes());
    }
}
pub(super) struct Ranks<const B: usize> {
    tree: Link,
    names: Link,
    pages: Vec<Page>,
    allocated: usize,
    pub(super) width: usize,
}
impl<const B: usize> Ranks<B> {
    pub(super) fn with_capacity(n: usize) -> Self {
        Self {
            tree: None,
            names: None,
            pages: Vec::with_capacity(n.div_ceil(LIMIT)),
            allocated: 0,
            width: 0,
        }
    }
    pub(super) fn len(&self) -> usize {
        len(&self.tree)
    }
    pub(super) fn bytes(&self) -> usize {
        mem(&self.tree)
            + mem(&self.names)
            + self.allocated
            + self.pages.capacity() * size_of::<Page>()
    }
    pub(super) fn entry(&self, id: u32) -> (&[u8], f64) {
        self.pages[id as usize / LIMIT].entry(id as usize % LIMIT)
    }
    pub(super) fn block(&self, i: usize) -> (usize, &Ids) {
        block(&self.tree, i)
    }
    pub(super) fn nth(&self, i: usize) -> (&[u8], f64) {
        let (start, ids) = self.block(i);
        self.entry(ids.at(i - start))
    }
    pub(super) fn rank(&self, k: &[u8], s: f64) -> usize {
        let word = prefix(k);
        rank(&self.tree, |id| {
            let (m, x) = self.entry(id);
            x.total_cmp(&s)
                .then_with(|| prefix(m).cmp(&word).then_with(|| m.cmp(k)))
        })
    }
    pub(super) fn find(&self, k: &[u8]) -> (usize, Option<u32>) {
        let word = prefix(k);
        let mut pos = 0;
        let mut link = self.names.as_ref();
        while let Some(n) = link {
            let cmp = |id| {
                let (m, _) = self.entry(id);
                prefix(m).cmp(&word).then_with(|| m.cmp(k))
            };
            if cmp(n.rows.at(0)).is_gt() {
                link = n.left.as_ref();
                continue;
            }
            pos += len(&n.left);
            if cmp(n.rows.at(n.rows.len() - 1)).is_lt() {
                pos += n.rows.len();
                link = n.right.as_ref();
                continue;
            }
            let (mut a, mut b) = (0, n.rows.len());
            while a < b {
                let i = a.midpoint(b);
                match cmp(n.rows.at(i)) {
                    Ordering::Less => a = i + 1,
                    Ordering::Greater => b = i,
                    Ordering::Equal => return (pos + i, Some(n.rows.at(i))),
                }
            }
            return (pos + a, None);
        }
        (pos, None)
    }
    pub(super) fn score(&self, k: &[u8]) -> Option<f64> {
        self.find(k).1.map(|id| self.entry(id).1)
    }
    pub(super) fn set(&mut self, k: &[u8], s: f64) -> bool {
        debug_assert!(!s.is_nan());
        let s = if s == 0. { 0. } else { s };
        self.put_at(k, s, self.find(k))
    }
    pub(super) fn put_at(&mut self, k: &[u8], s: f64, (pos, id): (usize, Option<u32>)) -> bool {
        if let Some(id) = id {
            let old = self.entry(id).1;
            if old == s {
                return false;
            }
            let r = self.rank(k, old);
            let neighbor = if old < s { r + 1 } else { r.wrapping_sub(1) };
            let to = if neighbor >= self.len() || {
                let (m, x) = self.nth(neighbor);
                if old < s {
                    (s, k) < (x, m)
                } else {
                    (s, k) > (x, m)
                }
            } {
                r
            } else {
                self.rank(k, s)
            };
            let to = to - usize::from(to > r);
            if to != r {
                remove(&mut self.tree, r);
                insert::<B>(&mut self.tree, to, id)
            }
            let g = &mut self.pages[id as usize / LIMIT];
            let a = g.start(id as usize % LIMIT);
            g.data[a..a + 8].copy_from_slice(&s.to_le_bytes());
            return false;
        }
        let r = self.rank(k, s);
        let id = self.len();
        if id.is_multiple_of(LIMIT) {
            self.pages.push(Page::default())
        }
        let g = self.pages.last_mut().unwrap();
        self.allocated -= g.bytes();
        g.add(k, s);
        self.allocated += g.bytes();
        self.width += k.len() + 16;
        insert::<B>(&mut self.names, pos, id as u32);
        insert::<B>(&mut self.tree, r, id as u32);
        true
    }
    pub(super) fn delete(&mut self, k: &[u8]) -> bool {
        let (pos, Some(id)) = self.find(k) else {
            return false;
        };
        self.remove_at(k, pos, id);
        true
    }
    pub(super) fn remove_at(&mut self, k: &[u8], pos: usize, id: u32) {
        let s = self.entry(id).1;
        let r = self.rank(k, s);
        remove(&mut self.names, pos);
        remove(&mut self.tree, r);
        self.width -= k.len() + 16;
        let last = self.len();
        if last != id as usize {
            let (m, s) = self.entry(last as u32);
            let r = self.rank(m, s);
            let (j, _) = self.find(m);
            rename(&mut self.names, j, id);
            rename(&mut self.tree, r, id);
            let (prior, tail) = self.pages.split_last_mut().unwrap();
            let (m, s) = prior.entry(last % LIMIT);
            if let Some(g) = tail.get_mut(id as usize / LIMIT) {
                self.allocated -= g.bytes();
                g.replace(id as usize % LIMIT, m, s);
                self.allocated += g.bytes()
            } else {
                let from = prior.start(last % LIMIT);
                let to = prior.start(id as usize % LIMIT);
                if m.len() + 8 == prior.start(id as usize % LIMIT + 1) - to {
                    prior.data.copy_within(from.., to)
                } else {
                    let k = m.to_vec();
                    self.allocated -= prior.bytes();
                    prior.replace(id as usize % LIMIT, &k, s);
                    self.allocated += prior.bytes()
                }
            }
        }
        let g = self.pages.last_mut().unwrap();
        g.remove(last % LIMIT);
        if g.count != 0 && g.data.capacity() > g.data.len() * 2 + 4096 {
            self.allocated -= g.bytes();
            g.data.shrink_to_fit();
            self.allocated += g.bytes();
        }
        if last.is_multiple_of(LIMIT) {
            self.allocated -= g.bytes();
            self.pages.pop();
            if self.pages.len() * 4 < self.pages.capacity() {
                self.pages.shrink_to_fit()
            }
        }
    }
}
fn walk(tree: &Link, f: &mut impl FnMut(u32) -> std::io::Result<()>) -> std::io::Result<()> {
    if let Some(node) = tree {
        walk(&node.left, f)?;
        for i in 0..node.rows.len() {
            f(node.rows.at(i))?
        }
        walk(&node.right, f)?
    }
    Ok(())
}
fn build<const B: usize>(n: usize, seq: &mut impl Iterator<Item = u32>) -> Link {
    if n == 0 {
        return None;
    }
    let l = (n.div_ceil(B) / 2) * B;
    let left = build::<B>(l, seq);
    let mut rows = Ids::default();
    for (i, id) in seq.take((n - l).min(B)).enumerate() {
        rows.insert(i, id)
    }
    let right = build::<B>(n - l - rows.len(), seq);
    let mut node = Box::new(Node {
        left,
        right,
        rows,
        ..Node::default()
    });
    fix(&mut node);
    Some(node)
}
impl<const B: usize> Ranks<B> {
    pub(super) fn visit(
        &self,
        by_name: bool,
        mut f: impl FnMut(u32) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        walk(if by_name { &self.names } else { &self.tree }, &mut f)
    }
    pub(super) fn from_index(raw: &[u8]) -> Option<Self> {
        if raw.len() < 6 + 96 * 16 {
            return None;
        }
        if raw[..2] == [crate::native::ESC, b'z']
            && (96..128).contains(&u32::from_le_bytes(raw[2..6].try_into().ok()?))
        {
            let rows = crate::native::sorted_set_rows(Some(raw)).ok()?;
            let mut out = Self::with_capacity(rows.len());
            let mut prev = None;
            for (m, s) in rows {
                if s.to_bits() == (-0.0f64).to_bits()
                    || prev.is_some_and(|p| p >= (s, m))
                    || !out.set(m, s)
                {
                    return None;
                }
                prev = Some((s, m))
            }
            return Some(out);
        }
        let idx = crate::native::sorted_set::index::validated(raw)?;
        let n = idx.count();
        let mut out = Self::with_capacity(n);
        for i in 0..n {
            let (m, s) = idx.row(i).ok()?;
            if i.is_multiple_of(LIMIT) {
                let end = (i + LIMIT).min(n);
                let capacity = idx.span(i, end)?;
                out.pages.push(Page {
                    data: Vec::with_capacity(capacity),
                    ..Default::default()
                })
            }
            out.pages.last_mut()?.add(m, s);
        }
        out.allocated = out.pages.iter().map(Page::bytes).sum();
        out.names = build::<B>(n, &mut (0..n as u32));
        out.tree = build::<B>(n, &mut idx.ids());
        out.width = raw.len() - 6;
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn widening_an_offset_does_not_change_other_members_or_ranks() {
        let mut rows = Ranks::<32>::with_capacity(1024);
        let mut keys: Vec<_> = (0..1010u32).map(|k| k.to_be_bytes().to_vec()).collect();
        keys[256].push(0);
        keys[579].resize(65535, 7);
        keys[1009].resize(80000, 1);
        for (i, k) in keys.iter().enumerate() {
            assert!(rows.set(k, i as f64));
        }
        for i in [10, 1009, 579, 256, 0, 1, 2] {
            assert!(rows.delete(&keys[i]));
            assert_eq!(rows.score(&keys[i]), None);
            for j in 0..rows.len() {
                let (member, score) = rows.nth(j);
                assert_eq!(member, keys[score as usize]);
                assert_eq!(rows.rank(member, score), j);
            }
            assert_eq!(
                rows.allocated,
                rows.pages.iter().map(Page::bytes).sum::<usize>()
            );
        }
    }
}
