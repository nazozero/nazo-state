//! Native concurrent DiskANN vector container with true compressed storage
//! (`Float` FP32, `Q8` 8-bit signed, `Binary` 1-bit packed), zero FP32 shadow copies,
//! streaming logical Checkpoint, optional discardable `.nzgr` graph snapshot, and
//! O(1) live `Totals` memory accounting.

use super::{
    Candidate, Quantization, VectorAdd, VectorHit, VectorInfo, VectorNeighbors, VectorQuery,
    VectorRaw, VectorSearch, dimension_mismatch,
    encoding::{
        Embedding, binary_distance, packed_q8_dot, project_with, q8_distance, q8_dot, similarity,
    },
    invalid, projection_mismatch,
};
use crate::native::ann::{self, search};
use ahash::RandomState;
use dashmap::DashMap;
use diskann_inmem::{BitByte, Index, Metric, index::Read as IndexRead, repr::Full};
#[cfg(feature = "persistence")]
use std::io::{Read, Write};
#[cfg(feature = "persistence")]
use std::path::Path;
use std::{
    borrow::Cow,
    collections::BinaryHeap,
    io,
    sync::{
        Arc, LazyLock, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering as AOrd},
    },
};

#[cfg(feature = "persistence")]
const NZGR_MAGIC: &[u8; 8] = b"NAZOVGR3";

#[cfg(all(test, feature = "persistence"))]
thread_local! {
    static FAULT_COUNTER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Private test hook: arm the next `n` DiskANN apply calls on the current thread to fail.
#[cfg(all(test, feature = "persistence"))]
pub(crate) fn arm_next_apply_fault(n: usize) {
    FAULT_COUNTER.with(|c| c.set(n));
}

#[inline]
fn check_injected_fault() -> io::Result<()> {
    #[cfg(all(test, feature = "persistence"))]
    {
        let hit = FAULT_COUNTER.with(|c| {
            let cur = c.get();
            if cur > 0 {
                c.set(cur - 1);
                true
            } else {
                false
            }
        });
        if hit {
            return Err(io::Error::other("injected diskann apply fault"));
        }
    }
    Ok(())
}

pub(crate) fn is_vector_image(bytes: &[u8]) -> bool {
    bytes.starts_with(&[crate::native::ESC, super::VECTOR])
}

/// Shared transaction delta operation for `ContainerDelta(Effects::Vector)`.
// The ordered edits and the transaction lookup maps share member and attribute bytes.
pub(crate) type StagedAttrs = std::collections::BTreeMap<Arc<[u8]>, Option<Arc<[u8]>>>;

#[derive(Debug)]
pub(crate) enum VectorTxOp {
    Add {
        member: Arc<[u8]>,
        vector: Vec<f32>,
        attr: Option<Arc<[u8]>>,
    },
    Rem {
        member: Arc<[u8]>,
    },
    SetAttr {
        member: Arc<[u8]>,
        attr: Arc<[u8]>,
    },
}

/// Compressed encoded vector ready for insertion/query in `VectorIndex`.
enum EncodedVec {
    Float(Vec<f32>),
    Q8(Vec<i8>),
    Binary(Vec<BitByte>),
}

/// True compressed DiskANN index — zero FP32 shadow copy for Q8 (1 B/dim) or Binary (1 bit/dim).
enum VectorIndex {
    Float(Index<Full<f32>, u64>),
    Q8(Index<Full<i8>, u64>),
    Binary(Index<Full<BitByte>, u64>),
}

// One read epoch covers both boundary ties and protocol scoring.
enum VectorReader<'a> {
    Float(IndexRead<'a, Full<f32>, u64>),
    Q8(IndexRead<'a, Full<i8>, u64>),
    Binary(IndexRead<'a, Full<BitByte>, u64>),
}

impl VectorReader<'_> {
    fn search_ann(
        &self,
        query: &EncodedVec,
        k: usize,
        l_search: usize,
        filter: Option<&(dyn Fn(&u64) -> bool + Send + Sync)>,
    ) -> io::Result<Vec<(u64, f32)>> {
        let ef = l_search.max(k);
        match (self, query) {
            (Self::Float(r), EncodedVec::Float(q)) => search(r, q, k, ef, filter),
            (Self::Q8(r), EncodedVec::Q8(q)) => search(r, q, k, ef, filter),
            (Self::Binary(r), EncodedVec::Binary(q)) => search(r, q, k, ef, filter),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "quantization mismatch",
            )),
        }
    }

    fn with_bytes<T>(&self, id: u64, visit: impl FnOnce(&[u8]) -> T) -> Option<T> {
        match self {
            #[cfg(target_endian = "big")]
            Self::Float(r) => r.with_vector_bytes(&id, |raw| {
                let mut bytes = raw.to_vec();
                for word in bytes.chunks_exact_mut(4) {
                    word.reverse();
                }
                visit(&bytes)
            }),
            #[cfg(target_endian = "little")]
            Self::Float(r) => r.with_vector_bytes(&id, visit),
            Self::Q8(r) => r.with_vector_bytes(&id, visit),
            Self::Binary(r) => r.with_vector_bytes(&id, visit),
        }
    }
}

impl VectorIndex {
    const MAX_DEGREE: usize = 64;

    fn new(
        enc: Quantization,
        dim: usize,
        m: usize,
        ef: usize,
        start_vec: &[f32],
    ) -> io::Result<Self> {
        let r = (m * 2).clamp(16, Self::MAX_DEGREE);
        let l_build = ef.clamp(32, 128);
        let encoded = encode_vector(enc, dim, start_vec)?;
        Ok(match encoded {
            EncodedVec::Float(v) => Self::Float(ann::create(
                v.into_boxed_slice(),
                Metric::CosineNormalized,
                r,
                l_build,
            )?),
            EncodedVec::Q8(v) => Self::Q8(ann::create(
                v.into_boxed_slice(),
                Metric::Cosine,
                r,
                l_build,
            )?),
            EncodedVec::Binary(v) => {
                Self::Binary(ann::create(v.into_boxed_slice(), Metric::L2, r, l_build)?)
            }
        })
    }

    fn allocated_bytes(&self) -> usize {
        match self {
            Self::Float(idx) => idx.allocated_bytes(),
            Self::Q8(idx) => idx.allocated_bytes(),
            Self::Binary(idx) => idx.allocated_bytes(),
        }
    }

    fn insert(&self, id: u64, vec: &EncodedVec) -> io::Result<()> {
        self.place(id, vec, |_| false)
    }

    fn place(&self, id: u64, vec: &EncodedVec, defer: impl FnOnce(u32) -> bool) -> io::Result<()> {
        fn publish<T: diskann_inmem::repr::FullPrecision>(
            idx: &Index<Full<T>, u64>,
            v: &[T],
            id: u64,
            defer: impl FnOnce(u32) -> bool,
        ) -> io::Result<()> {
            let writer = idx.write().map_err(io::Error::other)?;
            let slot = writer.set(v, id).map_err(io::Error::other)?;
            if !defer(slot) {
                writer.link(v, slot).map_err(io::Error::other)?;
            }
            Ok(())
        }
        match (self, vec) {
            (Self::Float(idx), EncodedVec::Float(v)) => publish(idx, v, id, defer),
            (Self::Q8(idx), EncodedVec::Q8(v)) => publish(idx, v, id, defer),
            (Self::Binary(idx), EncodedVec::Binary(v)) => publish(idx, v, id, defer),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "quantization mismatch",
            )),
        }
    }

    fn delete(&self, id: u64) -> io::Result<()> {
        match self {
            Self::Float(idx) => idx
                .write()
                .map_err(|e| io::Error::other(format!("diskann write: {e:?}")))?
                .delete(&id)
                .map_err(|e| io::Error::other(format!("diskann f32 delete: {e:?}"))),
            Self::Q8(idx) => idx
                .write()
                .map_err(|e| io::Error::other(format!("diskann write: {e:?}")))?
                .delete(&id)
                .map_err(|e| io::Error::other(format!("diskann i8 delete: {e:?}"))),
            Self::Binary(idx) => idx
                .write()
                .map_err(|e| io::Error::other(format!("diskann write: {e:?}")))?
                .delete(&id)
                .map_err(|e| io::Error::other(format!("diskann bin delete: {e:?}"))),
        }
    }

    fn reader(&self) -> Option<VectorReader<'_>> {
        match self {
            Self::Float(idx) => idx.read().ok().map(VectorReader::Float),
            Self::Q8(idx) => idx.read().ok().map(VectorReader::Q8),
            Self::Binary(idx) => idx.read().ok().map(VectorReader::Binary),
        }
    }

    fn get_raw_bytes(&self, id: u64) -> Option<Vec<u8>> {
        self.reader()?.with_bytes(id, <[u8]>::to_vec)
    }

    fn for_each_raw<F: FnMut(u64, &[u8])>(&self, mut f: F) {
        let mut scratch = Vec::new();
        match self {
            Self::Float(idx) => {
                if let Ok(r) = idx.read() {
                    let mut words = Vec::new();
                    r.for_each_vector(|&id, v| {
                        words.clear();
                        words.extend(v.iter().map(|x| x.to_le_bytes()));
                        f(id, words.as_flattened());
                    });
                }
            }
            Self::Q8(idx) => {
                if let Ok(r) = idx.read() {
                    r.for_each_vector(|&id, v| {
                        scratch.clear();
                        scratch.extend(v.iter().map(|&x| x as u8));
                        f(id, &scratch);
                    });
                }
            }
            Self::Binary(idx) => {
                if let Ok(r) = idx.read() {
                    r.for_each_vector(|&id, v| {
                        scratch.clear();
                        scratch.extend(v.iter().map(|b| b.0));
                        f(id, &scratch);
                    });
                }
            }
        }
    }

    #[cfg(feature = "persistence")]
    fn export_graph_nodes(
        &self,
        mut visit: impl FnMut(u32, Option<u64>, &[u32]) -> io::Result<()>,
    ) -> io::Result<()> {
        // Only topology belongs in a disposable graph file.
        macro_rules! export {
            ($idx:expr) => {{
                let read = $idx
                    .read()
                    .map_err(|_| io::Error::other("failed to pin vector graph"))?;
                let mut result = Ok(());
                read.for_each_graph_node(|internal, ext, _, links| {
                    if result.is_ok() {
                        result = visit(internal, ext.copied(), links);
                    }
                });
                result
            }};
        }
        match self {
            Self::Float(idx) => export!(idx),
            Self::Q8(idx) => export!(idx),
            Self::Binary(idx) => export!(idx),
        }
    }

    fn restore_graph_node_raw(
        &self,
        internal: u32,
        ext: Option<u64>,
        raw: &[u8],
        nbrs: &[u32],
    ) -> io::Result<()> {
        match self {
            Self::Float(idx) => {
                let v: Vec<f32> = raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&c| f32::from_le_bytes(c))
                    .collect();
                idx.restore_graph_node(internal, ext, &v, nbrs)
                    .map_err(io::Error::other)
            }
            Self::Q8(idx) => {
                let v: Vec<i8> = raw.iter().map(|&b| b as i8).collect();
                idx.restore_graph_node(internal, ext, &v, nbrs)
                    .map_err(io::Error::other)
            }
            Self::Binary(idx) => {
                let v: Vec<BitByte> = raw.iter().map(|&b| BitByte(b)).collect();
                idx.restore_graph_node(internal, ext, &v, nbrs)
                    .map_err(io::Error::other)
            }
        }
    }

    fn finish_restore(&self, max_internal_plus_one: u32) {
        match self {
            Self::Float(idx) => idx.finish_restore(max_internal_plus_one),
            Self::Q8(idx) => idx.finish_restore(max_internal_plus_one),
            Self::Binary(idx) => idx.finish_restore(max_internal_plus_one),
        }
    }

    fn neighbor_ext_ids(&self, id: u64) -> io::Result<Vec<u64>> {
        match self {
            Self::Float(idx) => idx.read().map(|r| r.neighbor_ids(&id)),
            Self::Q8(idx) => idx.read().map(|r| r.neighbor_ids(&id)),
            Self::Binary(idx) => idx.read().map(|r| r.neighbor_ids(&id)),
        }
        .map_err(|e| io::Error::other(format!("diskann read: {e:?}")))
    }
}

