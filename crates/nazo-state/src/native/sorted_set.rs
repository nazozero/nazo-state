use super::{
    Change, Native, NativeBackend, corrupt, invalid,
    packed::{Pack, append, header, range, write_header},
};
use std::{collections::BTreeMap, io};

#[cfg(test)]
#[path = "../../tests/unit/native/sorted_set/lifecycle_tests.rs"]
mod lifecycle_tests;
#[cfg(test)]
#[path = "../../tests/unit/native/sorted_set/pop_tests.rs"]
mod pop_tests;
#[cfg(test)]
#[path = "../../tests/unit/native/sorted_set/tests.rs"]
mod tests;

pub(crate) mod index;
use index::Index;
const ZSET: u8 = b'z';

// Bidirectional ZSET record layout:
// `[score: f64 LE (8B)][len: u32 LE (4B)][member: len B][len: u32 LE (4B)]`.
// Mirrors the double-ended length framing in `list/ring.rs` so forward and
// reverse range queries address from the nearer end with zero intermediate Vec.
#[inline]
fn append_record(out: &mut Vec<u8>, member: &[u8], score: f64) -> io::Result<()> {
    out.extend(score.to_le_bytes());
    append(out, member)?;
    out.extend((member.len() as u32).to_le_bytes());
    Ok(())
}

#[inline]
fn next<'a>(data: &mut Pack<'a>) -> io::Result<(&'a [u8], f64)> {
    let slice = data.data;
    if slice.len() < 16 {
        return Err(corrupt());
    }
    let score = f64::from_le_bytes(slice[..8].try_into().unwrap());
    if score.is_nan() {
        return Err(corrupt());
    }
    let len = u32::from_le_bytes(slice[8..12].try_into().unwrap()) as usize;
    if len > slice.len() - 16 {
        return Err(corrupt());
    }
    let end = 12 + len;
    let far = u32::from_le_bytes(slice[end..end + 4].try_into().unwrap()) as usize;
    if far != len {
        return Err(corrupt());
    }
    data.data = &slice[end + 4..];
    Ok((&slice[12..end], score))
}

#[inline]
fn prev<'a>(slice: &mut &'a [u8]) -> io::Result<(&'a [u8], f64)> {
    let total_len = slice.len();
    if total_len < 16 {
        return Err(corrupt());
    }
    let len = u32::from_le_bytes(slice[total_len - 4..total_len].try_into().unwrap()) as usize;
    if len > total_len - 16 {
        return Err(corrupt());
    }
    let start = total_len - (len + 16);
    let score = f64::from_le_bytes(slice[start..start + 8].try_into().unwrap());
    if score.is_nan() {
        return Err(corrupt());
    }
    let near = u32::from_le_bytes(slice[start + 8..start + 12].try_into().unwrap()) as usize;
    if near != len {
        return Err(corrupt());
    }
    let member = &slice[start + 12..start + 12 + len];
    *slice = &slice[..start];
    Ok((member, score))
}
// Validate the compact wire representation while borrowing its records.
// Score order (and lexicographic ties) plus unique members is equivalent
// to reconstructing the canonical image, without encoding either image.
#[cfg(feature = "persistence")]
pub(crate) type CompactScores<'a> = smallvec::SmallVec<[(&'a [u8], f64); 16]>;
#[cfg(feature = "persistence")]
pub(crate) fn compact_scores(raw: &[u8]) -> Option<CompactScores<'_>> {
    let mut data = Pack::open(Some(raw), ZSET).ok()?;
    if data.count == 0 || data.count >= index::MIN {
        return None;
    }
    let mut rows = CompactScores::with_capacity(data.count);
    let mut by_name = true;
    for _ in 0..data.count {
        let (member, score) = next(&mut data).ok()?;
        if score.to_bits() == (-0.0f64).to_bits() {
            return None;
        }
        if let Some(&(last, prev)) = rows.last() {
            if score < prev || (score == prev && member <= last) {
                return None;
            }
            by_name &= last < member;
        }
        rows.push((member, score));
    }
    data.done().ok()?;
    if !by_name {
        rows.sort_unstable_by(|a, b| a.0.cmp(b.0));
        if rows.windows(2).any(|w| w[0].0 == w[1].0) {
            return None;
        }
    }
    Some(rows)
}

