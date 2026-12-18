//! A hash directory only moves the affected leaf. The public row remains a
//! single key; sparse deadlines and the borrowed image have the Set lifetime.
use super::*;
use crate::native::ordered::{STRIDE, index_size};
pub type NativeHash = Directory<HashLeaf>;
type FieldPosition = (usize, Result<usize, usize>);

// Internal records are [name length, name, value]. The next offset supplies
// the value length, including for empty and arbitrary binary data.
#[derive(Default)]
pub struct HashLeaf {
    high: u64,
    data: Vec<u8>,
    offsets: Offsets,
}
// Offsets are local to one leaf (at most MAX_ITEMS records). A large
// binary field can still require full-width positions. Promote only the
// affected leaf before any of its positions could exceed u16::MAX.
enum Offsets {
    // With equal record widths the offset is implicit. Field names and
    // values may still have different lengths within each record.
    Stride { width: usize, count: usize },
    Small(Vec<u16>),
    Large(Vec<usize>),
}
impl Default for Offsets {
    fn default() -> Self {
        Self::Small(Vec::new())
    }
}
impl Offsets {
    fn with_capacity(n: usize, bytes: usize) -> Self {
        if bytes <= u16::MAX as usize {
            Self::Small(Vec::with_capacity(n))
        } else {
            Self::Large(Vec::with_capacity(n))
        }
    }
    fn len(&self) -> usize {
        match self {
            Self::Stride { count, .. } => *count,
            Self::Small(v) => v.len(),
            Self::Large(v) => v.len(),
        }
    }
    fn bytes(&self) -> usize {
        match self {
            Self::Stride { .. } => 0,
            Self::Small(v) => v.capacity() * size_of::<u16>(),
            Self::Large(v) => v.capacity() * size_of::<usize>(),
        }
    }
    #[inline]
    fn at(&self, i: usize) -> usize {
        match self {
            Self::Stride { width, .. } => i * width,
            Self::Small(v) => v[i] as usize,
            Self::Large(v) => v[i],
        }
    }
    fn insert(&mut self, i: usize, offset: usize) {
        match self {
            Self::Stride { count, .. } => *count += 1,
            Self::Small(v) => v.insert(i, u16::try_from(offset).unwrap()),
            Self::Large(v) => v.insert(i, offset),
        }
    }
    fn remove(&mut self, i: usize) {
        match self {
            Self::Stride { count, .. } => *count -= 1,
            Self::Small(v) => {
                v.remove(i);
            }
            Self::Large(v) => {
                v.remove(i);
            }
        }
    }
    fn shift(&mut self, i: usize, old: usize, new: usize, bytes: usize) {
        if let Self::Stride { width, count } = *self {
            if new == 0 || new == width {
                return;
            }
            // Expanding a uniform leaf is bounded by MAX_ITEMS, never
            // by the hash size. Both the old and new positions must fit.
            *self = if bytes.max(count * width) <= u16::MAX as usize {
                Self::Small((0..count).map(|x| (x * width) as u16).collect())
            } else {
                Self::Large((0..count).map(|x| x * width).collect())
            };
        }
        if bytes > u16::MAX as usize
            && let Self::Small(v) = self
        {
            *self = Self::Large(v.iter().map(|&x| x as usize).collect());
        }
        match self {
            Self::Stride { .. } => unreachable!(),
            Self::Small(v) => {
                // Both the old and new offsets are representable. A negative
                // displacement is equivalent to addition modulo 2^16.
                let by = new.wrapping_sub(old) as u16;
                for x in &mut v[i..] {
                    *x = x.wrapping_add(by);
                }
            }
            Self::Large(v) => {
                for x in &mut v[i..] {
                    *x = *x - old + new;
                }
            }
        }
    }
    fn split(&mut self, pos: usize, at: usize) -> Self {
        match self {
            Self::Stride { width, count } => {
                let right = *count - pos;
                *count = pos;
                Self::Stride {
                    width: *width,
                    count: right,
                }
            }
            Self::Small(v) => {
                let mut tail = v.split_off(pos);
                for x in &mut tail {
                    *x -= at as u16;
                }
                Self::Small(tail)
            }
            Self::Large(v) => {
                let mut tail = v.split_off(pos);
                for x in &mut tail {
                    *x -= at;
                }
                Self::Large(tail)
            }
        }
    }
}

