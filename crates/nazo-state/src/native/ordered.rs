//! Sorted hashes and sets share a sparse index over their packed records.
use super::{
    Change, ESC, corrupt,
    packed::{self, Pack},
};
use std::{cmp::Ordering, io};

pub(super) fn deadline(bytes: &[u8]) -> io::Result<u64> {
    Ok(u64::from_le_bytes(bytes.try_into().map_err(|_| corrupt())?))
}

pub(crate) const STRIDE: usize = 16;
const INDEX_MIN: usize = 64;
const OFFSET_BYTES: usize = size_of::<u64>();

fn index_offset(bytes: &[u8; OFFSET_BYTES]) -> io::Result<usize> {
    usize::try_from(u64::from_le_bytes(*bytes)).map_err(|_| corrupt())
}

#[derive(Clone, Copy)]
pub(super) struct Ordered<'a> {
    pub pack: Pack<'a>,
    index: &'a [u8],
    slots: bool,
}

impl<'a> Ordered<'a> {
    #[inline]
    pub fn is_indexed(value: Option<&[u8]>, tag: u8) -> bool {
        value.is_some_and(|bytes| bytes.starts_with(&[ESC, tag.to_ascii_uppercase()]))
    }

    #[inline(never)]
    pub fn find_indexed<const N: usize>(
        value: Option<&'a [u8]>,
        tag: u8,
        name: &[u8],
    ) -> io::Result<Option<[&'a [u8]; N]>> {
        Self::open(value, tag)?.find(name)
    }

    #[inline]
    pub fn open(value: Option<&'a [u8]>, tag: u8) -> io::Result<Self> {
        let indexed = Self::is_indexed(value, tag);
        let expected = if indexed {
            tag.to_ascii_uppercase()
        } else {
            tag
        };
        let mut pack = Pack::open(value, expected)?;
        let index = if indexed {
            if pack.count < INDEX_MIN {
                return Err(corrupt());
            }
            let (index, data) = pack
                .data
                .split_at_checked(index_size(pack.count))
                .ok_or_else(corrupt)?;
            pack.data = data;
            index
        } else {
            &[]
        };
        if (!indexed && tag == b'h' && pack.count >= INDEX_MIN) || pack.count > pack.data.len() / 4
        {
            return Err(corrupt());
        }
        Ok(Self {
            pack,
            index,
            slots: indexed && tag == b'h',
        })
    }

    #[inline(always)]
    pub fn find<const N: usize>(self, name: &[u8]) -> io::Result<Option<[&'a [u8]; N]>> {
        if self.index.is_empty() {
            let mut pack = self.pack;
            for _ in 0..pack.count {
                let record = take::<N>(&mut pack, false)?;
                match record[0].cmp(name) {
                    Ordering::Less => continue,
                    Ordering::Equal => return Ok(Some(record)),
                    Ordering::Greater => break,
                }
            }
            return Ok(None);
        }
        let (mut pack, start) = self.locate(name)?;
        let end = (pack.count - start).min(STRIDE);
        // Only the first block lacks a lower bound in the sparse index.
        if start == 0 && {
            let mut first = pack;
            first.one()?
        } > name
        {
            return Ok(None);
        }
        for _ in 0..end {
            let record = take::<N>(&mut pack, self.slots)?;
            if record[0] == name {
                return Ok(Some(record));
            }
        }
        Ok(None)
    }

    #[inline(always)]
    fn locate(self, name: &[u8]) -> io::Result<(Pack<'a>, usize)> {
        let mut low: usize = 0;
        let mut high = self.index.len() / OFFSET_BYTES;
        let mut block = self.pack;
        while low < high {
            let mid = low.midpoint(high);
            let next = self.block(mid + 1)?;
            let mut probe = next;
            if probe.one()? <= name {
                low = mid + 1;
                block = next;
            } else {
                high = mid;
            }
        }
        Ok((block, low * STRIDE))
    }

    /// The caller only supplies ranks from an untimed, single-column set.
    pub(super) fn set_at(self, rank: usize) -> io::Result<Pack<'a>> {
        if rank >= self.pack.count {
            return Err(corrupt());
        }
        let block = if self.index.is_empty() {
            0
        } else {
            rank / STRIDE
        };
        let mut data = if block == 0 {
            self.pack
        } else {
            self.block(block)?
        };
        for _ in block * STRIDE..rank {
            data.one()?;
        }
        Ok(data)
    }

    fn block(self, number: usize) -> io::Result<Pack<'a>> {
        let index = (number - 1) * OFFSET_BYTES;
        let offset = index_offset(self.index[index..index + OFFSET_BYTES].try_into().unwrap())?;
        let data = self.pack.data.get(offset..).ok_or_else(corrupt)?;
        Ok(Pack { data, ..self.pack })
    }
}