fn by_member<'a>(mut data: Pack<'a>) -> io::Result<BTreeMap<&'a [u8], f64>> {
    let mut entries = BTreeMap::new();
    if let Some(index) = Index::open(data)? {
        for i in 0..data.count {
            let (name, score) = index.at(i)?;
            if entries.insert(name, score).is_some() {
                return Err(corrupt());
            }
        }
        return Ok(entries);
    }
    for _ in 0..data.count {
        let (member, score) = next(&mut data)?;
        entries.insert(member, score);
    }
    data.done()?;
    Ok(entries)
}
fn write(entries: BTreeMap<&[u8], f64>) -> io::Result<Change<Vec<u8>>> {
    if entries.is_empty() {
        return Ok(Change::Delete);
    }
    write_sorted(entries.into_iter().collect())
}
// Write the canonical two directories from an already unique, name-ordered
// source. The common case of monotone scores needs no sorting scratch.
fn indexed_image<'a>(
    n: usize,
    row: impl Fn(usize) -> (&'a [u8], f64),
) -> io::Result<Option<Change<Vec<u8>>>> {
    if n < index::MIN {
        return Ok(None);
    }
    let mut size = 0;
    let mut previous = f64::NEG_INFINITY;
    let mut ordered = true;
    for i in 0..n {
        let (key, s) = row(i);
        size += 16 + key.len();
        ordered &= previous <= s;
        previous = s;
    }
    if !index::indexed(n, size) {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(6 + size);
    write_header(&mut out, ZSET, n)?;
    let mut offset = 0u32;
    for i in 0..n {
        out.extend(offset.to_le_bytes());
        offset += 8 + row(i).0.len() as u32;
    }
    if ordered {
        for i in 0..n as u32 {
            out.extend(i.to_le_bytes())
        }
    } else {
        let mut order: Vec<_> = (0..n as u32).collect();
        order.sort_unstable_by(|&i, &j| {
            row(i as usize)
                .1
                .total_cmp(&row(j as usize).1)
                .then(i.cmp(&j))
        });
        for i in order {
            out.extend(i.to_le_bytes())
        }
    }
    for i in 0..n {
        let (key, score) = row(i);
        out.extend(score.to_le_bytes());
        out.extend_from_slice(key);
    }
    Ok(Some(Change::set(out)))
}
fn write_sorted(mut sorted: Vec<(&[u8], f64)>) -> io::Result<Change<Vec<u8>>> {
    if let Some(image) = indexed_image(sorted.len(), |i| sorted[i])? {
        return Ok(image);
    }
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out = header(ZSET, sorted.len())?;
    for (member, score) in sorted {
        append_record(&mut out, member, score)?;
    }
    Ok(Change::set(out))
}

/// Borrow members and scores from one packed sorted set. Set inputs carry score one.
pub fn sorted_set_members(
    value: Option<&[u8]>,
    allow_set: bool,
) -> io::Result<BTreeMap<&[u8], f64>> {
    let mut remaining = usize::MAX;
    sorted_set_members_impl::<false>(value, allow_set, &mut remaining)
}

/// Limit actual source members before building the borrowed multi-key view.
pub fn sorted_set_members_bounded<'a>(
    value: Option<&'a [u8]>,
    allow_set: bool,
    remaining: &mut usize,
) -> io::Result<BTreeMap<&'a [u8], f64>> {
    sorted_set_members_impl::<true>(value, allow_set, remaining)
}

fn sorted_set_members_impl<'a, const BOUNDED: bool>(
    value: Option<&'a [u8]>,
    allow_set: bool,
    remaining: &mut usize,
) -> io::Result<BTreeMap<&'a [u8], f64>> {
    let charge = |remaining: &mut usize, n| -> io::Result<()> {
        if !BOUNDED {
            return Ok(());
        }
        *remaining = remaining
            .checked_sub(n)
            .ok_or_else(|| crate::resource_limit("sorted-set operation exceeds work budget"))?;
        Ok(())
    };
    if allow_set && super::set::expiry::timed(value) {
        return Err(invalid(
            "ERR operation not supported on a set with member expirations",
        ));
    }
    if allow_set && matches!(value, Some([super::ESC, b's' | b'S', ..])) {
        let mut entries = BTreeMap::new();
        super::set::expiry::visit_set_members(value, 0, |member, _| {
            charge(remaining, 1)?;
            entries.insert(member, 1.);
            Ok(())
        })?;
        return Ok(entries);
    }
    let data = Pack::open(value, ZSET)?;
    charge(remaining, data.count)?;
    by_member(data)
}

pub fn encode_sorted_set(entries: BTreeMap<&[u8], f64>) -> io::Result<Change<Vec<u8>>> {
    if entries.values().any(|score| score.is_nan()) {
        return Err(invalid("ERR resulting score is not a number (NaN)"));
    }
    write(entries)
}

/// Bidirectional streaming zero-copy cursor over an ordered packed sorted set.
#[derive(Clone, Copy)]
pub struct SortedSetIter<'a> {
    resident: Option<&'a dyn ScoreView>,
    block: Option<(usize, &'a crate::byte_memory::Ids)>,
    pack: Pack<'a>,
    remaining: usize,
    index: Option<Index<'a>>,
    first: usize,
}