impl HashLeaf {
    // Estimate one pivot from the ordered endpoints. No assumption about
    // the distribution of names is needed: only the full comparison below
    // can declare a hit or exclude records on either side of the pivot.
    #[inline]
    fn search_uniform<'a>(
        &self,
        count: usize,
        key: &[u8],
        word: u64,
        get: impl Fn(usize) -> &'a [u8],
    ) -> Result<usize, usize> {
        // The directory selected a nonempty leaf whose upper bound
        // includes the query. Ties may still need suffix comparisons.
        debug_assert!((1..=MAX_ITEMS).contains(&count) && word <= self.high);
        // The upper prefix may cover many different suffixes. In that
        // case use binary search directly, without loading the lower bound.
        let low = if word == self.high {
            word
        } else {
            prefix(get(0))
        };
        if word < low {
            return Err(0);
        }
        let last = count - 1;
        let span = self.high - low;
        let mut start = 0;
        let mut end = count;
        if span != 0 && span >= last as u64 {
            // Scale both operands down together so the multiplication
            // cannot overflow, even for binary keys spanning the entire word.
            let shift = MAX_ITEMS.ilog2().saturating_sub(span.leading_zeros());
            let pivot = (((word - low) >> shift) * last as u64 / (span >> shift)) as usize;
            match compare_name(get(pivot), key, word) {
                std::cmp::Ordering::Equal => return Ok(pivot),
                std::cmp::Ordering::Greater => end = pivot,
                std::cmp::Ordering::Less => start = pivot + 1,
            }
        }
        search_leaf(start..end, key, word, get)
    }

    #[inline]
    fn search<T: Copy + Into<usize>>(
        &self,
        offsets: &[T],
        key: &[u8],
        word: u64,
    ) -> Result<usize, usize> {
        search_leaf(0..offsets.len(), key, word, |i| {
            Self::unpack(&self.data[offsets[i].into()..]).0
        })
    }

    #[inline]
    fn visit<T: Copy + Into<usize>>(
        &self,
        offsets: &[T],
        emit: &mut impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut start = 0;
        for end in offsets
            .iter()
            .skip(1)
            .map(|&o| o.into())
            .chain([self.data.len()])
        {
            let (k, v) = Self::unpack(&self.data[start..end]);
            emit(k, v)?;
            start = end;
        }
        Ok(())
    }
    fn cap(&self) -> usize {
        self.data.capacity() + self.offsets.bytes()
    }
    fn end(&self, i: usize) -> usize {
        self.start(i + 1)
    }
    fn start(&self, i: usize) -> usize {
        if i < self.offsets.len() {
            self.offsets.at(i)
        } else {
            self.data.len()
        }
    }
    #[inline]
    fn unpack(bytes: &[u8]) -> (&[u8], &[u8]) {
        let (header, body) = bytes.split_first_chunk::<4>().unwrap();
        body.split_at(u32::from_le_bytes(*header) as usize)
    }
    fn pair(&self, i: usize) -> (&[u8], &[u8]) {
        if let Offsets::Stride { width, .. } = self.offsets {
            return Self::unpack(&self.data[i * width..][..width]);
        }
        Self::unpack(&self.data[self.offsets.at(i)..self.end(i)])
    }
    fn split(&mut self) -> Self {
        let pos = self.offsets.len() / 2;
        let at = self.offsets.at(pos);
        let offsets = self.offsets.split(pos, at);
        let high = self.high;
        self.high = prefix(self.pair(pos - 1).0);
        Self {
            high,
            data: self.data.split_off(at),
            offsets,
        }
    }
    fn push(&mut self, k: &[u8], v: &[u8]) {
        self.high = prefix(k);
        self.offsets.insert(self.offsets.len(), self.data.len());
        self.data.extend_from_slice(&(k.len() as u32).to_le_bytes());
        self.data.extend_from_slice(k);
        self.data.extend_from_slice(v);
    }
    fn write(&mut self, pos: Result<usize, usize>, k: &[u8], v: Option<&[u8]>) {
        let i = pos.unwrap_or_else(|i| i);
        let at = self.start(i);
        let end = if pos.is_ok() { self.end(i) } else { at };
        let new = v.map_or(0, |s| 4 + k.len() + s.len());
        let old = end - at;
        if new != old {
            let len = self.data.len();
            if new > old {
                self.data.resize(len + new - old, 0);
            }
            self.data.copy_within(end..len, at + new);
            self.data.truncate(len + new - old);
            self.offsets
                .shift(i + usize::from(pos.is_ok()), old, new, self.data.len());
        }
        if let Some(v) = v {
            if pos.is_err() {
                if i == self.offsets.len() {
                    self.high = prefix(k)
                }
                self.offsets.insert(i, at);
                self.data[at..at + 4].copy_from_slice(&(k.len() as u32).to_le_bytes());
                self.data[at + 4..at + 4 + k.len()].copy_from_slice(k);
            }
            self.data[at + 4 + k.len()..at + new].copy_from_slice(v);
        } else {
            self.offsets.remove(i);
            if i != 0 && i == self.offsets.len() {
                self.high = prefix(self.pair(i - 1).0)
            }
        }
    }
}

