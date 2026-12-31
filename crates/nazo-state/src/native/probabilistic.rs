//! Probabilistic values use the same key lifetime and atomic native update as
//! other collections. Hashing and statistical state are independent of TCP.
/// Sketch failures for which commands have distinct reply semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchError {
    WrongType,
    Exists,
    Full,
    MergeOverflow,
    MergeUnderflow,
}

impl SketchError {
    #[cold]
    fn invalid(self) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidInput, self)
    }

    pub fn matches(self, error: &io::Error) -> bool {
        error
            .get_ref()
            .and_then(|cause| cause.downcast_ref::<Self>())
            == Some(&self)
    }
}

impl std::fmt::Display for SketchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::WrongType => "WRONGTYPE Operation against a key holding the wrong kind of value",
            Self::Exists => "ERR item exists",
            Self::Full => "Filter is full",
            Self::MergeOverflow => "CMS: overflow",
            Self::MergeUnderflow => "CMS: underflow",
        })
    }
}

impl std::error::Error for SketchError {}

mod bloom;
mod countmin;
mod cuckoo;
mod digest;
#[cfg(test)]
#[path = "../../tests/unit/native/probabilistic.rs"]
mod tests;
mod topk;
use super::{
    Change, Native, NativeBackend, corrupt, invalid,
    packed::{append, take_array},
};
pub use bloom::{Bloom, BloomFilter, BloomInfo};
pub use countmin::CountMin;
pub use cuckoo::{Cuckoo, CuckooInfo};
pub use digest::Digest;
use std::{borrow::Cow, io};
pub use topk::{TopK, TopKMember};

pub enum Sketch<'a> {
    Bloom(Bloom<'a>),
    Cuckoo(Cuckoo<'a>),
    CountMin(CountMin<'a>),
    TopK(TopK<'a>),
    Digest(Digest<'a>),
}
impl<'a> Sketch<'a> {
    pub fn kind(&self) -> u8 {
        match self {
            Self::Bloom(_) => b'B',
            Self::Cuckoo(_) => b'C',
            Self::CountMin(_) => b'M',
            Self::TopK(_) => b'K',
            Self::Digest(_) => b'T',
        }
    }
    pub fn open(value: &'a [u8]) -> io::Result<Self> {
        let Some((&tag, body)) = value
            .strip_prefix(&[super::ESC])
            .and_then(|b| b.split_first())
        else {
            return Err(SketchError::WrongType.invalid());
        };
        let mut rd = Reader(body);
        let value = match tag {
            b'B' => Self::Bloom(Bloom::decode(&mut rd)?),
            b'C' => Self::Cuckoo(Cuckoo::decode(&mut rd)?),
            b'M' => Self::CountMin(CountMin::decode(&mut rd)?),
            b'K' => Self::TopK(TopK::decode(&mut rd)?),
            b'T' => Self::Digest(Digest::decode(&mut rd)?),
            _ => {
                return Err(SketchError::WrongType.invalid());
            }
        };
        if !rd.0.is_empty() {
            return Err(corrupt());
        }
        Ok(value)
    }
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut out = vec![super::ESC, self.kind()];
        match self {
            Self::Bloom(v) => v.encode(&mut out)?,
            Self::Cuckoo(v) => v.encode(&mut out)?,
            Self::CountMin(v) => v.encode(&mut out)?,
            Self::TopK(v) => v.encode(&mut out)?,
            Self::Digest(v) => v.encode(&mut out)?,
        }
        Ok(out)
    }
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(take_array(&mut self.0)?))
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(take_array(&mut self.0)?))
    }
    fn float(&mut self) -> io::Result<f64> {
        Ok(f64::from_bits(self.u64()?))
    }
    fn bytes(&mut self) -> io::Result<&'a [u8]> {
        super::packed::take(&mut self.0)
    }
}
fn zeros(n: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(n)
        .map_err(|_| invalid("ERR allocation failed"))?;
    data.resize(n, 0);
    Ok(data)
}

enum ChunkError {
    Cursor,
    CrossesLayer,
    Offset,
}

