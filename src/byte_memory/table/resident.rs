use super::*;
use crate::byte_memory::usage::Totals;
use std::{
    ops::{Deref, DerefMut},
    sync::{Arc, OnceLock},
};

// Only long keys have a suffix. Looking up the key must never build the image.
pub(crate) enum Payload<B> {
    Raw(B),
    Native(Box<Container>),
}
pub(crate) enum Container {
    Set(NativeSet),
    Hash(NativeHash),
    Sequence(NativeSequence),
    ZSet(NativeZSet),
}
impl Container {
    fn invalidate(&mut self) -> Option<Box<[u8]>> {
        match self {
            Self::Set(s) => s.invalidate(),
            Self::Hash(s) => s.invalidate(),
            Self::Sequence(s) => s.invalidate(),
            Self::ZSet(s) => s.invalidate(),
        }
    }
    fn encode(&self) -> Box<[u8]> {
        match self {
            Self::Set(s) => s.encode(),
            Self::Hash(s) => s.encode(),
            Self::Sequence(s) => s.encode(),
            Self::ZSet(s) => s.encode(),
        }
    }
    fn image(&self) -> &[u8] {
        match self {
            Self::Set(s) => s.image(),
            Self::Hash(s) => s.image(),
            Self::Sequence(s) => s.image(),
            Self::ZSet(s) => s.image(),
        }
    }
    fn len(&self) -> usize {
        match self {
            Self::Set(s) => s.len(),
            Self::Hash(s) => s.len(),
            Self::Sequence(s) => s.len(),
            Self::ZSet(s) => s.len(),
        }
    }
    fn owner_bytes(&self) -> usize {
        match self {
            Self::Set(s) => s.owner_bytes(),
            Self::Hash(s) => s.owner_bytes(),
            Self::Sequence(s) => s.owner_bytes(),
            Self::ZSet(s) => s.owner_bytes(),
        }
    }
    pub(super) fn suffix(&self) -> &[u8] {
        match self {
            Self::Set(s) => s.suffix(),
            Self::Hash(s) => s.suffix(),
            Self::Sequence(s) => s.suffix(),
            Self::ZSet(s) => s.suffix(),
        }
    }
    pub(super) fn snapshot(&self) -> crate::byte_memory::SnapshotValue<'_> {
        use crate::byte_memory::SnapshotValue;
        match self {
            Self::Set(s) => SnapshotValue::Set(s),
            Self::Hash(s) => SnapshotValue::Hash(s),
            Self::Sequence(s) => SnapshotValue::Sequence(s),
            Self::ZSet(s) => SnapshotValue::ZSet(s),
        }
    }
    fn into_image(self) -> Box<[u8]> {
        match self {
            Self::Set(s) => s.into_image(),
            Self::Hash(s) => s.into_image(),
            Self::Sequence(s) => s.into_image(),
            Self::ZSet(s) => s.into_image(),
        }
    }
}

const MAX_ITEMS: usize = 128;
const INITIAL_ITEMS: usize = MAX_ITEMS * 3 / 4;
#[derive(Default)]
pub struct Leaf {
    high: u64,
    data: Vec<u8>,
    count: usize,
    stride: usize,
    anchors: Option<Box<[usize; MAX_ITEMS / Leaf::STEP]>>,
}
fn prefix(x: &[u8]) -> u64 {
    if let Some(word) = x.first_chunk() {
        return u64::from_be_bytes(*word);
    }
    let mut buf = [0; 8];
    buf[..x.len()].copy_from_slice(x);
    u64::from_be_bytes(buf)
}
// A tied word proves equality through the shorter prefix, even
// when the word contains zero padding. Only the suffix remains.
#[inline]
fn compare_name(y: &[u8], x: &[u8], word: u64) -> std::cmp::Ordering {
    prefix(y).cmp(&word).then_with(|| {
        if x.len().min(y.len()) <= size_of::<u64>() {
            y.len().cmp(&x.len())
        } else {
            y[8..].cmp(&x[8..])
        }
    })
}
// Narrow by an order-preserving prefix before dereferencing a leaf.
// Resolve ties using the full binary name, including trailing zeroes.
#[inline]
fn locate_name<L>(
    leaves: &[L],
    x: &[u8],
    high: impl Fn(&L) -> u64,
    count: impl Fn(&L) -> usize,
    get: impl Fn(&L, usize) -> &[u8],
    search: impl Fn(&L, u64) -> Result<usize, usize>,
) -> (usize, Result<usize, usize>) {
    if leaves.is_empty() {
        return (0, Err(0));
    }
    let word = prefix(x);
    // Directory words are in key order. Dereference a leaf only for a
    // prefix tie, including variable length names ending in zero bytes.
    let mut i = leaves.partition_point(|l| high(l) < word);
    if let Some(l) = leaves.get(i)
        && high(l) == word
        && get(l, count(l) - 1) < x
    {
        i += 1;
        i += leaves[i..].partition_point(|l| high(l) == word && get(l, count(l) - 1) < x);
    }
    // The directory has already compared the last upper bound, including
    // tied suffixes. A past-end key belongs after that leaf's final row.
    let Some(l) = leaves.get(i) else {
        let last = leaves.len() - 1;
        return (last, Err(count(&leaves[last])));
    };
    (i, search(l, word))
}

#[inline]
fn search_leaf<'a>(
    range: std::ops::Range<usize>,
    x: &[u8],
    word: u64,
    get: impl Fn(usize) -> &'a [u8],
) -> Result<usize, usize> {
    let (mut left, mut right) = (range.start, range.end);
    while left < right {
        let mid = (left + right) / 2;
        let y = get(mid);
        match compare_name(y, x, word) {
            std::cmp::Ordering::Less => left = mid + 1,
            std::cmp::Ordering::Greater => right = mid,
            std::cmp::Ordering::Equal => return Ok(mid),
        }
    }
    Err(left)
}
impl Leaf {
    const STEP: usize = 16;
    fn len(&self) -> usize {
        self.count
    }
    fn width(&self, pos: usize) -> usize {
        4 + u32::from_le_bytes(self.data[pos..pos + 4].try_into().unwrap()) as usize
    }
    fn start(&self, i: usize) -> usize {
        if self.stride != 0 {
            return i * self.stride;
        }
        if i == self.count {
            return self.data.len();
        }
        let block = i / Self::STEP;
        let mut at = if block == 0 {
            0
        } else {
            self.anchors.as_ref().unwrap()[block - 1]
        };
        for _ in 0..i % Self::STEP {
            at += self.width(at);
        }
        at
    }
    fn get(&self, i: usize) -> &[u8] {
        let at = self.start(i);
        let width = if self.stride == 0 {
            self.width(at)
        } else {
            self.stride
        };
        &self.data[at + 4..at + width]
    }
    fn capacity(&self) -> usize {
        self.anchors.as_deref().map_or(0, std::mem::size_of_val) + self.data.capacity()
    }
    fn refresh(&mut self) {
        self.high = prefix(self.get(self.count - 1));
    }
    // Canonical records are authoritative. Equal-width leaves need no directory.
    fn reindex(&mut self) {
        if self.count == 0 {
            self.anchors = None;
            self.stride = 0;
            return;
        }
        let first = self.width(0);
        let mut uniform = true;
        let mut anchors = [0; MAX_ITEMS / Self::STEP];
        let mut at = 0;
        for i in 0..self.count {
            if i != 0 && i.is_multiple_of(Self::STEP) {
                anchors[i / Self::STEP - 1] = at;
            }
            let w = self.width(at);
            uniform &= w == first;
            at += w;
        }
        self.stride = if uniform { first } else { 0 };
        if uniform || self.count <= Self::STEP {
            self.anchors = None;
        } else {
            // Includes the transient 129th record before a split.
            **self.anchors.get_or_insert_with(Box::default) = anchors;
        }
    }
    fn split(&mut self) -> Self {
        let mid = self.count / 2;
        let mut right = Self {
            high: self.high,
            data: self.data.split_off(self.start(mid)),
            count: self.count - mid,
            stride: self.stride,
            ..Self::default()
        };
        self.count = mid;
        if self.stride == 0 {
            self.reindex();
            right.reindex();
        }
        self.data.shrink_to_fit();
        self.refresh();
        right
    }
    fn insert(&mut self, i: usize, x: &[u8]) {
        let at = self.start(i);
        let n = self.data.len();
        let width = 4 + x.len();
        if n + width > self.data.capacity() {
            self.data.reserve_exact(width.max(n / 4));
        }
        self.data.extend_from_slice(&(x.len() as u32).to_le_bytes());
        self.data.extend_from_slice(x);
        if at != n {
            self.data.copy_within(at..n, at + width);
            self.data[at..at + 4].copy_from_slice(&(x.len() as u32).to_le_bytes());
            self.data[at + 4..at + width].copy_from_slice(x);
        }
        self.count += 1;
        if self.stride != width {
            self.reindex();
        }
        if i + 1 == self.count {
            self.high = prefix(x);
        }
    }
    fn remove(&mut self, i: usize) {
        let at = self.start(i);
        let width = if self.stride == 0 {
            self.width(at)
        } else {
            self.stride
        };
        self.data.drain(at..at + width);
        self.count -= 1;
        if self.stride == 0 {
            self.reindex();
        }
        if i == self.count && i != 0 {
            self.refresh();
        }
    }
}
// The leaves, not this sparse side table, determine canonical order. A
// timestamp change must not shift all later members or scan for a new minimum.
struct MemberTimes {
    items: Vec<(Box<[u8]>, u64)>,
    positions: HashTable<usize>,
    hash: RandomState,
    bytes: usize,
}
impl MemberTimes {
    fn new() -> Box<Self> {
        Box::new(Self {
            items: Vec::new(),
            positions: HashTable::new(),
            hash: RandomState::new(),
            bytes: 0,
        })
    }
    fn get(&self, x: &[u8]) -> Option<u64> {
        let i = self
            .positions
            .find(self.hash.hash_bytes(x), |&i| self.items[i].0.as_ref() == x)?;
        Some(self.items[*i].1)
    }
    // Heap order makes the next deadline exact. Repair only the modified
    // branch, retaining one copy of the name even after repeated renewals.
    fn repair(&mut self, mut i: usize) {
        loop {
            let next = if i > 0 && self.items[i].1 < self.items[(i - 1) / 2].1 {
                (i - 1) / 2
            } else {
                let left = 2 * i + 1;
                if left >= self.items.len() {
                    break;
                }
                let right = left + 1;
                let child = if right < self.items.len() && self.items[right].1 < self.items[left].1
                {
                    right
                } else {
                    left
                };
                if self.items[child].1 >= self.items[i].1 {
                    break;
                }
                child
            };
            let pair = [i, next];
            let hashes = pair.map(|j| self.hash.hash_bytes(&self.items[j].0));
            let [a, b] = self
                .positions
                .get_disjoint_mut(hashes, |n, &pos| pos == pair[n]);
            std::mem::swap(a.unwrap(), b.unwrap());
            self.items.swap(i, next);
            i = next;
        }
    }
    fn put(&mut self, x: &[u8], stamp: u64) {
        let h = self.hash.hash_bytes(x);
        let i = if let Some(&i) = self.positions.find(h, |&i| self.items[i].0.as_ref() == x) {
            self.items[i].1 = stamp;
            i
        } else {
            let i = self.items.len();
            self.positions
                .insert_unique(h, i, |&j| self.hash.hash_bytes(&self.items[j].0));
            self.items.push((x.into(), stamp));
            self.bytes += x.len();
            i
        };
        self.repair(i);
    }
    fn remove(&mut self, x: &[u8]) -> bool {
        let Ok(entry) = self
            .positions
            .find_entry(self.hash.hash_bytes(x), |&i| self.items[i].0.as_ref() == x)
        else {
            return false;
        };
        let (i, _) = entry.remove();
        self.items.swap_remove(i);
        self.bytes -= x.len();
        if let Some((name, _)) = self.items.get(i) {
            *self
                .positions
                .find_mut(self.hash.hash_bytes(name), |&j| j == self.items.len())
                .unwrap() = i;
            self.repair(i);
        }
        true
    }
    // Iterate the expired prefix of the heap without mutating the live
    // index before durable acknowledgement. At most two children per hit.
    fn visit_due(&self, i: usize, now: u64, visit: &mut impl FnMut(&[u8])) -> Option<u64> {
        let (member, stamp) = self.items.get(i)?;
        if *stamp >= now {
            return Some(*stamp);
        }
        visit(member);
        let left = self.visit_due(2 * i + 1, now, visit);
        let right = self.visit_due(2 * i + 2, now, visit);
        match (left, right) {
            (Some(a), Some(b)) => Some(a.min(b)),
            _ => left.or(right),
        }
    }
    fn allocated(&self) -> usize {
        size_of::<Self>()
            + self.positions.allocation_size()
            + self.items.capacity() * size_of::<(Box<[u8]>, u64)>()
            + self.bytes
    }
}
mod hash;
mod ranks;
pub(crate) use ranks::Ids;
mod sequence;
mod zset;
pub use hash::NativeHash;
pub use sequence::NativeSequence;
pub use zset::NativeZSet;
pub type NativeSet = Directory<Leaf>;
pub struct Directory<L> {
    terms: Option<Box<MemberTimes>>,
    suffix: Box<[u8]>,
    leaves: Vec<L>,
    storage: usize,
    count: usize,
    bytes: usize,
    image: OnceLock<Box<[u8]>>,
    totals: Arc<Totals>,
}
impl<L> Directory<L> {
    pub(super) fn allocated(&self) -> usize {
        self.owner_bytes() + self.image.get().map_or(0, |b| b.len())
    }
    pub(super) fn suffix(&self) -> &[u8] {
        &self.suffix
    }
    // Structural ownership is charged by the same row delta as for raw
    // bytes. Only images created by shared readers need a separate counter.
    fn owner_bytes(&self) -> usize {
        size_of::<Container>()
            + self.storage
            + self.leaves.capacity() * size_of::<L>()
            + self.suffix.len()
            + self.terms.as_ref().map_or(0, |t| t.allocated())
    }
    fn invalidate(&mut self) -> Option<Box<[u8]>> {
        let image = self.image.take()?;
        self.totals.resident_delta(image.len().wrapping_neg());
        Some(image)
    }
    pub(in crate::byte_memory) fn empty(suffix: &[u8], totals: &Arc<Totals>) -> Box<Self> {
        Box::new(Self {
            terms: None,
            suffix: suffix.into(),
            leaves: Vec::new(),
            storage: 0,
            count: 0,
            bytes: 0,
            image: OnceLock::new(),
            totals: totals.clone(),
        })
    }
}
impl NativeSet {
    fn len(&self) -> usize {
        let n = self.count;
        self.suffix.len()
            + 6
            + crate::native::ordered::index_size(n)
            + if self.terms.is_some() { 16 * n } else { 4 * n }
            + self.bytes
    }
    pub(crate) fn visit_overlay(
        &self,
        d: &std::collections::BTreeMap<Vec<u8>, MemberState>,
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut edits = d.iter().peekable();
        for x in self.sorted() {
            while let Some((m, add)) = edits.next_if(|(m, _)| m.as_slice() < x) {
                if add.live() {
                    visit(m)?;
                }
            }
            if edits
                .next_if(|(m, _)| m.as_slice() == x)
                .is_none_or(|(_, add)| add.live())
            {
                visit(x)?;
            }
        }
        for (m, add) in edits {
            if add.live() {
                visit(m)?;
            }
        }
        Ok(())
    }
    pub(crate) fn sorted(&self) -> impl Iterator<Item = &[u8]> {
        self.leaves.iter().flat_map(|leaf| {
            let mut data = leaf.data.as_slice();
            (0..leaf.len()).map(move |_| {
                let width = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
                let x = &data[4..4 + width];
                data = &data[4 + width..];
                x
            })
        })
    }
    pub(in crate::byte_memory) fn owned_value(&self) -> Vec<u8> {
        if let Some(image) = self.image.get() {
            return image[..image.len() - self.suffix.len()].to_vec();
        }
        self.encode_members()
    }
    pub(crate) fn canonical_len(&self) -> usize {
        self.len() - self.suffix.len()
    }
    pub(crate) fn write_members(&self, mut out: impl std::io::Write) -> io::Result<()> {
        use crate::native::ordered::{STRIDE, index_size};
        let indexed = index_size(self.count) != 0;
        let timed = self.terms.is_some();
        let tag: u8 = if timed { b'u' } else { b's' };
        out.write_all(&[
            crate::native::ESC,
            if indexed {
                tag.to_ascii_uppercase()
            } else {
                tag
            },
        ])?;
        out.write_all(&(self.count as u32).to_le_bytes())?;
        if indexed {
            let mut base = 0;
            let mut start = 0;
            let mut next = STRIDE;
            for leaf in &self.leaves {
                while next < start + leaf.len() {
                    out.write_all(
                        &((base + leaf.start(next - start) + if timed { next * 12 } else { 0 })
                            as u64)
                            .to_le_bytes(),
                    )?;
                    next += STRIDE;
                }
                start += leaf.len();
                base += leaf.data.len();
            }
        }
        if let Some(terms) = &self.terms {
            for x in self.sorted() {
                let ms = terms.get(x).unwrap_or(0);
                out.write_all(&(x.len() as u32).to_le_bytes())?;
                out.write_all(x)?;
                out.write_all(&8u32.to_le_bytes())?;
                out.write_all(&ms.to_le_bytes())?;
            }
        } else {
            for leaf in &self.leaves {
                out.write_all(&leaf.data)?;
            }
        }
        Ok(())
    }
    fn encode_members(&self) -> Vec<u8> {
        let mut value = Vec::with_capacity(self.len());
        self.write_members(&mut value).expect("writing into a Vec");
        value
    }
    fn encode(&self) -> Box<[u8]> {
        let mut value = self.encode_members();
        value.extend_from_slice(&self.suffix);
        debug_assert_eq!(value.len(), self.len());
        value.into_boxed_slice()
    }
    pub(in crate::byte_memory) fn borrow_members(&self) -> &[u8] {
        &self.image()[..self.canonical_len()]
    }
    fn image(&self) -> &[u8] {
        self.image.get_or_init(|| {
            let bytes = self.encode();
            self.totals.resident_delta(bytes.len());
            bytes
        })
    }
    fn into_image(mut self) -> Box<[u8]> {
        self.invalidate().unwrap_or_else(|| self.encode())
    }
    fn locate(&self, x: &[u8]) -> (usize, Result<usize, usize>) {
        locate_name(
            &self.leaves,
            x,
            |l| l.high,
            |l| l.len(),
            |l, i| l.get(i),
            |l, word| search_leaf(0..l.len(), x, word, |i| l.get(i)),
        )
    }
    pub(crate) fn contains(&self, x: &[u8]) -> bool {
        self.count != 0 && self.locate(x).1.is_ok()
    }
    pub(crate) fn has_terms(&self) -> bool {
        self.terms.is_some()
    }
    pub(crate) fn deadline(&self, x: &[u8]) -> Option<u64> {
        self.terms.as_ref()?.get(x)
    }
    pub(crate) fn state(&self, x: &[u8]) -> MemberState {
        if let Some(t) = &self.terms
            && let Some(stamp) = t.get(x)
        {
            MemberState::present(stamp)
        } else if self.contains(x) {
            MemberState::Permanent
        } else {
            MemberState::Absent
        }
    }
    fn apply_state(&mut self, x: &[u8], state: MemberState) {
        match state {
            MemberState::Absent => self.apply_member(x, false),
            MemberState::Permanent => self.apply_member(x, true),
            MemberState::Until(stamp) => {
                if !self.contains(x) {
                    assert!(self.change(x, true));
                }
                self.terms
                    .get_or_insert_with(MemberTimes::new)
                    .put(x, stamp.get());
            }
        }
    }
    fn apply_member(&mut self, x: &[u8], add: bool) {
        if let Some(terms) = &mut self.terms
            && terms.remove(x)
        {
            if terms.items.is_empty() {
                self.terms = None;
            }
            if add {
                return;
            }
        }
        assert!(self.change(x, add));
    }
    fn change(&mut self, x: &[u8], add: bool) -> bool {
        let (i, pos) = self.locate(x);
        if pos.is_ok() == add {
            return false;
        }
        let leaf = &mut self.leaves[i];
        self.storage -= leaf.capacity();
        match pos {
            Ok(j) => {
                leaf.remove(j);
                self.bytes -= x.len();
                self.count -= 1;
                if leaf.len() == 0 {
                    self.leaves.remove(i);
                } else {
                    self.storage += leaf.capacity();
                }
            }
            Err(j) => {
                leaf.insert(j, x);
                self.bytes += x.len();
                self.count += 1;
                if leaf.len() > MAX_ITEMS {
                    let right = leaf.split();
                    self.storage += right.capacity() + leaf.capacity();
                    self.leaves.insert(i + 1, right);
                } else {
                    self.storage += leaf.capacity();
                }
            }
        }
        true
    }
}
#[cfg(test)]
thread_local! {static RELEASE:std::cell::RefCell<Option<Box<dyn FnOnce()>>>=const{std::cell::RefCell::new(None)};}
impl<L> Drop for Directory<L> {
    fn drop(&mut self) {
        #[cfg(test)]
        RELEASE.with(|probe| {
            if let Some(check) = probe.take() {
                check()
            }
        });
        if let Some(image) = self.image.get() {
            self.totals.resident_delta(image.len().wrapping_neg());
        }
    }
}
impl<B: AsRef<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> Payload<B> {
    fn set_mut(&mut self) -> Option<&mut NativeSet> {
        if let Self::Native(c) = self
            && let Container::Set(s) = c.as_mut()
        {
            Some(s)
        } else {
            None
        }
    }
    fn invalidate_image(&mut self) -> Option<Box<[u8]>> {
        match self {
            Self::Raw(_) => None,
            Self::Native(s) => s.invalidate(),
        }
    }
    fn detach(&mut self) -> Option<super::RetiredPayload> {
        let bytes = match self {
            Self::Raw(_) => return None,
            Self::Native(s) => s.invalidate().unwrap_or_else(|| s.encode()),
        };
        Some(std::mem::replace(self, Self::Raw(bytes.into())).into_owner())
    }
    pub(super) fn raw_mut(&mut self) -> &mut B {
        if !matches!(self, Self::Raw(_)) {
            let old = std::mem::replace(self, Self::Raw(B::from(Box::default())));
            let bytes = match old {
                Self::Native(s) => s.into_image(),
                _ => unreachable!(),
            };
            *self = Self::Raw(bytes.into());
        }
        let Self::Raw(b) = self else { unreachable!() };
        b
    }
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Raw(b) => b.as_ref().len(),
            Self::Native(s) => s.len(),
        }
    }
    pub(super) fn into_owner(self) -> Payload<Vec<u8>> {
        match self {
            Self::Raw(b) => Payload::Raw(b.into()),
            Self::Native(s) => Payload::Native(s),
        }
    }
    pub(super) fn into_vec(self) -> Vec<u8> {
        match self {
            Self::Raw(b) => b.into(),
            Self::Native(s) => s.into_image().into_vec(),
        }
    }
}
impl Payload<Box<[u8]>> {
    pub(super) fn capacity(&self) -> usize {
        match self {
            Self::Raw(v) => v.len(),
            Self::Native(s) => s.owner_bytes(),
        }
    }
}
impl Payload<Vec<u8>> {
    pub(super) fn capacity(&self) -> usize {
        match self {
            Self::Raw(v) => v.capacity(),
            Self::Native(s) => s.owner_bytes(),
        }
    }
    pub(super) fn clear(&mut self) {
        self.raw_mut().clear()
    }
    pub(super) fn extend_from_slice(&mut self, v: &[u8]) {
        self.raw_mut().extend_from_slice(v)
    }
}
impl<B: AsRef<[u8]>> Deref for Payload<B> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Raw(v) => v.as_ref(),
            Self::Native(s) => s.image(),
        }
    }
}
impl<B: AsRef<[u8]> + AsMut<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> DerefMut for Payload<B> {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.raw_mut().as_mut()
    }
}

