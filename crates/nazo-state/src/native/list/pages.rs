//! List pages have a fixed rank stride. Only the two ends may be partial.
//! Values are packed once in a block, with no per-value allocation.
//! Staging references runs in the base and offsets in the final binary log.
use super::super::{corrupt, packed::range};
use super::{
    End, PushCondition, invalid,
    ring::{HEADER, Head, View as Ring},
};
use std::{collections::VecDeque, io, ops::Range};

const WIDTH: usize = 64;
#[derive(Default)]
struct Block {
    data: Vec<u8>,
    ends: Vec<usize>,
    reversed: bool,
}
impl Block {
    fn with_capacity(count: usize, bytes: usize) -> Self {
        Self {
            data: Vec::with_capacity(bytes),
            ends: Vec::with_capacity(count),
            reversed: false,
        }
    }
    fn extend(&mut self, v: &[u8]) {
        self.data.extend_from_slice(v);
        self.ends.push(self.data.len());
    }
    fn compact(&mut self) {
        if self.data.capacity() > self.data.len() + WIDTH {
            self.data.shrink_to_fit();
        }
    }
    fn allocated(&self) -> usize {
        self.data.capacity() + self.ends.capacity() * size_of::<usize>()
    }
    fn bounds(&self, i: usize) -> Range<usize> {
        let j = if self.reversed {
            self.ends.len() - 1 - i
        } else {
            i
        };
        (if j == 0 { 0 } else { self.ends[j - 1] })..self.ends[j]
    }
    fn replace(&mut self, i: usize, value: &[u8]) {
        let at = self.bounds(i);
        let delta = value.len().wrapping_sub(at.len());
        if delta == 0 {
            self.data[at].copy_from_slice(value);
            return;
        }
        self.data.splice(at, value.iter().copied());
        let j = if self.reversed {
            self.ends.len() - 1 - i
        } else {
            i
        };
        for pos in &mut self.ends[j..] {
            *pos = pos.wrapping_add(delta)
        }
    }
    fn orient(&mut self, left: bool) {
        if self.reversed == left {
            return;
        }
        let mut data = Vec::with_capacity(self.data.len());
        let mut ends = Vec::with_capacity(self.ends.len());
        for j in 0..self.ends.len() {
            let i = if left { self.ends.len() - 1 - j } else { j };
            data.extend_from_slice(&self.data[self.bounds(i)]);
            ends.push(data.len())
        }
        *self = Self {
            data,
            ends,
            reversed: left,
        }
    }
}
#[derive(Default)]
pub(crate) struct Pages {
    blocks: VecDeque<Block>,
    count: usize,
    used: usize,
    allocated: usize,
    // Unchanged rings can contain slack and a wrapped head. Preserve their exact bytes
    // on a read-only promotion. The first committed edit canonicalizes the layout.
    original: Option<Box<[u8]>>,
    original_size: usize,
}
// Retain bounded space in the exported ring for clients which subsequently
// apply byte patches. This reserve is virtual until an image is requested.
fn capacity(used: usize) -> usize {
    (used + (used / 64).min(512)).max(64)
}
fn encoded_len(count: usize, used: usize) -> usize {
    if count == 0 {
        0
    } else {
        HEADER + capacity(used)
    }
}
impl Pages {
    pub(crate) fn load(raw: &[u8], preserve: bool) -> io::Result<Self> {
        let mut r = Ring::open(Some(raw))?;
        let mut p = Self {
            blocks: VecDeque::with_capacity(r.h.count.div_ceil(WIDTH)),
            ..Self::default()
        };
        // Size leaf data from the actual records. Reserving for the largest value
        // in a heterogeneous block would multiply its size by WIDTH.
        // Estimate once from the mean, without reserving for a whole page
        // of outliers. Boundaries and both record lengths are checked by Ring.
        let width = (r.h.used.div_ceil(r.h.count) - 8).min(64);
        while p.count < r.h.count {
            let count = (r.h.count - p.count).min(WIDTH);
            let mut leaf = Block::with_capacity(count, count * width);
            r.visit_forward(count, |value| {
                leaf.extend(value);
                Ok(())
            })?;
            leaf.compact();
            p.add_block(false, leaf);
        }
        if p.used != r.h.used {
            return Err(corrupt());
        }
        p.original_size = raw.len();
        if preserve && (r.h.head != 0 || r.h.capacity != p.used) {
            p.original = Some(raw.into());
        }
        Ok(p)
    }
    pub(crate) fn len(&self) -> usize {
        if self.original_size != 0 {
            self.original_size
        } else {
            encoded_len(self.count, self.used)
        }
    }
    pub(crate) fn count(&self) -> usize {
        self.count
    }
    pub(crate) fn allocated(&self) -> usize {
        self.allocated
            + self.blocks.capacity() * size_of::<Block>()
            + self.original.as_ref().map_or(0, |v| v.len())
    }
    fn pos(&self, i: usize) -> (usize, usize) {
        let first = self.blocks[0].ends.len();
        if i < first {
            (0, i)
        } else {
            (1 + (i - first) / WIDTH, (i - first) % WIDTH)
        }
    }
    fn at(&self, i: usize) -> &[u8] {
        let (b, i) = self.pos(i);
        let b = &self.blocks[b];
        &b.data[b.bounds(i)]
    }
    fn add_block(&mut self, left: bool, b: Block) {
        self.used += b.data.len() + 8 * b.ends.len();
        self.count += b.ends.len();
        self.allocated += b.allocated();
        if left {
            self.blocks.push_front(b)
        } else {
            self.blocks.push_back(b)
        }
    }
    fn push(&mut self, left: bool, v: &[u8]) {
        if (if left {
            self.blocks.front()
        } else {
            self.blocks.back()
        })
        // One partial leaf can serve either end. As soon as pushes target the
        // opposite end, give it its own leaf. A rotating queue then reverses a
        // completed leaf at most once instead of twice per element.
        .is_none_or(|b| b.ends.len() == WIDTH || (self.blocks.len() == 1 && b.reversed != left))
        {
            if left {
                self.blocks.push_front(Block::default())
            } else {
                self.blocks.push_back(Block::default())
            }
        }
        let b = if left {
            self.blocks.front_mut()
        } else {
            self.blocks.back_mut()
        }
        .unwrap();
        self.allocated -= b.allocated();
        b.orient(left);
        b.extend(v);
        self.allocated += b.allocated();
        self.count += 1;
        self.used += 8 + v.len()
    }
    fn pop(&mut self, left: bool, n: usize) {
        let mut n = n;
        while n != 0 {
            let b = if left {
                self.blocks.front_mut()
            } else {
                self.blocks.back_mut()
            }
            .unwrap();
            self.allocated -= b.allocated();
            let k = b.ends.len().min(n);
            self.used -= b.data.len() + 8 * k;
            self.count -= k;
            n -= k;
            if k == b.ends.len() {
                if left {
                    self.blocks.pop_front();
                } else {
                    self.blocks.pop_back();
                }
            } else {
                b.orient(left);
                b.ends.truncate(b.ends.len() - k);
                b.data.truncate(*b.ends.last().unwrap());
                self.used += b.data.len();
                self.allocated += b.allocated();
            }
        }
    }
    pub(crate) fn write(&self, out: &mut impl io::Write) -> io::Result<()> {
        if let Some(raw) = &self.original {
            return out.write_all(raw);
        }
        let head = Head {
            count: self.count,
            head: 0,
            used: self.used,
            capacity: self.len() - HEADER,
        };
        out.write_all(&head.bytes())?;
        for i in 0..self.count {
            let v = self.at(i);
            let n = (v.len() as u32).to_le_bytes();
            out.write_all(&n)?;
            out.write_all(v)?;
            out.write_all(&n)?;
        }
        out.write_all(&[0; 512][..head.capacity - head.used])
    }
    pub(crate) fn patch(&self) -> Patch {
        Patch {
            before: self.len(),
            initial: self.count,
            count: self.count,
            used: self.used,
            log: Default::default(),
            parts: smallvec::smallvec![Part::Base(0..self.count)],
        }
    }
    pub(crate) fn view<'a>(&'a self, patch: Option<&'a Patch>) -> View<'a> {
        View { base: self, patch }
    }
    // Publication can move the two ends without visiting the retained interior.
    pub(crate) fn publish(&mut self, p: &Patch) -> Option<Box<[u8]>> {
        let prior = self.original.take();
        let runs = p
            .parts
            .iter()
            .filter(|x| matches!(x, Part::Base(_)))
            .count();
        if runs <= 1 && !(p.count == self.count && p.aligned()) {
            let (i, keep) = p
                .parts
                .iter()
                .enumerate()
                .find_map(|(i, v)| match v {
                    Part::Base(r) => Some((i, r.clone())),
                    _ => None,
                })
                .unwrap_or((0, 0..0));
            self.pop(false, self.count - keep.end);
            self.pop(true, keep.start);
            for x in p.parts[..i].iter().rev() {
                self.push(true, p.value(x))
            }
            for x in &p.parts[i + usize::from(runs != 0)..] {
                self.push(false, p.value(x))
            }
        } else if p.count == self.count && p.aligned() {
            let mut pos = 0;
            for part in &p.parts {
                if let Part::New(_) = part {
                    let (b, i) = self.pos(pos);
                    let block = &mut self.blocks[b];
                    self.allocated -= block.allocated();
                    block.replace(i, p.value(part));
                    self.allocated += block.allocated()
                }
                pos += part.len()
            }
            self.used = p.used;
        } else {
            // A middle insert/remove shifts ranks. Repack in one pass, consuming
            // the old directory leaf by leaf instead of cloning the list.
            let mut next = Pages::default();
            let mut offset = 0;
            for part in &p.parts {
                match part {
                    Part::Base(r) => {
                        for i in r.clone() {
                            while i - offset >= self.blocks[0].ends.len() {
                                offset += self.blocks.pop_front().unwrap().ends.len();
                            }
                            let b = &self.blocks[0];
                            next.push(false, &b.data[b.bounds(i - offset)]);
                        }
                    }
                    Part::New(_) => next.push(false, p.value(part)),
                }
            }
            *self = next
        }
        self.original_size = 0;
        debug_assert_eq!((self.count, self.used), (p.count, p.used));
        prior
    }
}
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct View<'a> {
    base: &'a Pages,
    patch: Option<&'a Patch>,
}
impl<'a> View<'a> {
    pub(crate) fn owned(self) -> Vec<u8> {
        debug_assert!(self.patch.is_none());
        let mut out = Vec::with_capacity(self.base.len());
        self.base.write(&mut out).unwrap();
        out
    }
    pub(crate) fn count(self) -> usize {
        self.patch.map_or(self.base.count, |p| p.count)
    }
    fn at(self, i: usize) -> &'a [u8] {
        let Some(p) = self.patch else {
            return self.base.at(i);
        };
        let (j, off) = p.position(i);
        match &p.parts[j] {
            Part::Base(r) => self.base.at(r.start + off),
            part => p.value(part),
        }
    }
    /// Visit the requested end in logical index order. No temporary list of
    /// values or repeated block search is needed for a negative LPOS rank.
    pub(super) fn visit_direction(
        self,
        left: bool,
        count: usize,
        mut f: impl FnMut(usize, &[u8]) -> io::Result<bool>,
    ) -> io::Result<()> {
        let length = self.count();
        let count = count.min(length);
        if self.patch.is_some() {
            for step in 0..count {
                let i = if left { step } else { length - 1 - step };
                if !f(i, self.at(i))? {
                    break;
                }
            }
            return Ok(());
        }
        let mut step = 0;
        let blocks = self.base.blocks.len();
        for b in 0..blocks {
            let block = &self.base.blocks[if left { b } else { blocks - 1 - b }];
            let n = block.ends.len();
            for j in 0..n {
                if step == count {
                    return Ok(());
                }
                let i = if left { j } else { n - 1 - j };
                let logical = if left { step } else { length - 1 - step };
                if !f(logical, &block.data[block.bounds(i)])? {
                    return Ok(());
                }
                step += 1;
            }
        }
        Ok(())
    }

    pub(super) fn visit(
        self,
        start: i64,
        stop: i64,
        mut f: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        let r = range(self.count(), start, stop);
        if !r.is_empty() && self.patch.is_none() {
            let (first, mut index) = self.base.pos(r.start);
            let mut todo = r.len();
            for b in self.base.blocks.iter().skip(first) {
                let take = todo.min(b.ends.len() - index);
                if b.reversed {
                    for i in index..index + take {
                        f(&b.data[b.bounds(i)])?
                    }
                } else {
                    let mut at = if index == 0 { 0 } else { b.ends[index - 1] };
                    for &stop in &b.ends[index..index + take] {
                        f(&b.data[at..stop])?;
                        at = stop
                    }
                }
                todo -= take;
                if todo == 0 {
                    break;
                }
                index = 0;
            }
        } else {
            for i in r.clone() {
                f(self.at(i))?
            }
        }
        Ok(r.len())
    }
}
#[derive(Debug)]
enum Part {
    Base(Range<usize>),
    New(Range<usize>),
}
impl Part {
    fn len(&self) -> usize {
        match self {
            Self::Base(r) => r.len(),
            Self::New(_) => 1,
        }
    }
}
#[derive(Debug)]
pub(crate) struct Patch {
    before: usize,
    initial: usize,
    count: usize,
    used: usize,
    parts: smallvec::SmallVec<[Part; 3]>,
    pub(crate) log: smallvec::SmallVec<[u8; 64]>,
}
// Absolute rank in the preceding state, number removed and (optional) exact
// replacement. Never repeat comparisons or command interpretation on replay.
impl Patch {
    pub(crate) fn len(&self) -> usize {
        if self.log.is_empty() {
            self.before
        } else {
            encoded_len(self.count, self.used)
        }
    }
    pub(crate) fn check(&self, p: &Pages) -> bool {
        self.before == p.len() && self.initial == p.count
    }
    fn value<'a>(&'a self, p: &Part) -> &'a [u8] {
        let Part::New(r) = p else { unreachable!() };
        &self.log[r.clone()]
    }
    fn aligned(&self) -> bool {
        let mut i = 0;
        for p in &self.parts {
            if let Part::Base(r) = p
                && r.start != i
            {
                return false;
            }
            i += p.len()
        }
        true
    }
    fn position(&self, mut i: usize) -> (usize, usize) {
        if i == self.count {
            return (self.parts.len(), 0);
        }
        if i == 0 {
            return (0, 0);
        }
        if i > self.count / 2 {
            i = self.count - i;
            for (j, p) in self.parts.iter().enumerate().rev() {
                if i <= p.len() {
                    return (j, p.len() - i);
                }
                i -= p.len()
            }
        } else {
            for (j, p) in self.parts.iter().enumerate() {
                if i < p.len() {
                    return (j, i);
                }
                i -= p.len()
            }
        }
        unreachable!()
    }
    fn split(&mut self, i: usize) -> usize {
        let (j, off) = self.position(i);
        if off == 0 {
            return j;
        }
        let Part::Base(r) = &mut self.parts[j] else {
            unreachable!()
        };
        let right = r.start + off..r.end;
        r.end = right.start;
        self.parts.insert(j + 1, Part::Base(right));
        j + 1
    }
    // A multi-value push appends all descriptors, then rotates the new prefix
    // once. Keep both staging and replay linear even for a large LPUSH.
    fn push_many(&mut self, left: bool, values: &[&[u8]]) -> io::Result<()> {
        let count = u32::try_from(values.len()).map_err(|_| invalid("list too large"))?;
        if count == 0 {
            return Err(corrupt());
        }
        let total = push_size(self.used, values)?;
        self.parts.reserve(values.len());
        self.log.reserve(5 + total - self.used - 4 * values.len());
        self.log.push(130 + u8::from(left));
        self.log.extend_from_slice(&count.to_le_bytes());
        for v in values {
            self.log.extend_from_slice(&(v.len() as u32).to_le_bytes());
            let off = self.log.len();
            self.log.extend_from_slice(v);
            self.parts.push(Part::New(off..self.log.len()));
        }
        if left {
            self.parts.rotate_right(values.len());
            self.parts[..values.len()].reverse()
        }
        self.used = total;
        self.count += values.len();
        Ok(())
    }
    // Deletion positions are ascending ranks in the pre-edit view. A bulk
    // LREM therefore needs one linear pass even with alternating matches.
    fn remove_many(&mut self, base: &Pages, indices: &[usize]) -> io::Result<()> {
        if indices.is_empty()
            || indices.last().unwrap() >= &self.count
            || indices.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(corrupt());
        }
        self.log.push(132);
        self.log
            .extend_from_slice(&(indices.len() as u64).to_le_bytes());
        let mut removed = indices.iter().copied().peekable();
        let mut rank = 0;
        for part in std::mem::take(&mut self.parts) {
            let end = rank + part.len();
            let mut offset = rank;
            while let Some(i) = removed.next_if(|i| *i < end) {
                let bytes = match &part {
                    Part::Base(r) => {
                        if offset < i {
                            self.parts
                                .push(Part::Base((r.start + offset - rank)..(r.start + i - rank)))
                        }
                        base.at(r.start + i - rank).len()
                    }
                    Part::New(r) => r.len(),
                };
                self.used -= bytes + 8;
                self.log.extend_from_slice(&(i as u64).to_le_bytes());
                offset = i + 1;
            }
            if offset == rank {
                self.parts.push(part)
            } else if offset < end
                && let Part::Base(r) = part
            {
                self.parts
                    .push(Part::Base((r.start + offset - rank)..r.end))
            }
            rank = end;
        }
        self.count -= indices.len();
        Ok(())
    }
    fn splice(&mut self, base: &Pages, i: usize, n: usize, value: Option<&[u8]>) -> io::Result<()> {
        if i > self.count || n > self.count - i {
            return Err(corrupt());
        }
        if n == 0 && value.is_none() {
            return Ok(());
        }
        let bytes = value.map_or(Ok(0), |v| {
            u32::try_from(v.len()).map_err(|_| invalid("list element too large"))
        })?;
        let mut used = self.used;
        let view = base.view(Some(self));
        for j in i..i + n {
            used -= view.at(j).len() + 8;
        }
        if value.is_some() {
            used = used.checked_add(8 + bytes as usize).ok_or_else(corrupt)?;
        }
        let start = self.split(i);
        let end = self.split(i + n);
        self.parts.drain(start..end);
        self.log.push(128 + u8::from(value.is_some()));
        self.log.extend_from_slice(&(i as u64).to_le_bytes());
        self.log.extend_from_slice(&(n as u64).to_le_bytes());
        if let Some(v) = value {
            self.log.extend_from_slice(&bytes.to_le_bytes());
            let offset = self.log.len();
            self.log.extend_from_slice(v);
            self.parts.insert(start, Part::New(offset..self.log.len()));
        }
        self.count = self.count - n + usize::from(value.is_some());
        self.used = used;
        Ok(())
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn apply(&mut self, base: &Pages, mut log: &[u8]) -> io::Result<()> {
        while !log.is_empty() {
            if matches!(log[0], 130 | 131) {
                let (h, tail) = log.split_at_checked(5).ok_or_else(corrupt)?;
                let count = u32::from_le_bytes(h[1..].try_into().unwrap()) as usize;
                log = tail;
                let mut values = smallvec::SmallVec::<[&[u8]; 4]>::new();
                for _ in 0..count {
                    let (n, tail) = log.split_at_checked(4).ok_or_else(corrupt)?;
                    let (v, tail) = tail
                        .split_at_checked(u32::from_le_bytes(n.try_into().unwrap()) as usize)
                        .ok_or_else(corrupt)?;
                    values.push(v);
                    log = tail;
                }
                self.push_many(h[0] == 131, &values)?;
                continue;
            }
            if log[0] == 132 {
                let (h, tail) = log.split_at_checked(9).ok_or_else(corrupt)?;
                let count = usize::from_le_bytes(h[1..].try_into().unwrap());
                let (indices, tail) = tail
                    .split_at_checked(count.checked_mul(8).ok_or_else(corrupt)?)
                    .ok_or_else(corrupt)?;
                let indices: Vec<_> = indices
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .copied()
                    .map(usize::from_le_bytes)
                    .collect();
                self.remove_many(base, &indices)?;
                log = tail;
                continue;
            }
            let (h, tail) = log.split_at_checked(17).ok_or_else(corrupt)?;
            let i = usize::from_le_bytes(h[1..9].try_into().unwrap());
            let n = usize::from_le_bytes(h[9..].try_into().unwrap());
            log = tail;
            let value = match h[0] {
                128 if n != 0 => None,
                129 => {
                    let (len, tail) = log.split_at_checked(4).ok_or_else(corrupt)?;
                    let (value, tail) = tail
                        .split_at_checked(u32::from_le_bytes(len.try_into().unwrap()) as usize)
                        .ok_or_else(corrupt)?;
                    log = tail;
                    Some(value)
                }
                _ => return Err(corrupt()),
            };
            self.splice(base, i, n, value)?;
        }
        Ok(())
    }
    pub(crate) fn edit(&mut self, base: &Pages, edit: &mut Edit<'_>) -> io::Result<bool> {
        let old = self.log.len();
        (edit.0)(self, base)?;
        Ok(self.log.len() != old)
    }
}
type Resolve<'a> = dyn FnMut(&mut Patch, &Pages) -> io::Result<()> + 'a;
#[doc(hidden)]
pub struct Edit<'a>(&'a mut Resolve<'a>);
const PROMOTE: usize = 128;
pub(crate) fn promote(raw: &[u8], compact: bool) -> Option<bool> {
    let head = Head::open(Some(raw)).ok()?;
    (!compact || head.count >= PROMOTE).then_some(true)
}