// For equal Hamming distance, mismatching a larger query component
// reduces the dot product with the sign vector by more.
// Only equal scores straddling the last result can change membership.
// Delay reading their bytes until the final cutoff is known.
pub(crate) fn rank_boundary<T, D: PartialOrd>(
    hits: &mut [T],
    count: usize,
    dist: impl Fn(&T) -> D,
    cost: impl FnMut(&T) -> u32,
) {
    if count == 0 || hits.len() <= count || dist(&hits[count - 1]) != dist(&hits[count]) {
        return;
    }
    let cutoff = dist(&hits[count]);
    let start = hits.partition_point(|h| dist(h) < cutoff);
    let end = hits.partition_point(|h| dist(h) <= cutoff);
    hits[start..end].sort_by_cached_key(cost);
}

pub(crate) fn binary_mismatch(values: &[f32], query: &[u8], bits: &[u8]) -> f32 {
    let mut cost = 0.0;
    for (i, (&q, &b)) in query.iter().zip(bits).enumerate() {
        let mut diff = q ^ b;
        while diff != 0 {
            let j = 8 * i + diff.trailing_zeros() as usize;
            if let Some(value) = values.get(j) {
                cost += value.abs();
            }
            diff &= diff - 1;
        }
    }
    cost
}

fn encode_vector(enc: Quantization, dim: usize, values: &[f32]) -> io::Result<EncodedVec> {
    if values.len() != dim {
        return Err(dimension_mismatch(values.len(), dim));
    }
    let emb = enc.encode(values)?;
    raw_to_encoded(enc, &emb.data)
}

fn sample_budget(amount: usize) -> io::Result<usize> {
    // The result slots alone can exhaust the budget for draws with replacement.
    super::MAX_SET_BYTES
        .checked_sub(amount.saturating_mul(size_of::<Vec<u8>>()))
        .ok_or_else(|| invalid("ERR reply exceeds service limit"))
}

pub(crate) fn sample_limits(len: usize, count: i64) -> io::Result<(usize, usize)> {
    let mut amount = usize::try_from(count.unsigned_abs()).unwrap_or(usize::MAX);
    if count > 0 || len == 0 {
        amount = amount.min(len);
    }
    Ok((amount, sample_budget(amount)?))
}

fn copy_sample(name: &[u8], remaining: &mut usize) -> io::Result<Vec<u8>> {
    *remaining = remaining
        .checked_sub(name.len())
        .ok_or_else(|| invalid("ERR reply exceeds service limit"))?;
    Ok(name.to_vec())
}

/// Partial Fisher-Yates for distinct samples. A negative count draws with replacement.
pub(crate) fn sample_members(mut members: Vec<&[u8]>, count: i64) -> io::Result<Vec<Vec<u8>>> {
    sample_by(members.len(), count, |i, j| {
        let selected = members[j];
        if count > 0 {
            members.swap(i, j);
        }
        Ok(selected)
    })
}

pub(super) fn sample_by<'a>(
    len: usize,
    count: i64,
    mut select: impl FnMut(usize, usize) -> io::Result<&'a [u8]>,
) -> io::Result<Vec<Vec<u8>>> {
    let (amount, mut remaining) = sample_limits(len, count)?;
    if amount == 0 {
        return Ok(Vec::new());
    }
    let mut state = RandomState::new().hash_one(len);
    let mut out = Vec::with_capacity(amount.min(1024));
    for i in 0..amount {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let start = if count > 0 { i } else { 0 };
        let j = start + ((u128::from(state) * (len - start) as u128) >> 64) as usize;
        out.push(copy_sample(select(i, j)?, &mut remaining)?);
    }
    Ok(out)
}

pub(crate) fn filter_range(
    mut members: Vec<&[u8]>,
    start: &[u8],
    end: &[u8],
    count: i64,
) -> io::Result<Vec<Vec<u8>>> {
    members.retain(|&s| super::after_start(s, start) && !super::past_end(s, end));
    if let Ok(n) = usize::try_from(count)
        && n < members.len()
    {
        members.select_nth_unstable(n);
        members.truncate(n);
    }
    members.sort_unstable();
    Ok(members.into_iter().map(<[u8]>::to_vec).collect())
}

// Small live sets keep the encoded rows contiguous. Once the scan budget
// is exceeded, each insert helps move one row into the graph. No full
// rebuild on the threshold write. Only derived edges can lag publication.
const FLAT: u8 = 0;
const LINKING: u8 = 1;
const LINKED: u8 = 2;
// Scan at most 4096 rows within the existing per-encoding byte budget.
fn flat_limit(enc: Quantization, dim: usize) -> usize {
    ann::flat_limit(enc.bytes(dim), enc != Quantization::Float)
}

struct Q8Scale {
    range: f32,
    inv_norm: f32,
}

impl Q8Scale {
    fn new(raw: &[u8], range: f32) -> Self {
        Self {
            range,
            inv_norm: q8_dot(raw, raw).max(1.0).sqrt().recip(),
        }
    }
}

#[derive(Default)]
struct Flat {
    ids: Vec<u64>,
    blocks: Vec<Vec<u8>>,
    // Keep both scales beside Q8 rows until migration. The encoded norm
    // changes with rounding, while protocol scores use the original range.
    q8: Vec<Q8Scale>,
}

impl Flat {
    // Keep the first allocation small. Each subsequent block holds as many
    // whole rows as all preceding blocks together. This preserves contiguous
    // scans over long runs without copying existing rows on growth.
    fn location(i: usize, width: usize) -> (usize, usize) {
        let first = (8 * 1024 / width).max(1);
        match (i / first).checked_ilog2() {
            None => (0, i * width),
            Some(level) => (level as usize + 1, (i - (first << level)) * width),
        }
    }

    fn allocated_bytes(&self) -> usize {
        self.ids.capacity() * size_of::<u64>()
            + self.q8.capacity() * size_of::<Q8Scale>()
            + self.blocks.capacity() * size_of::<Vec<u8>>()
            + self.blocks.iter().map(Vec::capacity).sum::<usize>()
    }

    fn push(&mut self, id: u64, raw: &[u8], range: Option<f32>) -> usize {
        let count = self.ids.len();
        let (block, _) = Self::location(count, raw.len());
        let prev = self.ids.capacity();
        self.ids.push(id);
        let mut growth = (self.ids.capacity() - prev) * size_of::<u64>();
        if let Some(range) = range {
            let prev = self.q8.capacity();
            self.q8.push(Q8Scale::new(raw, range));
            growth += (self.q8.capacity() - prev) * size_of::<Q8Scale>();
        }
        if block == self.blocks.len() {
            let prev = self.blocks.capacity();
            let capacity = count * raw.len();
            self.blocks.push(Vec::with_capacity(capacity));
            growth += (self.blocks.capacity() - prev) * size_of::<Vec<u8>>()
                + self.blocks[block].capacity();
        }
        let bytes = &mut self.blocks[block];
        let prev = bytes.capacity();
        bytes.extend_from_slice(raw);
        growth + (bytes.capacity() - prev)
    }