/// Zero-allocation sorted cursor over an untimed packed Set (`[ESC, b's'|b'S', ...]`).
pub(crate) struct RawSetCursor<'a> {
    base: &'a [u8],
    index: &'a [u8],
    total: usize,
    pos: usize,
    rest: &'a [u8],
    current: &'a [u8],
}

impl<'a> RawSetCursor<'a> {
    #[inline]
    pub(crate) fn open(raw: &'a [u8]) -> io::Result<Self> {
        let ordered = Ordered::open(Some(raw), b's')?;
        let base = ordered.pack.data;
        let total = ordered.pack.count;
        let mut cursor = Self {
            base,
            index: ordered.index,
            total,
            pos: 0,
            rest: base,
            current: &[],
        };
        if total != 0 {
            cursor.current = cursor.read_one()?;
        }
        Ok(cursor)
    }

    #[inline(always)]
    fn read_one(&mut self) -> io::Result<&'a [u8]> {
        let mut next = self.rest;
        let val = packed::take(&mut next)?;
        self.rest = next;
        Ok(val)
    }

    #[inline(always)]
    fn block_first(&self, block: usize) -> io::Result<(&'a [u8], &'a [u8])> {
        let off_idx = (block - 1) * OFFSET_BYTES;
        let offset = index_offset(
            self.index[off_idx..off_idx + OFFSET_BYTES]
                .try_into()
                .unwrap(),
        )?;
        let mut next = self.base.get(offset..).ok_or_else(corrupt)?;
        let val = packed::take(&mut next)?;
        Ok((val, next))
    }
}

pub(crate) trait IntersectionCursor<'a> {
    fn len(&self) -> usize;
    fn current(&self) -> Option<&'a [u8]>;
    fn next_item(&mut self) -> io::Result<Option<&'a [u8]>>;
    fn seek(&mut self, target: &[u8]) -> io::Result<Option<&'a [u8]>>;
}

impl<'a> IntersectionCursor<'a> for RawSetCursor<'a> {
    #[inline(always)]
    fn len(&self) -> usize {
        self.total
    }

    #[inline(always)]
    fn current(&self) -> Option<&'a [u8]> {
        (self.pos < self.total).then_some(self.current)
    }

    #[inline(always)]
    fn next_item(&mut self) -> io::Result<Option<&'a [u8]>> {
        let next = self.pos + 1;
        if next >= self.total {
            self.pos = self.total;
            return Ok(None);
        }
        let val = self.read_one()?;
        self.pos = next;
        self.current = val;
        Ok(Some(val))
    }

    #[inline]
    fn seek(&mut self, target: &[u8]) -> io::Result<Option<&'a [u8]>> {
        if self.pos >= self.total {
            return Ok(None);
        }
        if self.current >= target {
            return Ok(Some(self.current));
        }
        if !self.index.is_empty() {
            let num_blocks = self.index.len() / OFFSET_BYTES;
            let next_block = self.pos / STRIDE + 1;
            if next_block <= num_blocks {
                let (mut blk_val, mut blk_rest) = self.block_first(next_block)?;
                if blk_val <= target {
                    // Gallop forward across sparse stride-16 blocks, then binary search.
                    let mut lo = next_block;
                    let mut step = 1usize;
                    let mut hi = (lo + step).min(num_blocks);
                    while lo < num_blocks {
                        let (v, r) = self.block_first(hi)?;
                        if v <= target {
                            lo = hi;
                            blk_val = v;
                            blk_rest = r;
                            if lo == num_blocks {
                                break;
                            }
                            step <<= 1;
                            hi = (lo + step).min(num_blocks);
                        } else {
                            break;
                        }
                    }
                    let mut r = hi;
                    while lo + 1 < r {
                        let mid = lo.midpoint(r);
                        let (v, rest) = self.block_first(mid)?;
                        if v <= target {
                            lo = mid;
                            blk_val = v;
                            blk_rest = rest;
                        } else {
                            r = mid;
                        }
                    }
                    self.pos = lo * STRIDE;
                    self.current = blk_val;
                    self.rest = blk_rest;
                    if self.current >= target {
                        return Ok(Some(self.current));
                    }
                }
            }
        }
        while self.current < target {
            let Some(val) = self.next_item()? else {
                return Ok(None);
            };
            if val >= target {
                return Ok(Some(val));
            }
        }
        Ok(Some(self.current))
    }
}