use crate::ByteStore;
use std::io;
#[cfg_attr(not(feature = "persistence"), allow(dead_code))]
pub(crate) struct MemberEdit<'a> {
    pub state: MemberState,
    pub member: &'a [u8],
    pub before: usize,
    pub after: usize,
}
type SetCommit<'a> = Option<(
    bool,
    &'a mut dyn FnMut(&[MemberEdit<'_>], Option<Instant>) -> io::Result<()>,
)>;
type Commit<'a> = Option<&'a mut dyn FnMut(&[MemberEdit<'_>]) -> io::Result<()>>;

#[derive(Default)]
struct RetiredSet {
    original: Option<Vec<u8>>,
    image: Option<Box<[u8]>>,
    demoted: Option<Box<Container>>,
}

const PROMOTE: usize = 64;
const DEMOTE: usize = 32;
impl NativeSet {
    pub(in crate::byte_memory) fn should_promote(&self) -> bool {
        self.count >= PROMOTE
    }
    pub(crate) fn count(&self) -> usize {
        self.count
    }
    fn promote_timed(
        raw: &[u8],
        suffix: &[u8],
        totals: &Arc<Totals>,
        minimum: usize,
    ) -> Option<Box<Self>> {
        // Validate offsets, ordering and widths before replacing a raw owner.
        let mut s = Self::empty(suffix, totals);
        let mut terms = MemberTimes::new();
        let mut prev = None;
        crate::native::visit_set_members(Some(raw), 0, |x, at| {
            if prev.is_some_and(|p| p >= x) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            prev = Some(x);
            if s.count.is_multiple_of(INITIAL_ITEMS) {
                s.leaves.push(Leaf::default());
            }
            let leaf = s.leaves.last_mut().unwrap();
            leaf.data.extend_from_slice(&(x.len() as u32).to_le_bytes());
            leaf.data.extend_from_slice(x);
            leaf.count += 1;
            s.count += 1;
            s.bytes += x.len();
            if let Some(ms) = at {
                terms.put(x, ms);
            }
            Ok(())
        })
        .ok()?;
        if terms.items.is_empty() || s.count < minimum {
            return None;
        }
        s.terms = Some(terms);
        for leaf in &mut s.leaves {
            leaf.data.shrink_to_fit();
            leaf.reindex();
            leaf.refresh();
            s.storage += leaf.capacity();
        }
        // Validate the raw directory without allocating a second byte image.
        let mut cursor = raw;
        if s.canonical_len() != raw.len() {
            return None;
        }
        cursor = &cursor[6..];
        let mut offset = 0;
        for (i, x) in s.sorted().enumerate() {
            if i > 0 && i.is_multiple_of(crate::native::ordered::STRIDE) {
                let expected = u64::from_le_bytes(cursor.get(..8)?.try_into().ok()?);
                if expected != offset {
                    return None;
                }
                cursor = &cursor[8..];
            }
            offset += 16 + x.len() as u64;
        }
        Some(s)
    }
    fn promote(raw: &[u8], suffix: &[u8], totals: &Arc<Totals>, min: usize) -> Option<Box<Self>> {
        if matches!(raw, [crate::native::ESC, b'u' | b'U', ..]) {
            return Self::promote_timed(raw, suffix, totals, min);
        }
        if raw.len() < 6 || !matches!(raw[1], b'S' | b's') {
            return None;
        }
        let mut s = Self::empty(suffix, totals);
        // Bound the directory by the physical record count before allocating.
        let count = u32::from_le_bytes(raw[2..6].try_into().ok()?) as usize;
        if count < min || count > (raw.len() - 6) / 4 {
            return None;
        }
        s.leaves.reserve_exact(count.div_ceil(INITIAL_ITEMS));
        // Group validated records before allocating. Growing then shrinking each
        // leaf leaves size-class holes in the allocator.
        crate::native::ordered::visit_indexed_set(raw, |x| {
            if s.count.is_multiple_of(INITIAL_ITEMS) {
                s.leaves.push(Leaf::default());
            }
            let leaf = s.leaves.last_mut().unwrap();
            leaf.count += 1;
            leaf.stride += 4 + x.len();
            s.bytes += x.len();
            s.count += 1;
        })
        .ok()?;
        let mut records = &raw[raw.len() - s.bytes - 4 * s.count..];
        for leaf in &mut s.leaves {
            let (part, rest) = records.split_at(leaf.stride);
            records = rest;
            leaf.data = part.to_vec();
            leaf.reindex();
            leaf.refresh();
            s.storage += leaf.capacity();
        }

        Some(s)
    }
}
impl<B: AsRef<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> Payload<B> {
    fn promote(&mut self, suffix: &[u8], totals: &Arc<Totals>, minimum: usize) -> Option<Vec<u8>> {
        let Self::Raw(bytes) = self else { return None };
        let raw = bytes.as_ref();
        let image = &raw[..raw.len() - suffix.len()];
        let native = NativeSet::promote(image, suffix, totals, minimum)?;
        Some(self.install_container(Container::Set(*native)))
    }
    fn install_container(&mut self, native: Container) -> Vec<u8> {
        let Self::Raw(old) = std::mem::replace(self, Self::Native(Box::new(native))) else {
            unreachable!()
        };
        old.into()
    }
    fn edit(
        &mut self,
        suffix: &[u8],
        totals: &Arc<Totals>,
        xs: &[&[u8]],
        add: bool,
        retire: &mut RetiredSet,
        policy: (Commit, bool),
    ) -> Option<io::Result<usize>> {
        let (commit, replay) = policy;
        if matches!(self, Self::Raw(_)) {
            retire.original =
                Some(self.promote(suffix, totals, if replay { DEMOTE } else { PROMOTE })?);
        }
        let s = self.set_mut()?;
        if !add && xs.len() >= s.count() {
            return None;
        }
        if add && s.count().checked_add(xs.len())? > u32::MAX as usize {
            return None;
        }
        if let Some(commit) = commit {
            // Evaluate duplicates and no-ops against the locked predecessor.
            // All records go into one frame. Publication follows its ACK.
            let mut delta = smallvec::SmallVec::<[MemberEdit<'_>; 1]>::new();
            let mut unique = std::collections::BTreeSet::new();
            let mut n = s.count();
            let mut before = s.len() - s.suffix.len();
            for &x in xs {
                if (xs.len() > 1 && !unique.insert(x)) || s.contains(x) == add {
                    continue;
                }
                delta.push(next_edit(x, add, &mut n, &mut before));
            }
            if delta.is_empty() {
                return Some(Ok(0));
            }
            if delta.len() > 1 && n < DEMOTE {
                return None;
            }
            if let Err(err) = commit(&delta) {
                return Some(Err(err));
            }
        }
        let mut changed = 0;
        for &x in xs {
            if s.change(x, add) {
                changed += 1;
            }
        }
        if changed != 0 {
            if let Some(image) = s.invalidate() {
                retire.image = Some(image);
            }
            if s.count() < DEMOTE {
                let compact = Self::Raw(s.encode().into());
                if let Self::Native(old) = std::mem::replace(self, compact) {
                    retire.demoted = Some(old);
                }
            }
        }
        Some(Ok(changed))
    }
}
impl Table {
    pub(in crate::byte_memory) fn release_images(&mut self) -> Vec<Box<[u8]>> {
        let mut old = Vec::new();
        for row in self.heap.rows.iter_mut() {
            if let Some(b) = row.body.data.invalidate_image() {
                old.push(b)
            }
        }
        for row in self.long.rows.iter_mut() {
            if let Some(b) = row.body.bytes.invalidate_image() {
                old.push(b)
            }
        }
        old
    }
    pub(in crate::byte_memory) fn detach_for_patch(
        &mut self,
        b: Bucket,
    ) -> Option<super::RetiredPayload> {
        match b {
            Bucket::Short(_) => None,
            Bucket::Heap(i) => {
                let row = &mut self.heap.rows.get_bucket_mut(i)?.body;
                let before = row.footprint();
                let old = row.data.detach()?;
                self.heap.allocated = self.heap.allocated - before + row.footprint();
                Some(old)
            }
            Bucket::Long(i) => {
                let row = &mut self.long.rows.get_bucket_mut(i)?.body;
                let before = row.footprint();
                let old = row.bytes.detach()?;
                self.long.allocated = self.long.allocated - before + row.footprint();
                Some(old)
            }
        }
    }
    pub(in crate::byte_memory) fn prepare_set(
        &self,
        b: Bucket,
        key: &[u8],
        totals: &Arc<Totals>,
        minimum: usize,
    ) -> Option<Box<NativeSet>> {
        if self.is_container(b) {
            return None;
        }
        let raw = self.physical_entry(b).value;
        if !matches!(raw, [crate::native::ESC, b's' | b'S' | b'u' | b'U', ..]) {
            return None;
        }
        let suffix = if matches!(b, Bucket::Long(_)) {
            key
        } else {
            &[]
        };
        NativeSet::promote(raw, suffix, totals, minimum)
    }
    fn promote_set(&mut self, b: Bucket, k: &[u8], totals: &Arc<Totals>) -> Option<Vec<u8>> {
        let base = self.prepare_set(b, k, totals, PROMOTE)?;
        Some(self.install_set(b, *base))
    }
    pub(in crate::byte_memory) fn install_set(&mut self, b: Bucket, base: NativeSet) -> Vec<u8> {
        self.install_directory(b, Container::Set(base))
    }
    pub(in crate::byte_memory) fn install_directory(
        &mut self,
        b: Bucket,
        base: Container,
    ) -> Vec<u8> {
        match b {
            Bucket::Heap(row) => {
                let bank = &mut self.heap;
                let body = &mut bank
                    .rows
                    .get_bucket_mut(row)
                    .expect("validated set predecessor")
                    .body;
                let before = body.footprint();
                let prior = body.data.install_container(base);
                bank.allocated = bank.allocated - before + body.footprint();
                prior
            }
            Bucket::Long(row) => {
                let bank = &mut self.long;
                let body = &mut bank
                    .rows
                    .get_bucket_mut(row)
                    .expect("validated set predecessor")
                    .body;
                let before = body.footprint();
                let prior = body.bytes.install_container(base);
                bank.allocated = bank.allocated - before + body.footprint();
                prior
            }
            Bucket::Short(_) => unreachable!("indexed set exceeds inline capacity"),
        }
    }
    fn bucket_protected(&self, b: Bucket) -> bool {
        match b {
            Bucket::Heap(j) => self.heap.rows.get_bucket(j).unwrap().body.no_evict(),
            Bucket::Long(j) => self.long.rows.get_bucket(j).unwrap().body.no_evict(),
            Bucket::Short(j) => self.short.physical_entry(j).no_evict,
        }
    }
    fn set_deadline_at(&self, b: Bucket) -> Option<Instant> {
        match b {
            Bucket::Heap(i) => self.heap.rows.get_bucket(i)?.expires_at,
            Bucket::Long(i) => self.long.rows.get_bucket(i)?.expires_at,
            Bucket::Short(i) => self.short.physical_entry(i).expires_at,
        }
    }
    pub(in crate::byte_memory) fn resident(&self, b: Bucket) -> Option<&NativeSet> {
        match b {
            Bucket::Short(_) => None,
            Bucket::Heap(i) => match &self.heap.rows.get_bucket(i)?.body.data {
                Payload::Native(c) => match c.as_ref() {
                    Container::Set(s) => Some(s),
                    _ => None,
                },
                _ => None,
            },
            Bucket::Long(i) => match &self.long.rows.get_bucket(i)?.body.bytes {
                Payload::Native(c) => match c.as_ref() {
                    Container::Set(s) => Some(s),
                    _ => None,
                },
                _ => None,
            },
        }
    }
    pub(in crate::byte_memory) fn observe_set(&self, b: Bucket) {
        match b {
            Bucket::Heap(i) => {
                if let Some(a) = &self.heap.access {
                    a.observe(i)
                }
            }
            Bucket::Long(i) => {
                if let Some(a) = &self.long.access {
                    a.observe(i)
                }
            }
            _ => {}
        }
    }
}
type Pop<'a> = Option<(&'a mut dyn FnMut(usize) -> usize, &'a mut Vec<u8>)>;
impl ByteStore {
    pub(crate) fn resident_intersection(
        &self,
        keys: &[&[u8]],
        check: impl FnOnce() -> io::Result<()>,
        visit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<Option<usize>> {
        if keys.is_empty() || keys.len() > super::super::MAX_READ_KEYS {
            return Ok(None);
        }
        let hashes: Vec<_> = keys.iter().map(|k| self.hash.hash_bytes(k)).collect();
        let mut tables: Vec<_> = (0..keys.len()).map(|_| None).collect();
        let mut slots = vec![0; keys.len()];
        self.lock_snapshot_shards(&hashes, &mut tables, &mut slots);
        check()?;
        let now = Instant::now();
        let mut sets = Vec::with_capacity(keys.len());
        for ((key, h), slot) in keys.iter().zip(hashes).zip(slots) {
            let t = tables[usize::from(slot)].as_ref().unwrap();
            let Some(b) = t.find(h, key) else {
                return Ok(None);
            };
            let Some(s) = t.resident(b) else {
                return Ok(None);
            };
            if s.terms.is_some() || t.deadline(h, key).flatten().is_some_and(|at| at <= now) {
                return Ok(None);
            }
            sets.push((t, b, s));
        }
        for (t, b, _) in &sets {
            t.observe_set(*b);
        }
        let first = sets
            .iter()
            .enumerate()
            .min_by_key(|(_, (_, _, s))| s.count())
            .unwrap()
            .0;
        let mut n = 0;
        for x in sets.swap_remove(first).2.sorted() {
            if sets.iter().all(|(_, _, s)| s.contains(x)) {
                visit(x)?;
                n += 1;
            }
        }
        Ok(Some(n))
    }

    #[inline]
    pub(crate) fn visit_set_index<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(crate::native::SetView) -> R,
    ) -> Option<R> {
        use crate::native::SetView;
        let h = self.hash.hash_bytes(key);
        let t = self.shards[self.shard_id(h)].table.read();
        if key.len() <= SHORT_KEY
            && !t.short.is_empty()
            && let Some(v) = t.short.lookup(h, key, Instant::now)
        {
            return Some(f(SetView::Bytes(Some(v))));
        }
        let b = if key.len() > SHORT_KEY {
            Bucket::Long(t.long.find(h, key)?)
        } else {
            Bucket::Heap(t.heap.find(h, key)?)
        };
        if t.set_deadline_at(b).is_some_and(|at| at <= Instant::now()) {
            return None;
        }
        t.observe_set(b);
        if let Some(s) = t.resident(b) {
            return Some(f(SetView::Resident(s)));
        }
        if let Some(z) = t.resident_sequence(b) {
            return Some(f(z.pages.view(None)));
        }
        if let Some(z) = t.resident_zset(b) {
            return Some(f(SetView::Scores(z)));
        }
        if let Some(h) = t.resident_hash(b) {
            return Some(f(SetView::Hash(h)));
        }
        let raw = match b {
            Bucket::Heap(i) => t.heap.rows.get_bucket(i)?.body.value(),
            Bucket::Long(i) => t.long.rows.get_bucket(i)?.body.value(),
            _ => unreachable!(),
        };
        Some(f(SetView::Bytes(Some(raw))))
    }
    // Only a search-enabled build can prove a key is unrelated to a catalog.
    // Call under the target lock, including for keys moved between namespaces.
    pub(in crate::byte_memory) fn set_needs_index(&self, key: &[u8]) -> bool {
        #[cfg(feature = "search")]
        {
            self.search_cache().matches(key)
        }
        #[cfg(not(feature = "search"))]
        {
            let _ = key;
            self.opaque_search_catalog()
        }
    }
    #[cfg(test)]
    pub(crate) fn read_set_index<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(&NativeSet) -> R,
    ) -> Option<R> {
        let h = self.hash.hash_bytes(key);
        let t = self.shards[self.shard_id(h)].table.read();
        let b = t.find(h, key)?;
        let s = t.resident(b)?;
        if t.deadline(h, key)?.is_some_and(|at| at <= Instant::now()) {
            return None;
        }
        t.observe_set(b);
        Some(f(s))
    }
    pub(in crate::byte_memory) fn set_delta_blocked(&self, key: &[u8]) -> bool {
        #[cfg(feature = "search")]
        {
            self.search_cache().requires_plan(key, false)
        }
        #[cfg(not(feature = "search"))]
        {
            self.set_needs_index(key)
        }
    }
    pub(crate) fn edit_set_index(
        &self,
        key: &[u8],
        xs: &[&[u8]],
        add: bool,
        submit: SetCommit<'_>,
        replay: bool,
        pop: Pop<'_>,
    ) -> Option<io::Result<usize>> {
        if Self::search_metadata_key(key) || xs.iter().any(|x| x.len() > u32::MAX as usize) {
            return None;
        }
        let h = self.hash.hash_bytes(key);
        let mut retire = RetiredSet::default();
        let guard = self.shards[self.shard_id(h)].table.prepare();
        // This operation only mutates a verified Set predecessor. A matching
        // HASH/JSON prefix alone cannot make that Set a document. Creation
        // and type changes still go through the ordinary indexed path.
        if !replay && self.set_delta_blocked(key) {
            return None;
        }
        let b = guard.find(h, key)?;
        // The bucket is already locked. A raw, permanent single-member edit
        // needs neither a materialized entry nor container/commit metadata.
        if let (true, [member], None, false, None, Bucket::Heap(i)) =
            (add, xs, submit.as_ref(), replay, pop.as_ref(), b)
            && let Some(row) = guard.heap.rows.get_bucket(i)
            && row.expires_at.is_none()
            && let Payload::Raw(raw) = &row.body.data
            && let Some(plan) = crate::native::Insertion::plan(raw, member)
        {
            match plan {
                Err(e) => return Some(Err(e)),
                Ok(None) => {
                    if let Some(access) = guard.heap.access.as_ref() {
                        access.reference(i).observe();
                    }
                    return Some(Ok(0));
                }
                Ok(Some(insert)) if guard.heap_only() => {
                    let protected = row.body.no_evict();
                    drop(guard.replace_heap(
                        i,
                        key,
                        protected,
                        None,
                        |heap| {
                            let Payload::Raw(v) = &mut heap.data else {
                                unreachable!()
                            };
                            insert.apply(v);
                            None
                        },
                        |_, _| {},
                    ));
                    return Some(Ok(1));
                }
                Ok(Some(_)) => {}
            }
        }
        if guard.resident(b).is_some_and(|s| s.terms.is_some()) {
            return None;
        }
        let deadline = guard.set_deadline_at(b);
        if deadline.is_some_and(|at| {
            submit.as_ref().is_some_and(|(fixed, _)| !*fixed) || at <= Instant::now()
        }) {
            return None;
        }
        let mut callback;
        let commit: Commit<'_> = if let Some((_, send)) = submit {
            callback = |edits: &[MemberEdit<'_>]| send(edits, deadline);
            Some(&mut callback)
        } else {
            None
        };
        if pop.is_none() && guard.resident(b).is_none() {
            let row = guard.physical_entry(b);
            let raw = row.value;
            if !raw.starts_with(&[crate::native::ESC, b'S']) {
                if !raw.starts_with(&[crate::native::ESC, b's']) {
                    return None;
                }
                if let [member] = xs {
                    let (mut change, n) =
                        match crate::native::edit_set_member(Some(raw), member, add) {
                            Ok(result) => result,
                            Err(e) => return Some(Err(e)),
                        };
                    if n == 0 {
                        if let Some(access) = row.access {
                            access.observe();
                        }
                        return Some(Ok(0));
                    }
                    if let crate::Change::Put { value, expires_at } = &mut change {
                        *expires_at = deadline;
                        if let Some(append) = commit {
                            let edit = MemberEdit {
                                state: if add {
                                    MemberState::Permanent
                                } else {
                                    MemberState::Absent
                                },
                                member,
                                before: raw.len(),
                                after: value.len(),
                            };
                            if let Err(e) = append(&[edit]) {
                                return Some(Err(e));
                            }
                        }
                    } else if commit.is_some() {
                        return None;
                    }
                    return self.update_prepared(
                        (h, guard),
                        Some(b),
                        key,
                        |_, _| (change, Some(Ok(n))),
                        Heap::replace_owned,
                        Table::put_owned,
                    );
                }
                let mut members = std::collections::BTreeSet::new();
                crate::native::ordered::visit_indexed_set(raw, |x| {
                    members.insert(x);
                })
                .ok()?;
                let mut n = members.len();
                let mut size = raw.len();
                let mut delta = smallvec::SmallVec::<[MemberEdit; 1]>::new();
                for &member in xs {
                    if if add {
                        members.insert(member)
                    } else {
                        members.remove(member)
                    } {
                        delta.push(next_edit(member, add, &mut n, &mut size));
                    }
                }
                if n == 0 {
                    return None;
                }
                if delta.is_empty() {
                    return Some(Ok(0));
                }
                let mut change = match crate::native::encode_set(&members) {
                    Ok(c) => c,
                    Err(e) => return Some(Err(e)),
                };
                if let Some(save) = commit
                    && let Err(e) = save(&delta)
                {
                    return Some(Err(e));
                }
                return self.update_prepared(
                    (h, guard),
                    Some(b),
                    key,
                    |entry, _| {
                        if let crate::Change::Put { expires_at, .. } = &mut change {
                            *expires_at = entry.and_then(|row| row.expires_at);
                        }
                        (change, Some(Ok(delta.len())))
                    },
                    Heap::replace_owned,
                    Table::put_owned,
                );
            }
        }
        let mut t = guard.track();
        let selected;
        let xs = if let Some((random, out)) = pop {
            let s = t.resident(b)?;
            let mut pos = random(s.count());
            assert!(pos < s.count());
            for leaf in &s.leaves {
                if pos < leaf.len() {
                    out.extend_from_slice(leaf.get(pos));
                    break;
                }
                pos -= leaf.len();
            }
            selected = [out.as_slice()];
            &selected[..]
        } else {
            xs
        };
        let result = match b {
            Bucket::Short(_) => return None,
            Bucket::Heap(i) => {
                let bank = &mut t.heap;
                let body = &mut bank.rows.get_bucket_mut(i)?.body;
                let before = body.footprint();
                let r = body
                    .data
                    .edit(&[], &self.totals, xs, add, &mut retire, (commit, replay));
                bank.allocated = bank.allocated - before + body.footprint();
                r
            }
            Bucket::Long(i) => {
                let bank = &mut t.long;
                let body = &mut bank.rows.get_bucket_mut(i)?.body;
                let before = body.footprint();
                let r = body
                    .bytes
                    .edit(key, &self.totals, xs, add, &mut retire, (commit, replay));
                body.value_len =
                    (body.value_len & PACKED_NO_EVICT) | (body.bytes.len() - key.len());
                bank.allocated = bank.allocated - before + body.footprint();
                r
            }
        }?;
        if result.is_err() {
            return Some(result);
        }
        t.observe_set(b);
        if matches!(result, Ok(1..)) {
            t.modified(b);
            t.touch(key);
        }
        Some(result)
    }
}

fn next_edit<'a>(member: &'a [u8], add: bool, n: &mut usize, size: &mut usize) -> MemberEdit<'a> {
    let before = *size;
    let body = before - crate::native::ordered::index_size(*n);
    *n = if add { *n + 1 } else { *n - 1 };
    *size = crate::native::ordered::index_size(*n)
        + if add {
            body + 4 + member.len()
        } else {
            body - 4 - member.len()
        };
    MemberEdit {
        state: if add {
            MemberState::Permanent
        } else {
            MemberState::Absent
        },
        member,
        before,
        after: *size,
    }
}
use crate::native::{MemberState, ScoreView, SetBackend, SetView, StagedMembers};
#[cfg(feature = "persistence")]
pub(crate) struct MemberGroup<'a> {
    pub(crate) key: &'a [u8],
    pub(crate) edits: Vec<MemberEdit<'a>>,
    pub(crate) deadline: Option<Instant>,
    pub(crate) timed: Option<bool>,
    pub(crate) renew: Option<(usize, bool)>,
}
/// A byte value or a borrowed native predecessor. Access observations stay
/// local to this scope until publication.
pub enum ScopeEntry<'a> {
    Bytes(Option<crate::EntryRef<'a, [u8]>>),
    Sequences {
        base: &'a NativeSequence,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
    },
    Scores {
        base: &'a NativeZSet,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
    },
    Hash {
        base: &'a NativeHash,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
    },
    Set {
        base: &'a NativeSet,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
    },
}
impl ScopeEntry<'_> {
    pub fn can_stage(&self, bound: usize, allow_deadlines: bool, may_purge: bool) -> bool {
        if let Self::Sequences {
            base, expires_at, ..
        } = self
        {
            return base.pages.can_stage(bound) && (expires_at.is_none() || allow_deadlines);
        }
        if let Self::Scores {
            base, expires_at, ..
        } = self
        {
            return base.count() > bound
                && base.count().saturating_add(bound) <= u32::MAX as usize
                && (expires_at.is_none() || allow_deadlines);
        }
        if let Self::Hash {
            base, expires_at, ..
        } = self
        {
            return base.can_stage(bound, may_purge) && (expires_at.is_none() || allow_deadlines);
        }
        matches!(self,Self::Set{base,expires_at,no_evict,..}
            if base.count().saturating_add(bound)<=u32::MAX as usize
            && (expires_at.is_none() || allow_deadlines)
            && (base.count()>bound || (!no_evict && expires_at.is_none())))
    }
    pub(in crate::byte_memory) fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Bytes(r) => r.and_then(|e| e.expires_at),
            Self::Sequences { expires_at, .. }
            | Self::Scores { expires_at, .. }
            | Self::Set { expires_at, .. }
            | Self::Hash { expires_at, .. } => *expires_at,
        }
    }
}
impl Table {
    pub(in crate::byte_memory) fn scope_set<'a>(
        &'a self,
        b: Bucket,
        store: &ByteStore,
        compact: Option<&'a Container>,
    ) -> Option<ScopeEntry<'a>> {
        if let Some(base) = match compact {
            Some(Container::Sequence(z)) => Some(z),
            None => self.resident_sequence(b),
            _ => None,
        } {
            return Some(ScopeEntry::Sequences {
                base,
                expires_at: self.set_deadline_at(b),
                no_evict: self.bucket_protected(b),
                access: store.local_access(self.access_word(b)),
            });
        }
        if let Some(base) = match compact {
            Some(Container::ZSet(z)) => Some(z),
            None => self.resident_zset(b),
            _ => None,
        } {
            return Some(ScopeEntry::Scores {
                base,
                expires_at: self.set_deadline_at(b),
                no_evict: self.bucket_protected(b),
                access: store.local_access(self.access_word(b)),
            });
        }
        let (hash, set) = match compact {
            Some(Container::Sequence(_) | Container::ZSet(_)) => unreachable!(),
            Some(Container::Hash(h)) => (Some(h), None),
            Some(Container::Set(s)) => (None, Some(s)),
            None => (self.resident_hash(b), self.resident(b)),
        };
        if let Some(base) = hash {
            return Some(ScopeEntry::Hash {
                base,
                expires_at: self.set_deadline_at(b),
                no_evict: self.bucket_protected(b),
                access: store.local_access(self.access_word(b)),
            });
        }
        Some(ScopeEntry::Set {
            base: set?,
            expires_at: self.set_deadline_at(b),
            no_evict: self.bucket_protected(b),
            access: store.local_access(self.access_word(b)),
        })
    }
    fn apply_members(&mut self, b: Bucket, ops: &[Effect]) -> Option<super::RetiredPayload> {
        let t = self;
        let mut retired = None;
        let size = ops.last().unwrap().after;
        let apply = |s: &mut NativeSet| {
            for op in ops {
                s.apply_state(&op.member, op.state);
            }
        };
        match b {
            Bucket::Heap(i) => {
                let bank = &mut t.heap;
                let body = &mut bank.rows.get_bucket_mut(i).unwrap().body;
                let before = body.footprint();
                let Some(s) = body.data.set_mut() else {
                    unreachable!()
                };
                apply(s);
                if s.count() < DEMOTE {
                    let compact = Payload::Raw(s.encode_members());
                    if let Payload::Native(old) = std::mem::replace(&mut body.data, compact) {
                        retired = Some(Payload::Native(old));
                    }
                } else {
                    retired = s.invalidate().map(|x| Payload::Raw(x.into_vec()));
                }
                bank.allocated = bank.allocated - before + body.footprint();
            }
            Bucket::Long(i) => {
                let bank = &mut t.long;
                let body = &mut bank.rows.get_bucket_mut(i).unwrap().body;
                let before = body.footprint();
                let Some(s) = body.bytes.set_mut() else {
                    unreachable!()
                };
                apply(s);
                if s.count() < DEMOTE {
                    let compact = Payload::Raw(s.encode());
                    if let Payload::Native(old) = std::mem::replace(&mut body.bytes, compact) {
                        retired = Some(Payload::Native(old));
                    }
                } else {
                    retired = s.invalidate().map(|x| Payload::Raw(x.into_vec()));
                }
                body.value_len = (body.value_len & PACKED_NO_EVICT) | size;
                bank.allocated = bank.allocated - before + body.footprint();
            }
            _ => unreachable!(),
        }

        retired
    }
}
#[derive(Debug)]
struct Effect {
    member: Vec<u8>,
    prior: MemberState,
    state: MemberState,
    before: usize,
    after: usize,
}
#[derive(Debug)]
pub struct ContainerDelta {
    effects: Effects,
    previous: Option<Instant>,
    deadline: Option<Instant>,
    protected: bool,
    timed: bool,
    len: usize,
    count: usize,
    terms: usize,
    changed: bool,
    access: Option<u32>,
}
#[derive(Debug)]
enum Effects {
    Sequence(Box<crate::native::sequence::Patch>),
    Scores {
        ops: crate::native::ScoreEdits,
        after: usize,
        previous: Vec<Option<f64>>,
    },
    Members(Vec<Effect>),
    Fields {
        ops: crate::native::FieldEdits,
        after: usize,
        previous: Vec<Option<(Vec<u8>, u64)>>,
        projected: bool,
    },
}
#[cfg(feature = "persistence")]
type JournalEdits<'a, T> = (&'a [T], usize, usize, Option<Instant>, bool);
impl ContainerDelta {
    fn members(&self) -> &[Effect] {
        let Effects::Members(ops) = &self.effects else {
            unreachable!()
        };
        ops
    }
    pub(in crate::byte_memory) fn needs_projection(&self) -> bool {
        matches!(
            self.effects,
            Effects::Fields {
                projected: false,
                ..
            }
        )
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn fields(&self) -> Option<hash::HashGroup<'_>> {
        let Effects::Fields { ops, after, .. } = &self.effects else {
            return None;
        };
        Some(hash::HashGroup {
            ops,
            before: self.len,
            after: *after,
            deadline: self.deadline,
            protected: self.protected,
        })
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn sequences(&self) -> Option<JournalEdits<'_, u8>> {
        let Effects::Sequence(p) = &self.effects else {
            return None;
        };
        Some((p.log(), self.len, p.len(), self.deadline, self.protected))
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn scores(&self) -> Option<JournalEdits<'_, (Vec<u8>, Option<f64>)>> {
        let Effects::Scores { ops, after, .. } = &self.effects else {
            return None;
        };
        Some((ops, self.len, *after, self.deadline, self.protected))
    }
    pub(in crate::byte_memory) fn validate(&self, entry: ScopeEntry<'_>) -> io::Result<()> {
        if let Effects::Sequence(p) = &self.effects {
            if let ScopeEntry::Sequences {
                base,
                expires_at,
                no_evict,
                ..
            } = entry
                && self.previous == expires_at
                && self.protected == no_evict
                && p.check(&base.pages)
            {
                return Ok(());
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sequence predecessor changed",
            ));
        }
        if let Effects::Scores {
            ops,
            after,
            previous,
        } = &self.effects
        {
            if let ScopeEntry::Scores {
                base,
                expires_at,
                no_evict,
                ..
            } = entry
                && base.canonical_len() == self.len
                && base.count() == self.count
                && self.previous == expires_at
                && self.protected == no_evict
                && ops
                    .iter()
                    .zip(previous)
                    .all(|((k, _), s)| base.score(k) == *s)
                && base.projected(ops)? == *after
            {
                return Ok(());
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sorted set predecessor changed",
            ));
        }
        if let Effects::Fields {
            ops,
            after,
            previous,
            ..
        } = &self.effects
        {
            if let ScopeEntry::Hash {
                base,
                expires_at,
                no_evict,
                ..
            } = entry
                && base.canonical_len() == self.len
                && base.count == self.count
                && self.previous == expires_at
                && self.protected == no_evict
                && ops
                    .iter()
                    .zip(previous)
                    .all(|((k, _), v)| base.field(k) == v.as_ref().map(|(v, t)| (v.as_slice(), *t)))
                && base.projected(ops)? == *after
            {
                return Ok(());
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "hash predecessor changed",
            ));
        }
        if let ScopeEntry::Set {
            base,
            expires_at,
            no_evict,
            ..
        } = entry
            && base.canonical_len() == self.len
            && base.count() == self.count
            && base.terms.as_ref().map_or(0, |t| t.items.len()) == self.terms
            && self.protected == no_evict
            && self.previous == expires_at
            && self
                .members()
                .iter()
                .all(|op| base.state(&op.member) == op.prior)
        {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "container predecessor changed",
        ))
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn group<'a>(&'a self, key: &'a [u8]) -> MemberGroup<'a> {
        MemberGroup {
            key,
            deadline: self.deadline,
            renew: (self.previous != self.deadline).then_some((self.len, self.protected)),
            timed: self.timed.then_some(self.protected),
            edits: self
                .members()
                .iter()
                .map(|e| MemberEdit {
                    member: &e.member,
                    before: e.before,
                    after: e.after,
                    state: e.state,
                })
                .collect(),
        }
    }
}
impl ByteStore {
    // Keep the member delta through WAL acceptance. Only a compact predecessor
    // needs its small encoded replacement constructed for publication.
    pub(in crate::byte_memory) fn prepare_compact_edit(
        &self,
        t: &Table,
        b: Option<Bucket>,
        key: &[u8],
        temp: Option<&mut NativeSet>,
        edit: &mut crate::TransactionEdit,
    ) -> bool {
        if let (Some(small), crate::TransactionEdit::ContainerDelta(d)) = (temp, &*edit) {
            if d.timed {
                self.note_subexpiry(key);
            }
            if !d.changed {
                if let Some(word) = d.access {
                    t.set_access_word(b.expect("live compact set"), word);
                }
                return false;
            }
            for op in d.members() {
                small.apply_state(&op.member, op.state);
            }
            *edit = crate::TransactionEdit::Put {
                value: small.encode_members(),
                expires_at: d.deadline,
                no_evict: d.protected,
                access: d
                    .access
                    .map(crate::AccessMetadata::Word)
                    .unwrap_or_default(),
            };
        }
        true
    }
    pub(in crate::byte_memory) fn apply_container(
        &self,
        t: &mut Table,
        (_, id): (u64, usize),
        key: &[u8],
        b: Bucket,
        d: &ContainerDelta,
    ) -> Option<super::RetiredPayload> {
        if d.previous != d.deadline {
            t.set_deadline(b, d.deadline);
            self.note(&self.shards[id], key, d.deadline);
        }
        let mut old = None;
        if let Effects::Sequence(p) = &d.effects {
            if !p.log().is_empty() {
                old = t.publish_sequence(b, p);
            }
        } else if let Effects::Scores { ops, after, .. } = &d.effects {
            if !ops.is_empty() {
                old = t.publish_zset(b, ops, *after);
            }
        } else if let Effects::Fields { ops, after, .. } = &d.effects {
            if !ops.is_empty() {
                if d.timed {
                    self.note_subexpiry(key)
                }
                old = t.publish_hash(b, ops, *after);
            }
        } else if !d.members().is_empty() {
            if d.timed {
                self.note_subexpiry(key);
            }
            old = t.apply_members(b, d.members());
        }
        if d.changed {
            t.modified(b);
            t.touch(key);
        }
        if let Some(word) = d.access {
            t.set_access_word(b, word);
        }
        old
    }
}