    // One runtime dispatch per query for the packed dot product / popcount.
    fn scan_quantized(
        &self,
        enc: Quantization,
        dim: usize,
        q: &Embedding<'_>,
        visit: impl FnMut(u64, f32, f32, &[u8]),
    ) {
        struct Scan<'a, F>(&'a Flat, Quantization, usize, &'a Embedding<'a>, F);
        impl<A: diskann_wide::Architecture, F: FnMut(u64, f32, f32, &[u8])>
            diskann_wide::arch::Target<A, ()> for Scan<'_, F>
        {
            #[inline(always)]
            fn run(self, arch: A) {
                let Scan(flat, enc, dim, query, mut visit) = self;
                let correction = if enc == Quantization::Q8 {
                    super::encoding::q8_correction(arch, &query.data)
                } else {
                    None
                };
                let mut i = 0;
                for block in &flat.blocks {
                    for raw in block.chunks_exact(query.data.len()) {
                        if enc == Quantization::Q8 {
                            let scale = &flat.q8[i];
                            let dot = match correction {
                                Some(bias) => packed_q8_dot(arch, &query.data, raw, bias),
                                None => q8_dot(&query.data, raw),
                            };
                            // Query norm is constant across the heap. A zero row has dot zero.
                            let rank = -dot * scale.inv_norm;
                            let dist = q8_distance(dot, query.range, scale.range, dim);
                            visit(flat.ids[i], rank, dist, raw);
                        } else {
                            let row = Embedding {
                                data: Cow::Borrowed(raw),
                                l2: 1.0,
                                range: 0.0,
                            };
                            let dist = enc.distance(dim, query, &row);
                            visit(flat.ids[i], dist, dist, raw);
                        }
                        i += 1;
                    }
                }
            }
        }
        diskann_wide::arch::dispatch(Scan(self, enc, dim, q, visit));
    }

    fn row(&self, i: usize, width: usize) -> &[u8] {
        let (block, offset) = Self::location(i, width);
        &self.blocks[block][offset..offset + width]
    }

    fn replace(&mut self, i: usize, id: u64, raw: &[u8], range: f32) {
        let (block, offset) = Self::location(i, raw.len());
        self.blocks[block][offset..offset + raw.len()].copy_from_slice(raw);
        self.ids[i] = id;
        if !self.q8.is_empty() {
            self.q8[i] = Q8Scale::new(raw, range);
        }
    }

    fn position(&self, id: u64) -> Option<usize> {
        // Append-only sets have dense one-based IDs. Deletes and restores
        // can change the order, so validate the hint before using it.
        let i = id.wrapping_sub(1) as usize;
        if self.ids.get(i) == Some(&id) {
            return Some(i);
        }
        self.ids.iter().position(|&other| other == id)
    }
    fn remove(&mut self, i: usize, width: usize) {
        self.ids.swap_remove(i);
        if !self.q8.is_empty() {
            self.q8.swap_remove(i);
        }
        let (last, _) = Self::location(self.ids.len(), width);
        // Match ids.swap_remove across block boundaries. Keep the vacant
        // tail for reuse until migration releases the flat storage.
        let (before, tail) = self.blocks.split_at_mut(last);
        let bytes = &mut tail[0];
        let end = bytes.len() - width;
        let (block, offset) = Self::location(i, width);
        if block == last {
            bytes.copy_within(end.., offset);
        } else {
            before[block][offset..offset + width].copy_from_slice(&bytes[end..]);
        }
        bytes.truncate(end);
    }
}

struct Member {
    name: Box<[u8]>,
    l2: f32,
    range: f32,
}

fn member_bytes(name: &[u8]) -> usize {
    // Forward and reverse entries each own their copy of the name.
    size_of::<(Box<[u8]>, u64)>() + size_of::<(u64, Member)>() + 2 * name.len()
}

// Use the existing member writer stripes to partition the name index.
// Only the short publication step needs exclusive access to names. Readers
// can still see the old version during WAL append and graph insertion.
type MemberMap = ahash::AHashMap<Box<[u8]>, u64>;
type MemberIds = parking_lot::RwLock<MemberMap>;
type MemberGuard<'a> = parking_lot::RwLockReadGuard<'a, MemberMap>;

fn take_rank<'a>(ids: &'a MemberMap, rank: &mut usize) -> Option<&'a [u8]> {
    if *rank < ids.len() {
        return ids.keys().nth(*rank).map(Box::as_ref);
    }
    *rank -= ids.len();
    None
}

fn member_names<'a>(guards: &'a [MemberGuard<'_>], len: usize) -> Vec<&'a [u8]> {
    let mut names = Vec::with_capacity(len);
    for ids in guards {
        names.extend(ids.keys().map(Box::as_ref));
    }
    names
}

#[derive(Default)]
struct MemberStripe {
    writer: parking_lot::Mutex<()>,
    ids: OnceLock<Box<MemberIds>>,
}

/// Native DiskANN vector set owned by `Payload::Native(Container::Vector(_))`.
pub(crate) struct NativeVector {
    owner: std::sync::Weak<Self>,
    pub(super) links: super::linking::Pending,
    pub(crate) dim: usize,
    pub(crate) input_dim: usize,
    pub(crate) m: usize,
    pub(crate) ef: usize,
    pub(crate) enc: Quantization,
    pub(crate) uid: u64,
    start_vec: Vec<f32>,
    pub(crate) projection: Option<Arc<[u8]>>,
    index: OnceLock<VectorIndex>,
    flat: parking_lot::RwLock<Flat>,
    phase: AtomicU8,
    next_id: AtomicU64,
    serial: AtomicU64,
    members: [MemberStripe; 64],
    // Searches must never see both physical rows of an overwrite. Appends
    // do not replace a row and remain independent of this guard.
    revisions: parking_lot::RwLock<()>,
    live: AtomicUsize,
    id_to_member: DashMap<u64, Member, RandomState>,
    attrs: LazyLock<DashMap<u64, Vec<u8>, RandomState>>,
    meta_bytes: AtomicUsize,
    attr_count: AtomicUsize,
    #[cfg(feature = "persistence")]
    empty_attrs: AtomicUsize,
    totals: OnceLock<Arc<crate::byte_memory::Totals>>,
    accounted: AtomicUsize,
    image_materialized: AtomicBool,
}

pub(crate) fn projection<'a>(
    vector: &'a [f32],
    dim: usize,
    matrix: Option<&[u8]>,
) -> Cow<'a, [f32]> {
    if dim == vector.len() && matrix.is_none() {
        Cow::Borrowed(vector)
    } else {
        Cow::Owned(project_with(vector, dim, matrix))
    }
}

pub(crate) fn staged_projection<'a>(
    vector: &'a [f32],
    dim: usize,
    matrix: Option<&[u8]>,
) -> io::Result<Cow<'a, [f32]>> {
    let projected = projection(vector, dim, matrix);
    super::encoding::norm(&projected)?;
    Ok(projected)
}

pub(crate) fn check_add(
    dim: usize,
    input: usize,
    enc: Quantization,
    m: usize,
    vector: &[f32],
    opt: VectorAdd<'_>,
) -> io::Result<()> {
    if enc != opt.quantization {
        return Err(invalid(
            "ERR asked quantization mismatch with existing vector set",
        ));
    }
    if m != opt.m {
        return Err(invalid(
            "ERR asked M value mismatch with existing vector set",
        ));
    }
    if opt.reduce.unwrap_or(input) != dim {
        return Err(dimension_mismatch(vector.len(), dim));
    }
    check_input(dim, input, vector.len())
}

fn check_input(dim: usize, input: usize, len: usize) -> io::Result<()> {
    if input != len {
        return Err(if input == dim {
            dimension_mismatch(len, dim)
        } else {
            projection_mismatch(len, input)
        });
    }
    Ok(())
}

impl NativeVector {
    fn stripe(&self, member: &[u8]) -> &MemberStripe {
        &self.members[xxhash_rust::xxh3::xxh3_64(member) as usize % self.members.len()]
    }

    fn member_id(&self, member: &[u8]) -> Option<u64> {
        self.stripe(member).ids.get()?.read().get(member).copied()
    }

    // Publish cardinality while holding the same guard as the mapping.
    // VSIM and VCARD then need no read locks across unrelated stripes.
    fn publish_member(&self, member: &[u8], id: u64) -> bool {
        let mut ids = self
            .stripe(member)
            .ids
            .get_or_init(Default::default)
            .write();
        let added = ids.insert(member.into(), id).is_none();
        if added {
            self.live.fetch_add(1, AOrd::Release);
        }
        added
    }

    fn directories(&self) -> impl Iterator<Item = &MemberIds> {
        self.members
            .iter()
            .filter_map(|s| s.ids.get().map(Box::as_ref))
    }