// LOADCHUNK's cursor points one byte past the chunk in a 1-based stream.
fn chunk_range(
    cursor: i64,
    len: usize,
    layers: impl Iterator<Item = usize>,
) -> Result<(usize, std::ops::Range<usize>), ChunkError> {
    let mut offset = cursor
        .checked_sub(len as i64)
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(ChunkError::Cursor)?;
    for (index, size) in layers.enumerate() {
        if offset < size {
            if len > size - offset {
                return Err(ChunkError::CrossesLayer);
            }
            return Ok((index, offset..offset + len));
        }
        offset -= size;
    }
    Err(ChunkError::Offset)
}

pub use super::hyperloglog::hash64;
pub fn hash32(data: &[u8], seed: u32) -> u32 {
    const M: u32 = 0x5bd1e995;
    let mut h = seed ^ data.len() as u32;
    let (chunks, tail) = data.as_chunks::<4>();
    for &bytes in chunks {
        let mut k = u32::from_le_bytes(bytes);
        k = k.wrapping_mul(M);
        k ^= k >> 24;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M) ^ k;
    }
    if !tail.is_empty() {
        let mut word = [0; 4];
        word[..tail.len()].copy_from_slice(tail);
        h ^= u32::from_le_bytes(word);
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^ (h >> 15)
}
impl<B: NativeBackend> Native<B> {
    pub fn sketch_read<R>(
        &self,
        key: &[u8],
        kind: u8,
        read: impl FnOnce(Option<Sketch<'_>>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0.native_read(key, |value| {
            let sketch = value.map(Sketch::open).transpose()?;
            if sketch.as_ref().is_some_and(|v| v.kind() != kind) {
                return Err(SketchError::WrongType.invalid());
            }
            read(sketch)
        })?
    }
    pub fn sketch_create(&self, key: &[u8], value: Sketch<'_>) -> io::Result<()> {
        self.edit(key, |old| {
            if old.is_some() {
                return Err(SketchError::Exists.invalid());
            }
            Ok((Change::set(value.encode()?), ()))
        })
    }
    pub fn sketch_update<R>(
        &self,
        key: &[u8],
        kind: u8,
        new: impl FnOnce() -> io::Result<Sketch<'static>>,
        update: impl FnOnce(&mut Sketch<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.edit(key, |old| {
            let mut sketch = match old {
                Some(value) => Sketch::open(value)?,
                None => new()?,
            };
            if sketch.kind() != kind {
                return Err(SketchError::WrongType.invalid());
            }
            let result = update(&mut sketch)?;
            Ok((Change::set(sketch.encode()?), result))
        })
    }
}
impl<B: NativeBackend> Native<B> {
    pub fn cms_merge(&self, dest: &[u8], sources: &[(&[u8], i64)]) -> io::Result<()> {
        let mut keys = vec![dest];
        keys.extend(sources.iter().map(|p| p.0));
        keys.sort_unstable();
        keys.dedup();
        self.0.native_transaction(&keys, |entries| {
            let all = entries
                .iter()
                .map(|entry| {
                    let Some(entry) = entry else {
                        return Err(invalid("CMS: key does not exist"));
                    };
                    let Sketch::CountMin(c) = Sketch::open(entry.value)? else {
                        return Err(invalid("CMS: wrong key type"));
                    };
                    Ok(c)
                })
                .collect::<io::Result<Vec<_>>>()?;
            let index = keys.binary_search(&dest).expect("declared destination");
            let refs: Vec<_> = sources
                .iter()
                .map(|(k, w)| (&all[keys.binary_search(k).expect("declared source")], *w))
                .collect();
            let result = all[index].merged(&refs)?;
            let mut changes: Vec<crate::TransactionEdit> =
                (0..keys.len()).map(|_| Change::Keep.into()).collect();
            changes[index] = Change::Put {
                value: Sketch::CountMin(result).encode()?,
                expires_at: entries[index].and_then(|e| e.expires_at),
            }
            .into();
            Ok((changes, ()))
        })
    }
}
impl<B: NativeBackend> Native<B> {
    /// Borrow already-compressed digests. The first query after new observations
    /// atomically records compression because INFO exposes its counters.
    pub fn digest_read<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(&Digest<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.digest_query(key, || Ok(()), |d, ()| read(d))
    }