impl<'a> SortedSetIter<'a> {
    fn resident_at(&mut self, z: &'a dyn ScoreView, i: usize) -> (&'a [u8], f64) {
        let Some(z) = z.resident() else {
            return z.nth(i);
        };
        let (start, block) = match self.block {
            Some((first, b)) if i.wrapping_sub(first) < b.len() => (first, b),
            _ => *self.block.insert(z.block(i)),
        };
        z.by_id(block.at(i - start))
    }
    /// Look up a member in the remaining window. For an untrimmed cursor this
    /// uses the name directory alone, without traversing the rank directory.
    pub fn score(self, member: &[u8]) -> io::Result<Option<f64>> {
        self.score_with_budget::<false>(member, &mut 0)
    }
    pub fn score_with_budget<const BOUNDED: bool>(
        mut self,
        member: &[u8],
        work: &mut usize,
    ) -> io::Result<Option<f64>> {
        if self.first == 0 && self.remaining == self.pack.count {
            if let Some(z) = self.resident {
                return Ok(z.score(member));
            }
            if let Some(index) = self.index {
                if BOUNDED {
                    *work = work
                        .checked_sub(self.remaining.checked_ilog2().unwrap_or(0) as usize + 2)
                        .ok_or_else(|| crate::resource_limit("collection work exceeds budget"))?;
                }
                return Ok(index.find(member)?.1);
            }
        }
        while self.remaining != 0 {
            if BOUNDED {
                *work = work
                    .checked_sub(1)
                    .ok_or_else(|| crate::resource_limit("collection work exceeds budget"))?;
            }
            let (m, s) = self.next_entry()?.ok_or_else(corrupt)?;
            if m == member {
                return Ok(Some(s));
            }
        }
        Ok(None)
    }
    /// Restrict the cursor to the half-open score interval without materializing
    /// members. Indexed/resident ranks permit logarithmic bounds; wide or
    /// compact sequential rows are scanned only as far as the upper bound.
    pub fn score_window<const BOUNDED: bool>(
        mut self,
        lower: f64,
        upper: f64,
        work: &mut usize,
    ) -> io::Result<Self> {
        fn charge<const BOUNDED: bool>(work: &mut usize) -> io::Result<()> {
            if BOUNDED {
                *work = work
                    .checked_sub(1)
                    .ok_or_else(|| crate::resource_limit("collection work exceeds budget"))?;
            }
            Ok(())
        }
        if self.resident.is_some() || self.index.is_some() {
            let mut bound = |score: f64| -> io::Result<usize> {
                let (mut lo, mut hi) = (self.first, self.first + self.remaining);
                while lo < hi {
                    charge::<BOUNDED>(work)?;
                    let mid = lo.midpoint(hi);
                    let value = if let Some(z) = self.resident {
                        self.resident_at(z, mid).1
                    } else {
                        self.index.unwrap().at(mid)?.1
                    };
                    if value < score {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                Ok(lo)
            };
            let start = bound(lower)?;
            let end = bound(upper)?;
            self.first = start;
            self.remaining = end.saturating_sub(start);
            return Ok(self);
        }
        let mut cursor = self;
        let mut start = None;
        while cursor.remaining != 0 {
            charge::<BOUNDED>(work)?;
            let before = cursor;
            let (_, score) = cursor.next_entry()?.ok_or_else(corrupt)?;
            if score >= upper {
                let mut result = start.unwrap_or(before);
                result.pack.data =
                    &result.pack.data[..result.pack.data.len() - before.pack.data.len()];
                result.remaining -= before.remaining;
                return Ok(result);
            }
            if score >= lower && start.is_none() {
                start = Some(before);
            }
        }
        let mut result = start.unwrap_or(cursor);
        if start.is_none() {
            result.remaining = 0;
        }
        Ok(result)
    }
    /// Look up the forward rank and score in the remaining window.
    pub fn rank(mut self, member: &[u8]) -> io::Result<Option<(usize, f64)>> {
        if let Some(z) = self.resident {
            let Some(s) = z.score(member) else {
                return Ok(None);
            };
            let i = z.rank_of(member, s);
            return Ok((self.first..self.first + self.remaining)
                .contains(&i)
                .then(|| (i - self.first, s)));
        }
        if let Some(index) = self.index {
            let (_, Some(score)) = index.find(member)? else {
                return Ok(None);
            };
            let pos = index.rank(member, score)?;
            if index.at(pos)?.0 != member {
                return Err(corrupt());
            }
            return Ok((self.first..self.first + self.remaining)
                .contains(&pos)
                .then(|| (pos - self.first, score)));
        }
        let before = self.remaining;
        while let Some((name, score)) = self.next_entry()? {
            if name == member {
                return Ok(Some((before - self.remaining - 1, score)));
            }
        }
        Ok(None)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.pack.count
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.pack.count == 0
    }

    #[inline]
    pub fn skip_n(&mut self, n: usize) -> io::Result<()> {
        if n > self.remaining {
            return Err(corrupt());
        }
        if self.index.is_some() || self.resident.is_some() {
            self.first += n;
            self.remaining -= n;
            return Ok(());
        }
        let mut slice = self.pack.data;
        for _ in 0..n {
            if slice.len() < 16 {
                return Err(corrupt());
            }
            let score = f64::from_le_bytes(slice[..8].try_into().unwrap());
            if score.is_nan() {
                return Err(corrupt());
            }
            let len = u32::from_le_bytes(slice[8..12].try_into().unwrap()) as usize;
            if len > slice.len() - 16 {
                return Err(corrupt());
            }
            let end = 12 + len;
            let far = u32::from_le_bytes(slice[end..end + 4].try_into().unwrap()) as usize;
            if far != len {
                return Err(corrupt());
            }
            slice = &slice[end + 4..];
        }
        self.pack.data = slice;
        self.remaining -= n;
        Ok(())
    }

    #[inline]
    pub fn skip_back(&mut self, n: usize) -> io::Result<()> {
        if n > self.remaining {
            return Err(corrupt());
        }
        if self.index.is_some() || self.resident.is_some() {
            self.remaining -= n;
            return Ok(());
        }
        let mut slice = self.pack.data;
        for _ in 0..n {
            let total_len = slice.len();
            if total_len < 16 {
                return Err(corrupt());
            }
            let len =
                u32::from_le_bytes(slice[total_len - 4..total_len].try_into().unwrap()) as usize;
            if len > total_len - 16 {
                return Err(corrupt());
            }
            let start = total_len - (len + 16);
            let score = f64::from_le_bytes(slice[start..start + 8].try_into().unwrap());
            if score.is_nan() {
                return Err(corrupt());
            }
            let near =
                u32::from_le_bytes(slice[start + 8..start + 12].try_into().unwrap()) as usize;
            if near != len {
                return Err(corrupt());
            }
            slice = &slice[..start];
        }
        self.pack.data = slice;
        self.remaining -= n;
        Ok(())
    }

    /// Narrow the cursor window to its last `n` remaining elements so callers
    /// can stream tail ranges forward with zero intermediate allocation.
    #[inline]
    pub fn narrow_tail(&mut self, n: usize) -> io::Result<()> {
        if self.index.is_some() || self.resident.is_some() {
            return self.skip_n(self.remaining.checked_sub(n).ok_or_else(corrupt)?);
        }
        let full = self.pack.data;
        self.skip_back(n)?;
        self.pack.data = &full[self.pack.data.len()..];
        self.remaining = n;
        Ok(())
    }

    /// Narrow the cursor window to its first `n` remaining elements so callers
    /// can stream head-side reverse ranges backward with zero allocation.
    #[inline]
    pub fn narrow_head(&mut self, n: usize) -> io::Result<()> {
        if self.index.is_some() || self.resident.is_some() {
            return self.skip_back(self.remaining.checked_sub(n).ok_or_else(corrupt)?);
        }
        let full = self.pack.data;
        self.skip_n(n)?;
        let consumed = full.len() - self.pack.data.len();
        self.pack.data = &full[..consumed];
        self.remaining = n;
        Ok(())
    }

    #[inline]
    pub fn next_entry(&mut self) -> io::Result<Option<(&'a [u8], f64)>> {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        if let Some(z) = self.resident {
            self.first += 1;
            return Ok(Some(self.resident_at(z, self.first - 1)));
        }
        if let Some(index) = self.index {
            self.first += 1;
            return index.at(self.first - 1).map(Some);
        }
        Ok(Some(next(&mut self.pack)?))
    }

    #[inline]
    pub fn prev_entry(&mut self) -> io::Result<Option<(&'a [u8], f64)>> {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        if let Some(z) = self.resident {
            return Ok(Some(self.resident_at(z, self.first + self.remaining)));
        }
        if let Some(index) = self.index {
            return index.at(self.first + self.remaining).map(Some);
        }
        Ok(Some(prev(&mut self.pack.data)?))
    }

