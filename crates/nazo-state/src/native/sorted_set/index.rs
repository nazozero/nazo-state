//! Large sets spend the same 16 metadata bytes per member as the compact
//! records. Physical rows are in member order. Rank changes only move u32
//! indices, never the members. Oversize images use the wide sequential codec.
use super::{Pack, ZSET, corrupt, write_header};
use crate::{ByteEdit, BytePatch, Change};
use std::io;

pub(super) const MIN: usize = 128;
pub(super) fn indexed(count: usize, size: usize) -> bool {
    count >= MIN && u32::try_from(size).is_ok()
}

#[derive(Clone, Copy)]
pub(crate) struct Index<'a> {
    offsets: &'a [[u8; 4]],
    ranks: &'a [u8],
    rows: &'a [u8],
}

fn word(buf: &[u8], i: usize) -> io::Result<usize> {
    let v = buf.as_chunks::<4>().0.get(i).ok_or_else(corrupt)?;
    Ok(u32::from_le_bytes(*v) as usize)
}

fn lower(mut hi: usize, mut before: impl FnMut(usize) -> io::Result<bool>) -> io::Result<usize> {
    let mut lo = 0;
    while lo < hi {
        let mid = lo.midpoint(hi);
        if before(mid)? {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    Ok(lo)
}

impl<'a> Index<'a> {
    pub(super) fn open(pack: Pack<'a>) -> io::Result<Option<Self>> {
        let n = pack.count;
        if !indexed(n, pack.data.len()) {
            return Ok(None);
        }
        if pack.data.len() < 16 * n {
            return Err(corrupt());
        }
        let (offsets, data) = pack.data.split_at(n * 4);
        let (ranks, rows) = data.split_at(n * 4);
        if word(offsets, 0)? != 0 {
            return Err(corrupt());
        }
        Ok(Some(Self {
            offsets: offsets.as_chunks().0,
            ranks,
            rows,
        }))
    }
    fn offset(self, i: usize) -> io::Result<usize> {
        if i == self.offsets.len() {
            return Ok(self.rows.len());
        }
        Ok(u32::from_le_bytes(*self.offsets.get(i).ok_or_else(corrupt)?) as usize)
    }
    pub(crate) fn row(self, i: usize) -> io::Result<(&'a [u8], f64)> {
        let data = self
            .rows
            .get(self.offset(i)?..self.offset(i + 1)?)
            .ok_or_else(corrupt)?;
        let (score, name) = data.split_first_chunk().ok_or_else(corrupt)?;
        let score = f64::from_le_bytes(*score);
        if score.is_nan() {
            return Err(corrupt());
        }
        Ok((name, score))
    }
    pub(super) fn at(self, r: usize) -> io::Result<(&'a [u8], f64)> {
        self.row(word(self.ranks, r)?)
    }
    pub(super) fn find(self, name: &[u8]) -> io::Result<(usize, Option<f64>)> {
        let n = self.offsets.len();
        let i = lower(n, |i| Ok(self.row(i)?.0 < name))?;
        if i < n {
            let (old, score) = self.row(i)?;
            if old == name {
                return Ok((i, Some(score)));
            }
        }
        Ok((i, None))
    }
    pub(super) fn lower_score(self, score: f64) -> io::Result<usize> {
        lower(self.count(), |i| Ok(self.at(i)?.1 < score))
    }
    pub(super) fn rank(self, name: &[u8], score: f64) -> io::Result<usize> {
        let len = self.offsets.len();
        if score.total_cmp(&self.at(len - 1)?.1).is_gt() {
            return Ok(len);
        }
        lower(len, |i| {
            let (peer, x) = self.at(i)?;
            Ok(x.total_cmp(&score).then_with(|| peer.cmp(name)).is_lt())
        })
    }
    // Compact a retained rank interval in member order. Reuse its existing
    // ordering instead of comparing or sorting members again.
    pub(super) fn retain(self, range: std::ops::Range<usize>) -> io::Result<Change<Vec<u8>>> {
        let count = range.len();
        if count == 0 {
            return Ok(Change::Delete);
        }
        if count < MIN {
            let mut out = Vec::new();
            write_header(&mut out, ZSET, count)?;
            for r in range {
                let (name, score) = self.at(r)?;
                super::append_record(&mut out, name, score)?
            }
            return Ok(Change::set(out));
        }
        if count + 1 == self.offsets.len() {
            let removed = if range.start == 0 { count } else { 0 };
            let (member, _) = self.at(removed)?;
            if let Some((ByteEdit::Value(change), 1)) = self.edit(member, None)? {
                return Ok(change);
            }
            return Err(corrupt());
        }
        let mut new_ids = vec![u32::MAX; self.offsets.len()];
        let mut size = 0;
        for r in range.clone() {
            let id = word(self.ranks, r)?;
            let slot = new_ids.get_mut(id).ok_or_else(corrupt)?;
            if *slot != u32::MAX {
                return Err(corrupt());
            }
            *slot = 0;
            size += 8 + self.row(id)?.0.len();
        }
        let base = 6 + 8 * count;
        let mut out = Vec::with_capacity(base + size);
        write_header(&mut out, ZSET, count)?;
        out.resize(base, 0);
        let mut next = 0;
        for (i, id) in new_ids.iter_mut().enumerate() {
            if *id == u32::MAX {
                continue;
            }
            *id = next as u32;
            let pos = 6 + 4 * next;
            let offset = (out.len() - base) as u32;
            out[pos..pos + 4].copy_from_slice(&offset.to_le_bytes());
            out.extend_from_slice(&self.rows[self.offset(i)?..self.offset(i + 1)?]);
            next += 1;
        }
        for (pos, r) in out[6 + 4 * count..base]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(range)
        {
            pos.copy_from_slice(&new_ids[word(self.ranks, r)?].to_le_bytes());
        }
        Ok(Change::set(out))
    }
    // None requests the full writer only at a size or representation boundary.
    #[inline(never)]
    pub(super) fn edit(
        self,
        name: &[u8],
        score: Option<f64>,
    ) -> io::Result<Option<(ByteEdit, usize)>> {
        let (id, old) = self.find(name)?;
        if score == old {
            return Ok(Some((Change::Keep.into(), 0)));
        }
        let n = self.offsets.len();
        let from = old.map(|s| self.rank(name, s)).transpose()?;
        if let Some(r) = from
            && word(self.ranks, r)? != id
        {
            return Err(corrupt());
        }
        let to = score.map(|s| self.rank(name, s)).transpose()?;
        if let (Some(i), Some(j), Some(value)) = (from, to, score) {
            let j = j - usize::from(j > i);
            let mut patch = BytePatch::new(6 + 8 * n + self.rows.len());
            patch.replace(6 + 8 * n + self.offset(id)?, &value.to_le_bytes())?;
            let base = 6 + 4 * n;
            if i != j {
                patch.replace(base + 4 * j, &(id as u32).to_le_bytes())?;
                if i < j {
                    patch.replace(base + 4 * i, &self.ranks[4 * (i + 1)..4 * (j + 1)])?;
                } else {
                    patch.replace(base + 4 * (j + 1), &self.ranks[4 * j..4 * i])?;
                }
            }
            return Ok(Some((ByteEdit::Patch(patch), 0)));
        }
        let insert = score.is_some();
        let size = 8 * n + self.rows.len();
        let (count, len) = if insert {
            (n + 1, size + 16 + name.len())
        } else {
            (n - 1, size - 16 - name.len())
        };
        if !indexed(count, len) {
            return Ok(None);
        }
        let mut out = Vec::with_capacity(6 + len);
        write_header(&mut out, ZSET, count)?;
        let pos = self.offset(id)?;
        out.extend_from_slice(self.offsets[..id].as_flattened());
        if insert {
            out.extend((pos as u32).to_le_bytes());
        }
        let step = 8 + name.len();
        for off in &self.offsets[id + usize::from(!insert)..] {
            let x = u32::from_le_bytes(*off) as usize;
            let v = if insert {
                x + step
            } else {
                x.checked_sub(step).ok_or_else(corrupt)?
            };
            out.extend((v as u32).to_le_bytes());
        }
        for (i, raw) in self.ranks.as_chunks::<4>().0.iter().enumerate() {
            if Some(i) == to {
                out.extend((id as u32).to_le_bytes());
            }
            if Some(i) == from {
                continue;
            }
            let x = u32::from_le_bytes(*raw) as usize;
            if x >= n {
                return Err(corrupt());
            }
            let v = if insert {
                x + usize::from(x >= id)
            } else {
                x - usize::from(x > id)
            };
            out.extend((v as u32).to_le_bytes());
        }
        if to == Some(n) {
            out.extend((id as u32).to_le_bytes());
        }
        out.extend_from_slice(&self.rows[..pos]);
        if let Some(s) = score {
            out.extend(s.to_le_bytes());
            out.extend_from_slice(name);
        }
        out.extend_from_slice(&self.rows[if insert { pos } else { pos + step }..]);
        Ok(Some((Change::set(out).into(), 1)))
    }
}

impl<'a> Index<'a> {
    pub(crate) fn span(self, start: usize, end: usize) -> Option<usize> {
        self.offset(end).ok()?.checked_sub(self.offset(start).ok()?)
    }
    pub(crate) fn count(self) -> usize {
        self.offsets.len()
    }
    pub(crate) fn ids(self) -> impl Iterator<Item = u32> + 'a {
        self.ranks
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
    }
}
// Strict member and (score, member) order also proves the rank permutation
// is complete: n distinct valid indices into n rows.
pub(crate) fn validated(raw: &[u8]) -> Option<Index<'_>> {
    let pack = Pack::open(Some(raw), ZSET).ok()?;
    let index = Index::open(pack).ok()??;
    let mut last = None;
    let mut prev = None;
    for (i, id) in index.ids().enumerate() {
        let (k, s) = index.row(i).ok()?;
        if s.to_bits() == (-0.0f64).to_bits() || last.is_some_and(|v| v >= k) {
            return None;
        }
        last = Some(k);
        let (m, a) = index.row(id as usize).ok()?;
        if prev.is_some_and(|v: (f64, &[u8])| v >= (a, m)) {
            return None;
        }
        prev = Some((a, m))
    }
    Some(index)
}