#[doc(hidden)]
pub struct Push<'a> {
    values: &'a [&'a [u8]],
    end: End,
    condition: PushCondition,
    result: &'a mut usize,
}
impl Push<'_> {
    pub(crate) fn compact(&mut self, raw: &[u8]) -> Option<io::Result<crate::ByteEdit>> {
        let head = Head::open(Some(raw)).ok()?;
        if head.count >= PROMOTE {
            return None;
        }
        Some(
            super::ring::push(Some(raw), self.values, self.end, self.condition).map(|(edit, n)| {
                *self.result = n;
                edit
            }),
        )
    }
    pub(crate) fn stage(self, p: &mut Patch, b: &Pages) -> io::Result<bool> {
        if p.count == 0 && self.condition == PushCondition::RequireExisting {
            return Ok(false);
        }
        if self.values.is_empty() {
            return Err(invalid("push requires at least one element"));
        }
        if let [v] = self.values {
            p.splice(
                b,
                if self.end == End::Left { 0 } else { p.count },
                0,
                Some(v),
            )?;
        } else {
            p.push_many(self.end == End::Left, self.values)?;
        }
        *self.result = p.count;
        Ok(true)
    }
    pub(crate) fn creates(&self) -> bool {
        self.condition == PushCondition::CreateIfMissing && self.values.len() >= PROMOTE
    }
    // Memory owns the shard for the entire operation. No redo buffer or
    // piece table is needed once every fallible check has completed.
    pub(crate) fn validate(&self, p: &Pages) -> io::Result<()> {
        if self.values.is_empty() {
            return Err(invalid("push requires at least one element"));
        }
        push_size(p.used, self.values).map(|_| ())
    }
    pub(crate) fn append(self, p: &mut Pages) -> Option<Box<[u8]>> {
        let left = self.end == End::Left;
        if p.count == 0 {
            p.blocks.reserve(self.values.len().div_ceil(WIDTH));
            for chunk in self.values.chunks(WIDTH) {
                let mut b = Block::with_capacity(chunk.len(), chunk.iter().map(|v| v.len()).sum());
                b.reversed = left;
                for v in chunk {
                    b.extend(v)
                }
                p.add_block(left, b);
            }
        } else {
            for &v in self.values {
                p.push(left, v);
            }
        }

        *self.result = p.count;
        p.original_size = 0;
        p.original.take()
    }
}
fn push_size(used: usize, values: &[&[u8]]) -> io::Result<usize> {
    values.iter().try_fold(used, |n, v| {
        u32::try_from(v.len()).map_err(|_| invalid("list element too large"))?;
        n.checked_add(8 + v.len()).ok_or_else(corrupt)
    })
}
impl<B: super::NativeBackend> super::Native<B> {
    fn list_change<R>(
        &self,
        key: &[u8],
        mut f: impl FnMut(&mut Patch, &Pages) -> io::Result<R>,
    ) -> Option<io::Result<R>> {
        let store = self.0.native_set_store()?;
        let mut result = None;
        let done = store.edit_sequence(
            key,
            super::super::SequenceEdit::List(&mut Edit(&mut |p, b| {
                result = Some(f(p, b)?);
                Ok(())
            })),
        )?;
        Some(done.map(|_| result.unwrap()))
    }
    pub(super) fn push_pages(
        &self,
        key: &[u8],
        values: &[&[u8]],
        end: End,
        condition: PushCondition,
    ) -> Option<io::Result<usize>> {
        let mut result = 0;
        let done = self.0.native_set_store()?.edit_sequence(
            key,
            super::super::SequenceEdit::Push(Push {
                values,
                end,
                condition,
                result: &mut result,
            }),
        )?;
        Some(done.map(|_| result))
    }
    pub(super) fn pop_page(
        &self,
        key: &[u8],
        left: bool,
        max: usize,
    ) -> Option<io::Result<Option<Vec<u8>>>> {
        self.list_change(key, |p, b| {
            if p.count == 0 {
                return Ok(None);
            }
            let i = if left { 0 } else { p.count - 1 };
            let v = b.view(Some(p)).at(i);
            if v.len() > max {
                return Err(invalid("ERR response exceeds configured limit"));
            }
            let owned = v.to_vec();
            p.splice(b, i, 1, None)?;
            Ok(Some(owned))
        })
    }
    pub(super) fn pop_pages(
        &self,
        key: &[u8],
        left: bool,
        count: usize,
        max: usize,
        budget: usize,
    ) -> Option<io::Result<Vec<Vec<u8>>>> {
        self.list_change(key, |p, b| {
            let n = count.min(p.count);
            let mut bytes = budget;
            let v = b.view(Some(p));
            let mut out = Vec::with_capacity(n);
            for i in 0..n {
                let value = v.at(if left { i } else { p.count - 1 - i });
                bytes = bytes
                    .checked_sub(value.len().saturating_add(32))
                    .filter(|_| value.len() <= max)
                    .ok_or_else(|| invalid("ERR response exceeds configured limit"))?;
                out.push(value.to_vec())
            }
            p.splice(b, if left { 0 } else { p.count - n }, n, None)?;
            Ok(out)
        })
    }
    pub(super) fn trim_pages(&self, key: &[u8], first: i64, last: i64) -> Option<io::Result<()>> {
        self.list_change(key, |p, b| {
            let keep = range(p.count, first, last);
            if keep.is_empty() {
                return p.splice(b, 0, p.count, None);
            }
            p.splice(b, keep.end, p.count - keep.end, None)?;
            p.splice(b, 0, keep.start, None)
        })
    }
    pub(super) fn set_page(&self, key: &[u8], index: i64, value: &[u8]) -> Option<io::Result<()>> {
        self.list_change(key, |p, b| {
            if p.count == 0 {
                return Err(invalid("ERR no such key"));
            }
            let i = if index < 0 {
                p.count as i128 + index as i128
            } else {
                index as i128
            };
            if i < 0 || i >= p.count as i128 {
                return Err(invalid("ERR index out of range"));
            }
            p.splice(b, i as usize, 1, Some(value))
        })
    }
    pub(super) fn insert_page(
        &self,
        key: &[u8],
        pivot: &[u8],
        value: &[u8],
        before: bool,
    ) -> Option<io::Result<i64>> {
        self.list_change(key, |p, b| {
            if p.count == 0 {
                return Ok(0);
            }
            let v = b.view(Some(p));
            let Some(i) = (0..p.count).find(|&i| v.at(i) == pivot) else {
                return Ok(-1);
            };
            p.splice(b, i + usize::from(!before), 0, Some(value))?;
            Ok(p.count as i64)
        })
    }
    pub(super) fn remove_pages(
        &self,
        key: &[u8],
        count: i64,
        needle: &[u8],
    ) -> Option<io::Result<usize>> {
        self.list_change(key, |p, b| {
            let limit = if count == 0 {
                usize::MAX
            } else {
                count.unsigned_abs() as usize
            };
            let v = b.view(Some(p));
            let mut positions: Vec<_> = (0..p.count)
                .map(|i| if count < 0 { p.count - 1 - i } else { i })
                .filter(|&i| v.at(i) == needle)
                .take(limit)
                .collect();
            if count < 0 {
                positions.reverse()
            }
            if let [i] = positions.as_slice() {
                p.splice(b, *i, 1, None)?
            } else if !positions.is_empty() {
                p.remove_many(b, &positions)?
            }
            Ok(positions.len())
        })
    }
}