    fn read_directories(&self) -> Vec<MemberGuard<'_>> {
        self.directories().map(MemberIds::read).collect()
    }

    // Shared table guards allow unrelated adds. Serialize WAL publication and
    // application for a single member, including the check for a cached image.
    pub(crate) fn writer(&self, member: &[u8]) -> parking_lot::MutexGuard<'_, ()> {
        self.stripe(member).writer.lock()
    }

    pub(crate) fn writers(&self) -> [parking_lot::MutexGuard<'_, ()>; 64] {
        self.members.each_ref().map(|stripe| stripe.writer.lock())
    }

    pub(crate) fn from_first(
        vector: &[f32],
        dim: usize,
        m: usize,
        ef: usize,
        enc: Quantization,
    ) -> io::Result<(Arc<Self>, Embedding<'static>)> {
        if dim == 0 || dim > vector.len() {
            return Err(invalid("invalid vector dimension"));
        }
        let seed = projection(vector, dim, None);
        let encoded = enc.encode(&seed)?;
        let nv = Self::with_seed(dim, vector.len(), m, ef, enc, seed.into_owned(), None);
        Ok((nv, encoded))
    }

    /// A freshly created set starts flat, including staged and copied rows.
    pub(crate) fn from_seed(
        dim: usize,
        input_dim: usize,
        m: usize,
        ef: usize,
        enc: Quantization,
        seed: &[f32],
        projection: Option<Arc<[u8]>>,
    ) -> io::Result<Arc<Self>> {
        if dim == 0 || seed.len() != dim {
            return Err(dimension_mismatch(seed.len(), dim));
        }
        super::encoding::norm(seed)?;
        Ok(Self::with_seed(
            dim,
            input_dim,
            m,
            ef,
            enc,
            seed.to_vec(),
            projection,
        ))
    }

    #[cfg(any(feature = "persistence", test))]
    pub(crate) fn new(
        dim: usize,
        input_dim: usize,
        m: usize,
        ef: usize,
        enc: Quantization,
        start_vec: &[f32],
        projection: Option<Arc<[u8]>>,
    ) -> io::Result<Arc<Self>> {
        let nv = Self::from_seed(dim, input_dim, m, ef, enc, start_vec, projection)?;
        nv.phase.store(LINKED, AOrd::Relaxed);
        Ok(nv)
    }

    fn with_seed(
        dim: usize,
        input_dim: usize,
        m: usize,
        ef: usize,
        enc: Quantization,
        start_vec: Vec<f32>,
        projection: Option<Arc<[u8]>>,
    ) -> Arc<Self> {
        let m = m.max(2);
        let ef = ef.max(1);
        let uid = RandomState::new().hash_one((dim, m, ef));
        Arc::new_cyclic(|owner| Self {
            owner: owner.clone(),
            links: super::linking::Pending::default(),
            dim,
            input_dim: if input_dim == 0 { dim } else { input_dim },
            m,
            ef,
            enc,
            uid,
            start_vec,
            projection,
            index: OnceLock::new(),
            flat: parking_lot::RwLock::default(),
            phase: AtomicU8::new(FLAT),
            next_id: AtomicU64::new(1),
            serial: AtomicU64::new(0),
            members: std::array::from_fn(|_| MemberStripe::default()),
            revisions: parking_lot::RwLock::new(()),
            live: AtomicUsize::new(0),
            // Avoid probing CPU quotas on a pinned reactor.
            id_to_member: DashMap::with_hasher_and_shard_amount(RandomState::new(), 16),
            attrs: LazyLock::new(|| DashMap::with_hasher_and_shard_amount(RandomState::new(), 16)),
            meta_bytes: AtomicUsize::new(0),
            attr_count: AtomicUsize::new(0),
            #[cfg(feature = "persistence")]
            empty_attrs: AtomicUsize::new(0),
            totals: OnceLock::new(),
            accounted: AtomicUsize::new(0),
            image_materialized: AtomicBool::new(false),
        })
    }

    pub(crate) fn attach_totals(&self, totals: Arc<crate::byte_memory::Totals>) {
        if self.totals.set(totals).is_ok() {
            self.sync_accounting();
        }
    }

    pub(crate) fn memory_bytes(&self) -> usize {
        size_of::<Self>()
            + self.projection.as_deref().map_or(0, <[u8]>::len)
            + self.start_vec.capacity() * size_of::<f32>()
            + self.index.get().map_or(0, VectorIndex::allocated_bytes)
            + self.meta_bytes.load(AOrd::Relaxed)
    }

    pub(crate) fn sync_accounting(&self) {
        let Some(totals) = self.totals.get() else {
            return;
        };
        // Sample again if another member published its footprint during the scan.
        let mut target = 0;
        let prev = self.accounted.update(AOrd::AcqRel, AOrd::Acquire, |_| {
            target = self.memory_bytes();
            target
        });
        if target != prev {
            totals.resident_delta(target.wrapping_sub(prev));
        }
    }

    #[cfg(test)]
    pub(crate) fn image_was_materialized(&self) -> bool {
        self.image_materialized.load(AOrd::Relaxed)
    }

    pub(crate) fn mark_image_materialized(&self) {
        self.image_materialized.store(true, AOrd::Relaxed);
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn start_vec(&self) -> &[f32] {
        &self.start_vec
    }

    pub(crate) fn len(&self) -> usize {
        self.live.load(AOrd::Acquire)
    }

    #[cfg(feature = "persistence")]
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn info(&self) -> VectorInfo {
        VectorInfo {
            encoding: self.enc,
            m: self.m,
            dim: self.dim,
            input: self.input_dim,
            count: self.len(),
            level: 1,
            attrs: self.attr_count.load(AOrd::Relaxed),
            uid: self.uid,
            serial: self.serial.load(AOrd::Relaxed),
        }
    }

    // Flat reads and writes need no DiskANN storage. The first transfer holds
    // the flat write guard; parallel restore creates the graph before spawning.
    fn graph(&self) -> io::Result<&VectorIndex> {
        if let Some(index) = self.index.get() {
            return Ok(index);
        }
        let index = VectorIndex::new(self.enc, self.dim, self.m, self.ef, &self.start_vec)?;
        Ok(self.index.get_or_init(|| index))
    }

    pub(super) fn link_slot(&self, slot: u32) -> io::Result<()> {
        match self.graph()? {
            VectorIndex::Float(idx) => idx.write().and_then(|w| w.link_stored(slot)),
            VectorIndex::Q8(idx) => idx.write().and_then(|w| w.link_stored(slot)),
            VectorIndex::Binary(idx) => idx.write().and_then(|w| w.link_stored(slot)),
        }
        .map_err(io::Error::other)
    }

    fn place(&self, id: u64, raw: &[u8]) -> io::Result<()> {
        let query = raw_to_encoded(self.enc, raw)?;
        self.graph()?.place(id, &query, |slot| {
            self.dim <= 1024 && self.links.offer(&self.owner, slot)
        })
    }

    fn insert_row(&self, id: u64, raw: &[u8], range: f32) -> io::Result<()> {
        let phase = self.phase.load(AOrd::Acquire);
        // A competing linker is already advancing the prefix. Insert this
        // writer's own row directly; readers alone must not starve promotion.
        if phase != LINKED && !(phase == LINKING && self.flat.is_locked_exclusive()) {
            let mut flat = self.flat.write();
            let current = self.phase.load(AOrd::Relaxed);
            if current == FLAT && flat.ids.len() < flat_limit(self.enc, self.dim) {
                // Count capacity changes here so another writer never waits for
                // the migration lock just to publish its memory usage.
                let growth = flat.push(id, raw, (self.enc == Quantization::Q8).then_some(range));
                if growth != 0 {
                    self.meta_bytes.fetch_add(growth, AOrd::Relaxed);
                }
                return Ok(());
            }
            if let Some(i) = flat.ids.len().checked_sub(1) {
                self.link_row(&mut flat, i, false)?;
            }
        }
        self.place(id, raw)
    }

    // The write guard makes moving a row atomic with respect to reads and
    // deletes. Only remove the old row after DiskANN accepts it.
    fn link_row(&self, flat: &mut Flat, i: usize, inline: bool) -> io::Result<()> {
        let width = self.enc.bytes(self.dim);
        let raw = flat.row(i, width);
        if inline {
            // A cold VLINKS needs the edges immediately. Queuing them would
            // start the write helpers just to wait for the same tiny batch.
            self.graph()?
                .insert(flat.ids[i], &raw_to_encoded(self.enc, raw)?)?;
        } else {
            self.place(flat.ids[i], raw)?;
        }
        self.phase.store(LINKING, AOrd::Release);
        self.remove_flat(flat, i);
        Ok(())
    }

    fn remove_flat(&self, flat: &mut Flat, i: usize) {
        flat.remove(i, self.enc.bytes(self.dim));
        if flat.ids.is_empty() && self.phase.load(AOrd::Relaxed) == LINKING {
            self.meta_bytes
                .fetch_sub(flat.allocated_bytes(), AOrd::Relaxed);
            *flat = Flat::default();
            self.phase.store(LINKED, AOrd::Release);
        }
    }

    fn drain_links(&self) -> io::Result<()> {
        if self.links.drain() {
            Ok(())
        } else {
            Err(io::Error::other("vector graph linking failed"))
        }
    }

    fn delete_row(&self, id: u64) -> io::Result<()> {
        if self.phase.load(AOrd::Acquire) != LINKED {
            let mut flat = self.flat.write();
            if let Some(i) = flat.position(id) {
                self.remove_flat(&mut flat, i);
                return Ok(());
            }
        }
        self.links.drain();
        self.graph()?.delete(id)
    }

    fn raw_row(&self, id: u64) -> Option<Vec<u8>> {
        self.with_row(id, <[u8]>::to_vec)
    }

    fn with_row<T>(&self, id: u64, visit: impl FnOnce(&[u8]) -> T) -> Option<T> {
        if self.phase.load(AOrd::Acquire) != LINKED {
            let flat = self.flat.read();
            if let Some(i) = flat.position(id) {
                let width = self.enc.bytes(self.dim);
                return Some(visit(flat.row(i, width)));
            }
        }
        self.index.get()?.reader()?.with_bytes(id, visit)
    }

    fn for_each_row(&self, mut visit: impl FnMut(u64, &[u8])) {
        // Keep the transfer guard until both partitions have been visited.
        let flat = (self.phase.load(AOrd::Acquire) != LINKED).then(|| self.flat.read());
        if let Some(flat) = &flat {
            let width = self.enc.bytes(self.dim);
            let rows = flat
                .blocks
                .iter()
                .flat_map(|block| block.chunks_exact(width));
            for (&id, row) in flat.ids.iter().zip(rows) {
                visit(id, row);
            }
        }
        if let Some(index) = self.index.get() {
            index.for_each_raw(visit);
        }
    }

    /// Insert or replace `member`. Strict error propagation — never ignores DiskANN errors.
    pub(crate) fn vadd(
        &self,
        member: &[u8],
        values: &[f32],
        attr: Option<&[u8]>,
    ) -> io::Result<bool> {
        check_input(self.dim, self.input_dim, values.len())?;
        self.add_encoded(member, self.encode_input(values)?, attr)
    }

    pub(crate) fn encode_add(
        &self,
        values: &[f32],
        opt: VectorAdd<'_>,
    ) -> io::Result<Embedding<'static>> {
        check_add(self.dim, self.input_dim, self.enc, self.m, values, opt)?;
        self.encode_input(values)
    }

    fn encode_input(&self, values: &[f32]) -> io::Result<Embedding<'static>> {
        self.enc
            .encode(&projection(values, self.dim, self.projection.as_deref()))
    }

    pub(crate) fn add_encoded(
        &self,
        member: &[u8],
        encoded: Embedding<'_>,
        attr: Option<&[u8]>,
    ) -> io::Result<bool> {
        self.add_with_admission(member, encoded, attr, || Ok(()), |_| {})
    }

    fn matches_row(&self, id: u64, encoded: &Embedding<'_>) -> bool {
        // Release the metadata guard before looking up the physical row.
        let Some((l2, range)) = self.id_to_member.get(&id).map(|m| (m.l2, m.range)) else {
            return false;
        };
        // BIN sign bits alone would miss a magnitude update.
        encoded.matches(l2, range, |bytes| {
            self.with_row(id, |row| row == bytes) == Some(true)
        })
    }

    // The transaction owns the table exclusively. Only an imported high ID
    // can leave fewer slots than edits. In that case compare successive
    // embeddings exactly as application does, including removes and re-adds.
    pub(crate) fn validate_tx_ids(&self, ops: &[VectorTxOp]) -> io::Result<()> {
        let mut left = u64::MAX - self.next_id.load(AOrd::Relaxed);
        if left >= ops.len() as u64 {
            return Ok(());
        }
        let mut staged = std::collections::BTreeMap::<&[u8], Option<Embedding<'_>>>::new();
        for op in ops {
            match op {
                VectorTxOp::Add { member, vector, .. } => {
                    let row = self.encode_input(vector)?;
                    let same = match staged.get(member.as_ref()) {
                        None => self
                            .member_id(member)
                            .is_some_and(|id| self.matches_row(id, &row)),
                        Some(None) => false,
                        Some(Some(old)) => {
                            row.matches(old.l2, old.range, |bytes| bytes == old.data.as_ref())
                        }
                    };
                    if !same {
                        left = left
                            .checked_sub(1)
                            .ok_or_else(|| invalid("ERR vector member ID space exhausted"))?;
                    }
                    staged.insert(member, Some(row));
                }
                VectorTxOp::Rem { member } => {
                    staged.insert(member, None);
                }
                VectorTxOp::SetAttr { .. } => {}
            }
        }
        Ok(())
    }

    // The member writer stays held through WAL admission and application.
    // Reserve the ID before logging so exhaustion cannot poison the journal.
    pub(crate) fn add_with_admission(
        &self,
        member: &[u8],
        encoded: Embedding<'_>,
        attr: Option<&[u8]>,
        admit: impl FnOnce() -> io::Result<()>,
        on_apply_error: impl FnOnce(&io::Error),
    ) -> io::Result<bool> {
        let existing = self.member_id(member);
        if let Some(old) = existing
            && self.matches_row(old, &encoded)
        {
            admit()?;
            check_injected_fault().inspect_err(on_apply_error)?;
            if let Some(attr) = attr {
                self.set_attr_by_id(old, attr);
            } else {
                self.serial.fetch_add(1, AOrd::Relaxed);
            }
            return Ok(false);
        }

        let id = self
            .next_id
            .try_update(AOrd::Relaxed, AOrd::Relaxed, |id| id.checked_add(1))
            .map_err(|_| invalid("ERR vector member ID space exhausted"))?;
        if let Err(error) = admit() {
            // Reclaim a rejected reservation only if no later writer has
            // advanced the sequence. In particular, never lose the last ID.
            let _ = self
                .next_id
                .compare_exchange(id + 1, id, AOrd::Relaxed, AOrd::Relaxed);
            return Err(error);
        }
        check_injected_fault()
            .and_then(|()| {
                let attr = VectorAdd::resolve_attr(attr.map(<[u8]>::to_vec), || {
                    existing.and_then(|old| self.attr(old).map(|a| a.clone()))
                });
                self.install_encoded(member, id, encoded, attr, existing)
            })
            .inspect_err(on_apply_error)
    }

    fn install_encoded(
        &self,
        member: &[u8],
        id: u64,
        encoded: Embedding<'_>,
        attr: Option<Vec<u8>>,
        existing: Option<u64>,
    ) -> io::Result<bool> {
        let (l2, range) = (encoded.l2, encoded.range);
        // The graph can discover a new ID as soon as the first back edge
        // is installed. Make that ID resolvable before publishing the row.
        self.id_to_member.insert(
            id,
            Member {
                name: member.into(),
                l2,
                range,
            },
        );
        if let Some(a) = attr {
            self.put_attr(id, a);
        }
        if let Some(old) = existing {
            if !self.replace_flat(member, old, id, &encoded.data, range) {
                // Keep the previous row pinned until publication, then use
                // the normal link barrier before retiring its slot.
                let _change = self.revisions.write();
                if let Err(err) = self.place(id, &encoded.data) {
                    self.remove_metadata(id);
                    return Err(err);
                }
                self.publish_member(member, id);
                self.delete_row(old)?;
            }
            self.remove_metadata(old);
        } else {
            if let Err(err) = self.insert_row(id, &encoded.data, range) {
                self.remove_metadata(id);
                return Err(err);
            }
            self.meta_bytes
                .fetch_add(member_bytes(member), AOrd::Relaxed);
            self.publish_member(member, id);
        }
        self.serial.fetch_add(1, AOrd::Relaxed);
        self.sync_accounting();
        Ok(existing.is_none())
    }

    fn replace_flat(&self, member: &[u8], old: u64, id: u64, raw: &[u8], range: f32) -> bool {
        if self.phase.load(AOrd::Acquire) == LINKED {
            return false;
        }
        let _change = self.revisions.write();
        // Checkpoints pin the name before reading its row. Keep that order
        // and replace the row in the existing allocation under both guards.
        let mut names = self.stripe(member).ids.get().unwrap().write();
        let mut flat = self.flat.write();
        let Some(i) = flat.position(old) else {
            return false;
        };
        flat.replace(i, id, raw, range);
        *names.get_mut(member).unwrap() = id;
        true
    }

    fn remove_metadata(&self, id: u64) {
        self.id_to_member.remove(&id);
        self.remove_attr(id);
    }

    fn attr(&self, id: u64) -> Option<dashmap::mapref::one::Ref<'_, u64, Vec<u8>>> {
        LazyLock::get(&self.attrs)?.get(&id)
    }

    // Vector chunks use length zero for absence. The canonical image can
    // distinguish an imported empty attribute without changing the WAL format.
    #[cfg(feature = "persistence")]
    pub(crate) fn needs_logical_checkpoint(&self) -> bool {
        self.empty_attrs.load(AOrd::Relaxed) != 0
    }

    fn put_attr(&self, id: u64, attr: Vec<u8>) {
        #[cfg(feature = "persistence")]
        if attr.is_empty() {
            self.empty_attrs.fetch_add(1, AOrd::Relaxed);
        }
        let size = attr.len() + 32;
        let previous = match self.attrs.insert(id, attr) {
            Some(old) => {
                #[cfg(feature = "persistence")]
                if old.is_empty() {
                    self.empty_attrs.fetch_sub(1, AOrd::Relaxed);
                }
                old.len() + 32
            }
            None => {
                self.attr_count.fetch_add(1, AOrd::Relaxed);
                0
            }
        };
        self.meta_bytes
            .fetch_add(size.wrapping_sub(previous), AOrd::Relaxed);
    }

    fn remove_attr(&self, id: u64) {
        if let Some(attrs) = LazyLock::get(&self.attrs)
            && let Some((_, old)) = attrs.remove(&id)
        {
            #[cfg(feature = "persistence")]
            if old.is_empty() {
                self.empty_attrs.fetch_sub(1, AOrd::Relaxed);
            }
            self.attr_count.fetch_sub(1, AOrd::Relaxed);
            self.meta_bytes.fetch_sub(old.len() + 32, AOrd::Relaxed);
        }
    }

    /// Delete `member`. Strict error propagation — never ignores `inplace_delete` errors.
    pub(crate) fn vrem(&self, member: &[u8]) -> io::Result<bool> {
        check_injected_fault()?;
        let Some(names) = self.stripe(member).ids.get() else {
            return Ok(false);
        };
        let _change = self.revisions.write();
        let mut ids = names.write();
        let Some(&id) = ids.get(member) else {
            return Ok(false);
        };
        self.delete_row(id)?;
        ids.remove(member);
        self.live.fetch_sub(1, AOrd::Release);
        drop(ids);
        self.remove_metadata(id);
        self.meta_bytes
            .fetch_sub(member_bytes(member), AOrd::Relaxed);
        self.serial.fetch_add(1, AOrd::Relaxed);
        self.sync_accounting();
        Ok(true)
    }

    pub(crate) fn vsetattr(&self, member: &[u8], attr: &[u8]) -> io::Result<bool> {
        check_injected_fault()?;
        let Some(id) = self.member_id(member) else {
            return Ok(false);
        };
        self.set_attr_by_id(id, attr);
        Ok(true)
    }

    fn set_attr_by_id(&self, id: u64, attr: &[u8]) {
        if attr.is_empty() {
            self.remove_attr(id);
        } else {
            self.put_attr(id, attr.to_vec());
        }
        self.serial.fetch_add(1, AOrd::Relaxed);
        self.sync_accounting();
    }

    pub(crate) fn apply_tx_ops(&self, ops: &[VectorTxOp]) -> io::Result<()> {
        for op in ops {
            match op {
                VectorTxOp::Add {
                    member,
                    vector,
                    attr,
                } => {
                    let _ = self.vadd(member, vector, attr.as_deref())?;
                }
                VectorTxOp::Rem { member } => {
                    let _ = self.vrem(member)?;
                }
                VectorTxOp::SetAttr { member, attr } => {
                    let _ = self.vsetattr(member, attr)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn vgetattr(&self, member: &[u8]) -> Option<Vec<u8>> {
        let ids = self.stripe(member).ids.get()?.read();
        let id = *ids.get(member)?;
        self.attr(id).map(|a| a.clone())
    }

    pub(crate) fn has_attr(&self, member: &[u8]) -> bool {
        self.member_id(member)
            .is_some_and(|id| self.attr(id).is_some())
    }

    pub(crate) fn vismember(&self, member: &[u8]) -> bool {
        self.member_id(member).is_some()
    }

    pub(crate) fn vemb_raw(&self, member: &[u8]) -> io::Result<Option<VectorRaw>> {
        let Some(names) = self.stripe(member).ids.get() else {
            return Ok(None);
        };
        let ids = names.read();
        let Some(&id) = ids.get(member) else {
            return Ok(None);
        };
        let Some(data) = self.raw_row(id) else {
            return Ok(None);
        };
        let (norm, range) = self
            .id_to_member
            .get(&id)
            .map(|r| (r.l2, r.range))
            .unwrap_or((1.0, 0.0));
        Ok(Some(VectorRaw {
            encoding: self.enc,
            data,
            norm,
            range,
        }))
    }

    pub(crate) fn vemb(&self, member: &[u8]) -> io::Result<Option<Vec<f32>>> {
        Ok(self.vemb_raw(member)?.map(|r| r.decode(self.dim)))
    }

    // Pin the directories only while selecting names. Returned rows own their bytes.
    pub(crate) fn with_members<R>(&self, visit: impl FnOnce(Vec<&[u8]>) -> R) -> R {
        let guards = self.read_directories();
        visit(member_names(&guards, self.len()))
    }

    pub(crate) fn vrange(&self, start: &[u8], end: &[u8], count: i64) -> io::Result<Vec<Vec<u8>>> {
        self.with_members(|names| filter_range(names, start, end, count))
    }

    pub(crate) fn vrandmember(&self, count: i64) -> io::Result<Vec<Vec<u8>>> {
        if count == 0 {
            return Ok(Vec::new());
        }
        if count == 1 || count == -1 {
            // Pin removals so the sampled rank stays reachable. An insert can
            // only grow the directories. Release each stripe before the next.
            let _view = self.revisions.read();
            let len = self.len();
            let mut rank =
                ((u128::from(RandomState::new().hash_one(len)) * len as u128) >> 64) as usize;
            for directory in self.directories() {
                let ids = directory.read();
                if let Some(name) = take_rank(&ids, &mut rank) {
                    return Ok(vec![copy_sample(name, &mut sample_budget(1)?)?]);
                }
            }
            return Ok(Vec::new());
        }
        // Reject oversized replies before allocating a full name directory.
        // A concurrent insert can grow the view, so sample_by checks its actual size.
        let (amount, _) = sample_limits(self.len(), count)?;
        if amount == 0 {
            return Ok(Vec::new());
        }
        let guards = self.read_directories();
        let len = guards.iter().map(|ids| ids.len()).sum();
        // With replacement, resolve a few random ranks directly in the pinned
        // directories. Even a run of draws from the widest stripe should
        // visit at most as many entries as collecting the full table.
        if count < 0
            && guards
                .iter()
                .all(|ids| ids.len().saturating_mul(amount) <= len)
        {
            return sample_by(len, count, |_, mut rank| {
                guards
                    .iter()
                    .find_map(|ids| take_rank(ids, &mut rank))
                    .ok_or_else(super::corrupt)
            });
        }
        sample_members(member_names(&guards, len), count)
    }

    fn scoring_embedding<'a>(&self, id: u64, raw: &'a [u8]) -> Embedding<'a> {
        // FP32 is already normalized and binary distance only needs the bits.
        let (l2, range) = if self.enc == Quantization::Q8 {
            self.id_to_member
                .get(&id)
                .map(|r| (r.l2, r.range))
                .unwrap_or((1.0, 0.0))
        } else {
            (1.0, 0.0)
        };
        Embedding {
            data: Cow::Borrowed(raw),
            l2,
            range,
        }
    }

    // The first exact search has already selected a bounded neighborhood.
    // Every pair in this tiny graph fits the degree budget. Install it once
    // instead of searching, pruning and patching reciprocal edges per row.
    fn seed_graph(&self, flat: &mut Flat, id: u64, seed: &[u64]) -> io::Result<()> {
        let Some(first) = flat.position(id) else {
            return Ok(());
        };
        let mut rows: Vec<_> = std::iter::once(first)
            .chain(seed.iter().filter_map(|&other| flat.position(other)))
            .collect();
        // Concurrent replacements can make two search hits resolve to
        // the same live row. Remove each slot once, in descending order.
        rows.sort_unstable();
        rows.dedup();
        let index = VectorIndex::new(self.enc, self.dim, self.m, self.ef, &self.start_vec)?;
        let width = self.enc.bytes(self.dim);
        // Slot zero is the hidden entry point. Swap each slot out of its
        // own list to produce both directions without self-edges.
        let mut links: Vec<u32> = (1..=rows.len() as u32).collect();
        index.restore_graph_node_raw(0, None, &[], &links)?;
        for (offset, &i) in rows.iter().enumerate() {
            let slot = links[offset];
            links[offset] = 0;
            index.restore_graph_node_raw(slot, Some(flat.ids[i]), flat.row(i, width), &links)?;
            links[offset] = slot;
        }
        index.finish_restore(links.len() as u32 + 1);
        // Keep both partitions intact on any construction error.
        self.index
            .set(index)
            .map_err(|_| io::Error::other("graph already initialized"))?;
        self.phase.store(LINKING, AOrd::Release);

        for i in rows.into_iter().rev() {
            self.remove_flat(flat, i);
        }
        Ok(())
    }

    pub(crate) fn vlinks(&self, member: &[u8]) -> io::Result<Option<VectorNeighbors>> {
        let _view = self.revisions.read();
        let Some(id) = self.member_id(member) else {
            return Ok(None);
        };
        // A singleton has no edges. Leave flat storage intact.
        if self.len() == 1 {
            return Ok(Some(vec![Vec::new()]));
        }
        let Some(raw_a) = self.vemb_raw(member)? else {
            return Ok(None);
        };
        let emb_a = Embedding {
            data: Cow::Borrowed(&raw_a.data),
            l2: raw_a.norm,
            range: raw_a.range,
        };
        // Seed a cold graph with the requested row's nearest neighbors.
        // Subsequent requests move just their own row. Report only real
        // DiskANN edges, never the seed candidates themselves.
        if self.phase.load(AOrd::Acquire) != LINKED {
            let mut seed = Vec::new();
            if self.phase.load(AOrd::Acquire) == FLAT {
                let degree = self.m.min(VectorIndex::MAX_DEGREE);
                let opts = VectorSearch {
                    count: degree + 1,
                    truth: true,
                    ..Default::default()
                };
                for hit in self.search_rows(VectorQuery::Element(member), &opts)? {
                    if let Some(other) = self.member_id(&hit.member)
                        && other != id
                    {
                        seed.push(other);
                        if seed.len() == degree {
                            break;
                        }
                    }
                }
            }
            let mut flat = self.flat.write();
            if self.phase.load(AOrd::Relaxed) == FLAT && self.index.get().is_none() {
                self.seed_graph(&mut flat, id, &seed)?;
            } else if let Some(i) = flat.position(id) {
                self.link_row(&mut flat, i, true)?;
            }
            drop(flat);
            self.sync_accounting();
        }
        self.drain_links()?;
        let Some(index) = self.index.get() else {
            return Ok(None);
        };
        let nbr_ids = index.neighbor_ext_ids(id)?;
        let mut layer = Vec::with_capacity(nbr_ids.len());
        for nb_id in nbr_ids {
            if let Some(nb_name) = self.id_to_member.get(&nb_id).map(|r| r.name.to_vec())
                && let Some(nb_raw) = index.get_raw_bytes(nb_id)
            {
                let emb_b = self.scoring_embedding(nb_id, &nb_raw);
                // VLINKS exposes the single-precision similarity.
                let sim = f64::from(similarity(self.enc.distance(self.dim, &emb_a, &emb_b)) as f32);
                layer.push((nb_name, sim));
            }
        }
        Ok(Some(vec![layer]))
    }

    pub(crate) fn vsearch(
        &self,
        query: VectorQuery<'_>,
        opt: &VectorSearch<'_>,
    ) -> io::Result<Vec<VectorHit>> {
        let _view = self.revisions.read();
        self.search_rows(query, opt)
    }

    fn search_rows(
        &self,
        query: VectorQuery<'_>,
        opt: &VectorSearch<'_>,
    ) -> io::Result<Vec<VectorHit>> {
        let query = super::PreparedQuery::new(
            query,
            self.dim,
            self.input_dim,
            self.enc,
            self.projection.as_deref(),
            |name| Ok(self.vemb_raw(name)?.map(VectorRaw::into_embedding)),
        )?;
        self.search_prepared(&query, opt, None, &[])
    }

    pub(crate) fn vsearch_overlay<'a>(
        &self,
        query: &super::PreparedQuery<'_>,
        opt: &VectorSearch<'_>,
        attrs: &StagedAttrs,
        visible: usize,
        touched: impl Iterator<Item = &'a Arc<[u8]>>,
    ) -> io::Result<Vec<VectorHit>> {
        let _view = self.revisions.read();
        let mut hidden = smallvec::SmallVec::<[u64; 8]>::new();
        if self.len() != visible {
            hidden.extend(touched.filter_map(|member| self.member_id(member)));
            hidden.sort_unstable();
        }
        self.search_prepared(query, opt, Some(attrs), &hidden)
    }

    fn search_prepared(
        &self,
        query: &super::PreparedQuery<'_>,
        opt: &VectorSearch<'_>,
        attrs: Option<&StagedAttrs>,
        hidden: &[u64],
    ) -> io::Result<Vec<VectorHit>> {
        let matches = |id: &u64, filter: &super::VectorFilter| {
            if let Some(attrs) = attrs
                && let Some(member) = self.id_to_member.get(id)
                && let Some(attr) = attrs.get(member.name.as_ref())
            {
                return attr.as_deref().is_some_and(|a| filter.matches(a));
            }
            self.attr(*id).is_some_and(|a| filter.matches(a.as_slice()))
        };
        let q_emb = &query.embedding;
        let len = self.len();
        if opt.count == 0 || len == 0 {
            return Ok(Vec::new());
        }

        let tie_query = query.tie;
        let (k, l_search) = query.limits(opt);
        let graph_hits = |reader: &VectorReader<'_>, q: &EncodedVec| {
            if opt.filter.is_none() && hidden.is_empty() {
                return reader.search_ann(q, k, l_search, None);
            }
            let visible = |id: &u64| {
                hidden.binary_search(id).is_err() && opt.filter.is_none_or(|f| matches(id, f))
            };
            reader.search_ann(q, k, l_search, Some(&visible))
        };
        if opt.truth
            || self.phase.load(AOrd::Acquire) != LINKED
            || opt.count >= len
            || !self.links.drain()
        {
            // Exact scans and the flat part of a migration share one top-k heap.
            let mut heap: BinaryHeap<Candidate> = BinaryHeap::with_capacity(k.min(len));
            let mut consider =
                |id, rank, dist| Candidate::offer(&mut heap, k, opt, id, rank, dist, hidden);
            let block = (opt.filter.is_none() && self.phase.load(AOrd::Acquire) != LINKED)
                .then(|| self.flat.read());
            // Match DiskANN's Q8 cosine selection while all rows are flat.
            // Mixed scans must use one metric across both partitions.
            let cosine = self.enc == Quantization::Q8
                && !opt.truth
                && opt.count < len
                && block.is_some()
                && self.phase.load(AOrd::Relaxed) == FLAT;
            if let Some(flat) = block {
                if self.enc == Quantization::Float {
                    let mut i = 0;
                    super::encoding::scan_float(&q_emb.data, &flat.blocks, |dist| {
                        consider(flat.ids[i], dist, dist);
                        i += 1;
                    });
                } else {
                    flat.scan_quantized(self.enc, self.dim, q_emb, |id, rank, dist, _| {
                        consider(id, if cosine { rank } else { dist }, dist);
                    });
                }
                // Keep the guard until both partitions have been searched.
                // A concurrent transfer must not hide or duplicate a row.
                if self.phase.load(AOrd::Relaxed) != FLAT {
                    let mut score = |id, raw: &[u8]| {
                        let row = self.scoring_embedding(id, raw);
                        let dist = self.enc.distance(self.dim, q_emb, &row);
                        consider(id, dist, dist);
                    };
                    if !opt.truth
                        && len.saturating_sub(flat.ids.len()) > l_search
                        && self.links.drain()
                    {
                        let q = raw_to_encoded(self.enc, &q_emb.data)?;
                        let index = self.graph()?;
                        let reader = index
                            .reader()
                            .ok_or_else(|| io::Error::other("vector read failed"))?;
                        // Only rescore graph candidates in the stored metric. Keep the
                        // extra BIN candidates until ties across both sides are resolved.
                        for (id, _) in graph_hits(&reader, &q)? {
                            reader.with_bytes(id, |raw| score(id, raw));
                        }
                    } else {
                        self.graph()?.for_each_raw(score);
                    }
                }
            } else {
                self.for_each_row(|id, raw| {
                    if opt.filter.is_some_and(|f| !matches(&id, f)) {
                        return;
                    }
                    let cand = self.scoring_embedding(id, raw);
                    let dist = self.enc.distance(self.dim, q_emb, &cand);
                    consider(id, dist, dist);
                });
            }
            let mut res = if cosine {
                let mut rows = heap.into_vec();
                rows.sort_unstable_by(|a, b| a.dist.total_cmp(&b.dist));
                rows
            } else {
                heap.into_sorted_vec()
            };
            if let Some(values) = tie_query {
                rank_boundary(
                    &mut res,
                    opt.count,
                    |c| c.dist,
                    |c| {
                        self.with_row(c.id, |bits| query.mismatch(values, bits))
                            .unwrap_or(u32::MAX)
                    },
                );
                res.truncate(opt.count);
            }
            return Ok(res
                .into_iter()
                .filter_map(|Candidate { dist, id, .. }| {
                    let member = self.id_to_member.get(&id)?.name.to_vec();
                    let attr = opt
                        .attributes
                        .then(|| self.attr(id).map(|a| a.clone()))
                        .flatten();
                    Some(VectorHit {
                        member,
                        score: similarity(dist),
                        attr,
                    })
                })
                .collect());
        }

        let q_enc = raw_to_encoded(self.enc, &q_emb.data)?;
        let reader = self
            .graph()?
            .reader()
            .ok_or_else(|| io::Error::other("vector read failed"))?;
        let mut raw_hits = graph_hits(&reader, &q_enc)?;

        if let Some(values) = tie_query {
            rank_boundary(
                &mut raw_hits,
                opt.count,
                |h| h.1,
                |&(id, _)| {
                    reader
                        .with_bytes(id, |bits| query.mismatch(values, bits))
                        .unwrap_or(u32::MAX)
                },
            );
        }
        raw_hits.truncate(opt.count);
        let mut hits = Vec::with_capacity(raw_hits.len());
        for (id, dist) in raw_hits {
            let (member, distance) = if self.enc == Quantization::Binary {
                // The graph already returned the exact Hamming count.
                let distance = binary_distance(dist, self.dim);
                if opt.excludes(distance) {
                    continue;
                }
                let Some(member) = self.id_to_member.get(&id) else {
                    continue;
                };
                (member.name.to_vec(), distance)
            } else {
                let Some((member, l2, range)) = self
                    .id_to_member
                    .get(&id)
                    .map(|r| (r.name.to_vec(), r.l2, r.range))
                else {
                    continue;
                };
                let distance = reader
                    .with_bytes(id, |raw| {
                        let row = Embedding {
                            data: Cow::Borrowed(raw),
                            l2,
                            range,
                        };
                        self.enc.distance(self.dim, q_emb, &row)
                    })
                    .unwrap_or(dist);
                if opt.excludes(distance) {
                    continue;
                }
                (member, distance)
            };
            let attr = opt
                .attributes
                .then(|| self.attr(id).map(|a| a.clone()))
                .flatten();
            hits.push(VectorHit {
                member,
                score: similarity(distance),
                attr,
            });
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        Ok(hits)
    }

    /// COPY, transactions and RDB all see the same lossless logical image.
    /// Called under writers(), so references to member names remain stable.
    pub(crate) fn encode_canonical(&self) -> Vec<u8> {
        self.mark_image_materialized();
        let guards = self.read_directories();
        let mut rows: Vec<_> = guards.iter().flat_map(|ids| ids.iter()).collect();
        rows.sort_unstable_by_key(|(name, _)| *name);
        let cfg = super::image::Config {
            dim: self.dim,
            input_dim: if self.input_dim == self.dim && self.projection.is_none() {
                0
            } else {
                self.input_dim
            },
            enc: self.enc,
            m: self.m,
            uid: self.uid,
            serial: self.serial.load(AOrd::Relaxed),
            attrs: self.attr_count.load(AOrd::Relaxed),
        };
        let mut image =
            super::image::LogicalImage::new(cfg, rows.len(), self.ef, self.projection.as_deref())
                .expect("bounded vector count");
        for (name, &id) in rows {
            let meta = self.id_to_member.get(&id).expect("published vector");
            let attr = self.attr(id);
            self.with_row(id, |raw| {
                let embedding = Embedding {
                    data: Cow::Borrowed(raw),
                    l2: meta.l2,
                    range: meta.range,
                };
                image.push(id, name, attr.as_deref().map(Vec::as_slice), &embedding)
            })
            .expect("published vector bytes")
            .expect("bounded member and attribute");
        }
        image.finish()
    }

    pub(crate) fn decode_canonical(bytes: &[u8]) -> io::Result<Arc<Self>> {
        Self::from_logical_view(&super::image::View::open(bytes)?)
    }

    pub(super) fn from_logical_view(view: &super::image::View<'_>) -> io::Result<Arc<Self>> {
        let c = view.config;
        let ef = view.ef;
        let seed = c.enc.decode(c.dim, &view.row(0)?.embedding);
        let nv = Self::from_seed(
            c.dim,
            c.input_dim,
            c.m,
            ef,
            c.enc,
            &seed,
            view.projection.map(Arc::from),
        )?;
        let mut max_id = 0;
        for i in 0..view.count {
            let row = view.row(i)?;
            let id = view.node_id(i)?;
            if id == 0 || id == u64::MAX || nv.id_to_member.contains_key(&id) {
                return Err(super::corrupt());
            }
            max_id = max_id.max(id);
            if nv.vismember(row.member) {
                return Err(super::corrupt());
            }
            // A snapshot describes stored state. An empty attribute here is
            // present, unlike an empty SETATTR argument which clears it.
            nv.install_encoded(
                row.member,
                id,
                row.embedding,
                row.attr.map(<[u8]>::to_vec),
                None,
            )?;
        }
        nv.next_id.store(max_id + 1, AOrd::Relaxed);
        nv.serial.store(c.serial, AOrd::Relaxed);
        Ok(nv)
    }

    /// Stream logical rows into Checkpoint chunks (zero full-set copy) and emit `.nzgr` sidecar.
    #[cfg(feature = "persistence")]
    pub(crate) fn stream_checkpoint_chunks(
        &self,
        key: &[u8],
        dir: &Path,
        snapshot_id: u64,
        mut emit: impl FnMut(u8, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        const CHUNK_TARGET: usize = 256 * 1024;
        let mut buf = Vec::with_capacity(CHUNK_TARGET + 4096);
        let mut digest = crc32fast::Hasher::new();
        // Iterate by member, not by graph slot: an overwrite never produces
        // two logical rows, even when it moves to another slot during export.
        for ids in self.directories() {
            for (member, &id) in ids.read().iter() {
                let raw = self
                    .raw_row(id)
                    .ok_or_else(|| io::Error::other("missing vector during checkpoint"))?;
                let (l2, range) = self
                    .id_to_member
                    .get(&id)
                    .map(|r| (r.l2, r.range))
                    .ok_or_else(|| io::Error::other("missing vector scale"))?;
                let attr = self.attr(id);
                let attr_slice = attr.as_deref().map(Vec::as_slice).unwrap_or(&[]);
                buf.extend_from_slice(&id.to_le_bytes());
                buf.extend_from_slice(&l2.to_le_bytes());
                buf.extend_from_slice(&range.to_le_bytes());
                buf.extend_from_slice(&(member.len() as u32).to_le_bytes());
                buf.extend_from_slice(member);
                buf.extend_from_slice(&(raw.len() as u32).to_le_bytes());
                buf.extend_from_slice(&raw);
                buf.extend_from_slice(&(attr_slice.len() as u32).to_le_bytes());
                buf.extend_from_slice(attr_slice);
                drop(attr);
                if buf.len() >= CHUNK_TARGET {
                    digest.update(&buf);
                    emit(1, &buf)?;
                    buf.clear();
                }
            }
        }
        if !buf.is_empty() {
            digest.update(&buf);
            emit(1, &buf)?;
        }

        // A checkpoint must not build a graph just to cache it. Logical
        // chunks already contain every flat row, including its external ID.
        if self.phase.load(AOrd::Acquire) != LINKED {
            return emit(3, &[]);
        }
        // Write optional discardable `.nzgr` sidecar graph snapshot
        let nzgr_name = nzgr_filename(snapshot_id, key);
        let nzgr_path = dir.join(&nzgr_name);
        let mut meta = Vec::new();
        if self
            .write_nzgr_sidecar(&nzgr_path, digest.finalize())
            .is_ok()
        {
            meta.extend_from_slice(nzgr_name.as_bytes());
        }
        // Kind 3: finish marker carrying optional `.nzgr` sidecar filename
        emit(3, &meta)
    }

    #[cfg(feature = "persistence")]
    fn write_nzgr_sidecar(&self, path: &Path, logical_crc: u32) -> io::Result<()> {
        self.drain_links()?;
        let tmp = path.with_extension("nzgr.tmp");
        let file = std::fs::File::create(&tmp)?;
        let mut w = io::BufWriter::with_capacity(256 * 1024, file);
        let mut hash = crc32fast::Hasher::new();
        let mut bytes = Vec::with_capacity(512);
        bytes.extend_from_slice(NZGR_MAGIC);
        bytes.extend_from_slice(&logical_crc.to_le_bytes());
        self.graph()?.export_graph_nodes(|internal, ext, links| {
            bytes.extend_from_slice(&internal.to_le_bytes());
            bytes.extend_from_slice(&ext.unwrap_or(0).to_le_bytes());
            bytes.extend_from_slice(&(links.len() as u32).to_le_bytes());
            for link in links {
                bytes.extend_from_slice(&link.to_le_bytes());
            }
            hash.update(&bytes);
            w.write_all(&bytes)?;
            bytes.clear();
            Ok(())
        })?;
        w.write_all(&hash.finalize().to_le_bytes())?;
        w.flush()?;
        let file = w.into_inner().map_err(io::IntoInnerError::into_error)?;
        file.sync_data()?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

impl Drop for NativeVector {
    fn drop(&mut self) {
        if let Some(totals) = self.totals.get() {
            let prev = self.accounted.swap(0, AOrd::AcqRel);
            if prev != 0 {
                totals.resident_delta(prev.wrapping_neg());
            }
        }
    }
}

#[cfg(feature = "persistence")]
fn nzgr_filename(snapshot_id: u64, key: &[u8]) -> String {
    let h = xxhash_rust::xxh3::xxh3_64(key);
    format!("vector-graph-{snapshot_id}-{h:016x}.nzgr")
}

#[cfg(feature = "persistence")]
type PendingRow = (u64, f32, f32, Vec<u8>, Option<Vec<u8>>);

/// Logical rows own all vector data. Keep fixed-width bytes contiguous so a
/// large restore does not strand a million small allocations in the allocator.
#[cfg(feature = "persistence")]
pub(crate) struct PendingVectorRestore {
    dim: usize,
    input_dim: usize,
    m: usize,
    ef: usize,
    enc: Quantization,
    start_vec: Vec<f32>,
    pub(crate) projection: Option<Arc<[u8]>>,
    pub(crate) deadline: Option<std::time::Instant>,
    pub(crate) no_evict: bool,
    /// Compact logical metadata & raw compressed vectors (used for metadata + fallback rebuild).
    rows: Vec<PendingRow>,
    raw: Vec<u8>,
    digest: crc32fast::Hasher,
}

#[cfg(feature = "persistence")]
impl PendingVectorRestore {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        dim: usize,
        input_dim: usize,
        m: usize,
        ef: usize,
        enc: Quantization,
        start_vec: &[u8],
        projection: &[u8],
        deadline: Option<std::time::Instant>,
        no_evict: bool,
    ) -> io::Result<Self> {
        if start_vec.len() != dim * 4 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid start_vec length",
            ));
        }
        super::image::validate_projection(dim, input_dim, projection)?;
        let sv = start_vec
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| f32::from_le_bytes(c))
            .collect();
        Ok(Self {
            dim,
            input_dim: if input_dim == 0 { dim } else { input_dim },
            m,
            ef,
            enc,
            start_vec: sv,
            projection: (!projection.is_empty()).then(|| Arc::from(projection)),
            deadline,
            no_evict,
            rows: Vec::new(),
            raw: Vec::new(),
            digest: crc32fast::Hasher::new(),
        })
    }

    pub(crate) fn push_logical_chunk(&mut self, data: &[u8]) -> io::Result<()> {
        self.digest.update(data);
        let mut pos = 0;
        while pos < data.len() {
            if pos + 20 > data.len() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "chunk eof"));
            }
            let id = u64::from_le_bytes(data[pos..pos + 8].try_into().unwrap());
            let l2 = f32::from_le_bytes(data[pos + 8..pos + 12].try_into().unwrap());
            let range = f32::from_le_bytes(data[pos + 12..pos + 16].try_into().unwrap());
            let mlen = u32::from_le_bytes(data[pos + 16..pos + 20].try_into().unwrap()) as usize;
            pos += 20;
            if pos + mlen + 4 > data.len() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "chunk member"));
            }
            let member = data[pos..pos + mlen].to_vec();
            pos += mlen;
            let rlen = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            if pos + rlen + 4 > data.len() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "chunk raw"));
            }
            if rlen != self.enc.bytes(self.dim) || id == 0 || id == u64::MAX {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid vector record",
                ));
            }
            self.raw.extend_from_slice(&data[pos..pos + rlen]);
            pos += rlen;
            let alen = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            if pos + alen > data.len() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "chunk attr"));
            }
            let attr = (alen > 0).then(|| data[pos..pos + alen].to_vec());
            pos += alen;
            self.rows.push((id, l2, range, member, attr));
        }
        Ok(())
    }

    pub(crate) fn finish(
        self,
        meta: &[u8],
        dir: Option<&Path>,
    ) -> io::Result<(Arc<NativeVector>, bool)> {
        let loaded = std::str::from_utf8(meta)
            .ok()
            .filter(|name| {
                name.starts_with("vector-graph-")
                    && name.ends_with(".nzgr")
                    && Path::new(name).file_name() == Some(name.as_ref())
            })
            .and_then(|name| self.try_load_nzgr(&dir?.join(name)).ok());
        let used = loaded.is_some();
        let nv = if let Some(nv) = loaded {
            nv
        } else if meta.is_empty() && self.rows.len() <= flat_limit(self.enc, self.dim) {
            let nv = self.empty_index()?;
            let width = self.enc.bytes(self.dim);
            let mut flat = Flat::default();
            for (row, raw) in self.rows.iter().zip(self.raw.chunks_exact(width)) {
                flat.push(row.0, raw, (self.enc == Quantization::Q8).then_some(row.2));
            }
            nv.meta_bytes
                .fetch_add(flat.allocated_bytes(), AOrd::Relaxed);
            *nv.flat.write() = flat;
            nv.phase.store(FLAT, AOrd::Relaxed);
            nv
        } else {
            let nv = self.empty_index()?;
            let index = nv.graph()?;
            crate::native::ann::build_rows(self.rows.len(), |i| {
                index.insert(self.rows[i].0, &raw_to_encoded(self.enc, self.bytes(i))?)?;
                Ok(())
            })?;
            nv
        };
        drop(self.raw);
        let mut max_id = 0;
        for (id, l2, range, member, attr) in self.rows {
            max_id = max_id.max(id);
            nv.meta_bytes
                .fetch_add(member_bytes(&member), AOrd::Relaxed);
            if !nv.publish_member(&member, id)
                || nv
                    .id_to_member
                    .insert(
                        id,
                        Member {
                            name: member.into_boxed_slice(),
                            l2,
                            range,
                        },
                    )
                    .is_some()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "duplicate checkpoint vector",
                ));
            }
            if let Some(a) = attr {
                nv.put_attr(id, a);
            }
        }
        nv.next_id.store(max_id + 1, AOrd::Relaxed);
        nv.sync_accounting();
        Ok((nv, used))
    }

    fn bytes(&self, i: usize) -> &[u8] {
        let width = self.enc.bytes(self.dim);
        &self.raw[i * width..(i + 1) * width]
    }

    fn empty_index(&self) -> io::Result<Arc<NativeVector>> {
        NativeVector::new(
            self.dim,
            self.input_dim,
            self.m,
            self.ef,
            self.enc,
            &self.start_vec,
            self.projection.clone(),
        )
    }

    // Validate before installing any node. The second pass remaps sparse
    // physical slots to dense IDs and prunes edges to concurrently deleted rows.
    fn try_load_nzgr(&self, path: &Path) -> io::Result<Arc<NativeVector>> {
        use std::io::Seek;
        let mut file = io::BufReader::with_capacity(256 * 1024, std::fs::File::open(path)?);
        let len = file.get_ref().metadata()?.len();
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "invalid vector graph");
        type Visit<'a> = dyn FnMut(usize, u64, &[u8]) -> io::Result<()> + 'a;
        let mut scan = |visit: &mut Visit<'_>| -> io::Result<()> {
            file.rewind()?;
            let mut hash = crc32fast::Hasher::new();
            let mut header = [0; 12];
            file.read_exact(&mut header)?;
            if &header[..8] != NZGR_MAGIC
                || header[8..] != self.digest.clone().finalize().to_le_bytes()
            {
                return Err(bad());
            }
            hash.update(&header);
            let mut left = len.checked_sub(16).ok_or_else(bad)?;
            let mut buf = Vec::new();
            while left > 0 {
                let mut h = [0; 16];
                file.read_exact(&mut h)?;
                let slot = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
                let id = u64::from_le_bytes(h[4..12].try_into().unwrap());
                let degree = u32::from_le_bytes(h[12..].try_into().unwrap()) as usize;
                if slot >= ann::CAPACITY || degree > 4096 || (slot == 0) != (id == 0) {
                    return Err(bad());
                }
                left = left.checked_sub(16 + degree as u64 * 4).ok_or_else(bad)?;
                buf.resize(degree * 4, 0);
                file.read_exact(&mut buf)?;
                hash.update(&h);
                hash.update(&buf);
                visit(slot, id, &buf)?;
            }
            let mut crc = [0; 4];
            file.read_exact(&mut crc)?;
            if hash.finalize() != u32::from_le_bytes(crc) {
                return Err(bad());
            }
            Ok(())
        };
        let mut pending: std::collections::HashMap<_, _> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| (row.0, i))
            .collect();
        // Slot numbers come from the optional graph, before its checksum is
        // known. Bound the remap by live rows, even after heavy deletion.
        let slot_limit = self.rows.len().saturating_mul(4).max(4096);
        let mut slots = Vec::new();
        let mut next = 1u32;
        scan(&mut |slot, id, _| {
            if slot >= slot_limit {
                return Err(bad());
            }
            if slot >= slots.len() {
                slots.resize(slot + 1, None);
            }
            if slots[slot].is_some() {
                return Err(bad());
            }
            if id == 0 {
                slots[slot] = Some((0, 0));
            } else if let Some(i) = pending.remove(&id) {
                slots[slot] = Some((next, i));
                next += 1;
            }
            Ok(())
        })?;
        if !matches!(slots.first(), Some(Some((0, _)))) || pending.len() > self.rows.len() / 20 {
            return Err(bad());
        }
        let nv = self.empty_index()?;
        let index = nv.graph()?;
        let mut links = Vec::new();
        scan(&mut |slot, id, bytes| {
            let Some(&(node, i)) = slots.get(slot).and_then(Option::as_ref) else {
                return Ok(());
            };
            links.clear();
            links.extend(bytes.as_chunks::<4>().0.iter().filter_map(|&b| {
                slots
                    .get(u32::from_le_bytes(b) as usize)?
                    .map(|(target, _)| target)
            }));
            if id != 0 && self.rows[i].0 != id {
                return Err(bad());
            }
            // DiskANN initializes its start point from the logical header.
            let raw = if id == 0 { &[][..] } else { self.bytes(i) };
            index.restore_graph_node_raw(node, (id != 0).then_some(id), raw, &links)
        })?;
        index.finish_restore(next);
        for (id, i) in pending {
            index.insert(id, &raw_to_encoded(self.enc, self.bytes(i))?)?;
        }
        Ok(nv)
    }
}

fn raw_to_encoded(enc: Quantization, raw: &[u8]) -> io::Result<EncodedVec> {
    match enc {
        Quantization::Float => {
            if !raw.len().is_multiple_of(4) {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "bad f32 raw"));
            }
            Ok(EncodedVec::Float(
                raw.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&c| f32::from_le_bytes(c))
                    .collect(),
            ))
        }
        Quantization::Q8 => Ok(EncodedVec::Q8(raw.iter().map(|&b| b as i8).collect())),
        Quantization::Binary => Ok(EncodedVec::Binary(
            raw.iter().map(|&b| BitByte(b)).collect(),
        )),
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/native/vector_diskann.rs"]
mod tests;
