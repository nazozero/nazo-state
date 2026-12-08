//! Exact cosine search over a bounded packed vector set.
use super::{
    Change, Native, NativeBackend, corrupt, invalid,
    packed::{Pack, append, header, take_array},
};
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::io;

const VECTOR: u8 = b'v';
pub const MAX_VECTOR_DIMENSIONS: usize = 4096;
pub const MAX_VECTOR_RESULTS: usize = 256;
const MAX_COMPONENTS: usize = 1_048_576;
const MAX_SET_BYTES: usize = 8 * 1024 * 1024;

fn norm(values: impl Iterator<Item = f32>) -> Option<f64> {
    let mut sum = 0.0;
    for value in values {
        if !value.is_finite() {
            return None;
        }
        sum += f64::from(value) * f64::from(value);
    }
    (sum > 0.0).then(|| sum.sqrt())
}

fn vector_norm(vector: &[f32]) -> io::Result<f64> {
    if !(1..=MAX_VECTOR_DIMENSIONS).contains(&vector.len()) {
        return Err(invalid("unsupported vector dimensionality"));
    }
    norm(vector.iter().copied()).ok_or_else(|| invalid("vector must be finite and nonzero"))
}

struct Vectors<'a> {
    rows: Pack<'a>,
    dim: usize,
}
impl<'a> Vectors<'a> {
    fn open(value: Option<&'a [u8]>) -> io::Result<Self> {
        let mut rows = Pack::open(value, VECTOR)?;
        let dim = if value.is_some() {
            u32::from_le_bytes(take_array(&mut rows.data)?) as usize
        } else {
            0
        };
        if value.is_some_and(|v| {
            v.len() > MAX_SET_BYTES
                || rows.count == 0
                || !(1..=MAX_VECTOR_DIMENSIONS).contains(&dim)
                || rows.count.saturating_mul(dim) > MAX_COMPONENTS
        }) {
            return Err(corrupt());
        }
        Ok(Self { rows, dim })
    }

    fn one(&mut self) -> io::Result<(&'a [u8], &'a [u8])> {
        let member = self.rows.one()?;
        let (coords, rest) = self
            .rows
            .data
            .split_at_checked(self.dim * 4)
            .ok_or_else(corrupt)?;
        self.rows.data = rest;
        Ok((member, coords))
    }
}

struct Hit<'a> {
    member: &'a [u8],
    score: f64,
}
// The worst hit is at the top of the heap. Ties prefer ascending member bytes.
impl Ord for Hit<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .score
            .total_cmp(&self.score)
            .then_with(|| self.member.cmp(other.member))
    }
}
impl PartialOrd for Hit<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Hit<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Hit<'_> {}

impl<B: NativeBackend> Native<B> {
    /// Insert or replace one member. Returns true only for a new member.
    pub fn vadd(&self, key: &[u8], member: &[u8], vector: &[f32]) -> io::Result<bool> {
        vector_norm(vector)?;
        if member.len() > MAX_SET_BYTES - 14 - vector.len() * 4 {
            return Err(invalid("vector member too large"));
        }
        self.edit(key, |previous| {
            let mut set = Vectors::open(previous)?;
            if set.dim != 0 && set.dim != vector.len() {
                return Err(invalid("vector dimensionality mismatch"));
            }
            let row_size = 4 + member.len() + vector.len() * 4;
            for _ in 0..set.rows.count {
                let offset = set.rows.data.len();
                let (name, old) = set.one()?;
                if name != member {
                    continue;
                }
                if old
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(vector)
                    .all(|(a, b)| *a == b.to_le_bytes())
                {
                    return Ok((Change::Keep, false));
                }
                let previous = previous.ok_or_else(corrupt)?;
                let mut out = previous.to_vec();
                let start = previous.len() - offset + 4 + member.len();
                for (slot, value) in out[start..start + old.len()]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(vector)
                {
                    slot.copy_from_slice(&value.to_le_bytes());
                }
                return Ok((Change::set(out), false));
            }
            set.rows.done()?;
            let count = set.rows.count + 1;
            if count * vector.len() > MAX_COMPONENTS
                || previous.map_or(10, <[u8]>::len) + row_size > MAX_SET_BYTES
            {
                return Err(invalid("vector set limit exceeded"));
            }
            let mut out = header(VECTOR, count)?;
            out.extend_from_slice(&(vector.len() as u32).to_le_bytes());
            out.reserve(previous.map_or(0, |p| p.len() - 10) + row_size);
            if let Some(previous) = previous {
                out.extend_from_slice(&previous[10..]);
            }
            append(&mut out, member)?;
            for value in vector {
                out.extend_from_slice(&value.to_le_bytes());
            }
            Ok((Change::set(out), true))
        })
    }

    pub fn vcard(&self, key: &[u8]) -> io::Result<usize> {
        self.0
            .native_read(key, |value| Ok(Vectors::open(value)?.rows.count))?
    }