    #[inline]
    pub fn finish(self) -> io::Result<()> {
        if self.remaining != 0 {
            return Err(corrupt());
        }
        if self.index.is_some() || self.resident.is_some() {
            Ok(())
        } else {
            self.pack.done()
        }
    }
}

/// Open a streaming zero-copy cursor over one packed sorted set.
pub fn sorted_set_stream(value: Option<&[u8]>) -> io::Result<SortedSetIter<'_>> {
    let pack = Pack::open(value, ZSET)?;
    let remaining = pack.count;
    Ok(SortedSetIter {
        resident: None,
        block: None,
        pack,
        remaining,
        index: Index::open(pack)?,
        first: 0,
    })
}

/// Iterate the already ordered representation without copying member bytes.
pub fn sorted_set_rows(value: Option<&[u8]>) -> io::Result<Vec<(&[u8], f64)>> {
    let mut data = sorted_set_stream(value)?;
    let mut rows = Vec::with_capacity(data.len());
    while let Some(row) = data.next_entry()? {
        rows.push(row)
    }
    data.finish()?;
    Ok(rows)
}

#[derive(Clone, Copy)]
pub enum ZMoveCondition {
    Always,
    Absent,
    Present,
}

pub enum ZMoveSelection<'a> {
    Rank {
        reverse: bool,
        count: usize,
    },
    Score {
        lower: (f64, bool),
        upper: (f64, bool),
        count: usize,
    },
    Members(&'a [&'a [u8]]),
}

impl ZMoveSelection<'_> {
    fn choose<'v>(&self, source: &BTreeMap<&'v [u8], f64>) -> Vec<(&'v [u8], f64)> {
        if let Self::Members(members) = self {
            return members
                .iter()
                .filter_map(|member| {
                    source
                        .get_key_value(*member)
                        .map(|(&member, &score)| (member, score))
                })
                .collect();
        }
        let mut rows: Vec<_> = source
            .iter()
            .map(|(&member, &score)| (member, score))
            .collect();
        rows.sort_by(|a, b| a.1.total_cmp(&b.1));
        let count = match *self {
            Self::Rank { reverse, count } => {
                if reverse {
                    rows.reverse();
                }
                count
            }
            Self::Score {
                lower: (lo, lo_exclusive),
                upper: (hi, hi_exclusive),
                count,
            } => {
                rows.retain(|(_, score)| {
                    (*score > lo || !lo_exclusive && *score == lo)
                        && (*score < hi || !hi_exclusive && *score == hi)
                });
                count
            }
            Self::Members(_) => unreachable!(),
        };
        rows.truncate(count);
        rows
    }
}

impl<B: NativeBackend> Native<B> {
    /// Move source members and their scores in one storage transaction. Both
    /// deadlines are preserved and an unchanged destination keeps its WATCH.
    pub fn zmove(
        &self,
        source: &[u8],
        destination: &[u8],
        selection: ZMoveSelection<'_>,
        condition: ZMoveCondition,
    ) -> io::Result<Vec<(Vec<u8>, f64)>> {
        self.zmove_projected(
            source,
            destination,
            selection,
            condition,
            (usize::MAX, usize::MAX),
            Ok,
        )
    }