struct Overlay<'a> {
    row: usize,
    now: u64,
    notify: fn(&[u8]),
    access: Option<crate::AccessState>,
    previous: Option<Instant>,
    deadline: std::cell::Cell<Option<Instant>>,
    key: &'a [u8],
    base: &'a NativeSet,
    // Deleting a key cuts off every predecessor, including its member
    // deadlines. Subsequent operations see the same empty base as creation.
    reset: std::cell::OnceCell<Box<NativeSet>>,
    replaced: std::cell::Cell<bool>,
    protected: bool,
    edits: std::cell::RefCell<std::collections::BTreeMap<Vec<u8>, MemberState>>,
    count: std::cell::Cell<usize>,
    changed: std::cell::Cell<bool>,
}
impl Overlay<'_> {
    fn current(&self) -> &NativeSet {
        self.reset.get().map_or(self.base, Box::as_ref)
    }
    fn observe(&self) {
        if self.count.get() != 0
            && let Some(access) = &self.access
        {
            access.reference().observe();
        }
    }
}
impl StagedMembers for Overlay<'_> {
    fn purge(&self, now: u64) -> Option<u64> {
        let terms = self.current().terms.as_ref()?;
        let mut changed = false;
        let next = terms.visit_due(0, now, &mut |member| {
            // An earlier command may have recreated or renewed this member.
            if self.state(member).expired(now) {
                changed |= self.assign(member, MemberState::Absent);
            }
        });
        if changed {
            self.finish();
        }
        next
    }
    fn replace_with_bytes(&self) -> (Option<u32>, bool) {
        self.replaced.set(true);
        if self.count.get() == 0 {
            return (None, false);
        }
        let word = self.access.as_ref().map(|state| {
            let access = state.reference();
            access.modified();
            access.word()
        });
        (word, self.protected && self.reset.get().is_none())
    }
    fn remove_key(&self) -> bool {
        if self.count.replace(0) == 0 {
            return false;
        }
        self.finish();
        true
    }
    fn finish(&self) {
        self.changed.set(true);
        if self.count.get() == 0 {
            self.deadline.set(None);
            self.edits.borrow_mut().clear();
            if self.base.count() != 0 {
                self.reset
                    .get_or_init(|| NativeSet::empty(&[], &self.base.totals));
            }
        }
        if let Some(a) = &self.access {
            if self.count.get() == 0 {
                a.reset();
            } else {
                a.reference().modified();
            }
        }
        (self.notify)(self.key);
    }
    fn state(&self, member: &[u8]) -> MemberState {
        self.edits
            .borrow()
            .get(member)
            .copied()
            .unwrap_or_else(|| self.current().state(member))
    }
    fn assign(&self, member: &[u8], state: MemberState) -> bool {
        let initial = self.current().state(member);
        let mut edits = self.edits.borrow_mut();
        let old = edits.get(member).copied().unwrap_or(initial);
        if old == state {
            return false;
        }
        if initial == state {
            edits.remove(member);
        } else {
            edits.insert(member.to_vec(), state);
        }
        self.count
            .set(self.count.get() - usize::from(old.live()) + usize::from(state.live()));
        true
    }
}
fn member_effects<'a>(
    base: &NativeSet,
    edits: &'a std::collections::BTreeMap<Vec<u8>, MemberState>,
) -> (Vec<MemberEdit<'a>>, bool) {
    let (mut n, mut size) = (base.count(), base.canonical_len());
    let timed = base.terms.as_ref();
    let mut left = timed.map_or(0, |t| t.items.len());
    let mut raw_size = size - if timed.is_some() { 12 * n } else { 0 };
    let ops = edits
        .iter()
        .filter(|(_, a)| a.live())
        .chain(edits.iter().filter(|(_, a)| !a.live()))
        .map(|(m, &state)| {
            let before = size;
            let prior = base.state(m);
            left -= usize::from(matches!(prior, MemberState::Until(_)));
            left += usize::from(matches!(state, MemberState::Until(_)));
            if prior.live() != state.live() {
                next_edit(m, state.live(), &mut n, &mut raw_size);
            }
            size = raw_size + if left != 0 { 12 * n } else { 0 };
            MemberEdit {
                member: m,
                state,
                before,
                after: size,
            }
        })
        .collect::<Vec<_>>();

    (ops, timed.is_some() || left != 0)
}