/// Seek each sorted cursor to the largest member seen so far. Once all
/// cursors agree, advance the smallest set to start the next round.
#[inline]
pub(crate) fn intersect<'a>(
    cursors: &mut [impl IntersectionCursor<'a>],
    limit: usize,
    mut emit: impl FnMut(&'a [u8]) -> io::Result<()>,
) -> io::Result<usize> {
    cursors.sort_unstable_by_key(|c| c.len());
    let Some(mut target) = cursors.first().and_then(|c| c.current()) else {
        return Ok(0);
    };
    let mut count = 0;
    let mut matches = 1;
    let mut idx = 1;
    loop {
        if matches == cursors.len() {
            emit(target)?;
            count += 1;
            if count == limit {
                break;
            }
            let Some(next) = cursors[0].next_item()? else {
                break;
            };
            target = next;
            matches = 1;
            idx = 1;
            continue;
        }
        let Some(val) = cursors[idx].seek(target)? else {
            break;
        };
        if val == target {
            matches += 1;
        } else {
            target = val;
            matches = 1;
        }
        idx += 1;
        if idx == cursors.len() {
            idx = 0;
        }
    }
    Ok(count)
}

// An equal-length write can borrow the caller's bytes under the original
// memory guard. Staged edits must own their redo before the guard is released.
pub(crate) enum FieldWrite<'a> {
    Overwrite {
        value_len: usize,
        offset: usize,
        bytes: &'a [u8],
    },
    Value(Change<Vec<u8>>),
}

impl FieldWrite<'_> {
    pub(super) fn into_edit(self) -> io::Result<crate::ByteEdit> {
        match self {
            Self::Overwrite {
                value_len,
                offset,
                bytes,
            } => Ok(crate::ByteEdit::Patch(crate::BytePatch::single(
                value_len, offset, bytes,
            )?)),
            Self::Value(change) => Ok(change.into()),
        }
    }
}