    /// Project a move's accepted members before either row is published.
    /// Limits are maximum result members and maximum rows inspected.
    pub fn zmove_projected<R>(
        &self,
        source: &[u8],
        destination: &[u8],
        selection: ZMoveSelection<'_>,
        condition: ZMoveCondition,
        limits: (usize, usize),
        project: impl FnOnce(Vec<(Vec<u8>, f64)>) -> io::Result<R>,
    ) -> io::Result<R> {
        match selection {
            ZMoveSelection::Rank { count: 0, .. } | ZMoveSelection::Score { count: 0, .. } => {
                return Err(invalid("ERR count should be greater than 0"));
            }
            ZMoveSelection::Score { lower, upper, .. } if lower.0.is_nan() || upper.0.is_nan() => {
                return Err(invalid("ERR min or max is not a float"));
            }
            ZMoveSelection::Members([]) => {
                return Err(invalid("ERR Number of members must be a positive integer"));
            }
            _ => {}
        }
        let mut keys = [source, destination];
        keys.sort_unstable();
        let keys = &keys[..if source == destination { 1 } else { 2 }];
        // Declaring the destination is bookkeeping; a missing or wrong-type
        // source must not observe its expiry or its access counter.
        let capture = crate::AccessNoTouch::enter();
        self.0.native_transaction_lookup(keys, |entries, expired| {
            drop(capture);
            let mut edits: Vec<crate::TransactionEdit> =
                keys.iter().map(|_| Change::Keep.into()).collect();
            let mut visited = 0u8;
            let mut lookup = |index: usize| {
                visited |= 1 << index;
                entries[index].map(|mut entry| {
                    if let Some(access) = entry.access {
                        entry.access_word = access.observe();
                    }
                    entry
                })
            };
            let src = keys.binary_search(&source).unwrap();
            let dst = keys.binary_search(&destination).unwrap();
            let result = (|| {
                let Some(source_entry) = lookup(src) else {
                    return project(Vec::new());
                };
                let mut remaining = limits.1;
                let mut members = |value| {
                    if limits.1 == usize::MAX {
                        sorted_set_members(value, false)
                    } else {
                        sorted_set_members_bounded(value, false, &mut remaining)
                    }
                };
                let mut from = members(Some(source_entry.value))?;
                let target = lookup(dst).map(|entry| entry.value);
                if src == dst {
                    return project(Vec::new());
                }
                let mut to = members(target)?;
                let candidates = selection.choose(&from);
                let mut moved = Vec::new();
                let mut target_changed = false;
                for (member, score) in candidates {
                    let old = to.get(member).copied();
                    let accepted = match condition {
                        ZMoveCondition::Always => true,
                        ZMoveCondition::Absent => old.is_none(),
                        ZMoveCondition::Present => old.is_some(),
                    };
                    if accepted && from.remove(member).is_some() {
                        target_changed |= old != Some(score);
                        to.insert(member, score);
                        if moved.len() == limits.0 {
                            return Err(crate::resource_limit("command reply exceeds budget"));
                        }
                        moved.push((member.to_vec(), score));
                    }
                }
                let preserving = |change, index: usize| match change {
                    Change::Put { value, .. } => Change::Put {
                        value,
                        expires_at: entries[index].and_then(|entry| entry.expires_at),
                    },
                    other => other,
                };
                if !moved.is_empty() {
                    edits[src] = preserving(write(from)?, src).into();
                    if target_changed {
                        edits[dst] = preserving(write(to)?, dst).into();
                    }
                }
                project(moved)
            })();
            // Errors discard command writes, while an expiry reached during
            // the lookup remains a real change and must be published.
            if result.is_err() {
                for edit in &mut edits {
                    *edit = Change::Keep.into();
                }
            }
            for (index, edit) in edits.iter_mut().enumerate() {
                if visited & (1 << index) != 0
                    && expired(index)
                    && matches!(edit, crate::TransactionEdit::Value(Change::Keep))
                {
                    *edit = Change::Delete.into();
                }
            }
            Ok((edits, result))
        })?
    }
}

#[inline(always)]
fn edit_one(
    mut pack: Pack<'_>,
    member: &[u8],
    score: Option<f64>,
) -> io::Result<(Change<Vec<u8>>, usize)> {
    let body = pack.data;
    let mut old = None;
    let mut insertion = 0;
    for _ in 0..pack.count {
        let start = body.len() - pack.data.len();
        let (name, previous_score) = next(&mut pack)?;
        if name == member {
            if old.is_some() {
                return Err(corrupt());
            }
            old = Some((start, body.len() - pack.data.len(), previous_score));
        }
        // Keep the end of the last row preceding the new rank.
        if score.is_some_and(|s| {
            previous_score
                .total_cmp(&s)
                .then_with(|| name.cmp(member))
                .is_lt()
        }) {
            insertion = body.len() - pack.data.len();
        }
    }
    pack.done()?;
    if old.map(|(_, _, s)| s) == score {
        return Ok((Change::Keep, 0));
    }

    let added = usize::from(old.is_none());
    let removed = usize::from(score.is_none());
    let count = (pack.count - removed)
        .checked_add(added)
        .ok_or_else(corrupt)?;
    if count == 0 {
        return Ok((Change::Delete, removed));
    }

    let (start, end) = old.map_or((insertion, insertion), |(start, end, _)| (start, end));
    let extra = score.map_or(0, |_| 16 + member.len());
    let size = body.len() - (end - start) + extra;
    if index::indexed(count, size) {
        // A real insertion or removal crossed a representation boundary.
        let mut all = by_member(Pack {
            count: pack.count,
            data: body,
        })?;
        if let Some(value) = score {
            all.insert(member, value);
        } else {
            all.remove(member);
        }
        return Ok((write(all)?, added + removed));
    }
    let mut out = Vec::with_capacity(6 + size);
    write_header(&mut out, ZSET, count)?;
    // Copy the unmodified runs around the removed and inserted positions.
    out.extend_from_slice(&body[..start.min(insertion)]);
    if insertion >= end {
        out.extend_from_slice(&body[end..insertion]);
    }
    if let Some(score) = score {
        if old.is_some() {
            out.extend_from_slice(&score.to_le_bytes());
            out.extend_from_slice(&body[start + 8..end]);
        } else {
            append_record(&mut out, member, score)?;
        }
    }
    if insertion < start {
        out.extend_from_slice(&body[insertion..start]);
    }
    out.extend_from_slice(&body[end.max(insertion)..]);
    Ok((Change::set(out), added + removed))
}