impl NativeHash {
    fn locate(&self, k: &[u8]) -> FieldPosition {
        if let Some(last) = self.leaves.last()
            && prefix(k) > last.high
        {
            return (self.leaves.len() - 1, Err(last.offsets.len()));
        }
        locate_name(
            &self.leaves,
            k,
            |l| l.high,
            |l| l.offsets.len(),
            // A key carries its own length. Only fetching the value needs
            // the next record's offset.
            |l, i| HashLeaf::unpack(&l.data[l.offsets.at(i)..]).0,
            |l, word| match &l.offsets {
                Offsets::Stride { width, count } => l.search_uniform(*count, k, word, |i| {
                    HashLeaf::unpack(&l.data[i * width..]).0
                }),
                Offsets::Small(v) => l.search(v, k, word),
                Offsets::Large(v) => l.search(v, k, word),
            },
        )
    }
    pub(crate) fn field(&self, k: &[u8]) -> Option<(&[u8], u64)> {
        let (i, pos) = self.locate(k);
        let pos = pos.ok()?;
        Some((self.leaves[i].pair(pos).1, self.stamp(k)))
    }
    fn stamp(&self, k: &[u8]) -> u64 {
        self.terms.as_ref().and_then(|t| t.get(k)).unwrap_or(0)
    }
    fn deadline(&mut self, k: &[u8], at: u64) {
        if at != 0 {
            self.terms.get_or_insert_with(MemberTimes::new).put(k, at);
        } else if let Some(t) = &mut self.terms {
            t.remove(k);
            if t.items.is_empty() {
                self.terms = None;
            }
        }
    }
    fn write(&mut self, k: &[u8], value: Option<(&[u8], u64)>) {
        let location = self.locate(k);
        self.write_at(location, k, value)
    }
    fn write_at(&mut self, (mut i, mut pos): FieldPosition, k: &[u8], value: Option<(&[u8], u64)>) {
        if pos.is_err() && value.is_none() {
            return;
        }
        if self.leaves.is_empty() {
            self.leaves.push(HashLeaf::default())
        }
        self.storage -= self.leaves[i].cap();
        if pos.is_err() && self.leaves[i].offsets.len() >= MAX_ITEMS {
            let right = self.leaves[i].split();
            let middle = self.leaves[i].offsets.len();
            self.leaves.insert(i + 1, right);
            if let Err(p) = pos
                && p >= middle
            {
                self.storage += self.leaves[i].cap();
                i += 1;
                pos = Err(p - middle)
            } else {
                self.storage += self.leaves[i + 1].cap();
            }
        }
        let l = &mut self.leaves[i];
        self.bytes -= l.data.len();
        self.count -= l.offsets.len();
        l.write(pos, k, value.map(|v| v.0));
        self.bytes += l.data.len();
        self.count += l.offsets.len();
        if l.offsets.len() == 0 {
            self.leaves.remove(i);
        } else {
            self.storage += l.cap();
        }
        self.deadline(k, value.map_or(0, |v| v.1));
    }
    fn promote(
        raw: &[u8],
        suffix: &[u8],
        totals: &Arc<Totals>,
        minimum: usize,
    ) -> Option<Box<Self>> {
        if !matches!(raw, [crate::native::ESC, b'h' | b'H' | b'e' | b'E', ..]) || raw.len() < 6 {
            return None;
        }
        let n = u32::from_le_bytes(raw[2..6].try_into().ok()?) as usize;
        if n < minimum || n > raw.len() / 8 {
            return None;
        }
        let mut new = Self::empty(suffix, totals);
        // Size one leaf at a time, omitting the index for uniform records.
        // The input may mix tiny fields and large blobs, so size each independently.
        new.leaves.reserve_exact(n.div_ceil(INITIAL_ITEMS));
        let mut group = Vec::with_capacity(INITIAL_ITEMS);
        let mut last = None;
        let mut bytes = 0;
        crate::native::visit_hash_fields(raw, 0, |k, v, expiry| {
            if last.is_some_and(|name| name >= k) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            last = Some(k);
            group.push((k, v));
            bytes += 4 + k.len() + v.len();
            new.count += 1;
            if let Some(at) = expiry {
                new.deadline(k, at);
            }
            if group.len() == INITIAL_ITEMS || new.count == n {
                let width = 4 + group[0].0.len() + group[0].1.len();
                let offsets = if group.iter().all(|(k, v)| 4 + k.len() + v.len() == width) {
                    Offsets::Stride { width, count: 0 }
                } else {
                    Offsets::with_capacity(group.len(), bytes)
                };
                let mut leaf = HashLeaf {
                    data: Vec::with_capacity(bytes),
                    offsets,
                    ..Default::default()
                };
                for (field, value) in group.drain(..) {
                    leaf.push(field, value);
                }
                new.storage += leaf.cap();
                new.bytes += bytes;
                new.leaves.push(leaf);
                bytes = 0;
            }
            Ok(())
        })
        .ok()?;
        // A raw user row must round-trip exactly, including the sparse
        // directory. Do not normalize malformed rows or their padding.
        let mut check = Verify(raw);
        new.write_fields(&mut check).ok()?;
        check.0.is_empty().then_some(new)
    }
    // The generic visitor can inline the caller for a complete leaf run.
    // A live overlay instead merges its edits in field order.
    #[inline]
    pub(crate) fn visit_plain(
        &self,
        emit: &mut impl FnMut(&[u8], &[u8]) -> io::Result<()>,
    ) -> Option<io::Result<usize>> {
        if self.terms.is_some() {
            return None;
        }
        for leaf in &self.leaves {
            let result = match &leaf.offsets {
                Offsets::Stride { width, .. } => {
                    for row in leaf.data.chunks_exact(*width) {
                        let (k, v) = HashLeaf::unpack(row);
                        if let Err(e) = emit(k, v) {
                            return Some(Err(e));
                        }
                    }
                    Ok(())
                }
                Offsets::Small(v) => leaf.visit(v, emit),
                Offsets::Large(v) => leaf.visit(v, emit),
            };
            if let Err(e) = result {
                return Some(Err(e));
            }
        }
        Some(Ok(self.count))
    }
    pub(crate) fn fields(&self) -> impl Iterator<Item = (&[u8], &[u8], u64)> {
        self.leaves
            .iter()
            .flat_map(|l| (0..l.offsets.len()).map(|i| l.pair(i)))
            .map(|(k, v)| (k, v, self.stamp(k)))
    }
    fn overhead(n: usize, timed: bool) -> usize {
        if timed {
            16
        } else {
            4 + usize::from(index_size(n) != 0)
        }
    }
    pub(crate) fn canonical_len(&self) -> usize {
        6 + index_size(self.count)
            + self.bytes
            + Self::overhead(self.count, self.terms.is_some()) * self.count
    }
    pub(super) fn len(&self) -> usize {
        self.canonical_len() + self.suffix.len()
    }
    pub(crate) fn write_fields(&self, mut w: impl io::Write) -> io::Result<()> {
        let indexed = index_size(self.count) != 0;
        let timed = self.terms.is_some();
        let tag: u8 = if timed { b'e' } else { b'h' };
        w.write_all(&[
            crate::native::ESC,
            if indexed {
                tag.to_ascii_uppercase()
            } else {
                tag
            },
        ])?;
        w.write_all(&(self.count as u32).to_le_bytes())?;
        if indexed {
            let mut base = 0;
            let mut start = 0;
            let mut next = STRIDE;
            for leaf in &self.leaves {
                while next < start + leaf.offsets.len() {
                    let offset = base
                        + leaf.offsets.at(next - start)
                        + next * Self::overhead(self.count, timed);
                    w.write_all(&(offset as u64).to_le_bytes())?;
                    next += STRIDE;
                }
                base += leaf.data.len();
                start += leaf.offsets.len();
            }
        }
        for (k, v, at) in self.fields() {
            w.write_all(&(k.len() as u32).to_le_bytes())?;
            w.write_all(k)?;
            if indexed && !timed {
                w.write_all(&[0])?;
            }
            w.write_all(&(v.len() as u32).to_le_bytes())?;
            w.write_all(v)?;
            if timed {
                w.write_all(&8u32.to_le_bytes())?;
                w.write_all(&at.to_le_bytes())?;
            }
        }
        Ok(())
    }
    pub(super) fn encode(&self) -> Box<[u8]> {
        let mut v = Vec::with_capacity(self.len());
        self.write_fields(&mut v).unwrap();
        v.extend_from_slice(&self.suffix);
        debug_assert_eq!(v.len(), self.len());
        v.into_boxed_slice()
    }
    pub(super) fn into_image(mut self) -> Box<[u8]> {
        self.invalidate().unwrap_or_else(|| self.encode())
    }
    pub(super) fn image(&self) -> &[u8] {
        self.image.get_or_init(|| {
            let v = self.encode();
            self.totals.resident_delta(v.len());
            v
        })
    }
    pub(in crate::byte_memory) fn borrow_fields(&self) -> &[u8] {
        &self.image()[..self.canonical_len()]
    }
}
struct Verify<'a>(&'a [u8]);
impl io::Write for Verify<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .strip_prefix(bytes)
            .ok_or(io::ErrorKind::InvalidData)?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Table {
    pub(in crate::byte_memory) fn is_container(&self, b: Bucket) -> bool {
        match b {
            Bucket::Short(_) => false,
            Bucket::Heap(i) => self
                .heap
                .rows
                .get_bucket(i)
                .is_some_and(|r| matches!(r.body.data, Payload::Native(_))),
            Bucket::Long(i) => self
                .long
                .rows
                .get_bucket(i)
                .is_some_and(|r| matches!(r.body.bytes, Payload::Native(_))),
        }
    }
    pub(in crate::byte_memory) fn resident_hash(&self, b: Bucket) -> Option<&NativeHash> {
        match b {
            Bucket::Short(_) => None,
            Bucket::Heap(i) => match &self.heap.rows.get_bucket(i)?.body.data {
                Payload::Native(c) => match c.as_ref() {
                    Container::Hash(h) => Some(h),
                    _ => None,
                },
                _ => None,
            },
            Bucket::Long(i) => match &self.long.rows.get_bucket(i)?.body.bytes {
                Payload::Native(c) => match c.as_ref() {
                    Container::Hash(h) => Some(h),
                    _ => None,
                },
                _ => None,
            },
        }
    }
}