    pub fn digest_query<P, R>(
        &self,
        key: &[u8],
        prepare: impl FnOnce() -> io::Result<P>,
        read: impl FnOnce(&Digest<'_>, P) -> io::Result<R>,
    ) -> io::Result<R> {
        use std::ops::ControlFlow::{Break, Continue};
        let state = self.0.native_read(key, |value| {
            let Some(raw) = value else {
                return Err(invalid("ERR T-Digest: key does not exist"));
            };
            let Sketch::Digest(digest) = Sketch::open(raw)? else {
                return Err(SketchError::WrongType.invalid());
            };
            let args = prepare()?;
            if digest.unmerged_weight != 0 {
                return Ok(Continue((read, args)));
            }
            read(&digest, args).map(Break)
        })??;
        let (read, args) = match state {
            Break(result) => return Ok(result),
            Continue(query) => query,
        };
        // Compression is part of the already observed read.
        let retry = crate::AccessNoTouch::enter();
        self.0.native_transaction(&[key], |entries| {
            drop(retry);
            let Some(entry) = entries[0] else {
                return Err(invalid("ERR T-Digest: key does not exist"));
            };
            let Sketch::Digest(mut digest) = Sketch::open(entry.value)? else {
                return Err(SketchError::WrongType.invalid());
            };
            let changed = digest.unmerged_weight != 0;
            digest.compress();
            let result = read(&digest, args)?;
            let change = if changed {
                crate::TransactionEdit::Representation {
                    value: Sketch::Digest(digest).encode()?,
                    expires_at: entry.expires_at,
                }
            } else {
                Change::Keep.into()
            };
            Ok((vec![change], result))
        })
    }
    pub fn digest_merge(
        &self,
        dest: &[u8],
        sources: &[&[u8]],
        compression: Option<u64>,
        replace: bool,
    ) -> io::Result<()> {
        let mut keys = vec![dest];
        keys.extend(sources.iter().copied());
        keys.sort_unstable();
        keys.dedup();
        self.0.native_transaction(&keys, |entries| {
            let mut values = entries
                .iter()
                .map(|entry| {
                    entry
                        .map(|entry| {
                            let Sketch::Digest(value) = Sketch::open(entry.value)? else {
                                return Err(SketchError::WrongType.invalid());
                            };
                            Ok(value)
                        })
                        .transpose()
                })
                .collect::<io::Result<Vec<_>>>()?;
            let index = keys.binary_search(&dest).expect("destination");
            let indices: Vec<_> = sources
                .iter()
                .map(|key| keys.binary_search(key).expect("source"))
                .collect();
            if indices.iter().any(|i| values[*i].is_none()) {
                return Err(invalid("ERR T-Digest: key does not exist"));
            }
            let inherited = if replace {
                None
            } else {
                values[index].as_ref().map(|digest| digest.compression)
            };
            let desired = compression.or(inherited).unwrap_or_else(|| {
                indices
                    .iter()
                    .map(|&i| values[i].as_ref().expect("present").compression)
                    .max()
                    .unwrap_or(100)
            });
            let mut result = Digest::new(desired)?;
            let mut changes: Vec<crate::TransactionEdit> =
                (0..keys.len()).map(|_| Change::Keep.into()).collect();
            for (i, digest) in values.iter_mut().enumerate() {
                if let Some(digest) = digest
                    && digest.unmerged_weight != 0
                {
                    digest.compress();
                    if i != index {
                        let mut encoded = vec![super::ESC, b'T'];
                        digest.encode(&mut encoded)?;
                        changes[i] = crate::TransactionEdit::Representation {
                            value: encoded,
                            expires_at: entries[i].and_then(|e| e.expires_at),
                        };
                    }
                }
            }
            if !replace && let Some(current) = &values[index] {
                result.append_digest(current)?;
            }
            for i in indices {
                result.append_digest(values[i].as_ref().expect("source exists"))?;
            }
            changes[index] = Change::Put {
                value: Sketch::Digest(result).encode()?,
                expires_at: entries[index].and_then(|e| e.expires_at),
            }
            .into();
            Ok((changes, ()))
        })
    }
}