impl<B: NativeBackend> Native<B> {
    /// redis-rs member/score argument order.
    pub fn zadd(&self, key: &[u8], member: &[u8], score: f64) -> io::Result<usize> {
        self.zadd_multiple(key, &[(score, member)])
    }
    pub fn zadd_multiple(&self, key: &[u8], members: &[(f64, &[u8])]) -> io::Result<usize> {
        if members.is_empty() {
            return Err(invalid("ZADD requires at least one member and score"));
        }
        if members.iter().any(|m| m.0.is_nan()) {
            return Err(invalid("ERR value is not a valid float"));
        }
        if let [(score, m)] = members
            && let Some(r) = self
                .0
                .native_set_store()
                .and_then(|s| s.store_score(key, m, Some(if *score == 0. { 0. } else { *score })))
        {
            return r;
        }
        if let Some(r) = self.change_scores(key, |z| {
            score_changes(z, members, ZAddOptions::default()).map(|(ops, r)| (ops, r.0))
        }) {
            return r;
        }
        self.edit_bytes(key, super::WriteIntent::All, |v| {
            let pack = Pack::open(v, ZSET)?;
            if let [(score, member)] = members {
                let score = if *score == 0. { 0. } else { *score };
                if pack.count >= index::MIN
                    && let Some(index) = Index::open(pack)?
                {
                    if let Some(edit) = index.edit(member, Some(score))? {
                        return Ok(edit);
                    }
                } else {
                    let (change, added) = edit_one(pack, member, Some(score))?;
                    return Ok((change.into(), added));
                }
            }
            if pack.count == 0 && pack.data.is_empty() {
                if members.len() >= index::MIN
                    && members.windows(2).all(|pair| pair[0].1 < pair[1].1)
                    && let Some(image) = indexed_image(members.len(), |i| {
                        let (s, k) = members[i];
                        (k, if s == 0. { 0. } else { s })
                    })?
                {
                    return Ok((image.into(), members.len()));
                }
                // A batch of new scores needs only references until its final image is written.
                // Stable ordering retains the last score for repeated names.
                let mut rows: Vec<_> = members
                    .iter()
                    .rev()
                    .map(|&(s, k)| (k, if s == 0. { 0. } else { s }))
                    .collect();
                rows.sort_by_key(|x| x.0);
                rows.dedup_by_key(|x| x.0);
                let added = rows.len();
                return Ok((write_sorted(rows)?.into(), added));
            }
            let mut all = by_member(pack)?;
            let before = all.len();
            let mut changed = false;
            for &(score, member) in members {
                let canonical = if score == 0. { 0. } else { score };
                changed |= all.insert(member, canonical) != Some(canonical);
            }
            let added = all.len() - before;
            Ok((
                if changed { write(all)? } else { Change::Keep }.into(),
                added,
            ))
        })
    }
    pub fn zrem(&self, key: &[u8], members: &[&[u8]]) -> io::Result<usize> {
        if members.is_empty() {
            return Err(invalid("ZREM requires at least one member"));
        }
        if let [m] = members
            && let Some(r) = self
                .0
                .native_set_store()
                .and_then(|s| s.store_score(key, m, None))
        {
            return r;
        }
        if let Some(r) = self.change_scores(key, |z| {
            let mut seen = std::collections::BTreeSet::new();
            let ops = members
                .iter()
                .copied()
                .filter(|m| (members.len() == 1 || seen.insert(*m)) && z.score(m).is_some())
                .map(|k| (k.to_vec(), None))
                .collect::<ScoreEdits>();
            let n = ops.len();
            Ok((ops, n))
        }) {
            return r;
        }
        self.edit(key, |v| {
            let pack = Pack::open(v, ZSET)?;
            if let [member] = members {
                if let Some(index) = Index::open(pack)? {
                    if let Some((crate::ByteEdit::Value(change), n)) = index.edit(member, None)? {
                        return Ok((change, n));
                    }
                } else {
                    return edit_one(pack, member, None);
                }
            }
            let mut all = by_member(pack)?;
            let n = members.iter().filter(|&&m| all.remove(m).is_some()).count();
            Ok((if n == 0 { Change::Keep } else { write(all)? }, n))
        })
    }
    pub fn zcard(&self, key: &[u8]) -> io::Result<usize> {
        self.read_scores(key, |v| match v {
            super::SetView::Scores(z) => Ok(z.count()),
            super::SetView::Bytes(v) => Ok(Pack::open(v, ZSET)?.count),
            _ => Err(super::wrong_type()),
        })
    }
    pub fn zscore(&self, key: &[u8], member: &[u8]) -> io::Result<Option<f64>> {
        self.read_scores(key, |src| {
            let v = match src {
                super::SetView::Scores(z) => return Ok(z.score(member)),
                super::SetView::Bytes(v) => v,
                _ => return Err(super::wrong_type()),
            };
            let mut data = Pack::open(v, ZSET)?;
            if data.count >= index::MIN
                && let Some(index) = Index::open(data)?
            {
                return Ok(index.find(member)?.1);
            }
            for _ in 0..data.count {
                let (name, score) = next(&mut data)?;
                if name == member {
                    return Ok(Some(score));
                }
            }
            Ok(None)
        })
    }
    pub fn visit_zrange(
        &self,
        key: &[u8],
        start: i64,
        stop: i64,
        mut visit: impl FnMut(&[u8], f64) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.with_sorted_set(key, |mut iter| {
            let total = iter.len();
            let bounds = range(total, start, stop);
            if bounds.len() > 1
                && let Some(z) = iter.resident.and_then(ScoreView::resident)
            {
                z.visit_range(bounds.clone(), visit)?;
            } else if !bounds.is_empty() {
                if bounds.start <= total - bounds.end {
                    iter.skip_n(bounds.start)?;
                } else {
                    iter.skip_back(total - bounds.end)?;
                    iter.narrow_tail(bounds.len())?;
                }
                for _ in 0..bounds.len() {
                    let (member, score) = iter.next_entry()?.ok_or_else(corrupt)?;
                    visit(member, score)?;
                }
            }
            Ok(bounds.len())
        })
    }
    pub fn zrange_withscores(
        &self,
        key: &[u8],
        start: i64,
        stop: i64,
    ) -> io::Result<Vec<(Vec<u8>, f64)>> {
        let mut entries = Vec::new();
        self.visit_zrange(key, start, stop, |m, s| {
            entries.push((m.to_vec(), s));
            Ok(())
        })?;
        Ok(entries)
    }
    pub fn zrange(&self, key: &[u8], start: i64, stop: i64) -> io::Result<Vec<Vec<u8>>> {
        let mut members = Vec::new();
        self.visit_zrange(key, start, stop, |m, _| {
            members.push(m.to_vec());
            Ok(())
        })?;
        Ok(members)
    }
}

#[derive(Clone, Copy, Default)]
pub struct ZAddOptions {
    pub nx: bool,
    pub xx: bool,
    pub gt: bool,
    pub lt: bool,
    pub increment: bool,
}