use crate::byte_memory::table::RetiredPayload;
use crate::native::{FieldEdits, FieldState, HashEdit, HashView};
// Promotion is the first edit of an already populated byte row. The lower
// threshold is deliberately separate to avoid oscillating at a page edge.
const HASH_PROMOTE: usize = 256;
// A persisted field edit also pays for encoding and validating its redo.
// Promote earlier for redo and leave room for deletions before demotion.
const HASH_REDO: usize = HASH_PROMOTE / 2;
const HASH_DEMOTE: usize = HASH_REDO / 2;
impl HashView for NativeHash {
    fn directory(&self) -> Option<&NativeHash> {
        Some(self)
    }
    fn field(&self, k: &[u8]) -> Option<(&[u8], u64)> {
        self.field(k)
    }
    fn count(&self) -> usize {
        self.count
    }
    fn visit(&self, emit: &mut crate::native::hash::HashVisitor<'_>) -> io::Result<()> {
        for (k, v, at) in self.fields() {
            emit(k, v, at)?
        }
        Ok(())
    }
    fn due(&self, now: u64, emit: &mut dyn FnMut(&[u8])) -> Option<u64> {
        self.terms.as_ref()?.visit_due(0, now, &mut |k| emit(k))
    }
}

impl NativeHash {
    pub(super) fn can_stage(&self, bound: usize, may_purge: bool) -> bool {
        // A lazy purge can remove every timed field in one operation.
        // A surviving permanent field also keeps the key metadata valid.
        let reserved = if may_purge {
            self.terms.as_ref().map_or(0, |t| t.items.len())
        } else {
            0
        };
        self.count.saturating_sub(reserved) > bound
            && self.count.saturating_add(bound) <= u32::MAX as usize
    }
    pub(super) fn projected(&self, edits: &FieldEdits) -> io::Result<usize> {
        self.plan(edits).map(|(len, _)| len)
    }
    // A single edit cannot displace its own target between validation
    // and publication under the same shard guard. Batch edits can.
    fn plan(&self, edits: &FieldEdits) -> io::Result<(usize, Option<FieldPosition>)> {
        let mut single = None;
        let mut count = self.count;
        let mut timed = self.terms.as_ref().map_or(0, |t| t.items.len());
        let mut bytes = self.bytes;
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid hash field effect");
        let mut seen = std::collections::BTreeSet::new();
        for (k, state) in edits {
            if edits.len() > 1 && !seen.insert(k) {
                return Err(invalid());
            }
            let location = self.locate(k);
            if edits.len() == 1 {
                single = Some(location);
            }
            let old = location
                .1
                .ok()
                .map(|i| (self.leaves[location.0].pair(i).1, self.stamp(k)));
            if let Some((v, at)) = old {
                timed -= usize::from(at != 0);
                count -= 1;
                bytes -= 4 + k.len() + v.len();
            }
            let (len, until) = match state {
                FieldState::Absent => {
                    old.ok_or_else(invalid)?;
                    continue;
                }
                FieldState::Value(v, at) => (v.len(), *at),
                FieldState::Expiration(at) => (old.ok_or_else(invalid)?.0.len(), *at),
            };
            if k.len() > u32::MAX as usize || len > u32::MAX as usize {
                return Err(invalid());
            }
            count += 1;
            timed += usize::from(until != 0);
            bytes += 4 + k.len() + len;
        }
        if count > u32::MAX as usize {
            return Err(invalid());
        }
        Ok((
            if count == 0 {
                0
            } else {
                6 + index_size(count) + bytes + count * Self::overhead(count, timed != 0)
            },
            single,
        ))
    }
    fn apply_fields(&mut self, edits: &FieldEdits) {
        for (k, state) in edits {
            match state {
                FieldState::Absent => self.write(k, None),
                FieldState::Expiration(at) => self.deadline(k, *at),
                FieldState::Value(v, at) => self.write(k, Some((v, *at))),
            }
        }
    }
}
impl<B: AsRef<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> Payload<B> {
    fn mutate_hash(&mut self, change: impl FnOnce(&mut NativeHash)) -> Option<RetiredPayload> {
        let Self::Native(c) = self else {
            unreachable!()
        };
        let Container::Hash(h) = c.as_mut() else {
            unreachable!()
        };
        change(h);
        if h.count < HASH_DEMOTE {
            let raw = h.encode();
            return Some(std::mem::replace(self, Self::Raw(raw.into())).into_owner());
        }
        h.invalidate().map(|b| Payload::Raw(b.into_vec()))
    }
}
impl Table {
    pub(super) fn publish_hash(
        &mut self,
        b: Bucket,
        edits: &FieldEdits,
        len: usize,
    ) -> Option<RetiredPayload> {
        let retired = self.mutate_hash(b, |h| h.apply_fields(edits));
        debug_assert_eq!(
            self.resident_hash(b).map_or_else(
                || self.physical_entry(b).value.len(),
                NativeHash::canonical_len
            ),
            len
        );
        retired
    }
    fn mutate_hash(
        &mut self,
        b: Bucket,
        change: impl FnOnce(&mut NativeHash),
    ) -> Option<RetiredPayload> {
        match b {
            Bucket::Short(_) => unreachable!(),
            Bucket::Heap(i) => {
                let row = &mut self.heap.rows.get_bucket_mut(i).unwrap().body;
                let old = row.footprint();
                let retired = row.data.mutate_hash(change);

                self.heap.allocated = self.heap.allocated - old + row.footprint();
                retired
            }
            Bucket::Long(i) => {
                let row = &mut self.long.rows.get_bucket_mut(i).unwrap().body;
                let old = row.footprint();
                let key_len = row.bytes.len() - (row.value_len & !PACKED_NO_EVICT);
                let retired = row.bytes.mutate_hash(change);
                row.value_len = (row.value_len & PACKED_NO_EVICT) | (row.bytes.len() - key_len);
                self.long.allocated = self.long.allocated - old + row.footprint();
                retired
            }
        }
    }
    pub(in crate::byte_memory) fn prepare_hash(
        &self,
        b: Bucket,
        key: &[u8],
        totals: &Arc<Totals>,
    ) -> Option<Box<NativeHash>> {
        self.prepare_hash_min(b, key, totals, HASH_PROMOTE)
    }
    fn prepare_hash_min(
        &self,
        b: Bucket,
        key: &[u8],
        totals: &Arc<Totals>,
        minimum: usize,
    ) -> Option<Box<NativeHash>> {
        if self.is_container(b) || matches!(b, Bucket::Short(_)) {
            return None;
        }
        let suffix = if matches!(b, Bucket::Long(_)) {
            key
        } else {
            &[]
        };
        NativeHash::promote(self.physical_entry(b).value, suffix, totals, minimum)
    }
}
impl ByteStore {
    pub(crate) fn read_hash_index<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(crate::native::HashSource<'_>) -> R,
    ) -> Option<R> {
        use crate::native::HashSource;
        let h = self.hash.hash_bytes(key);
        let t = self.shards[self.shard_id(h)].table.read();
        if key.len() <= SHORT_KEY
            && !t.short.is_empty()
            && let Some(v) = t.short.lookup(h, key, Instant::now)
        {
            return Some(f(HashSource::Bytes(v)));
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
        if let Some(s) = t.resident_hash(b) {
            return Some(f(HashSource::Resident(s)));
        }
        let raw = match b {
            Bucket::Heap(i) => t.heap.rows.get_bucket(i)?.body.value(),
            Bucket::Long(i) => t.long.rows.get_bucket(i)?.body.value(),
            _ => unreachable!(),
        };
        Some(f(HashSource::Bytes(raw)))
    }
    // A Memory write has no failure point after validation. Reuse the
    // position under the same guard, without constructing an owned WAL edit.
    pub(crate) fn store_hash_field(
        &self,
        key: &[u8],
        field: &[u8],
        value: &[u8],
    ) -> Option<io::Result<usize>> {
        if Self::search_metadata_key(key)
            || field.len() > u32::MAX as usize
            || value.len() > u32::MAX as usize
        {
            return None;
        }
        let route = self.write_route(key);
        let mut old = None;
        let guard = self.shards[route.1].table.prepare();
        if self.set_needs_index(key) || self.set_delta_blocked(key) {
            return None;
        }
        let b = guard.find(route.0, key)?;
        let at = guard.set_deadline_at(b);
        if at.is_some_and(|d| d <= Instant::now()) {
            return None;
        }
        let prepared = if guard.resident_hash(b).is_none() {
            if let Some(h) = guard.prepare_hash(b, key, &self.totals) {
                Some(h)
            } else {
                if guard.is_container(b) {
                    return None;
                }
                let raw = guard.physical_entry(b).value;
                if !matches!(raw, [crate::native::ESC, b'h' | b'H', ..]) {
                    return None;
                }
                let (change, added) = match crate::native::hash::put_one(Some(raw), field, value) {
                    Ok(r) => r,
                    Err(e) => return Some(Err(e)),
                };
                let retired = match change {
                    crate::ByteEdit::Patch(p) => guard.patch(self, key, b, &p),
                    crate::ByteEdit::Value(mut change) => {
                        if let crate::Change::Put { expires_at, .. } = &mut change {
                            *expires_at = at
                        }
                        let protect = guard.bucket_protected(b);
                        self.apply_change(
                            &mut guard.track(),
                            route,
                            key,
                            Some(b),
                            crate::byte_memory::transaction::RowChange::Value(change)
                                .inherit(protect),
                        )
                    }
                };
                drop(retired);
                return Some(Ok(added));
            }
        } else {
            None
        };
        let base = prepared.as_deref().or_else(|| guard.resident_hash(b))?;
        let location = base.locate(field);
        let added = usize::from(location.1.is_err());
        if added != 0 && base.count == u32::MAX as usize {
            return Some(Err(io::ErrorKind::InvalidInput.into()));
        }
        let mut t = guard.track();
        if let Some(h) = prepared {
            old = Some(t.install_directory(b, Container::Hash(*h)))
        }
        let retired = t.mutate_hash(b, |h| h.write_at(location, field, Some((value, 0))));
        t.modified(b);
        t.touch(key);
        drop(t);
        drop((old, retired));
        Some(Ok(added))
    }
    // Resolve dependencies before invoking the editor. A catalog race may
    // retry via the ordinary encoded path only until the first invocation.
    #[cfg(feature = "search")]
    #[inline(never)]
    pub(crate) fn edit_document(
        &self,
        key: &[u8],
        fixed: bool,
        edit: &mut HashEdit<'_>,
        now: impl FnOnce() -> u64,
        commit: impl FnOnce(
            &dyn crate::TransactionRead,
            &[(Vec<u8>, crate::TransactionEdit)],
        ) -> io::Result<()>,
    ) -> Option<io::Result<()>> {
        use crate::native::search::order::CATALOG;
        let plan = self.search_cache().plan(key)?;
        let mut ids: Vec<_> = plan.keys().iter().map(|k| self.write_route(k).1).collect();
        ids.sort_unstable();
        ids.dedup();
        let _reclaim = crate::byte_memory::access::ReclaimOnExit(self);
        self.transaction_scope_core(
            false,
            &ids,
            |read| {
                if !read.permits_set_delta(key)
                    || !plan.current(read.entry(CATALOG).map(|e| e.value))
                {
                    return Ok((Vec::new(), false));
                }
                read.prepare_set_peers(&mut std::iter::once(key));
                let ScopeEntry::Hash {
                    base,
                    expires_at,
                    no_evict,
                    access,
                } = read.scope_entry(key)
                else {
                    return Ok((Vec::new(), false));
                };
                if expires_at.is_some() && !fixed {
                    return Ok((Vec::new(), false));
                }
                let now = now();
                let mut pending = Pending::new(0, key, base, expires_at, no_evict, access, |_| {});
                pending.projection = Some(Box::new(Projection {
                    plan,
                    now,
                    fields: Default::default(),
                }));
                pending.edit(edit)?;
                let mut changes = Vec::new();
                if pending.changed.get() {
                    let projection = pending.projection.as_ref().unwrap();
                    let keys = projection.plan.keys();
                    let entries: Vec<_> = keys
                        .iter()
                        .map(|&k| if k == key { None } else { read.entry(k) })
                        .collect();
                    let mut expired = 0;
                    base.due(now, &mut |_| expired += 1);
                    let fields = projection.fields.take();
                    let records = pending.with(|v| {
                        projection.plan.field_changes(
                            &entries,
                            now,
                            v,
                            &fields,
                            base.count > expired,
                        )
                    })?;
                    for (k, action) in keys.into_iter().zip(records) {
                        if k != key
                            && !matches!(action, crate::TransactionEdit::Value(crate::Change::Keep))
                        {
                            changes.push((k.to_vec(), action));
                        }
                    }
                }
                if let Some(e) = pending.effect()? {
                    changes.push((key.to_vec(), e));
                }
                Ok((changes, true))
            },
            commit,
            || {},
        )
        .map(|done| done.then_some(()))
        .transpose()
    }
    pub(crate) fn edit_hash_index<const REDO: bool>(
        &self,
        key: &[u8],
        fixed: bool,
        edit: &mut HashEdit<'_>,
        submit: impl FnOnce(&FieldEdits, usize, usize, Option<Instant>, bool) -> io::Result<()>,
        #[cfg(feature = "search")] indexed: impl FnOnce(&mut HashEdit<'_>) -> Option<io::Result<()>>,
    ) -> Option<io::Result<()>> {
        if Self::search_metadata_key(key) {
            return None;
        }
        let (hash, id) = self.write_route(key);
        let mut prior = None;
        let mut retired = None;
        let mut prepared = None;
        let guard = self.shards[id].table.prepare();
        if self.set_needs_index(key) {
            #[cfg(feature = "search")]
            {
                drop(guard);
                return indexed(edit);
            }
            #[cfg(not(feature = "search"))]
            return None;
        }
        let b = guard.find(hash, key)?;
        let at = guard.set_deadline_at(b);
        if at.is_some_and(|d| !fixed || d <= Instant::now()) {
            return None;
        }
        let base = if let Some(h) = guard.resident_hash(b) {
            h
        } else {
            prepared.insert(guard.prepare_hash_min(
                b,
                key,
                &self.totals,
                if REDO { HASH_REDO } else { HASH_PROMOTE },
            )?)
        };
        let ops = match edit(base, at) {
            Ok(ops) => ops,
            Err(e) => return Some(Err(e)),
        };
        let (len, single) = match base.plan(&ops) {
            Ok(n) => n,
            Err(e) => return Some(Err(e)),
        };
        if !ops.is_empty()
            && let Err(e) = submit(
                &ops,
                base.canonical_len(),
                len,
                at,
                guard.bucket_protected(b),
            )
        {
            return Some(Err(e));
        }
        let mut t = guard.track();
        if len == 0 {
            t.touch(key);
            retired = t.remove(b);
        } else {
            if let Some(h) = prepared {
                prior = Some(t.install_directory(b, Container::Hash(*h)))
            }
            if !ops.is_empty() {
                retired = if let Some(location) = single {
                    let (field, state) = &ops[0];
                    t.mutate_hash(b, |h| match state {
                        FieldState::Expiration(at) => h.deadline(field, *at),
                        FieldState::Absent => h.write_at(location, field, None),
                        FieldState::Value(v, at) => h.write_at(location, field, Some((v, *at))),
                    })
                } else {
                    t.publish_hash(b, &ops, len)
                };
                if ops.iter().any(|(_, state)| {
                    matches!(
                        state,
                        FieldState::Value(_, 1..) | FieldState::Expiration(1..)
                    )
                }) {
                    self.note_subexpiry(key)
                }
                t.modified(b);
                t.touch(key);
            } else {
                t.observe_set(b)
            }
        }
        drop(t);
        drop((prior, retired));
        Some(Ok(()))
    }
}

#[cfg(feature = "persistence")]
impl ByteStore {
    pub(crate) fn restore_hash_fields(
        &mut self,
        key: &[u8],
        before: usize,
        at: Option<Instant>,
        effects: &FieldEdits,
        len: usize,
        protect: bool,
    ) -> io::Result<bool> {
        let (hash, id) = self.write_route(key);
        let mut t = self.shards[id].table.get_mut();
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "hash predecessor mismatch");
        let b = t.find(hash, key).ok_or_else(invalid)?;
        if t.set_deadline_at(b) != at {
            return Err(invalid());
        }
        if t.resident_hash(b).is_none() {
            let Some(h) = t.prepare_hash_min(b, key, &self.totals, HASH_REDO) else {
                return Ok(false);
            };
            t.install_directory(b, Container::Hash(*h));
        }
        let h = t.resident_hash(b).unwrap();
        if len == 0 || h.canonical_len() != before || h.projected(effects)? != len {
            return Err(invalid());
        }
        t.publish_hash(b, effects, len);
        t.set_no_evict(b, protect);
        Ok(true)
    }
}