impl<'a> Ordered<'a> {
    /// A field replacement cannot change ranks. Only offsets after the
    /// replaced value move, and only when the payload size changes.
    #[inline]
    pub fn replace_value<'v>(
        self,
        raw: &[u8],
        previous: &[u8],
        value: &'v [u8],
    ) -> io::Result<FieldWrite<'v>> {
        let start = previous.as_ptr().addr() - raw.as_ptr().addr();
        if value.len() == previous.len() {
            // Publish even an empty field replacement for watchers.
            let (offset, bytes) = if value.is_empty() {
                (start - 4, &[0u8; 4][..])
            } else {
                (start, value)
            };
            return Ok(FieldWrite::Overwrite {
                value_len: raw.len(),
                offset,
                bytes,
            });
        }
        self.resize_value(raw, start, previous.len(), value)
            .map(FieldWrite::Value)
    }
    #[inline(never)]
    fn resize_value(
        self,
        raw: &[u8],
        start: usize,
        old: usize,
        value: &[u8],
    ) -> io::Result<Change<Vec<u8>>> {
        let capacity = old
            + if self.slots {
                raw[start - 5] as usize
            } else {
                0
            };
        // A native write must leave the directory canonical. Otherwise a
        // shorter overwrite can make a growing row permanently ineligible
        // for promotion and for logical field replay.
        let mut out = Vec::with_capacity(raw.len() - capacity + value.len());
        out.extend_from_slice(&raw[..start - 4]);
        if self.slots {
            out[start - 5] = 0;
        }
        packed::append(&mut out, value)?;
        out.extend_from_slice(&raw[start + capacity..]);
        let base = raw.len() - self.pack.data.len();
        for slot in out[6..base]
            .as_chunks_mut::<OFFSET_BYTES>()
            .0
            .iter_mut()
            .rev()
        {
            let offset = index_offset(slot)?;
            if offset < start - base {
                break;
            }
            if offset > self.pack.data.len() || offset < start - base + capacity {
                return Err(corrupt());
            }
            slot.copy_from_slice(&((offset - capacity + value.len()) as u64).to_le_bytes());
        }
        Ok(Change::set(out))
    }

    // Insert or remove a field without decoding and rewriting surviving rows.
    // Offsets before the edit stay valid. Walk only the suffix to re-index it.
    fn splice_field<const N: usize>(
        self,
        name: &[u8],
        fields: Option<[&[u8]; N]>,
        count: usize,
    ) -> io::Result<Change<Vec<u8>>> {
        let (mut pack, mut rank) = self.locate(name)?;
        while rank < pack.count {
            let mut next = pack;
            if next.one()? >= name {
                break;
            }
            slot(&mut next)?;
            pack = next;
            rank += 1;
        }
        let data = self.pack.data;
        let prefix = data.len() - pack.data.len();
        if fields.is_none() {
            if rank == pack.count || pack.one()? != name {
                return Ok(Change::Keep);
            }
            slot(&mut pack)?;
        }
        let payload = prefix + fields.as_ref().map_or(0, |v| record_size(v) + 1) + pack.data.len();
        let mut writer = Writer::new(b'h', count, payload)?;
        let copied = rank.saturating_sub(1) / STRIDE * OFFSET_BYTES;
        writer.out[6..6 + copied].copy_from_slice(&self.index[..copied]);
        writer.out.extend_from_slice(&data[..prefix]);
        writer.written = rank;
        if let Some(row) = fields {
            writer.push(row)?;
        }
        writer.out.extend_from_slice(pack.data);
        for i in writer.written..count {
            if i != 0 && i.is_multiple_of(STRIDE) {
                let at = 6 + (i / STRIDE - 1) * OFFSET_BYTES;
                let offset = (payload - pack.data.len()) as u64;
                writer.out[at..at + OFFSET_BYTES].copy_from_slice(&offset.to_le_bytes());
            }
            pack.one()?;
            slot(&mut pack)?;
        }
        pack.done()?;
        Ok(writer.finish())
    }

    /// Rewrite a single entry without allocating a temporary tree. Records
    /// preceding and following the edit remain in order.
    #[inline]
    pub(super) fn compact_position<const N: usize>(
        self,
        name: &[u8],
        insert: bool,
    ) -> io::Result<Option<(usize, usize)>> {
        let mut pack = self.pack;
        let source = pack.data;
        // Compare machine-word prefixes while validating the ordered input.
        // Equal prefixes require the full lexicographic tie-break.
        #[inline(always)]
        fn prefix(x: &[u8]) -> Option<u64> {
            x.first_chunk().map(|v| u64::from_be_bytes(*v))
        }
        #[inline(always)]
        fn cmp(a: &[u8], ap: Option<u64>, b: &[u8], bp: Option<u64>) -> Ordering {
            if let (Some(x), Some(y)) = (ap, bp) {
                if x != y {
                    return x.cmp(&y);
                }
                return a[8..].cmp(&b[8..]);
            }
            a.cmp(b)
        }
        let target = prefix(name);
        let mut last = None;
        let mut pos = source.len();
        let mut found = false;
        let mut width = 4 + name.len();
        for _ in 0..pack.count {
            let offset = source.len() - pack.data.len();
            let member = pack.one()?;
            if N == 2 {
                pack.one()?;
            }
            let word = prefix(member);
            if last.is_some_and(|(x, xp)| cmp(x, xp, member, word) != Ordering::Less) {
                return Err(corrupt());
            }
            last = Some((member, word));
            if pos == source.len() {
                match cmp(member, word, name, target) {
                    Ordering::Less => continue,
                    Ordering::Equal if insert => return Ok(None),
                    Ordering::Greater if !insert => return Ok(None),
                    order => {
                        pos = offset;
                        found = order == Ordering::Equal;
                        if found {
                            width = source.len() - pack.data.len() - offset;
                        }
                    }
                }
            }
        }
        pack.done()?;
        if found == insert {
            return Ok(None);
        }
        Ok(Some((pos, width)))
    }
    pub(super) fn appendable(self) -> bool {
        self.index.is_empty() && self.pack.count + 1 < INDEX_MIN
    }
    pub fn edit_one<const N: usize>(
        self,
        tag: u8,
        name: &'a [u8],
        replacement: Option<[&'a [u8]; N]>,
    ) -> io::Result<(Change<Vec<u8>>, usize)> {
        if self.slots && replacement.is_none() && self.pack.count > INDEX_MIN {
            return self
                .splice_field::<N>(name, None, self.pack.count - 1)
                .map(|v| {
                    let removed = usize::from(!matches!(v, Change::Keep));
                    (v, removed)
                });
        }
        if (N == 1 && tag == b's' || N == 2 && tag == b'h' && replacement.is_none())
            && self.pack.count + usize::from(replacement.is_some()) < INDEX_MIN
        {
            let Some((pos, width)) = self.compact_position::<N>(name, replacement.is_some())?
            else {
                return Ok((Change::Keep, 0));
            };
            let found = replacement.is_none();
            let pack = self.pack;
            let source = pack.data;
            if found && pack.count == 1 {
                return Ok((Change::Delete, 1));
            }
            let (count, end, bytes) = if found {
                (pack.count - 1, pos + width, source.len() - width)
            } else {
                (pack.count + 1, pos, source.len() + width)
            };
            let mut out = Vec::with_capacity(6 + bytes);
            packed::write_header(&mut out, tag, count)?;
            out.extend_from_slice(&source[..pos]);
            if !found {
                packed::append(&mut out, name)?;
            }
            out.extend_from_slice(&source[end..]);
            return Ok((
                Change::Put {
                    value: out,
                    expires_at: None,
                },
                1,
            ));
        }
        let previous = self.find(name)?;
        if previous == replacement {
            return Ok((Change::Keep, 0));
        }
        let added = usize::from(previous.is_none());
        let removed = usize::from(replacement.is_none());
        let count = (self.pack.count - removed)
            .checked_add(added)
            .ok_or_else(corrupt)?;
        if count == 0 {
            return Ok((Change::Delete, removed));
        }
        if self.slots && count >= INDEX_MIN && added + removed == 1 {
            return Ok((self.splice_field(name, replacement, count)?, 1));
        }
        let old_size = previous.as_ref().map_or(0, record_size);
        let new_size = replacement.as_ref().map_or(0, record_size);
        let payload = (self.pack.data.len() - old_size)
            .checked_add(new_size)
            .ok_or_else(corrupt)?;
        let mut writer = Writer::new(tag, count, payload)?;
        let mut pack = self.pack;
        let mut insert = replacement;
        let mut last: Option<&[u8]> = None;
        for _ in 0..pack.count {
            let record = take::<N>(&mut pack, self.slots)?;
            if last.is_some_and(|last| last >= record[0]) {
                return Err(corrupt());
            }
            last = Some(record[0]);
            let order = record[0].cmp(name);
            if order != Ordering::Less
                && let Some(value) = insert.take()
            {
                writer.push(value)?;
            }
            if order != Ordering::Equal {
                writer.push(record)?;
            }
        }
        pack.done()?;
        if let Some(value) = insert {
            writer.push(value)?;
        }
        if writer.written != count {
            return Err(corrupt());
        }
        Ok((writer.finish(), added + removed))
    }
}