impl<B: NativeBackend> Native<B> {
    /// Count insertions and actual score changes independently.
    pub fn zadd_options(
        &self,
        key: &[u8],
        members: &[(f64, &[u8])],
        options: ZAddOptions,
    ) -> io::Result<(usize, usize, Option<f64>)> {
        if let Some(r) = self.change_scores(key, |z| score_changes(z, members, options)) {
            return r;
        }
        self.edit(key, |raw| {
            let mut map = by_member(Pack::open(raw, ZSET)?)?;
            let (mut added, mut changed, mut result) = (0, 0, None);
            for &(score, member) in members {
                let old = map.get(member).copied();
                if options.nx && old.is_some() || options.xx && old.is_none() {
                    continue;
                }
                let value = if options.increment {
                    old.unwrap_or(0.) + score
                } else {
                    score
                };
                if value.is_nan() {
                    return Err(invalid("ERR resulting score is not a number (NaN)"));
                }
                if old.is_some_and(|old| options.gt && value <= old || options.lt && value >= old) {
                    continue;
                }
                result = Some(value);
                if old == Some(value) {
                    continue;
                }
                added += usize::from(old.is_none());
                changed += 1;
                map.insert(member, if value == 0. { 0. } else { value });
            }
            Ok((
                if changed == 0 {
                    Change::Keep
                } else {
                    write(map)?
                },
                (added, changed, result),
            ))
        })
    }
    pub fn zpop(&self, key: &[u8], count: usize, max: bool) -> io::Result<Vec<(Vec<u8>, f64)>> {
        self.zpop_projected(key, count, max, usize::MAX, Ok)
    }

    pub fn zpop_projected<R>(
        &self,
        key: &[u8],
        count: usize,
        max: bool,
        max_results: usize,
        project: impl FnOnce(Vec<(Vec<u8>, f64)>) -> io::Result<R>,
    ) -> io::Result<R> {
        let mut project = Some(project);
        if let Some(r) = self.change_scores(key, |z| {
            let take = count.min(z.count());
            if take > max_results {
                return Err(crate::resource_limit("command reply exceeds budget"));
            }
            let mut ops = ScoreEdits::new();
            let mut out = Vec::with_capacity(take);
            for i in 0..take {
                let (k, s) = z.nth(if max { z.count() - i - 1 } else { i });
                ops.push((k.to_vec(), None));
                out.push((k.to_vec(), s));
            }
            Ok((ops, project.take().unwrap()(out)?))
        }) {
            return r;
        }
        self.edit(key, |raw| {
            let (change, members) = pop_bounded(raw, count, max, max_results)?;
            Ok((change, project.unwrap()(members)?))
        })
    }

    pub fn zmpop(
        &self,
        source: &[&[u8]],
        count: usize,
        max: bool,
    ) -> io::Result<Option<SortedSetPop>> {
        self.zmpop_projected(source, count, max, usize::MAX, Ok)
    }

    pub fn zmpop_projected<R>(
        &self,
        source: &[&[u8]],
        count: usize,
        max: bool,
        max_results: usize,
        project: impl FnOnce(Option<SortedSetPop>) -> io::Result<R>,
    ) -> io::Result<R> {
        if source.is_empty() {
            return Err(invalid("ERR numkeys should be greater than 0"));
        }
        if count == 0 {
            return Err(invalid("ERR count should be greater than 0"));
        }
        let mut keys = source.to_vec();
        keys.sort_unstable();
        keys.dedup();
        self.0.native_transaction(&keys, |entries| {
            let mut edits: Vec<crate::TransactionEdit> =
                keys.iter().map(|_| Change::Keep.into()).collect();
            for key in source {
                let index = keys.binary_search(key).unwrap();
                let entry = entries[index];
                let (mut change, members) =
                    pop_bounded(entry.map(|entry| entry.value), count, max, max_results)?;
                if !members.is_empty() {
                    if let Change::Put { expires_at, .. } = &mut change {
                        *expires_at = entry.and_then(|e| e.expires_at);
                    }
                    edits[index] = change.into();
                    return Ok((edits, project(Some((key.to_vec(), members)))?));
                }
            }
            Ok((edits, project(None)?))
        })
    }

    pub fn zremove_where(
        &self,
        key: &[u8],
        remove: impl FnMut(usize, &[u8], f64, usize) -> bool,
    ) -> io::Result<usize> {
        self.zremove_where_bounded(key, usize::MAX, remove)
    }
    pub fn zremove_where_bounded(
        &self,
        key: &[u8],
        max_work: usize,
        mut remove: impl FnMut(usize, &[u8], f64, usize) -> bool,
    ) -> io::Result<usize> {
        self.edit(key, |raw| {
            let mut pack = sorted_set_stream(raw)?;
            let mut values = BTreeMap::new();
            let total = pack.len();
            if total > max_work {
                return Err(crate::resource_limit(
                    "sorted-set removal exceeds work budget",
                ));
            }
            for i in 0..total {
                let (member, score) = pack.next_entry()?.ok_or_else(corrupt)?;
                if !remove(i, member, score, total) {
                    values.insert(member, score);
                }
            }
            pack.finish()?;
            let removed = total - values.len();
            Ok((
                if removed == 0 {
                    Change::Keep
                } else {
                    write(values)?
                },
                removed,
            ))
        })
    }
}

pub type SortedSetPop = (Vec<u8>, Vec<(Vec<u8>, f64)>);