#[cfg(feature = "persistence")]
pub(crate) struct HashGroup<'a> {
    pub ops: &'a FieldEdits,
    pub before: usize,
    pub after: usize,
    pub deadline: Option<Instant>,
    pub protected: bool,
}

type Changes = std::collections::BTreeMap<Vec<u8>, FieldState>;

/// Only terminal effects live here. An expiry edit borrows the unchanged
/// value from the predecessor, even after several renewals in one EXEC.
pub(super) struct Pending<'a> {
    pub row: usize,
    key: &'a [u8],
    base: &'a NativeHash,
    deadline: Option<Instant>,
    protected: bool,
    access: Option<crate::AccessState>,
    notify: fn(&[u8]),
    edits: std::cell::RefCell<Changes>,
    count: std::cell::Cell<usize>,
    changed: std::cell::Cell<bool>,
    #[cfg(feature = "search")]
    pub(super) projection: Option<Box<Projection>>,
}
#[cfg(feature = "search")]
pub(super) struct Projection {
    pub plan: crate::native::search::order::Plan,
    pub now: u64,
    pub fields: std::cell::RefCell<Vec<Vec<u8>>>,
}
struct View<'a> {
    base: &'a NativeHash,
    edits: &'a Changes,
    count: usize,
}
impl HashView for View<'_> {
    fn count(&self) -> usize {
        self.count
    }
    fn field(&self, k: &[u8]) -> Option<(&[u8], u64)> {
        match self.edits.get(k) {
            None => self.base.field(k),
            Some(FieldState::Value(v, t)) => Some((v, *t)),
            Some(FieldState::Absent) => None,
            Some(FieldState::Expiration(t)) => Some((self.base.field(k)?.0, *t)),
        }
    }
    fn visit(&self, emit: &mut crate::native::hash::HashVisitor<'_>) -> io::Result<()> {
        let mut iter = self.edits.keys().peekable();
        for (k, v, t) in self.base.fields() {
            while let Some(n) = iter.next_if(|n| n.as_slice() < k) {
                if let Some((v, t)) = self.field(n) {
                    emit(n, v, t)?
                }
            }
            if iter.next_if(|n| n.as_slice() == k).is_some() {
                if let Some((v, t)) = self.field(k) {
                    emit(k, v, t)?
                }
            } else {
                emit(k, v, t)?
            }
        }
        for k in iter {
            if let Some((v, t)) = self.field(k) {
                emit(k, v, t)?
            }
        }
        Ok(())
    }
    fn due(&self, now: u64, emit: &mut dyn FnMut(&[u8])) -> Option<u64> {
        let mut next = self.base.due(now, &mut |k| {
            if !self.edits.contains_key(k) {
                emit(k)
            }
        });
        for k in self.edits.keys() {
            if let Some((_, at)) = self.field(k)
                && at != 0
            {
                if at < now {
                    emit(k)
                } else {
                    next = Some(next.map_or(at, |v| v.min(at)))
                }
            }
        }
        next
    }
}
impl<'a> Batch<'a> {
    pub(super) fn hash_row(&self, k: &[u8]) -> Option<&Pending<'a>> {
        let (start, end) = self.hash_range.get();
        let range = &self.hashes[start..end];
        Some(&range[range.binary_search_by_key(&k, |v| v.key).ok()?])
    }
}
impl<'a> Pending<'a> {
    pub(super) fn new(
        row: usize,
        key: &'a [u8],
        base: &'a NativeHash,
        deadline: Option<Instant>,
        protected: bool,
        access: Option<crate::AccessState>,
        notify: fn(&[u8]),
    ) -> Self {
        Self {
            row,
            key,
            base,
            deadline,
            protected,
            access,
            notify,
            edits: Default::default(),
            count: base.count.into(),
            changed: Default::default(),
            #[cfg(feature = "search")]
            projection: None,
        }
    }
    pub(super) fn with<R>(&self, f: impl FnOnce(&dyn HashView) -> R) -> R {
        f(&View {
            base: self.base,
            edits: &self.edits.borrow(),
            count: self.count.get(),
        })
    }
    pub(super) fn metadata(&self) -> (usize, Option<Instant>) {
        if let Some(a) = &self.access {
            a.reference().observe();
        }
        (self.count.get(), self.deadline)
    }
    pub(super) fn read(&self, read: &mut dyn FnMut(&dyn HashView)) {
        self.metadata();
        self.with(read)
    }
    pub(super) fn edit(&self, edit: &mut HashEdit<'_>) -> io::Result<()> {
        let ops = self.with(|h| edit(h, self.deadline))?;
        if ops.is_empty() {
            if let Some(a) = &self.access {
                a.reference().observe();
            }
            return Ok(());
        }
        #[cfg(feature = "search")]
        if let Some(p) = &self.projection {
            p.fields
                .borrow_mut()
                .extend(ops.iter().map(|(k, _)| k.clone()));
        }
        for (k, state) in ops {
            let existed = self.with(|h| h.field(&k).is_some());
            self.count.set(
                self.count.get() - usize::from(existed)
                    + usize::from(!matches!(state, FieldState::Absent)),
            );
            let mut edits = self.edits.borrow_mut();
            match state {
                FieldState::Absent if self.base.field(&k).is_none() => {
                    edits.remove(&k);
                }
                FieldState::Expiration(at)
                    if let Some(FieldState::Value(_, stamp)) = edits.get_mut(&k) =>
                {
                    *stamp = at
                }
                _ => {
                    edits.insert(k, state);
                }
            }
        }
        if let Some(a) = &self.access {
            a.reference().modified()
        }
        self.changed.set(true);
        (self.notify)(self.key);
        Ok(())
    }
    pub(super) fn effect(&self) -> io::Result<Option<crate::TransactionEdit>> {
        let changed = self.changed.get();
        let access = self.access.as_ref().map(|a| a.word());
        if !changed && access.is_none() {
            return Ok(None);
        }
        if self.count.get() == 0 {
            return Ok(Some(crate::Change::Delete.into()));
        }
        let ops: FieldEdits = self.edits.take().into_iter().collect();
        #[cfg(feature = "search")]
        let projected = if let Some(p) = &self.projection {
            if !p.fields.borrow().is_empty() {
                return Err(io::Error::other("unstaged document projection"));
            }
            true
        } else {
            false
        };
        #[cfg(not(feature = "search"))]
        let projected = false;
        let after = self.base.projected(&ops)?;
        let timed = ops
            .iter()
            .any(|(_, op)| matches!(op, FieldState::Value(_, 1..) | FieldState::Expiration(1..)));
        let previous = ops
            .iter()
            .map(|(k, _)| self.base.field(k).map(|(v, t)| (v.to_vec(), t)))
            .collect();
        Ok(Some(crate::TransactionEdit::ContainerDelta(Box::new(
            ContainerDelta {
                effects: Effects::Fields {
                    ops,
                    after,
                    previous,
                    projected,
                },
                previous: self.deadline,
                deadline: self.deadline,
                protected: self.protected,
                timed,
                len: self.base.canonical_len(),
                count: self.base.count,
                terms: 0,
                changed,
                access,
            },
        ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{HashCondition, HashDeadline, HashExpireCondition, Native};
    #[test]
    fn timed_hash_single_and_repeated_edits_agree_across_sizes() {
        use HashExpireCondition::{Always, Nx};
        for n in [8, 63, 64, 128, 256] {
            let db = ByteStore::new(4);
            let api = Native::new(&db);
            let keys: Vec<_> = (0u32..n).map(u32::to_be_bytes).collect();
            let pairs: Vec<_> = keys
                .iter()
                .map(|k| (k.as_slice(), b"value".as_slice()))
                .collect();
            api.hset_multiple(b"h", &pairs).unwrap();
            let name = pairs[n as usize / 2].0;
            let at = 2_000_000_000_000;
            assert_eq!(api.hfield_expire(b"h", &[name], Some(at), Nx).unwrap(), [1]);
            assert_eq!(
                api.hfield_expire(b"h", &[name], Some(at + 1), Nx).unwrap(),
                [0]
            );
            assert_eq!(
                api.hfield_ttls(b"h", &[name], true, false).unwrap(),
                [at as i64]
            );
            assert_eq!(
                api.hfield_expire(b"h", &[name], Some(at + 2), Always)
                    .unwrap(),
                [1]
            );
            assert_eq!(
                api.hfield_ttls(b"h", &[name, pairs[0].0], true, false)
                    .unwrap(),
                [(at + 2) as i64, -1]
            );
            assert_eq!(
                api.hfield_expire(b"h", &[name, name], None, Always)
                    .unwrap(),
                [1, -1]
            );
            assert_eq!(
                api.hfield_expire(b"h", &[name], Some(1), Always).unwrap(),
                [2]
            );
            assert_eq!(
                api.hfield_expire(b"h", &[name], Some(at), Always).unwrap(),
                [-2]
            );
        }
    }

    #[test]
    fn uniform_lookup_matches_binary_search_on_hits_gaps_and_prefix_ties() {
        for count in [1, 2, 3, INITIAL_ITEMS, MAX_ITEMS] {
            for scale in [1, 23, u64::MAX / (count.max(2) - 1) as u64] {
                let mut names: Vec<_> = (0..count)
                    .map(|i| (i as u64 * scale).to_be_bytes().to_vec())
                    .collect();
                for tied in [false, true] {
                    if tied {
                        for name in &mut names {
                            name.splice(..0, [0; 8]);
                        }
                    }
                    let mut leaf = HashLeaf {
                        offsets: Offsets::Stride {
                            width: 20,
                            count: 0,
                        },
                        ..Default::default()
                    };
                    for name in &names {
                        leaf.push(name, &[0; 16][name.len()..]);
                    }
                    for name in &names {
                        for probe in [
                            name.clone(),
                            name[..name.len() - 1].to_vec(),
                            [name.as_slice(), &[0]].concat(),
                        ] {
                            let word = prefix(&probe);
                            if word <= leaf.high {
                                let got =
                                    leaf.search_uniform(count, &probe, word, |i| leaf.pair(i).0);
                                assert_eq!(got, names.binary_search(&probe));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn uniform_records_can_split_shrink_and_change_width() {
        let mut leaf = HashLeaf {
            offsets: Offsets::Stride { width: 8, count: 0 },
            ..Default::default()
        };
        for i in 0..128u8 {
            if i % 2 == 0 {
                leaf.push(&[i], b"abc");
            } else {
                leaf.push(&[i, 0], b"de");
            }
        }
        assert_eq!(leaf.offsets.bytes(), 0);
        let mut tail = leaf.split();
        assert_eq!(tail.pair(0), (&[64][..], &b"abc"[..]));
        tail.write(Ok(0), &[64], None);
        assert_eq!(tail.pair(0), (&[65, 0][..], &b"de"[..]));
        tail.write(Err(0), &[64], Some(b"xyz"));
        assert_eq!(tail.offsets.bytes(), 0);
        tail.write(Ok(0), &[64], Some(b""));
        assert!(matches!(tail.offsets, Offsets::Small(_)));
        assert_eq!(tail.pair(0), (&[64][..], &b""[..]));
        tail.write(Err(1), &[64, 1], Some(&vec![1; 65536]));
        assert!(matches!(tail.offsets, Offsets::Large(_)));
        assert_eq!(tail.pair(2), (&[65, 0][..], &b"de"[..]));
        leaf.write(Ok(0), &[0], Some(&vec![3; 65536]));
        assert!(matches!(leaf.offsets, Offsets::Large(_)));
        assert_eq!(leaf.pair(1), (&[1, 0][..], &b"de"[..]));
    }

    #[test]
    fn positions_promote_before_overflow_and_survive_split() {
        let mut leaf = HashLeaf::default();
        for k in 0..128u8 {
            leaf.push(&[k], b"value");
        }
        let bytes = usize::from(u16::MAX) - leaf.data.len() + 5;
        leaf.write(Ok(0), &[0], Some(&vec![8; bytes]));
        assert!(matches!(leaf.offsets, Offsets::Small(_)));
        leaf.write(Ok(0), &[0], Some(&vec![8; bytes + 1]));
        assert!(matches!(leaf.offsets, Offsets::Large(_)));
        leaf.write(Ok(1), &[1], Some(&vec![3; 65536]));
        assert!(leaf.offsets.at(2) > u16::MAX as usize);
        let right = leaf.split();
        leaf.write(Ok(1), &[1], None);
        for k in 2..128u8 {
            let (name, v) = if k < 64 {
                leaf.pair(k as usize - 1)
            } else {
                right.pair(k as usize - 64)
            };
            assert_eq!(name, &[k]);
            assert_eq!(v, b"value");
        }
    }

    #[test]
    fn sparse_hash_promotes_splits_and_demotes_without_reusing_a_stale_image() {
        for key in [b"h".as_slice(), b"long binary hash key\0\xff"] {
            let db = ByteStore::new(4);
            let api = Native::new(&db);
            let keys: Vec<_> = (0u32..1024).map(u32::to_be_bytes).collect();
            let pairs: Vec<_> = keys
                .iter()
                .map(|k| (k.as_slice(), b"".as_slice()))
                .collect();
            assert_eq!(api.hset_multiple(key, &pairs[..512]).unwrap(), 512);
            for k in keys[512..].iter().rev() {
                assert_eq!(api.hset(key, k, b"extra").unwrap(), 1);
            }
            let stamp = 2_000_000_000_000;
            let names = [keys[10].as_slice(), &keys[733]];
            assert_eq!(
                api.hfield_expire(key, &names, Some(stamp), HashExpireCondition::Nx)
                    .unwrap(),
                [1, 1]
            );
            assert_eq!(
                api.hfield_ttls(key, &names, true, false).unwrap(),
                [stamp as i64; 2]
            );
            assert_eq!(
                api.hfield_expire(key, &names[..1], None, HashExpireCondition::Always)
                    .unwrap(),
                [1]
            );
            assert!(
                api.hset_ex(
                    key,
                    &[(names[1], b"new")],
                    HashCondition::AllExist,
                    HashDeadline::Keep
                )
                .unwrap()
            );
            assert_eq!(
                api.hfield_ttls(key, &names, true, false).unwrap(),
                [-1, stamp as i64]
            );
            assert_eq!(api.hget(key, names[1]).unwrap().unwrap(), b"new");
            db.sweep_native_expiry(&db, 16).unwrap();
            assert_eq!(api.hgetall(key).unwrap().len(), 1024);
            let (hash, id) = db.write_route(key);
            let t = db.shards[id].table.read();
            let h = t.resident_hash(t.find(hash, key).unwrap()).unwrap();
            assert!(h.image.get().is_none());
            assert_eq!(h.storage, h.leaves.iter().map(HashLeaf::cap).sum::<usize>());
            let old = h.borrow_fields().to_vec();
            assert_eq!(
                crate::native::hash::expiry::fields(Some(&old))
                    .unwrap()
                    .len(),
                1024
            );
            drop(t);
            let del: Vec<_> = keys[3..].iter().map(|k| k.as_slice()).collect();
            assert_eq!(api.hdel(key, &del).unwrap(), 1021);
            assert_eq!(api.hlen(key).unwrap(), 3);
            assert_eq!(api.hget(key, names[1]).unwrap(), None);
            assert_eq!(api.hget(key, &keys[0]).unwrap(), Some(vec![]));
        }
    }
}