// Indexed hashes can reuse up to 31 bytes left by a shorter overwrite.
// Only the value has a slack byte. Keys, timed fields and small hashes don't.
const MAX_GAP: usize = 31;
pub(super) fn hash_value<'a>(pack: &mut Pack<'a>, plain: bool) -> io::Result<&'a [u8]> {
    if !plain || pack.count < INDEX_MIN {
        return pack.one();
    }
    slot(pack)
}
fn slot<'a>(pack: &mut Pack<'a>) -> io::Result<&'a [u8]> {
    let (head, data) = pack.data.split_first_chunk::<5>().ok_or_else(corrupt)?;
    let gap = head[0] as usize;
    let len = u32::from_le_bytes(head[1..].try_into().unwrap()) as usize;
    if gap > MAX_GAP {
        return Err(corrupt());
    }
    pack.data = data.get(len + gap..).ok_or_else(corrupt)?;
    let value = &data[..len];
    Ok(value)
}
fn take<'a, const N: usize>(pack: &mut Pack<'a>, slots: bool) -> io::Result<[&'a [u8]; N]> {
    let mut fields = [&[][..]; N];
    for (i, field) in fields.iter_mut().enumerate() {
        *field = if slots && i == 1 {
            slot(pack)?
        } else {
            pack.one()?
        };
    }
    Ok(fields)
}

fn record_size<const N: usize>(fields: &[&[u8]; N]) -> usize {
    fields.iter().map(|v| 4 + v.len()).sum()
}