type PopChange = (Change<Vec<u8>>, Vec<(Vec<u8>, f64)>);
#[cfg(test)]
fn pop(raw: Option<&[u8]>, count: usize, max: bool) -> io::Result<PopChange> {
    pop_bounded(raw, count, max, usize::MAX)
}
fn pop_bounded(
    raw: Option<&[u8]>,
    count: usize,
    max: bool,
    max_results: usize,
) -> io::Result<PopChange> {
    let mut pack = Pack::open(raw, ZSET)?;
    let total = pack.count;
    let take = count.min(total);
    if take > max_results {
        return Err(crate::resource_limit("command reply exceeds budget"));
    }
    if let Some(index) = Index::open(pack)? {
        let mut result = Vec::with_capacity(take);
        for i in 0..take {
            let (name, score) = index.at(if max { total - i - 1 } else { i })?;
            result.push((name.to_vec(), score));
        }
        if take == 0 {
            return Ok((Change::Keep, result));
        }
        let kept = if max { 0..total - take } else { take..total };
        let change = index.retain(kept)?;
        return Ok((change, result));
    }
    let body = pack.data;
    let split = if max { total - take } else { take };
    let mut split_offset = 0;
    let mut result = Vec::with_capacity(take);
    for i in 0..total {
        let (member, score) = next(&mut pack)?;
        if if max { i >= total - take } else { i < take } {
            result.push((member.to_vec(), score))
        }
        if i + 1 == split {
            split_offset = body.len() - pack.data.len();
        }
    }
    // Even a no-op validates the complete source before returning. The kept
    // prefix or suffix is already encoded in the order required by the result.
    pack.done()?;
    if max {
        result.reverse()
    }
    Ok((
        if take == 0 {
            Change::Keep
        } else if take == total {
            Change::Delete
        } else {
            let kept = if max {
                &body[..split_offset]
            } else {
                &body[split_offset..]
            };
            if index::indexed(total - take, kept.len()) {
                let mut rest = Pack {
                    count: total - take,
                    data: kept,
                };
                let mut map = BTreeMap::new();
                for _ in 0..rest.count {
                    let (member, score) = next(&mut rest)?;
                    map.insert(member, score);
                }
                rest.done()?;
                return Ok((write(map)?, result));
            }
            let mut out = Vec::with_capacity(6 + kept.len());
            write_header(&mut out, ZSET, total - take)?;
            out.extend_from_slice(kept);
            Change::set(out)
        },
        result,
    ))
}

#[doc(hidden)]
pub trait ScoreView {
    fn owned_value(&self) -> Option<Vec<u8>> {
        None
    }
    fn resident(&self) -> Option<&crate::byte_memory::NativeZSet> {
        None
    }
    fn score(&self, k: &[u8]) -> Option<f64>;
    fn nth(&self, i: usize) -> (&[u8], f64);
    fn count(&self) -> usize;
    fn rank_of(&self, k: &[u8], s: f64) -> usize;
}
#[doc(hidden)]
pub type ScoreEdits = smallvec::SmallVec<[(Vec<u8>, Option<f64>); 1]>;
#[doc(hidden)]
pub type ScoreEdit<'a> =
    dyn FnMut(&dyn ScoreView, Option<std::time::Instant>) -> io::Result<ScoreEdits> + 'a;
impl<B: NativeBackend> Native<B> {
    fn read_scores<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(super::SetView<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        let mut f = Some(f);
        self.0.native_set_read(key, |v| f.take().unwrap()(v))
    }
    fn change_scores<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(&dyn ScoreView) -> io::Result<(ScoreEdits, R)>,
    ) -> Option<io::Result<R>> {
        let mut f = Some(f);
        let mut result = None;
        let status = self.0.native_set_store()?.edit_scores(key, &mut |v, _| {
            let (ops, r) = f.take().unwrap()(v)?;
            result = Some(r);
            Ok(ops)
        })?;
        Some(status.map(|()| result.unwrap()))
    }
    pub fn with_sorted_set<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(SortedSetIter<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.read_scores(key, |source| match source {
            super::SetView::Scores(z) => f(SortedSetIter {
                resident: Some(z),
                block: None,
                index: None,
                first: 0,
                remaining: z.count(),
                pack: Pack {
                    data: &[],
                    count: z.count(),
                },
            }),
            super::SetView::Bytes(v) => f(sorted_set_stream(v)?),
            _ => Err(super::wrong_type()),
        })
    }
    /// Read only the packed rank/name directories while a transaction row
    /// is held. The projected backend performs key admission without imposing
    /// a whole-value copy limit on point lookups.
    pub fn with_sorted_set_projected<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(SortedSetIter<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0
            .native_read_projected(key, |value| f(sorted_set_stream(value)?))?
    }
}

type ScoreResult = (usize, usize, Option<f64>);
fn score_changes(
    z: &dyn ScoreView,
    members: &[(f64, &[u8])],
    opt: ZAddOptions,
) -> io::Result<(ScoreEdits, ScoreResult)> {
    let mut changes = BTreeMap::new();
    let mut ops = ScoreEdits::new();
    let (mut added, mut changed, mut result) = (0, 0, None);
    for &(s, k) in members {
        let old = changes.get(k).copied().or_else(|| z.score(k));
        if opt.nx && old.is_some() || opt.xx && old.is_none() {
            continue;
        }
        let v = if opt.increment {
            old.unwrap_or(0.) + s
        } else {
            s
        };
        if v.is_nan() {
            return Err(invalid("ERR resulting score is not a number (NaN)"));
        }
        if old.is_some_and(|a| opt.gt && v <= a || opt.lt && v >= a) {
            continue;
        }
        result = Some(v);
        if old == Some(v) {
            continue;
        }
        added += usize::from(old.is_none());
        changed += 1;
        let v = if v == 0. { 0. } else { v };
        if members.len() == 1 {
            ops.push((k.to_vec(), Some(v)))
        } else {
            changes.insert(k, v);
        }
    }
    ops.extend(changes.into_iter().map(|(k, v)| (k.to_vec(), Some(v))));
    Ok((ops, (added, changed, result)))
}

pub(crate) fn compact_edit(
    raw: &[u8],
    k: &[u8],
    s: Option<f64>,
) -> Option<io::Result<(Change<Vec<u8>>, usize)>> {
    let pack = Pack::open(Some(raw), ZSET).ok()?;
    if pack.count >= index::MIN {
        return None;
    }
    Some(edit_one(pack, k, s))
}