    pub fn vdim(&self, key: &[u8]) -> io::Result<usize> {
        self.0
            .native_read(key, |value| Ok(Vectors::open(value)?.dim))?
    }

    pub fn vrem(&self, key: &[u8], member: &[u8]) -> io::Result<bool> {
        self.edit(key, |previous| {
            let mut set = Vectors::open(previous)?;
            for _ in 0..set.rows.count {
                let offset = set.rows.data.len();
                if set.one()?.0 == member {
                    if set.rows.count == 1 {
                        return Ok((Change::Delete, true));
                    }
                    let previous = previous.ok_or_else(corrupt)?;
                    let mut out =
                        Vec::with_capacity(previous.len() - 4 - member.len() - 4 * set.dim);
                    out.extend_from_slice(&previous[..2]);
                    out.extend_from_slice(&((set.rows.count - 1) as u32).to_le_bytes());
                    out.extend_from_slice(&previous[6..previous.len() - offset]);
                    out.extend_from_slice(set.rows.data);
                    return Ok((Change::set(out), true));
                }
            }
            set.rows.done()?;
            Ok((Change::Keep, false))
        })
    }

    /// Exact top-k cosine similarity, normalized to [0, 1].
    pub fn vsim(
        &self,
        key: &[u8],
        vector: &[f32],
        count: usize,
    ) -> io::Result<Vec<(Vec<u8>, f64)>> {
        let query_norm = vector_norm(vector)?;
        if !(1..=MAX_VECTOR_RESULTS).contains(&count) {
            return Err(invalid("unsupported vector result count"));
        }
        self.0.native_read(key, |value| {
            let mut set = Vectors::open(value)?;
            if set.dim != 0 && set.dim != vector.len() {
                return Err(invalid("vector dimensionality mismatch"));
            }
            let mut best = BinaryHeap::with_capacity(count.min(set.rows.count));
            for _ in 0..set.rows.count {
                let (member, coords) = set.one()?;
                let (mut dot, mut squared) = (0.0, 0.0);
                for (&a, &b) in coords.as_chunks::<4>().0.iter().zip(vector) {
                    let a = f64::from(f32::from_le_bytes(a));
                    dot += a * f64::from(b);
                    squared += a * a;
                }
                if squared == 0.0 || !squared.is_finite() {
                    return Err(corrupt());
                }
                let score = (0.5 + 0.5 * dot / (query_norm * squared.sqrt())).clamp(0.0, 1.0);
                let hit = Hit { member, score };
                if best.len() < count {
                    best.push(hit);
                } else if best.peek().is_some_and(|worst| hit < *worst) {
                    *best.peek_mut().expect("nonzero top-k") = hit;
                }
            }
            set.rows.done()?;
            Ok(best
                .into_sorted_vec()
                .into_iter()
                .map(|h| (h.member.to_vec(), h.score))
                .collect())
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ByteStore;

    #[test]
    fn exact_search_update_delete_and_reject_invalid_vectors() -> io::Result<()> {
        let db = Native::new(ByteStore::new(2));
        assert!(db.vsim(b"k", &[1.0], 1)?.is_empty());
        for (id, vector) in [
            (b"z", [1.0, 0.0]),
            (b"a", [1.0, 0.0]),
            (b"b", [0.0, 1.0]),
            (b"c", [-1.0, 0.0]),
        ] {
            assert!(db.vadd(b"k", id, &vector)?);
        }
        assert_eq!(db.key_type(b"k")?, "vectorset");
        assert!(db.get(b"k").is_err());
        assert_eq!(db.vcard(b"k")?, 4);
        assert_eq!(db.vdim(b"k")?, 2);
        assert_eq!(
            db.vsim(b"k", &[2.0, 0.0], 3)?,
            vec![
                (b"a".to_vec(), 1.0),
                (b"z".to_vec(), 1.0),
                (b"b".to_vec(), 0.5)
            ]
        );
        assert!(!db.vadd(b"k", b"z", &[1.0, 0.0])?);
        assert!(!db.vadd(b"k", b"b", &[-2.0, 0.0])?);
        for invalid in [
            &[][..],
            &[0.0, 0.0],
            &[f32::NAN, 1.0],
            &[1.0],
            &[1.0, f32::INFINITY],
        ] {
            assert!(db.vadd(b"k", b"bad", invalid).is_err());
        }
        assert_eq!(db.vcard(b"k")?, 4);
        assert!(db.vsim(b"k", &[1.0, 0.0], 0).is_err());
        assert!(db.vsim(b"k", &[1.0, 0.0], MAX_VECTOR_RESULTS + 1).is_err());
        assert!(!db.vrem(b"k", b"missing")?);
        for id in [b"a", b"c", b"z"] {
            assert!(db.vrem(b"k", id)?);
        }
        assert_eq!(db.vsim(b"k", &[1.0, 0.0], 1)?, vec![(b"b".to_vec(), 0.0)]);
        assert!(db.vrem(b"k", b"b")?);
        assert_eq!(db.key_type(b"k")?, "none");
        Ok(())
    }
}