/// Check both ordering and every sparse offset before changing representation.
pub(crate) fn visit_indexed_set<'a>(
    raw: &'a [u8],
    mut visit: impl FnMut(&'a [u8]),
) -> io::Result<()> {
    let set = Ordered::open(Some(raw), b's')?;
    let mut cursor = set.pack;
    let mut prev = None;
    for i in 0..cursor.count {
        if !set.index.is_empty()
            && i != 0
            && i % STRIDE == 0
            && set.block(i / STRIDE)?.data.len() != cursor.data.len()
        {
            return Err(corrupt());
        }
        let x = cursor.one()?;
        if prev.is_some_and(|p| p >= x) {
            return Err(corrupt());
        }
        visit(x);
        prev = Some(x);
    }
    cursor.done()
}
pub(crate) fn index_size(count: usize) -> usize {
    if count >= INDEX_MIN {
        ((count - 1) / STRIDE) * OFFSET_BYTES
    } else {
        0
    }
}

/// Recover a logical deadline effect only when re-encoding would produce
/// exactly the patched bytes. Raw callers can also supply noncanonical data.
#[cfg(feature = "persistence")]
pub(crate) fn deadline_effect<'a>(
    raw: &'a [u8],
    patch: &crate::BytePatch,
) -> Option<(&'a [u8], u64)> {
    let mut spans = patch.segments();
    let (offset, bytes) = spans.next()?;
    let until = u64::from_le_bytes(bytes.try_into().ok()?);
    if until == 0 || spans.next().is_some() {
        return None;
    }
    let ordered = Ordered::open(Some(raw), b'e').ok()?;
    let mut pack = ordered.pack;
    if ordered.index.len() != index_size(pack.count) {
        return None;
    }
    let mut field = None;
    let mut prev = None;
    for i in 0..pack.count {
        if !ordered.index.is_empty()
            && i != 0
            && i.is_multiple_of(STRIDE)
            && ordered.block(i / STRIDE).ok()?.data.len() != pack.data.len()
        {
            return None;
        }
        let [name, _, stamp] = take::<3>(&mut pack, false).ok()?;
        if stamp.len() != 8 || prev.is_some_and(|last| last >= name) {
            return None;
        }
        prev = Some(name);
        if raw.len() - pack.data.len() - stamp.len() == offset {
            field = Some(name);
        }
    }
    pack.done().ok()?;
    Some((field?, until))
}

pub(crate) struct Writer {
    out: Vec<u8>,
    data_start: usize,
    written: usize,
}

impl Writer {
    pub(crate) fn new(tag: u8, count: usize, payload: usize) -> io::Result<Self> {
        let index = index_size(count);
        let data_start = 6 + index;
        let mut out = Vec::with_capacity(data_start.saturating_add(payload));
        packed::write_header(
            &mut out,
            if index != 0 {
                tag.to_ascii_uppercase()
            } else {
                tag
            },
            count,
        )?;
        out.resize(data_start, 0);
        Ok(Self {
            out,
            data_start,
            written: 0,
        })
    }
    pub(crate) fn push<const N: usize>(&mut self, fields: [&[u8]; N]) -> io::Result<()> {
        if self.data_start != 6 && self.written != 0 && self.written.is_multiple_of(STRIDE) {
            let index = 6 + (self.written / STRIDE - 1) * OFFSET_BYTES;
            let offset = (self.out.len() - self.data_start) as u64;
            self.out
                .get_mut(index..index + OFFSET_BYTES)
                .ok_or_else(corrupt)?
                .copy_from_slice(&offset.to_le_bytes());
        }
        for (i, field) in fields.into_iter().enumerate() {
            if i == 1 && self.out[1] == b'H' {
                self.out.push(0);
            }
            packed::append(&mut self.out, field)?;
        }
        self.written += 1;
        Ok(())
    }
    pub(crate) fn finish(self) -> Change<Vec<u8>> {
        Change::set(self.out)
    }
}

pub(super) fn write<'a, const N: usize>(
    tag: u8,
    count: usize,
    records: impl IntoIterator<Item = [&'a [u8]; N]>,
) -> io::Result<Change<Vec<u8>>> {
    if count == 0 {
        return Ok(Change::Delete);
    }
    let mut writer = Writer::new(tag, count, count.saturating_mul(4 * N))?;
    for record in records {
        writer.push(record)?;
    }
    Ok(writer.finish())
}

#[cfg(test)]
#[path = "../../tests/unit/native/ordered.rs"]
mod tests;
