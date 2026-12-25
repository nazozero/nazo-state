//! Probabilistic values use the same key lifetime and atomic native update as
//! other collections. Hashing and statistical state are independent of TCP.
/// Sketch failures for which commands have distinct reply semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SketchError {
    WrongType,
    Exists,
    Full,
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
        })
    }
}

impl std::error::Error for SketchError {}

mod bloom;
mod countmin;
mod cuckoo;
mod digest;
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
        let n = self.u32()? as usize;
        let (raw, rest) = self.0.split_at_checked(n).ok_or_else(corrupt)?;
        self.0 = rest;
        Ok(raw)
    }
}
fn zeros(n: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(n)
        .map_err(|_| invalid("ERR allocation failed"))?;
    data.resize(n, 0);
    Ok(data)
}
pub fn hash64(data: &[u8], seed: u64) -> u64 {
    const M: u64 = 0xc6a4a7935bd1e995;
    let mut h = seed ^ ((data.len() as u64).wrapping_mul(M));
    let (chunks, tail) = data.as_chunks::<8>();
    for &bytes in chunks {
        let mut k = u64::from_le_bytes(bytes);
        k = k.wrapping_mul(M);
        k ^= k >> 47;
        k = k.wrapping_mul(M);
        h ^= k;
        h = h.wrapping_mul(M);
    }
    if !tail.is_empty() {
        let mut low = [0; 8];
        low[..tail.len()].copy_from_slice(tail);
        h ^= u64::from_le_bytes(low);
        h = h.wrapping_mul(M);
    }
    h ^= h >> 47;
    h = h.wrapping_mul(M);
    h ^ (h >> 47)
}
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
        self.sketch_read_mode(key, kind, false, read)
    }
    pub fn sketch_read_mode<R>(
        &self,
        key: &[u8],
        kind: u8,
        projected: bool,
        read: impl FnOnce(Option<Sketch<'_>>) -> io::Result<R>,
    ) -> io::Result<R> {
        let read = |value: Option<&[u8]>| {
            let sketch = value.map(Sketch::open).transpose()?;
            if sketch.as_ref().is_some_and(|v| v.kind() != kind) {
                return Err(SketchError::WrongType.invalid());
            }
            read(sketch)
        };
        if projected {
            self.0.native_read_projected(key, read)?
        } else {
            self.0.native_read(key, read)?
        }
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
        self.cms_merge_impl::<false>(dest, sources, 0, 0)
    }
    pub fn cms_merge_bounded(
        &self,
        dest: &[u8],
        sources: &[(&[u8], i64)],
        byte_limit: usize,
        work: usize,
    ) -> io::Result<()> {
        self.cms_merge_impl::<true>(dest, sources, byte_limit, work)
    }
    fn cms_merge_impl<const BOUNDED: bool>(
        &self,
        dest: &[u8],
        sources: &[(&[u8], i64)],
        byte_limit: usize,
        work: usize,
    ) -> io::Result<()> {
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
            let current = &all[index];
            let mut result = if BOUNDED {
                if (current.width as usize)
                    .saturating_mul(current.depth as usize)
                    .saturating_add(1)
                    .saturating_mul(sources.len())
                    > work
                {
                    return Err(crate::resource_limit("sketch merge exceeds work budget"));
                }
                CountMin::new_bounded(current.width, current.depth, current.cell_size, byte_limit)?
            } else {
                CountMin::new(current.width, current.depth, current.cell_size)?
            };
            let refs: Vec<_> = sources
                .iter()
                .map(|(k, w)| (&all[keys.binary_search(k).expect("declared source")], *w))
                .collect();
            result.merge(&refs)?;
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
        self.digest_query_impl::<false, _, _>(key, prepare, read, 0, 0, 0)
    }
    pub fn digest_query_bounded<P, R>(
        &self,
        key: &[u8],
        prepare: impl FnOnce() -> io::Result<P>,
        read: impl FnOnce(&Digest<'_>, P) -> io::Result<R>,
        queries: usize,
        work: usize,
        byte_limit: usize,
    ) -> io::Result<R> {
        self.digest_query_impl::<true, _, _>(key, prepare, read, queries, work, byte_limit)
    }
    fn digest_query_impl<const BOUNDED: bool, P, R>(
        &self,
        key: &[u8],
        prepare: impl FnOnce() -> io::Result<P>,
        read: impl FnOnce(&Digest<'_>, P) -> io::Result<R>,
        queries: usize,
        work: usize,
        byte_limit: usize,
    ) -> io::Result<R> {
        use std::ops::ControlFlow::{Break, Continue};
        let check = |digest: &Digest<'_>| -> io::Result<()> {
            if BOUNDED && digest.query_work(queries) > work {
                return Err(crate::resource_limit("digest exceeds work budget"));
            }
            if BOUNDED
                && digest.unmerged_weight != 0
                && digest.centroids().len().saturating_add(62) > byte_limit
            {
                return Err(crate::resource_limit("sketch exceeds value budget"));
            }
            Ok(())
        };
        let project = |value: Option<&[u8]>| {
            let Some(raw) = value else {
                return Err(invalid("ERR T-Digest: key does not exist"));
            };
            let Sketch::Digest(digest) = Sketch::open(raw)? else {
                return Err(SketchError::WrongType.invalid());
            };
            let args = prepare()?;
            check(&digest)?;
            if digest.unmerged_weight != 0 {
                return Ok(Continue((read, args)));
            }
            read(&digest, args).map(Break)
        };
        let state = if BOUNDED {
            self.0.native_read_projected(key, project)??
        } else {
            self.0.native_read(key, project)??
        };
        let (read, args) = match state {
            Break(result) => return Ok(result),
            Continue(query) => query,
        };
        self.0.native_transaction(&[key], |entries| {
            let Some(entry) = entries[0] else {
                return Err(invalid("ERR T-Digest: key does not exist"));
            };
            let Sketch::Digest(mut digest) = Sketch::open(entry.value)? else {
                return Err(SketchError::WrongType.invalid());
            };
            let changed = digest.unmerged_weight != 0;
            check(&digest)?;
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
        self.digest_merge_impl::<false>(dest, sources, compression, replace, 0, 0)
    }
    pub fn digest_merge_bounded(
        &self,
        dest: &[u8],
        sources: &[&[u8]],
        compression: Option<u64>,
        replace: bool,
        work: usize,
        byte_limit: usize,
    ) -> io::Result<()> {
        self.digest_merge_impl::<true>(dest, sources, compression, replace, work, byte_limit)
    }
    fn digest_merge_impl<const BOUNDED: bool>(
        &self,
        dest: &[u8],
        sources: &[&[u8]],
        compression: Option<u64>,
        replace: bool,
        mut work: usize,
        byte_limit: usize,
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
                    if BOUNDED {
                        digest.compress_bounded(&mut work, byte_limit)?;
                    } else {
                        digest.compress();
                    }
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
                if BOUNDED {
                    result.append_digest_bounded(current, &mut work, byte_limit)?;
                } else {
                    result.append_digest(current)?;
                }
            }
            for i in indices {
                let source = values[i].as_ref().expect("source exists");
                if BOUNDED {
                    result.append_digest_bounded(source, &mut work, byte_limit)?;
                } else {
                    result.append_digest(source)?;
                }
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