/// Dynamic scopes borrow the same overlay as a fixed-key batch. No shard
/// may be re-entered while the command scope owns its snapshot.
pub struct ScopedSets<'a> {
    batch: Batch<'a>,
}
impl<'a> ScopedSets<'a> {
    pub fn new(changed: fn(&[u8])) -> Self {
        Self {
            batch: Batch {
                selected: Default::default(),
                views: Vec::new(),
                sequences: Vec::new(),
                scores: Vec::new(),
                sequence_range: Default::default(),
                score_range: Default::default(),
                hashes: Vec::new(),
                hash_range: Default::default(),
                changed,
            },
        }
    }
    pub fn bind(&mut self, key: &'a [u8], entry: ScopeEntry<'a>, now: u64, bound: usize) -> bool {
        if !entry.can_stage(bound, true, false) {
            return false;
        }
        let row = self.batch.views.len()
            + self.batch.hashes.len()
            + self.batch.scores.len()
            + self.batch.sequences.len();
        if let ScopeEntry::Sequences {
            base,
            expires_at,
            no_evict,
            access,
        } = entry
        {
            self.batch.sequences.push(sequence::Pending::new(
                row,
                key,
                base,
                expires_at,
                no_evict,
                access,
                self.batch.changed,
            ));
            self.batch.select_rows(0..row + 1);
            return true;
        }
        if let ScopeEntry::Scores {
            base,
            expires_at,
            no_evict,
            access,
        } = entry
        {
            self.batch.scores.push(zset::Pending::new(
                row,
                key,
                base,
                expires_at,
                no_evict,
                access,
                self.batch.changed,
            ));
            self.batch.select_rows(0..row + 1);
            return true;
        }
        if let ScopeEntry::Hash {
            base,
            expires_at,
            no_evict,
            access,
        } = entry
        {
            self.batch.hashes.push(hash::Pending::new(
                row,
                key,
                base,
                expires_at,
                no_evict,
                access,
                self.batch.changed,
            ));
            self.batch.select_rows(0..row + 1);
            return true;
        }
        let ScopeEntry::Set {
            base,
            expires_at,
            no_evict,
            access,
        } = entry
        else {
            return false;
        };

        self.batch.views.push(Overlay {
            row,
            now,
            notify: self.batch.changed,
            access,
            previous: expires_at,
            deadline: expires_at.into(),
            base,
            reset: Default::default(),
            replaced: Default::default(),
            protected: no_evict,
            key,
            edits: Default::default(),
            count: base.count().into(),
            changed: false.into(),
        });
        self.batch.select_rows(0..row + 1);
        true
    }
    #[cfg(feature = "search")]
    pub fn bind_document(
        &mut self,
        key: &'a [u8],
        entry: ScopeEntry<'a>,
        now: u64,
        bound: usize,
        cache: &crate::native::search::order::Cache,
    ) -> bool {
        let ScopeEntry::Hash { base, .. } = &entry else {
            return false;
        };
        // The document projection is evaluated at the fixed transaction
        // time. A future deadline is not a deletion. Only inspect the
        // expired heap prefix if permanent fields alone are insufficient.
        if !base.can_stage(bound, true) {
            let mut expired = 0;
            if let Some(terms) = &base.terms {
                terms.visit_due(0, now, &mut |_| expired += 1);
            }
            if base.count.saturating_sub(expired) <= bound {
                return false;
            }
        }
        let Some(plan) = cache.plan(key) else {
            return false;
        };
        if !self.bind(key, entry, now, bound) {
            return false;
        }
        self.batch.hashes.last_mut().unwrap().projection = Some(Box::new(hash::Projection {
            plan,
            now,
            fields: Default::default(),
        }));
        true
    }
    /// Update document IDs in child execution order, before another child
    /// can observe the staged buckets. The primary remains a field delta.
    #[cfg(feature = "search")]
    pub fn project_documents(&self, staging: &impl crate::native::NativeBackend) -> io::Result<()> {
        for hash in &self.batch.hashes {
            if let Some(p) = &hash.projection
                && !p.fields.borrow().is_empty()
            {
                let mut fields = p.fields.borrow_mut();
                hash.with(|v| p.plan.stage_fields(staging, p.now, v, &fields))?;
                fields.clear();
            }
        }
        Ok(())
    }
    pub fn backend(&self) -> Option<&dyn SetBackend> {
        (!self.batch.views.is_empty()
            || !self.batch.hashes.is_empty()
            || !self.batch.sequences.is_empty()
            || !self.batch.scores.is_empty())
        .then_some(&self.batch)
    }
    pub fn finish(&self, mut put: impl FnMut(usize, crate::TransactionEdit)) -> io::Result<()> {
        for v in &self.batch.sequences {
            if let Some(edit) = v.effect()? {
                put(v.row, edit)
            }
        }
        for v in &self.batch.scores {
            if let Some(edit) = v.effect()? {
                put(v.row, edit)
            }
        }
        for view in &self.batch.hashes {
            if let Some(edit) = view.effect()? {
                put(view.row, edit)
            }
        }
        for view in &self.batch.views {
            if let Some(edit) = view.effect()? {
                put(view.row, edit);
            }
        }
        Ok(())
    }
}
impl Overlay<'_> {
    fn effect(&self) -> io::Result<Option<crate::TransactionEdit>> {
        use crate::{Change, TransactionEdit};
        let v = self;
        if v.replaced.get() {
            return Ok(None);
        }
        let access = v.access.as_ref().map(|a| a.word());
        let changed = v.changed.get();
        let deadline = v.deadline.get();
        let edits = v.edits.borrow();
        if !changed && (access.is_none() || v.count.get() == 0) {
            return Ok(None);
        }
        if v.count.get() == 0 {
            Ok(Some(Change::Delete.into()))
        } else if v.reset.get().is_some() || v.base.count() == 0 {
            let names = edits
                .iter()
                .filter_map(|(m, s)| s.stamp().map(|at| (m.as_slice(), at)))
                .collect();
            let Change::Put { value, .. } = crate::native::encode_set_expirations(&names)? else {
                return Err(io::Error::other("empty rebuilt set"));
            };
            Ok(Some(TransactionEdit::Put {
                value,
                expires_at: deadline,
                no_evict: false,
                access: access.map(crate::AccessMetadata::Word).unwrap_or_default(),
            }))
        } else {
            let base = v.base;
            let (ops, timed) = member_effects(base, &edits);
            Ok(Some(TransactionEdit::ContainerDelta(Box::new(
                ContainerDelta {
                    effects: Effects::Members(
                        ops.into_iter()
                            .map(|op| Effect {
                                member: op.member.to_vec(),
                                prior: base.state(op.member),
                                state: op.state,
                                before: op.before,
                                after: op.after,
                            })
                            .collect(),
                    ),
                    previous: v.previous,
                    deadline,
                    protected: v.protected,
                    timed,
                    len: base.canonical_len(),
                    count: base.count(),
                    terms: base.terms.as_ref().map_or(0, |t| t.items.len()),
                    changed,
                    access,
                },
            ))))
        }
    }
}
struct Batch<'a> {
    selected: std::cell::Cell<(usize, usize)>,
    views: Vec<Overlay<'a>>,
    sequences: Vec<sequence::Pending<'a>>,
    scores: Vec<zset::Pending<'a>>,
    sequence_range: std::cell::Cell<(usize, usize)>,
    score_range: std::cell::Cell<(usize, usize)>,
    hashes: Vec<hash::Pending<'a>>,
    hash_range: std::cell::Cell<(usize, usize)>,
    changed: fn(&[u8]),
}
impl Batch<'_> {
    fn active(&self, key: &[u8]) -> Option<&Overlay<'_>> {
        let (start, end) = self.selected.get();
        let rows = &self.views[start..end];
        let i = rows.binary_search_by_key(&key, |v| v.key).ok()?;
        let v = &rows[i];
        (!v.replaced.get()).then_some(v)
    }
}
impl SetBackend for Batch<'_> {
    fn edit_sequence(
        &self,
        key: &[u8],
        edit: crate::native::SequenceEdit<'_, '_>,
    ) -> Option<io::Result<()>> {
        Some(self.sequence_row(key)?.edit(edit))
    }
    fn edit_scores(
        &self,
        key: &[u8],
        edit: &mut crate::native::ScoreEdit<'_>,
    ) -> Option<io::Result<()>> {
        Some(self.score_row(key)?.edit(edit))
    }
    fn read_hash(
        &self,
        k: &[u8],
        read: &mut dyn FnMut(crate::native::HashSource<'_>),
    ) -> Option<io::Result<()>> {
        let h = self.hash_row(k)?;
        h.read(&mut |v| read(crate::native::HashSource::Resident(v)));
        Some(Ok(()))
    }
    fn edit_hash(
        &self,
        k: &[u8],
        edit: &mut crate::native::HashEdit<'_>,
    ) -> Option<io::Result<()>> {
        Some(self.hash_row(k)?.edit(edit))
    }
    fn clear_replacement(&self, row: usize) -> bool {
        let Ok(i) = self.views.binary_search_by_key(&row, |v| v.row) else {
            return false;
        };
        let v = &self.views[i];
        if !v.replaced.replace(false) {
            return false;
        }
        v.count.set(0);
        v.finish();
        true
    }
    fn select_rows(&self, range: std::ops::Range<usize>) {
        self.sequence_range.set((
            self.sequences.partition_point(|v| v.row < range.start),
            self.sequences.partition_point(|v| v.row < range.end),
        ));
        self.score_range.set((
            self.scores.partition_point(|v| v.row < range.start),
            self.scores.partition_point(|v| v.row < range.end),
        ));
        self.hash_range.set((
            self.hashes.partition_point(|v| v.row < range.start),
            self.hashes.partition_point(|v| v.row < range.end),
        ));
        self.selected.set((
            self.views.partition_point(|v| v.row < range.start),
            self.views.partition_point(|v| v.row < range.end),
        ));
    }
    fn staged_members(&self, key: &[u8]) -> Option<&dyn StagedMembers> {
        let view = self.active(key)?;
        view.observe();
        Some(view)
    }
    fn change_staged_deadline(
        &self,
        k: &[u8],
        at: Option<Instant>,
        accept: &mut dyn FnMut(Option<Instant>) -> bool,
    ) -> Option<bool> {
        let v = self.active(k)?;
        v.observe();
        if v.count.get() == 0 || !accept(v.deadline.get()) {
            return Some(false);
        }
        v.deadline.set(at);
        v.changed.set(true);
        if let Some(access) = &v.access {
            access.reference().modified();
        }
        (self.changed)(k);
        Some(true)
    }
    fn staged_set(&self, k: &[u8]) -> Option<(usize, Option<Instant>)> {
        if let Some(v) = self.active(k) {
            v.observe();
            Some((v.count.get(), v.deadline.get()))
        } else {
            self.hash_row(k)
                .map(hash::Pending::metadata)
                .or_else(|| self.sequence_row(k).map(sequence::Pending::metadata))
                .or_else(|| self.score_row(k).map(zset::Pending::metadata))
        }
    }
    fn visit_resident(&self, k: &[u8], f: &mut dyn FnMut(SetView)) -> io::Result<()> {
        if let Some(z) = self.sequence_row(k) {
            z.metadata();
            z.with(f);
            return Ok(());
        }
        if let Some(z) = self.score_row(k) {
            z.metadata();
            z.with(|v| f(SetView::Scores(v)));
            return Ok(());
        }
        if let Some(h) = self.hash_row(k) {
            h.read(&mut |v| f(SetView::Hash(v)));
            return Ok(());
        }
        let Some(view) = self.active(k) else {
            return Ok(());
        };
        view.observe();
        f(SetView::Overlay(
            view.current(),
            &view.edits.borrow(),
            view.count.get(),
        ));
        Ok(())
    }
    fn change_set_index(&self, k: &[u8], xs: &[&[u8]], add: bool) -> Option<io::Result<usize>> {
        let view = self.active(k)?;
        view.observe();
        if add && view.now != 0 {
            view.purge(view.now);
        }
        let mut n = 0;
        for &x in xs {
            if view.state(x).live() != add {
                view.assign(
                    x,
                    if add {
                        MemberState::Permanent
                    } else {
                        MemberState::Absent
                    },
                );
                n += 1;
            }
        }
        if n != 0 {
            view.finish();
        }
        Some(Ok(n))
    }
    fn pop_resident(
        &self,
        k: &[u8],
        random: &mut dyn FnMut(usize) -> usize,
        out: &mut Vec<u8>,
    ) -> Option<io::Result<usize>> {
        let view = self.active(k)?;
        view.purge(view.now);
        let count = view.count.get();
        if count == 0 {
            return Some(Ok(0));
        }
        // Sample the disjoint union of untouched and newly visible members.
        // Persist the selected member, never the random draw.
        let rank = random(count);
        {
            let edits = view.edits.borrow();
            // Unmodified leaves can be skipped using their counts. Only
            // leaves intersected by the transaction need a member walk.
            let mut pos = rank;
            let mut changed = edits.keys().peekable();
            let selected = view.current().leaves.iter().find_map(|leaf| {
                if changed
                    .peek()
                    .is_none_or(|m| m.as_slice() > leaf.get(leaf.len() - 1))
                {
                    if pos < leaf.len() {
                        return Some(leaf.get(pos));
                    }
                    pos -= leaf.len();
                    return None;
                }
                for i in 0..leaf.len() {
                    let x = leaf.get(i);
                    while changed.next_if(|m| m.as_slice() < x).is_some() {}
                    if changed.next_if(|m| m.as_slice() == x).is_some() {
                        continue;
                    }
                    if pos == 0 {
                        return Some(x);
                    }
                    pos -= 1;
                }
                None
            });
            let mut added = edits
                .iter()
                .filter_map(|(m, live)| live.live().then_some(m.as_slice()));
            out.extend_from_slice(selected.or_else(|| added.nth(pos)).expect("visible member"));
        }
        self.change_set_index(k, &[out.as_slice()], false)
    }
    fn pop_staged(
        &self,
        k: &[u8],
        count: usize,
        random: &mut dyn FnMut(usize) -> usize,
    ) -> Option<io::Result<Vec<Vec<u8>>>> {
        let view = self.active(k)?;
        if count != 0 {
            view.purge(view.now);
        }
        let len = view.count.get();
        let take = count.min(len);
        if take == 0 {
            view.observe();
            return Some(Ok(Vec::new()));
        }
        // A sparse partial shuffle needs O(returned members) ranks. Resolve
        // their bytes once, in order, without cloning the predecessor.
        let mut swaps = std::collections::BTreeMap::new();
        let mut positions = std::collections::BTreeMap::new();
        for i in 0..take {
            let j = i + random(len - i);
            let at = swaps.remove(&i).unwrap_or(i);
            let selected = if i == j {
                at
            } else {
                swaps.insert(j, at).unwrap_or(j)
            };
            positions.insert(selected, i);
        }
        let mut values = vec![Vec::new(); take];
        let mut rank = 0;
        let mut which = positions.into_iter().peekable();
        if let Err(e) = view.current().visit_overlay(&view.edits.borrow(), |m| {
            if let Some((_, slot)) = which.next_if(|&(n, _)| n == rank) {
                values[slot] = m.to_vec();
            }
            rank += 1;
            Ok(())
        }) {
            return Some(Err(e));
        }
        assert_eq!(rank, len);
        let refs: Vec<_> = values.iter().map(Vec::as_slice).collect();
        Some(self.change_set_index(k, &refs, false)?.map(|_| values))
    }
    fn intersection(
        &self,
        keys: &[&[u8]],
        visit: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<Option<usize>> {
        if keys.iter().all(|key| self.active(key).is_none()) {
            return Ok(None);
        }
        let inputs = keys
            .iter()
            .map(|k| self.active(k).ok_or_else(crate::native::wrong_type))
            .collect::<io::Result<Vec<_>>>()?;
        for v in &inputs {
            v.observe();
        }
        let Some(&source) = inputs.iter().min_by_key(|v| v.count.get()) else {
            return Ok(None);
        };
        if source.count.get() == 0 {
            return Ok(Some(0));
        }
        let mut n = 0;
        source
            .current()
            .visit_overlay(&source.edits.borrow(), |m| {
                if inputs.iter().all(|&v| {
                    if v.now != 0 {
                        let state = v.state(m);
                        state.live() && !state.expired(v.now)
                    } else {
                        std::ptr::eq(v, source) || v.state(m).live()
                    }
                }) {
                    visit(m)?;
                    n += 1;
                }
                Ok(())
            })?;
        Ok(Some(n))
    }
}
impl ByteStore {
    // Recovery owns the unopened table. Replay must not use live time to
    // expire a row that was live at the fixed recovery instant.
    #[cfg(feature = "persistence")]
    pub(crate) fn restore_set_delta(
        &mut self,
        key: &[u8],
        prior: usize,
        deadline: Option<Instant>,
        edits: &[(&[u8], Option<u64>)],
        len: usize,
        no_evict: bool,
    ) -> io::Result<bool> {
        // The private recovery table is discarded on any validation error.
        let (hash, id) = self.write_route(key);
        let mut t = self.shards[id].table.get_mut();
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid set effect");
        let b = t.find(hash, key).ok_or_else(invalid)?;
        if t.set_deadline_at(b) != deadline {
            return Err(invalid());
        }
        if t.resident(b).is_none() && t.promote_set(b, key, &self.totals).is_none() {
            return Ok(false);
        }
        let apply = |s: &mut NativeSet| -> io::Result<()> {
            if s.canonical_len() != prior {
                return Err(invalid());
            }
            for &(x, stamp) in edits {
                if s.count == 0 || x.len() > u32::MAX as usize {
                    return Err(invalid());
                }
                let state = stamp.map_or(MemberState::Absent, MemberState::present);
                if state == s.state(x) {
                    return Err(invalid());
                }
                s.apply_state(x, state);
            }
            s.invalidate();

            if s.count == 0 || s.count > u32::MAX as usize || s.canonical_len() != len {
                return Err(invalid());
            }
            Ok(())
        };
        match b {
            Bucket::Heap(i) => {
                let bank = &mut t.heap;
                let body = &mut bank.rows.get_bucket_mut(i).unwrap().body;
                let before = body.footprint();
                let Some(s) = body.data.set_mut() else {
                    unreachable!()
                };
                apply(s)?;
                if s.count < DEMOTE {
                    body.data = Payload::Raw(s.encode_members());
                }
                bank.allocated = bank.allocated - before + body.footprint();
            }
            Bucket::Long(i) => {
                let bank = &mut t.long;
                let body = &mut bank.rows.get_bucket_mut(i).unwrap().body;
                let before = body.footprint();
                let Some(s) = body.bytes.set_mut() else {
                    unreachable!()
                };
                apply(s)?;
                if s.count < DEMOTE {
                    body.bytes = Payload::Raw(s.encode());
                }
                body.value_len = (body.value_len & PACKED_NO_EVICT) | len;
                bank.allocated = bank.allocated - before + body.footprint();
            }
            _ => unreachable!(),
        }
        t.set_no_evict(b, no_evict);
        Ok(true)
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn with_set_predecessor<R>(
        &mut self,
        key: &[u8],
        prior: Option<usize>,
        deadline: Option<Instant>,
        f: impl FnOnce(Option<&[u8]>) -> io::Result<R>,
    ) -> io::Result<R> {
        let Some(size) = prior else {
            return f(None);
        };
        let (h, id) = self.write_route(key);
        let t = self.shards[id].table.get_mut();
        let row = t.find(h, key).map(|b| t.physical_entry(b)).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "missing set delta predecessor")
        })?;
        if row.value.len() != size || row.expires_at != deadline {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "set delta predecessor mismatch",
            ));
        }
        f(Some(row.value))
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn suspend_set_deadline(&mut self, key: &[u8], at: Instant) -> io::Result<()> {
        let (hash, id) = self.write_route(key);
        let mut t = self.shards[id].table.get_mut();
        let b = t
            .find(hash, key)
            .filter(|&b| t.set_deadline_at(b) == Some(at))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "set deadline mismatch"))?;
        t.set_deadline(b, None);
        Ok(())
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn resume_set_deadline(&mut self, key: &[u8], at: Instant) -> io::Result<()> {
        let (hash, id) = self.write_route(key);
        let mut t = self.shards[id].table.get_mut();
        let b = t
            .find(hash, key)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing set after redo"))?;
        t.set_deadline(b, Some(at));
        drop(t);
        self.note(&self.shards[id], key, Some(at));
        Ok(())
    }
    pub(crate) fn stage_members(
        &self,
        plan: crate::native::SetPlan<'_>,
        allow_deadlines: bool,
        run: &mut crate::native::SetRun<'_>,
        commit: impl FnOnce(
            &[Option<crate::EntryRef<'_, [u8]>>],
            &[crate::TransactionEdit],
        ) -> io::Result<()>,
    ) -> Option<io::Result<()>> {
        let crate::native::SetPlan {
            physical,
            member_keys,
            logical,
            bound,
            changed,
            published,
            millis,
            resident_only,
        } = plan;
        if logical.is_empty()
            || logical.len() > physical.len()
            || member_keys.len() != logical.len()
            || physical.iter().any(|k| Self::search_metadata_key(k))
        {
            return None;
        }
        // Reject duplicate transaction positions before acquiring any locks.
        // The logical order is sorted by the queue. Physical database prefixes
        // can change that order, so test uniqueness separately.
        let names = &physical[..logical.len()];
        if !names.windows(2).all(|w| w[0] < w[1])
            && names
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != names.len()
        {
            return None;
        }
        let routes: Vec<_> = physical.iter().map(|k| self.write_route(k)).collect();
        let mut ids: Vec<_> = routes.iter().map(|r| r.1).collect();
        ids.sort_unstable();
        ids.dedup();

        let mut scratch = Vec::with_capacity(logical.len());
        let mut old_rows = Vec::with_capacity(logical.len());
        let mut guards: Vec<_> = ids.iter().map(|&i| self.shards[i].table.write()).collect();
        if physical.iter().any(|key| self.set_needs_index(key)) {
            return None;
        }
        let mut batch = Batch {
            selected: Default::default(),
            views: Vec::with_capacity(logical.len()),
            sequences: Vec::new(),
            scores: Vec::new(),
            sequence_range: Default::default(),
            score_range: Default::default(),
            hashes: Vec::new(),
            hash_range: Default::default(),
            changed,
        };
        let mut locations = Vec::with_capacity(logical.len());
        let mut original = vec![None; physical.len()];
        let at = Instant::now();
        use crate::native::RowUse;
        for (i, &intent) in member_keys.iter().enumerate() {
            let k = physical[i];
            let (hash, id) = routes[i];
            let pos = ids.binary_search(&id).ok()?;
            let t = &guards[pos];
            let slot = t.find(hash, k);
            if intent == RowUse::Sequences {
                if let Some(b) = slot {
                    if t.set_deadline_at(b)
                        .is_some_and(|d| d <= at || !allow_deadlines)
                    {
                        return None;
                    }
                    if let Some(z) = t.prepare_sequence(b, k, &self.totals, true) {
                        let old = guards[pos].install_directory(b, Container::Sequence(*z));
                        old_rows.push(Some(Payload::Raw(old)));
                    }
                }
                continue;
            }
            if intent == RowUse::Scores {
                if let Some(b) = slot {
                    if t.set_deadline_at(b)
                        .is_some_and(|d| d <= at || !allow_deadlines)
                    {
                        return None;
                    }
                    if let Some(z) = t.prepare_zset(b, k, &self.totals) {
                        let old = guards[pos].install_directory(b, Container::ZSet(*z));
                        old_rows.push(Some(Payload::Raw(old)));
                    }
                }
                continue;
            }
            if intent.uses_fields()
                && let Some(b) = slot
                && t.resident_hash(b).is_some()
            {
                if t.set_deadline_at(b)
                    .is_some_and(|d| d <= at || !allow_deadlines)
                {
                    return None;
                }
                continue;
            }
            if intent == RowUse::Bytes
                || intent.uses_fields()
                || (intent == RowUse::Value && slot.and_then(|b| t.resident(b)).is_none())
            {
                if let Some(b) = slot
                    && (t.set_deadline_at(b).is_some_and(|d| d <= at))
                {
                    return None;
                }
                continue;
            }
            if resident_only
                && !slot.is_some_and(|b| {
                    t.resident(b).is_some()
                        || matches!(t.physical_entry(b).value, [crate::native::ESC, b'U', ..])
                })
            {
                return None;
            }
            let Some(b) = slot else {
                scratch.push(Some(NativeSet::empty(&[], &self.totals)));
                locations.push((i, pos, None));
                continue;
            };
            if t.set_deadline_at(b)
                .is_some_and(|d| d <= at || !allow_deadlines)
            {
                return None;
            }
            let temp = if t.resident(b).is_some() {
                None
            } else if intent == RowUse::MemberOrBytes
                && !matches!(
                    t.physical_entry(b).value,
                    [crate::native::ESC, b's' | b'S' | b'u' | b'U', ..]
                )
            {
                // Let the ordinary byte handler decide type and error priority.
                // Never make a sibling set pay for this row's representation.
                continue;
            } else if matches!(
                t.physical_entry(b).value,
                [crate::native::ESC, b'S' | b'U', ..]
            ) {
                // A large first SADD or restored image has no directory yet.
                // Change representation once without a logical write.
                let t = &mut guards[pos];
                let previous = t.promote_set(b, k, &self.totals)?;
                old_rows.push(Some(Payload::Raw(previous)));
                None
            } else {
                Some(NativeSet::promote(
                    t.physical_entry(b).value,
                    &[],
                    &self.totals,
                    1,
                )?)
            };
            scratch.push(temp);
            locations.push((i, pos, Some(b)));
        }
        // Finish all promotions before borrowing byte rows. No resident
        // image is requested by a metadata-only operation.
        let mut resident = locations.iter().peekable();
        for (i, row) in original.iter_mut().enumerate().take(logical.len()) {
            if resident.next_if(|l| l.0 == i).is_none() {
                let (h, id) = routes[i];
                let t = &guards[ids.binary_search(&id).ok()?];
                if member_keys[i] == RowUse::Sequences
                    && let Some(b) = t.find(h, physical[i])
                    && let Some(base) = t.resident_sequence(b)
                    && base.pages.can_stage(bound)
                {
                    batch.sequences.push(sequence::Pending::new(
                        i,
                        logical[i],
                        base,
                        t.set_deadline_at(b),
                        t.bucket_protected(b),
                        self.local_access(t.access_word(b)),
                        changed,
                    ));
                } else if member_keys[i] == RowUse::Scores
                    && let Some(b) = t.find(h, physical[i])
                    && let Some(base) = t.resident_zset(b)
                    && base.count() > bound
                    && base.count().saturating_add(bound) <= u32::MAX as usize
                {
                    batch.scores.push(zset::Pending::new(
                        i,
                        logical[i],
                        base,
                        t.set_deadline_at(b),
                        t.bucket_protected(b),
                        self.local_access(t.access_word(b)),
                        changed,
                    ));
                } else if member_keys[i].uses_fields()
                    && let Some(b) = t.find(h, physical[i])
                    && let Some(base) = t.resident_hash(b)
                    && base.can_stage(bound, member_keys[i] == RowUse::PurgeFields)
                {
                    batch.hashes.push(hash::Pending::new(
                        i,
                        logical[i],
                        base,
                        t.set_deadline_at(b),
                        t.bucket_protected(b),
                        self.local_access(t.access_word(b)),
                        changed,
                    ));
                } else {
                    *row = t.find(h, physical[i]).map(|b| t.physical_entry(b));
                }
            }
        }
        for (&(i, pos, b), temp) in locations.iter().zip(&scratch) {
            let name = logical[i];
            let base = temp.as_deref().or_else(|| guards[pos].resident(b?))?;
            let now = if base.has_terms() { millis() } else { 0 };
            if (base.count() != 0
                && base.count() <= bound
                && b.is_some_and(|bucket| {
                    guards[pos].set_deadline_at(bucket).is_some()
                        || guards[pos].bucket_protected(bucket)
                }))
                || base.count().checked_add(bound)? > u32::MAX as usize
            {
                return None;
            }
            batch.views.push(Overlay {
                row: i,
                now,
                notify: changed,
                access: self.local_access(b.map_or(0, |bucket| guards[pos].access_word(bucket))),
                previous: b.and_then(|bucket| guards[pos].set_deadline_at(bucket)),
                deadline: b
                    .and_then(|bucket| guards[pos].set_deadline_at(bucket))
                    .into(),
                base,
                reset: Default::default(),
                replaced: Default::default(),
                protected: b.is_some_and(|bucket| guards[pos].bucket_protected(bucket)),
                key: name,
                edits: Default::default(),
                count: base.count().into(),
                changed: false.into(),
            });
        }
        batch.select_rows(0..logical.len());
        let mut bytes = match run(&batch, &original) {
            Ok(edits) => edits,
            Err(e) => return Some(Err(e)),
        };
        if let Err(e) = crate::TransactionEdit::validate(&bytes, &original) {
            return Some(Err(e));
        }
        // After a replacement the ordinary byte rows own the lineage,
        // including any later DEL and recreation in this transaction.
        for (&(i, _, _), view) in locations.iter().zip(&batch.views) {
            match &bytes[i] {
                crate::TransactionEdit::Value(crate::Change::Keep) if !view.replaced.get() => {}
                crate::TransactionEdit::Put { .. }
                | crate::TransactionEdit::Value(crate::Change::Delete)
                    if view.replaced.get() => {}
                _ => return Some(Err(io::Error::other("unexpected edit to a staged set"))),
            }
        }
        for view in &batch.views {
            let edits = view.edits.borrow();
            if (!resident_only
                && edits.len().saturating_sub(bound)
                    > view.base.terms.as_ref().map_or(0, |t| t.items.len()))
                || edits.keys().any(|m| m.len() > u32::MAX as usize)
            {
                return Some(Err(io::Error::other("staged set exceeded bounds")));
            }
            drop(edits);
            match view.effect() {
                Ok(Some(edit)) => bytes[view.row] = edit,
                Ok(None) => {}
                Err(err) => return Some(Err(err)),
            }
        }
        for view in &batch.hashes {
            if !matches!(
                bytes[view.row],
                crate::TransactionEdit::Value(crate::Change::Keep)
            ) {
                return Some(Err(io::Error::other("conflicting hash edits")));
            }
            match view.effect() {
                Ok(Some(edit)) => bytes[view.row] = edit,
                Ok(None) => {}
                Err(err) => return Some(Err(err)),
            }
        }
        for view in &batch.sequences {
            if !matches!(
                bytes[view.row],
                crate::TransactionEdit::Value(crate::Change::Keep)
            ) {
                return Some(Err(io::Error::other("conflicting sequence edits")));
            }
            match view.effect() {
                Ok(Some(edit)) => bytes[view.row] = edit,
                Ok(None) => {}
                Err(err) => return Some(Err(err)),
            }
        }
        for view in &batch.scores {
            if !matches!(
                bytes[view.row],
                crate::TransactionEdit::Value(crate::Change::Keep)
            ) {
                return Some(Err(io::Error::other("conflicting score edits")));
            }
            match view.effect() {
                Ok(Some(edit)) => bytes[view.row] = edit,
                Ok(None) => {}
                Err(err) => return Some(Err(err)),
            }
        }
        drop(batch);
        if let Err(e) = commit(&original, &bytes) {
            return Some(Err(e));
        }
        drop(original);
        let mut temps = locations.iter().zip(&mut scratch).peekable();
        for (i, mut edit) in bytes.into_iter().enumerate() {
            let temp = temps
                .next_if(|(loc, _)| loc.0 == i)
                .and_then(|(_, s)| s.as_deref_mut());
            if matches!(edit, crate::TransactionEdit::Value(crate::Change::Keep)) {
                continue;
            }
            let (h, id) = routes[i];
            let t = &mut guards[ids.binary_search(&id).unwrap()];
            let key = physical[i];
            let b = t.find(h, key);
            // A mixed batch bypasses the engine's ordinary byte commit hook.
            // Register final images (including stream producer records) only
            // after durable acceptance and before releasing the row locks.
            crate::native::note_subexpiry_edit(self, key, &edit);
            if !self.prepare_compact_edit(t, b, key, temp, &mut edit) {
                continue;
            }
            let change = super::super::transaction::RowChange::<Vec<u8>>::from(edit)
                .inherit(b.is_some_and(|b| t.bucket_protected(b)));
            old_rows.push(self.apply_change(t, routes[i], key, b, change));
        }
        published();
        drop(guards);
        Some(Ok(()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::Native;
    #[test]
    fn retirement_releases_shard_before_destroying_set() {
        for key in [b"k".as_slice(), b"packed key longer than 16"] {
            for op in 0..8 {
                let db = Arc::new(ByteStore::new(1));
                let data: Vec<_> = (0u32..512).map(u32::to_be_bytes).collect();
                let xs: Vec<_> = data.iter().map(|v| v.as_slice()).collect();
                let c = Native::new(db.as_ref());
                c.sadd(key, &xs).unwrap();
                c.sadd(key, &[xs[1]]).unwrap();
                let raw = db.get_owned(key).unwrap();
                if op == 4 {
                    db.expire(
                        key,
                        Some(Instant::now() + std::time::Duration::from_millis(5)),
                    )
                    .unwrap();
                }
                let owner = db.clone();
                RELEASE.with(|probe| {
                    probe.replace(Some(Box::new(move || {
                        assert!(owner.shards[0].table.try_read().is_some(), "op={op}");
                    })))
                });
                match op {
                    0 => db.set(key, b"replace"),
                    1 => assert!(db.delete(key).unwrap()),
                    2 => assert_eq!(db.take(key).unwrap(), raw),
                    3 => assert_eq!(db.insert_bytes(key, vec![42; 4096]).unwrap(), raw),
                    4 => {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        db.sweep().unwrap();
                    }
                    5 => {
                        assert!(
                            db.edit_field::<1>(key, 0, |_| Ok(()), |_, _, _| Ok(()))
                                .unwrap()
                        );
                        assert_eq!(db.get_owned(key).unwrap(), raw);
                    }
                    6 => assert!(c.evict_if_eligible(key, false).unwrap()),
                    _ => {
                        db.remove_many(vec![key.to_vec()]).unwrap();
                    }
                }
                assert!(
                    RELEASE.with(|probe| probe.take().is_none()),
                    "no retirement op={op}"
                );
            }
        }
    }
    #[test]
    fn canonical_across_sparse_boundary_and_repeated_promotion() {
        let db = ByteStore::new(4);
        let c = Native::new(&db);
        let data: Vec<_> = (0u32..512).map(u32::to_be_bytes).collect();
        let xs: Vec<_> = data.iter().map(|x| x.as_slice()).collect();
        for k in [b"a".as_slice(), b"large physical key with suffix"] {
            c.sadd(k, &xs).unwrap();
            c.sadd(k, &[xs[0]]).unwrap();
            let mut n = xs.len();
            for m in [
                257, 129, 96, 65, 64, 63, 48, 32, 31, 10, 64, 65, 128, 256, 512,
            ] {
                if m < n {
                    c.srem(k, &xs[m..n]).unwrap();
                } else {
                    c.sadd(k, &xs[n..m]).unwrap();
                }
                n = m;
                let expected =
                    crate::native::encode_set(&xs[..n].iter().copied().collect()).unwrap();
                let crate::Change::Put { value, .. } = expected else {
                    panic!()
                };
                assert_eq!(db.get_owned(k).unwrap(), value);
                db.read(k, |raw| assert_eq!(raw, Some(value.as_slice())));
            }
        }
    }
    #[test]
    fn deadline_heap_tracks_moves_ties_and_cancelled_minima() {
        let mut terms = MemberTimes::new();
        let mut model = std::collections::BTreeMap::new();
        for i in 0..4000u32 {
            let key = (i.wrapping_mul(37) % 193).to_be_bytes();
            let stamp = u64::from(i.wrapping_mul(53) % 29) + 1;
            if i % 7 == 0 {
                assert_eq!(terms.remove(&key), model.remove(&key).is_some());
            } else {
                terms.put(&key, stamp);
                model.insert(key, stamp);
            }
            assert_eq!(terms.get(&key), model.get(&key).copied());
            if i % 31 == 0 {
                let mut due = Vec::new();
                let next = terms.visit_due(0, stamp, &mut |k| due.push(k.to_vec()));
                due.sort_unstable();
                assert_eq!(
                    due,
                    model
                        .iter()
                        .filter(|(_, v)| **v < stamp)
                        .map(|(k, _)| k.to_vec())
                        .collect::<Vec<_>>()
                );
                assert_eq!(next, model.values().copied().filter(|&v| v >= stamp).min());
            }
        }
    }
    #[test]
    fn sparse_expiry_uses_resident_members_without_snapshot() {
        let db = ByteStore::new(4);
        let c = Native::new(&db);
        let names: Vec<_> = (0u32..512).map(u32::to_be_bytes).collect();
        let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
        let k = b"timed set with long key";
        let fresh = || {
            assert_eq!(
                db.read_set_index(k, |s| s.image.get().is_none()),
                Some(true)
            )
        };
        c.sadd(k, &xs).unwrap();
        c.sadd(k, &[b"extra"]).unwrap();
        let stamp = 2_000_000_000_000;
        let always = crate::native::SetExpireCondition::Always;
        assert_eq!(
            c.smember_expire(k, &[xs[0]], Some(stamp), always).unwrap(),
            [1]
        );
        fresh();
        assert_eq!(c.key_type(k).unwrap(), "set");
        fresh();
        assert!(c.sismember(k, xs[0]).unwrap());
        assert_eq!(
            c.smember_ttls(k, &[xs[0], xs[1]], true, false).unwrap(),
            [stamp as i64, -1]
        );
        fresh();
        db.sweep_native_expiry(&db, 16).unwrap();
        fresh();
        assert_eq!(c.sadd(k, &[xs[0], b"later"]).unwrap(), 1);
        fresh();
        assert_eq!(c.srem(k, &[xs[1]]).unwrap(), 1);
        fresh();
        assert!(c.smove(k, b"dest", xs[0]).unwrap());
        assert_eq!(
            c.smember_ttls(b"dest", &[xs[0]], true, false).unwrap(),
            [stamp as i64]
        );
        fresh();
        assert_eq!(db.read_set_index(k, |s| s.terms.is_none()), Some(true));
    }
    #[test]
    fn staged_changes_publish_together_without_bytes() {
        let db = ByteStore::new(4);
        db.configure_access(crate::AccessConfig {
            mode: crate::AccessMode::Lfu,
            lfu_log_factor: 0,
            lfu_decay_minutes: 0,
        })
        .unwrap();
        let k = b"overlapping member edits";
        let names: Vec<_> = (0u32..256).map(u32::to_be_bytes).collect();
        let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
        let c = Native::new(&db);
        c.sadd(k, &xs).unwrap();
        c.sadd(k, &[b"keep"]).unwrap();
        for fail in [true, false] {
            let freq = db.key_memory(k).unwrap().frequency;
            let result = db
                .stage_members(
                    crate::native::SetPlan {
                        physical: &[k],
                        member_keys: &[crate::native::RowUse::Members],
                        millis: &|| 0,
                        resident_only: false,
                        logical: &[k],
                        bound: 6,
                        changed: |_| {},
                        published: || {},
                    },
                    false,
                    &mut |s, _| {
                        assert_eq!(
                            s.change_set_index(k, &[b"a", b"a", b"b"], true).unwrap()?,
                            2
                        );
                        assert_eq!(s.change_set_index(k, &[b"a", xs[0]], false).unwrap()?, 2);
                        s.visit_resident(k, &mut |v| {
                            let SetView::Overlay(_, map, n) = v else {
                                panic!()
                            };
                            assert_eq!(n, 257);
                            assert_eq!(map.len(), 2);
                        })?;
                        let _peek = crate::AccessNoTouch::enter();
                        s.visit_resident(k, &mut |_| {})?;
                        Ok(vec![crate::Change::Keep.into()])
                    },
                    |_, edits| {
                        let crate::TransactionEdit::ContainerDelta(d) = &edits[0] else {
                            panic!()
                        };
                        let ops = d.members();
                        assert_eq!(ops.len(), 2);
                        assert_eq!(ops[0].after, ops[1].before);
                        if fail {
                            Err(io::Error::other("rejected"))
                        } else {
                            Ok(())
                        }
                    },
                )
                .unwrap();
            assert_eq!(result.is_err(), fail);
            assert_eq!(
                db.key_memory(k).unwrap().frequency,
                freq + if fail { 0 } else { 3 }
            );
            assert_eq!(c.sismember(k, xs[0]).unwrap(), fail);
            assert_eq!(c.sismember(k, b"b").unwrap(), !fail);
            assert_eq!(
                db.read_set_index(k, |s| s.image.get().is_none()),
                Some(true)
            );
        }
    }
    #[test]
    fn staged_expiry_removes_only_due_predecessors_and_respects_commit_failure() {
        let db = ByteStore::new(4);
        let key = b"timed";
        let names: Vec<_> = (0u32..256).map(u32::to_be_bytes).collect();
        let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
        let c = Native::new(&db);
        c.sadd(key, &xs).unwrap();
        c.sadd(key, &[b"keep"]).unwrap();
        let at = 2_000_000_000_000;
        c.smember_expire(
            key,
            &xs[..16],
            Some(at),
            crate::native::SetExpireCondition::Always,
        )
        .unwrap();
        for fail in [true, false] {
            let result = db
                .stage_members(
                    crate::native::SetPlan {
                        physical: &[key],
                        logical: &[key],
                        member_keys: &[crate::native::RowUse::Members],
                        bound: 2,
                        changed: |_| {},
                        published: || {},
                        millis: &|| at + 1,
                        resident_only: false,
                    },
                    false,
                    &mut |s, _| {
                        let v = s.staged_members(key).unwrap();
                        assert_eq!(v.purge(at), Some(at));
                        assert_eq!(s.change_set_index(key, &[xs[0]], true).unwrap()?, 1);
                        assert_eq!(s.change_set_index(key, &[xs[1]], true).unwrap()?, 1);
                        assert_eq!(v.state(xs[0]), MemberState::Permanent);
                        assert_eq!(s.staged_set(key), Some((243, None)));
                        Ok(vec![crate::Change::Keep.into()])
                    },
                    |_, edits| {
                        let crate::TransactionEdit::ContainerDelta(d) = &edits[0] else {
                            panic!()
                        };
                        assert_eq!(d.members().len(), 16);
                        if fail {
                            Err(io::Error::other("rejected"))
                        } else {
                            Ok(())
                        }
                    },
                )
                .unwrap();
            assert_eq!(result.is_err(), fail);
            assert_eq!(
                db.read_set_index(key, |s| (s.image.get().is_none(), s.count(), s.has_terms())),
                Some((true, if fail { 257 } else { 243 }, fail))
            );
        }
    }
    #[test]
    fn deletion_cuts_off_the_base_and_discards_private_deadlines() {
        let db = ByteStore::new(4);
        let key = b"set";
        let names: Vec<_> = (0u32..256).map(u32::to_be_bytes).collect();
        let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
        let c = Native::new(&db);
        c.sadd(key, &xs).unwrap();
        c.sadd(key, &[b"keep"]).unwrap();
        for fail in [true, false] {
            let result=db.stage_members(crate::native::SetPlan{
                physical:&[key],logical:&[key],member_keys:&[crate::native::RowUse::Members],bound:4,
                changed: |_|{},published:||{},millis:&||0,resident_only:false,
            },false,&mut |s,_|{
                let v=s.staged_members(key).unwrap();
                assert!(v.assign(xs[0],MemberState::present(100)));
                v.finish();
                assert!(v.remove_key());
                assert!(!v.remove_key());
                assert_eq!(v.state(xs[0]),MemberState::Absent);
                assert!(v.assign(xs[0],MemberState::Permanent));
                v.finish();
                assert_eq!(s.staged_set(key),Some((1,None)));
                assert_eq!(v.state(xs[1]),MemberState::Absent);
                Ok(vec![crate::Change::Keep.into()])
            },|_,edits|{
                assert!(matches!(&edits[0],crate::TransactionEdit::Put {value,..} if value.len()<32));
                if fail {Err(io::Error::other("rejected"))} else {Ok(())}
            }).unwrap();
            assert_eq!(result.is_err(), fail);
            if fail {
                assert_eq!(
                    db.read_set_index(key, |s| s.image.get().is_none()),
                    Some(true)
                );
            }
            assert_eq!(c.scard(key).unwrap(), if fail { 257 } else { 1 });
            assert!(c.sismember(key, xs[0]).unwrap());
            assert_eq!(c.sismember(key, xs[1]).unwrap(), fail);
        }
    }
    #[test]
    fn failed_publish_keeps_the_predecessor() {
        let db = ByteStore::new(4);
        let k = b"published";
        let names: Vec<_> = (0u32..256).map(u32::to_be_bytes).collect();
        let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
        let c = Native::new(&db);
        c.sadd(k, &xs).unwrap();
        c.sadd(k, &[b"live"]).unwrap();
        let h = db.hash.hash_bytes(k);
        std::thread::scope(|scope| {
            let (ready, recv) = std::sync::mpsc::channel();
            let (done, ack) = std::sync::mpsc::channel();
            let db = &db;
            let reader = scope.spawn(move || {
                recv.recv().unwrap();
                assert!(db.shards[db.shard_id(h)].table.try_read().is_none());
                done.send(()).unwrap();
                assert!(!Native::new(db).sismember(k, b"pending").unwrap());
            });
            let mut fail = |edits: &[MemberEdit], _: Option<Instant>| {
                assert_eq!(edits.len(), 1);
                ready.send(()).unwrap();
                ack.recv().unwrap();
                Err(io::Error::other("commit failed"))
            };
            assert!(
                db.edit_set_index(
                    k,
                    &[b"pending"],
                    true,
                    Some((false, &mut fail)),
                    false,
                    None
                )
                .unwrap()
                .is_err()
            );
            reader.join().unwrap();
        });
        assert_eq!(c.scard(k).unwrap(), 257);
    }
    #[test]
    fn native_charges_follow_growth_images_and_retirement() {
        for key in [b"k".as_slice(), b"packed key longer than 16"] {
            let db = ByteStore::new(1);
            let api = Native::new(&db);
            let names: Vec<_> = (0u32..4096).map(u32::to_be_bytes).collect();
            let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
            api.sadd(key, &xs).unwrap();
            for i in [4096usize, 3100, 512, 64, 31, 0] {
                if i == xs.len() {
                    api.sadd(key, &[xs[0]]).unwrap();
                } else {
                    api.srem(key, &xs[i..]).unwrap();
                }
                db.shrink_to_fit();
                let before = db.memory_usage();
                let rows = db.shards[0].table.read();
                assert_eq!(
                    rows.heap.allocated,
                    rows.heap
                        .rows
                        .iter()
                        .fold(super::super::Footprint::default(), |a, r| a + r
                            .body
                            .footprint())
                );
                assert_eq!(
                    rows.long.allocated,
                    rows.long
                        .rows
                        .iter()
                        .fold(super::super::Footprint::default(), |a, r| a + r
                            .body
                            .footprint())
                );
                drop(rows);
                let raw = db.get_owned(key);
                assert_eq!(
                    before.payload_bytes,
                    raw.as_ref().map_or(0, |v| v.len() + key.len())
                );
                db.shrink_to_fit();
                assert_eq!(db.memory_usage().allocated_bytes, before.allocated_bytes);
            }
        }
    }

    #[test]
    fn scoped_first_edit_adopts_the_directory_only_after_commit() {
        let db = ByteStore::new(4);
        let native = Native::new(&db);
        let members: Vec<_> = (0_u32..512).map(u32::to_be_bytes).collect();
        let names: Vec<_> = members.iter().map(|x| x.as_slice()).collect();
        for key in [b"s".as_slice(), b"packed key beyond sixteen bytes"] {
            native.sadd(key, &names).unwrap();
            let raw = db.get_owned(key).unwrap();
            assert!(db.read_set_index(key, |_| ()).is_none());
            for fail in [true, false] {
                let result = db.transaction_scope_after(
                    |read| {
                        read.prepare_set_peers(&mut std::iter::once(key));
                        let mut sets = ScopedSets::new(|_| {});
                        assert!(sets.bind(key, read.scope_entry(key), 0, 1));
                        assert_eq!(
                            sets.backend()
                                .unwrap()
                                .change_set_index(key, &[b"x"], true)
                                .unwrap()?,
                            1
                        );
                        let mut edits = Vec::new();
                        sets.finish(|_, e| edits.push((key.to_vec(), e)))?;
                        Ok((edits, ()))
                    },
                    |_, edits| {
                        assert!(matches!(
                            &edits[0].1,
                            crate::TransactionEdit::ContainerDelta(_)
                        ));
                        if fail {
                            Err(io::Error::other("refuse publication"))
                        } else {
                            Ok(())
                        }
                    },
                    || {},
                );
                assert_eq!(result.is_err(), fail);
                if fail {
                    assert!(db.read_set_index(key, |_| ()).is_none());
                    assert_eq!(db.get_owned(key).unwrap(), raw);
                }
            }
            assert_eq!(
                db.read_set_index(key, |s| (s.count(), s.image.get().is_none())),
                Some((513, true))
            );
            assert!(native.sismember(key, b"x").unwrap());
            assert_eq!(native.scard(key).unwrap(), 513);
            let encoded = db.get_owned(key).unwrap();
            db.set(key, &encoded);
            assert_eq!(native.scard(key).unwrap(), 513);
        }
    }
    #[test]
    fn overlapping_images_and_demotion() {
        let db = ByteStore::new(4);
        let c = Native::new(&db);
        let keys: &[&[u8]] = &[b"a", b"this key is deliberately long"];
        let names: Vec<_> = (0u32..256).map(u32::to_le_bytes).collect();
        let xs: Vec<_> = names.iter().map(|x| x.as_slice()).collect();
        for &k in keys {
            assert_eq!(c.sadd(k, &xs).unwrap(), 256);
            assert_eq!(c.sadd(k, &[b"new", b"new"]).unwrap(), 1);
            assert_eq!(c.scard(k).unwrap(), 257);
            assert!(c.sismember(k, b"new").unwrap());
            assert_eq!(c.smembers(k).unwrap().len(), 257);
            assert_eq!(
                db.read_set_index(k, |s| s.image.get().is_none()),
                Some(true)
            );
        }
        let before = db.memory_usage();
        let (a, b) = db
            .transaction_scope(|view| {
                let x = view.entry(keys[0]).unwrap().value;
                let y = view.entry(keys[1]).unwrap().value;
                assert_eq!(x, y);
                assert!(std::ptr::eq(x, view.entry(keys[0]).unwrap().value));
                Ok((vec![], (x.to_vec(), y.to_vec())))
            })
            .unwrap();
        let cached = db.memory_usage();
        assert_eq!(
            cached.allocated_bytes - before.allocated_bytes,
            a.len() + b.len() + keys[1].len()
        );
        db.shrink_to_fit();
        for &k in keys {
            assert_eq!(
                db.read_set_index(k, |s| s.image.get().is_none()),
                Some(true)
            );
            assert_eq!(db.get_owned(k).unwrap(), a);
            assert_eq!(
                db.read_set_index(k, |s| s.image.get().is_none()),
                Some(true)
            );
            db.read(k, |v| assert_eq!(v, Some(a.as_slice())));
            assert_eq!(c.srem(k, &[b"new", b"new"]).unwrap(), 1);
            assert_eq!(
                db.read_set_index(k, |s| s.image.get().is_none()),
                Some(true)
            );
            assert_ne!(db.get_owned(k).unwrap(), a);
            db.set(k, &a);
            assert_eq!(c.scard(k).unwrap(), 257);
            assert_eq!(c.srem(k, &xs[..230]).unwrap(), 230);
            assert_eq!(c.scard(k).unwrap(), 27);
            assert_eq!(db.read_set_index(k, |_| ()), None);
            assert!(db.delete(k).unwrap());
        }
        assert_eq!(db.memory_usage().payload_bytes, 0);
    }

    #[test]
    fn split_overlap_expire_and_pop() {
        use crate::native::{SetBackend, SetExpireCondition, SetView};
        let db = ByteStore::new(8);
        let c = Native::new(&db);
        let mut data = std::collections::BTreeSet::new();
        for i in 0u32..2048 {
            let mut x = vec![0; (i % 12) as usize];
            x.extend_from_slice(&i.to_le_bytes());
            data.insert(x);
        }
        data.insert(Vec::new());
        let xs: Vec<_> = data.iter().map(Vec::as_slice).collect();
        for k in [b"a", b"b"] {
            c.sadd(k, &xs[..200]).unwrap();
            for &x in xs[200..].iter().rev() {
                assert_eq!(c.sadd(k, &[x, x]).unwrap(), 1);
            }
            assert_eq!(
                c.smembers(k)
                    .unwrap()
                    .iter()
                    .map(Vec::as_slice)
                    .collect::<Vec<_>>(),
                xs
            );
        }
        let mut seen = Vec::new();
        assert_eq!(
            db.intersection(&[b"a", b"b", b"a"], &mut |x| {
                seen.push(x.to_vec());
                Ok(())
            })
            .unwrap(),
            Some(xs.len())
        );
        assert!(seen.iter().map(Vec::as_slice).eq(xs.iter().copied()));
        db.transaction_scope(|v| {
            assert!(matches!(v.set_view(b"a"), SetView::Resident(_)));
            Ok((vec![], ()))
        })
        .unwrap();
        assert_eq!(
            c.spop_count(b"a", 1, |n| n / 2).unwrap(),
            vec![xs[xs.len() / 2]]
        );
        assert_eq!(
            db.read_set_index(b"a", |s| s.image.get().is_none()),
            Some(true)
        );
        assert_eq!(
            c.smember_expire(b"a", &[xs[2]], Some(1), SetExpireCondition::Always)
                .unwrap(),
            [2]
        );
        assert!(!c.sismember(b"a", xs[2]).unwrap());
        assert_eq!(c.scard(b"a").unwrap(), xs.len() - 2);
    }
}
