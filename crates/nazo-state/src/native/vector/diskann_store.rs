//! Native concurrent DiskANN vector container with true compressed storage
//! (`Float` FP32, `Q8` 8-bit signed, `Binary` 1-bit packed), zero FP32 shadow copies,
//! streaming logical Checkpoint, optional discardable `.nzgr` graph snapshot, and
//! O(1) live `Totals` memory accounting.

use super::{
    Quantization, VectorHit, VectorInfo, VectorNeighbors, VectorQuery, VectorRaw, VectorSearch,
    dimension_mismatch,
    encoding::{Embedding, packed_q8_dot, project, q8_distance, q8_dot},
    invalid, projection_mismatch,
};
use ahash::RandomState;
use dashmap::DashMap;
use diskann_inmem::{
    BitByte, Index, Metric,
    diskann::{
        graph::{
            config::{Builder as GraphBuilder, MaxDegree as DaMaxDegree},
            search::{
                Knn,
                filtered::{AdaptiveL, InlineFilterSearch},
            },
        },
        neighbor::{BackInserter, Neighbor},
    },
    diskann_utils::views::rowmajor,
    index::Read as IndexRead,
    num::{Capacity, MaxDegree},
    repr::Full,
};
#[cfg(feature = "persistence")]
use std::io::{Read, Write};
#[cfg(feature = "persistence")]
use std::path::Path;
use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::BinaryHeap,
    io,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering as AOrd},
    },
};

const CANONICAL_MAGIC: &[u8; 4] = &[crate::native::ESC, b'V', b'D', b'A'];
const CANONICAL_VERSION: u8 = 2;
#[cfg(feature = "persistence")]
const NZGR_MAGIC: &[u8; 8] = b"NAZOVGR3";
const MAX_REPLY_BYTES: usize = 64 * 1024 * 1024;
const UNBOUNDED_LOGICAL_CAP: usize = 16_000_000;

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

pub(crate) fn quant_to_u8(q: Quantization) -> u8 {
    match q {
        Quantization::Float => 0,
        Quantization::Q8 => 1,
        Quantization::Binary => 2,
    }
}

pub(crate) fn u8_to_quant(v: u8) -> Quantization {
    match v {
        0 => Quantization::Float,
        2 => Quantization::Binary,
        _ => Quantization::Q8,
    }
}

pub(crate) fn is_canonical_vector(bytes: &[u8]) -> bool {
    bytes.len() >= 13 && &bytes[..4] == CANONICAL_MAGIC
}

pub(crate) fn is_legacy_vector(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0] == crate::native::ESC && bytes[1] == b'v'
}

/// Shared transaction delta operation for `ContainerDelta(Effects::Vector)`.
#[derive(Clone, Debug)]
pub(crate) enum VectorTxOp {
    Add {
        member: Vec<u8>,
        vector: Vec<f32>,
        attr: Option<Vec<u8>>,
    },
    Rem {
        member: Vec<u8>,
    },
    SetAttr {
        member: Vec<u8>,
        attr: Vec<u8>,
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
        fn search<T: diskann_inmem::repr::FullPrecision>(
            r: &IndexRead<'_, Full<T>, u64>,
            q: &[T],
            k: usize,
            ef: usize,
            filter: Option<&(dyn Fn(&u64) -> bool + Send + Sync)>,
        ) -> io::Result<Vec<(u64, f32)>> {
            // EF bounds traversal, not the number of external IDs to resolve.
            let mut results = vec![Neighbor::new(0u64, 0.0); k];
            let mut out = BackInserter::new(&mut results);
            if let Some(pred) = filter {
                let params = InlineFilterSearch::new(
                    Knn::new_default(ef).map_err(|e| io::Error::other(format!("{e:?}")))?,
                    Some(AdaptiveL::default()),
                );
                let mut s = r
                    .filtered_inline(q, pred)
                    .map_err(|e| io::Error::other(format!("diskann search: {e:?}")))?;
                let _ = s
                    .inline_filtered(params, &mut out)
                    .map_err(|e| io::Error::other(format!("diskann search: {e:?}")))?;
            } else {
                let knn = Knn::new_default(ef).map_err(|e| io::Error::other(format!("{e:?}")))?;
                let _ = r
                    .search(q, knn, &mut out)
                    .map_err(|e| io::Error::other(format!("diskann search: {e:?}")))?;
            }
            let count = diskann_inmem::diskann::graph::SearchOutputBuffer::current_len(&out);
            Ok(results
                .into_iter()
                .take(count)
                .map(|n| (*n.id(), *n.distance()))
                .collect())
        }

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
        let cap = Capacity::new(UNBOUNDED_LOGICAL_CAP);
        let (encoded, _, _) = encode_vector(enc, dim, start_vec)?;
        match encoded {
            EncodedVec::Float(v) => {
                let graph_cfg = GraphBuilder::new(
                    r,
                    DaMaxDegree::default_slack(),
                    l_build,
                    Metric::CosineNormalized.into(),
                )
                .build()
                .map_err(|e| io::Error::other(format!("diskann graph config: {e:?}")))?;
                let deg = MaxDegree::new(graph_cfg.max_degree().get());
                let sp = rowmajor::Owned::row_vector(v.into_boxed_slice());
                let cfg = Full::config(cap, deg, Metric::CosineNormalized, sp)
                    .map_err(|e| io::Error::other(format!("diskann f32 cfg: {e:?}")))?;
                let idx = Index::new(cfg, graph_cfg)
                    .map_err(|e| io::Error::other(format!("diskann f32 init: {e:?}")))?;
                Ok(Self::Float(idx))
            }
            EncodedVec::Q8(v) => {
                let graph_cfg = GraphBuilder::new(
                    r,
                    DaMaxDegree::default_slack(),
                    l_build,
                    Metric::Cosine.into(),
                )
                .build()
                .map_err(|e| io::Error::other(format!("diskann graph config: {e:?}")))?;
                let deg = MaxDegree::new(graph_cfg.max_degree().get());
                let sp = rowmajor::Owned::row_vector(v.into_boxed_slice());
                let cfg = Full::config(cap, deg, Metric::Cosine, sp)
                    .map_err(|e| io::Error::other(format!("diskann i8 cfg: {e:?}")))?;
                let idx = Index::new(cfg, graph_cfg)
                    .map_err(|e| io::Error::other(format!("diskann i8 init: {e:?}")))?;
                Ok(Self::Q8(idx))
            }
            EncodedVec::Binary(v) => {
                let graph_cfg =
                    GraphBuilder::new(r, DaMaxDegree::default_slack(), l_build, Metric::L2.into())
                        .build()
                        .map_err(|e| io::Error::other(format!("diskann graph config: {e:?}")))?;
                let deg = MaxDegree::new(graph_cfg.max_degree().get());
                let sp = rowmajor::Owned::row_vector(v.into_boxed_slice());
                let cfg = Full::config(cap, deg, Metric::L2, sp)
                    .map_err(|e| io::Error::other(format!("diskann bin cfg: {e:?}")))?;
                let idx = Index::new(cfg, graph_cfg)
                    .map_err(|e| io::Error::other(format!("diskann bin init: {e:?}")))?;
                Ok(Self::Binary(idx))
            }
        }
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

    fn delete(&self, id: u64, _ef: usize) -> io::Result<()> {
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
fn rank_boundary<T>(
    hits: &mut [T],
    count: usize,
    dist: impl Fn(&T) -> f32,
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

fn binary_mismatch(values: &[f32], query: &[u8], bits: &[u8]) -> f32 {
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

fn encode_vector(
    enc: Quantization,
    dim: usize,
    values: &[f32],
) -> io::Result<(EncodedVec, f32, f32)> {
    if values.len() != dim {
        return Err(dimension_mismatch(values.len(), dim));
    }
    let emb = enc.encode(values)?;
    Ok((raw_to_encoded(enc, &emb.data)?, emb.l2, emb.range))
}

/// Shared random sampling helper for both standalone and transactional `VRANDMEMBER`.
pub(crate) fn sample_members(members: &[Vec<u8>], count: i64) -> io::Result<Vec<Vec<u8>>> {
    if members.is_empty() || count == 0 {
        return Ok(Vec::new());
    }
    let len = members.len();
    let amount = if count < 0 {
        usize::try_from(count.unsigned_abs()).unwrap_or(usize::MAX)
    } else {
        (count as usize).min(len)
    };
    let mut state = RandomState::new().hash_one(len);
    let mut next_u64 = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        state
    };
    let mut out = Vec::with_capacity(amount.min(1024));
    let mut charged = 0usize;
    if count < 0 {
        for _ in 0..amount {
            let idx = ((u128::from(next_u64()) * len as u128) >> 64) as usize;
            let m = &members[idx];
            charged = charged.saturating_add(m.len() + size_of::<Vec<u8>>());
            if charged > MAX_REPLY_BYTES {
                return Err(invalid("ERR reply exceeds service limit"));
            }
            out.push(m.clone());
        }
    } else {
        let mut indices: Vec<usize> = (0..len).collect();
        for i in 0..amount {
            let rem = len - i;
            let j = i + (((u128::from(next_u64()) * rem as u128) >> 64) as usize);
            indices.swap(i, j);
            let m = &members[indices[i]];
            charged = charged.saturating_add(m.len() + size_of::<Vec<u8>>());
            if charged > MAX_REPLY_BYTES {
                return Err(invalid("ERR reply exceeds service limit"));
            }
            out.push(m.clone());
        }
    }
    Ok(out)
}

/// Shared lexicographical range filter for both standalone and transactional `VRANGE`.
pub(crate) fn filter_range(
    members: &mut [Vec<u8>],
    start: &[u8],
    end: &[u8],
    count: i64,
) -> io::Result<Vec<Vec<u8>>> {
    fn valid(v: &[u8]) -> bool {
        v.len() > 1 && matches!(v[0], b'[' | b'(') || matches!(v, b"-" | b"+")
    }
    if !valid(start) {
        return Err(invalid("ERR invalid start range format"));
    }
    if !valid(end) {
        return Err(invalid("ERR invalid end range format"));
    }
    if start == b"+" || end == b"-" {
        return Err(invalid(
            "ERR '-' can only be used as first argument, '+' only as second",
        ));
    }
    members.sort();
    let mut out = Vec::new();
    for name in members.iter() {
        if count >= 0 && out.len() == count as usize {
            break;
        }
        let s = name.as_slice();
        if end != b"+" && (s > &end[1..] || (s == &end[1..] && end[0] == b'(')) {
            break;
        }
        if start == b"-" || s > &start[1..] || (s == &start[1..] && start[0] == b'[') {
            out.push(name.clone());
        }
    }
    Ok(out)
}

// Small live sets keep the encoded rows contiguous. Once the scan budget
// is exceeded, each insert helps move one row into the graph. No full
// rebuild on the threshold write. Only derived edges can lag publication.
const FLAT: u8 = 0;
const LINKING: u8 = 1;
const LINKED: u8 = 2;
// Scan at most 4096 rows within the existing per-encoding byte budget.
fn flat_limit(enc: Quantization, dim: usize) -> usize {
    let budget = if enc == Quantization::Float {
        2 * 1024 * 1024
    } else {
        512 * 1024
    };
    4096.min(budget / enc.bytes(dim).max(1))
}

struct Q8Scale {
    range: f32,
    inv_norm: f32,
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
            self.q8.push(Q8Scale {
                range,
                inv_norm: q8_dot(raw, raw).max(1.0).sqrt().recip(),
            });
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
type MemberIds = parking_lot::RwLock<ahash::AHashMap<Box<[u8]>, u64>>;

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
    index: OnceLock<VectorIndex>,
    flat: parking_lot::RwLock<Flat>,
    phase: AtomicU8,
    next_id: AtomicU64,
    serial: AtomicU64,
    members: [MemberStripe; 64],
    live: AtomicUsize,
    id_to_member: DashMap<u64, Member, RandomState>,
    attrs: std::sync::LazyLock<DashMap<u64, Vec<u8>, RandomState>>,
    meta_bytes: AtomicUsize,
    attr_bytes: AtomicUsize,
    totals: OnceLock<Arc<crate::byte_memory::Totals>>,
    accounted: AtomicUsize,
    image_materialized: AtomicBool,
}

fn projection(vector: &[f32], dim: usize) -> Cow<'_, [f32]> {
    if dim == vector.len() {
        Cow::Borrowed(vector)
    } else {
        Cow::Owned(project(vector, dim))
    }
}

pub(crate) fn staged_projection(vector: &[f32], dim: usize) -> io::Result<Cow<'_, [f32]>> {
    let projected = projection(vector, dim);
    super::encoding::norm(&projected)?;
    Ok(projected)
}

pub(crate) fn check_add(
    dim: usize,
    input: usize,
    enc: Quantization,
    m: usize,
    vector: &[f32],
    opt: super::VectorAdd<'_>,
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
    if input != vector.len() {
        return Err(if input == dim {
            dimension_mismatch(vector.len(), dim)
        } else {
            projection_mismatch(vector.len(), input)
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
            self.live.fetch_add(1, AOrd::Relaxed);
        }
        added
    }

    fn directories(&self) -> impl Iterator<Item = &MemberIds> {
        self.members
            .iter()
            .filter_map(|s| s.ids.get().map(Box::as_ref))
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
    ) -> io::Result<Arc<Self>> {
        if dim == 0 || dim > vector.len() {
            return Err(invalid("invalid vector dimension"));
        }
        let nv = Self::new(dim, vector.len(), m, ef, enc, &projection(vector, dim))?;
        nv.phase.store(FLAT, AOrd::Relaxed);
        Ok(nv)
    }

    pub(crate) fn new(
        dim: usize,
        input_dim: usize,
        m: usize,
        ef: usize,
        enc: Quantization,
        start_vec: &[f32],
    ) -> io::Result<Arc<Self>> {
        if dim == 0 || start_vec.len() != dim {
            return Err(dimension_mismatch(start_vec.len(), dim));
        }
        let m = m.max(2);
        let ef = ef.max(1);
        super::encoding::norm(start_vec)?;
        let uid = RandomState::new().hash_one((dim, m, ef));
        Ok(Arc::new_cyclic(|owner| Self {
            owner: owner.clone(),
            links: super::linking::Pending::default(),
            dim,
            input_dim: if input_dim == 0 { dim } else { input_dim },
            m,
            ef,
            enc,
            uid,
            start_vec: start_vec.to_vec(),
            index: OnceLock::new(),
            flat: parking_lot::RwLock::default(),
            phase: AtomicU8::new(LINKED),
            next_id: AtomicU64::new(1),
            serial: AtomicU64::new(0),
            members: std::array::from_fn(|_| MemberStripe::default()),
            live: AtomicUsize::new(0),
            // Avoid probing CPU quotas on a pinned reactor.
            id_to_member: DashMap::with_hasher_and_shard_amount(RandomState::new(), 16),
            attrs: std::sync::LazyLock::new(|| {
                DashMap::with_hasher_and_shard_amount(RandomState::new(), 16)
            }),
            meta_bytes: AtomicUsize::new(0),
            attr_bytes: AtomicUsize::new(0),
            totals: OnceLock::new(),
            accounted: AtomicUsize::new(0),
            image_materialized: AtomicBool::new(false),
        }))
    }

    pub(crate) fn attach_totals(&self, totals: Arc<crate::byte_memory::Totals>) {
        if self.totals.set(totals).is_ok() {
            self.sync_accounting();
        }
    }

    pub(crate) fn memory_bytes(&self) -> usize {
        size_of::<Self>()
            + self.index.get().map_or(0, VectorIndex::allocated_bytes)
            + self.meta_bytes.load(AOrd::Relaxed)
            + self.attr_bytes.load(AOrd::Relaxed)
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

    pub(crate) fn start_vec(&self) -> &[f32] {
        &self.start_vec
    }

    pub(crate) fn len(&self) -> usize {
        self.live.load(AOrd::Relaxed)
    }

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
            attrs: self.attrs.len(),
            uid: self.uid,
            serial: self.serial.load(AOrd::Relaxed),
        }
    }

    fn prepare_input<'a>(&self, values: &'a [f32]) -> io::Result<Cow<'a, [f32]>> {
        if values.len() != self.input_dim {
            return Err(if self.input_dim == self.dim {
                dimension_mismatch(values.len(), self.dim)
            } else {
                projection_mismatch(values.len(), self.input_dim)
            });
        }
        Ok(projection(values, self.dim))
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
        self.graph()?.delete(id, self.ef)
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
        self.add_encoded(member, self.encode_input(values)?, attr)
    }

    pub(crate) fn encode_input(&self, values: &[f32]) -> io::Result<Embedding<'static>> {
        self.enc.encode(&self.prepare_input(values)?)
    }

    pub(crate) fn add_encoded(
        &self,
        member: &[u8],
        encoded: Embedding<'_>,
        attr: Option<&[u8]>,
    ) -> io::Result<bool> {
        check_injected_fault()?;
        let (l2, range) = (encoded.l2, encoded.range);

        let existing = self.member_id(member);
        let id = self.next_id.fetch_add(1, AOrd::Relaxed);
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
        let attr = match attr {
            Some(a) => (!a.is_empty()).then(|| a.to_vec()),
            None => existing.and_then(|old| self.attrs.get(&old).map(|a| a.clone())),
        };
        if let Some(a) = attr {
            self.attr_bytes.fetch_add(a.len() + 32, AOrd::Relaxed);
            self.attrs.insert(id, a);
        }
        if let Err(err) = self.insert_row(id, &encoded.data, range) {
            self.remove_metadata(id);
            return Err(err);
        }
        if existing.is_none() {
            self.meta_bytes
                .fetch_add(member_bytes(member), AOrd::Relaxed);
        }
        // The member mapping publishes a fully initialized record. A checkpoint
        // holding that mapping can still read the old bytes until publication.
        self.publish_member(member, id);
        if let Some(old_id) = existing {
            self.delete_row(old_id)?;
            self.remove_metadata(old_id);
        }
        self.serial.fetch_add(1, AOrd::Relaxed);
        self.sync_accounting();
        Ok(existing.is_none())
    }

    fn remove_metadata(&self, id: u64) {
        self.id_to_member.remove(&id);
        if let Some((_, old)) = self.attrs.remove(&id) {
            self.attr_bytes.fetch_sub(old.len() + 32, AOrd::Relaxed);
        }
    }

    /// Delete `member`. Strict error propagation — never ignores `inplace_delete` errors.
    pub(crate) fn vrem(&self, member: &[u8]) -> io::Result<bool> {
        check_injected_fault()?;
        let Some(names) = self.stripe(member).ids.get() else {
            return Ok(false);
        };
        let mut ids = names.write();
        let Some(id) = ids.remove(member) else {
            return Ok(false);
        };
        self.live.fetch_sub(1, AOrd::Relaxed);
        drop(ids);
        self.delete_row(id)?;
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
        if attr.is_empty() {
            if let Some((_, old)) = self.attrs.remove(&id) {
                self.attr_bytes.fetch_sub(old.len() + 32, AOrd::Relaxed);
            }
        } else {
            let new_len = attr.len();
            if let Some(old) = self.attrs.insert(id, attr.to_vec()) {
                self.attr_bytes.fetch_sub(old.len() + 32, AOrd::Relaxed);
            }
            self.attr_bytes.fetch_add(new_len + 32, AOrd::Relaxed);
        }
        self.serial.fetch_add(1, AOrd::Relaxed);
        self.sync_accounting();
        Ok(true)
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
        let id = self.member_id(member)?;
        self.attrs.get(&id).map(|a| a.clone())
    }

    pub(crate) fn vismember(&self, member: &[u8]) -> bool {
        self.member_id(member).is_some()
    }

    pub(crate) fn vemb_raw(&self, member: &[u8]) -> io::Result<Option<VectorRaw>> {
        let Some(id) = self.member_id(member) else {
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
        let Some(raw) = self.vemb_raw(member)? else {
            return Ok(None);
        };
        let emb = Embedding {
            data: Cow::Borrowed(&raw.data),
            l2: raw.norm,
            range: raw.range,
        };
        Ok(Some(self.enc.decode(self.dim, &emb)))
    }

    pub(crate) fn all_members(&self) -> Vec<Vec<u8>> {
        let mut names = Vec::with_capacity(self.len());
        for ids in self.directories() {
            names.extend(ids.read().keys().map(|name| name.to_vec()));
        }
        names
    }

    pub(crate) fn vrange(&self, start: &[u8], end: &[u8], count: i64) -> io::Result<Vec<Vec<u8>>> {
        let mut members = self.all_members();
        filter_range(&mut members, start, end, count)
    }

    pub(crate) fn vrandmember(&self, count: i64) -> io::Result<Vec<Vec<u8>>> {
        let members = self.all_members();
        sample_members(&members, count)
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
        let Some(id) = self.member_id(member) else {
            return Ok(None);
        };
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
                for hit in self.vsearch(VectorQuery::Element(member), &opts)? {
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
                let sim = f64::from(self.enc.similarity(self.dim, &emb_a, &emb_b));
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
        let q_emb = match query {
            VectorQuery::Values(vals) => {
                let proj = if vals.len() == self.dim {
                    Cow::Borrowed(vals)
                } else {
                    self.prepare_input(vals)?
                };
                self.enc.encode(&proj)?
            }
            VectorQuery::Element(name) => {
                let Some(raw) = self.vemb_raw(name)? else {
                    return Err(invalid("ERR element not found in set"));
                };
                Embedding {
                    data: Cow::Owned(raw.data),
                    l2: raw.norm,
                    range: raw.range,
                }
            }
        };
        let len = self.len();
        if opt.count == 0 || len == 0 {
            return Ok(Vec::new());
        }

        let min_sim = 1.0 - opt.epsilon;

        // A short BIN code often has many equal Hamming distances at
        // rank k. Use the original query only to break that boundary tie,
        // without retaining floats or changing stored scores or search EF.
        let tie_query = match query {
            VectorQuery::Values(q) if self.enc == Quantization::Binary && q.len() == self.dim => {
                Some(q)
            }
            _ => None,
        };
        let l_search = if opt.filter.is_some() {
            opt.filter_ef
                .unwrap_or(opt.ef.max(opt.count.saturating_mul(4)))
        } else {
            opt.ef.max(opt.count)
        };
        let k = if tie_query.is_some() {
            opt.count.saturating_add(8).min(l_search.max(opt.count))
        } else {
            opt.count
        };
        if opt.truth
            || self.phase.load(AOrd::Acquire) != LINKED
            || opt.count >= len
            || !self.links.drain()
        {
            // Exact scans and the flat part of a migration share one top-k heap.
            #[derive(PartialEq)]
            struct Cand {
                rank: f32,
                dist: f32,
                id: u64,
            }
            impl Eq for Cand {}
            impl PartialOrd for Cand {
                fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                    Some(self.cmp(other))
                }
            }
            impl Ord for Cand {
                fn cmp(&self, other: &Self) -> Ordering {
                    self.rank.total_cmp(&other.rank)
                }
            }
            let mut heap: BinaryHeap<Cand> = BinaryHeap::with_capacity(k.min(len));
            let mut consider = |id, rank: f32, dist: f32| {
                if heap.len() == k && heap.peek().is_some_and(|worst| rank >= worst.rank)
                    || 1.0 - f64::from(dist) / 2.0 < min_sim
                {
                    return;
                }
                if heap.len() == k {
                    *heap.peek_mut().unwrap() = Cand { rank, dist, id };
                } else {
                    heap.push(Cand { rank, dist, id });
                }
            };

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
                    flat.scan_quantized(self.enc, self.dim, &q_emb, |id, rank, dist, _| {
                        consider(id, if cosine { rank } else { dist }, dist);
                    });
                }
                // Keep the guard until both partitions have been searched.
                // A concurrent transfer must not hide or duplicate a row.
                if self.phase.load(AOrd::Relaxed) != FLAT {
                    let mut score = |id, raw: &[u8]| {
                        let row = self.scoring_embedding(id, raw);
                        let dist = self.enc.distance(self.dim, &q_emb, &row);
                        consider(id, dist, dist);
                    };
                    if !opt.truth
                        && self.enc == Quantization::Float
                        && len.saturating_sub(flat.ids.len()) > opt.ef.max(opt.count)
                        && self.links.drain()
                    {
                        let q = raw_to_encoded(self.enc, &q_emb.data)?;
                        let index = self.graph()?;
                        let reader = index
                            .reader()
                            .ok_or_else(|| io::Error::other("vector read failed"))?;
                        for (id, _) in reader.search_ann(&q, opt.count, opt.ef, None)? {
                            reader.with_bytes(id, |raw| score(id, raw));
                        }
                    } else {
                        self.graph()?.for_each_raw(score);
                    }
                }
            } else {
                self.for_each_row(|id, raw| {
                    if let Some(f) = opt.filter {
                        let attr = self.attrs.get(&id);
                        if !attr.is_some_and(|a| f.matches(a.as_slice())) {
                            return;
                        }
                    }
                    let cand = self.scoring_embedding(id, raw);
                    let dist = self.enc.distance(self.dim, &q_emb, &cand);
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
                        self.with_row(c.id, |bits| {
                            binary_mismatch(values, &q_emb.data, bits).to_bits()
                        })
                        .unwrap_or(u32::MAX)
                    },
                );
                res.truncate(opt.count);
            }
            return Ok(res
                .into_iter()
                .filter_map(|Cand { dist, id, .. }| {
                    let member = self.id_to_member.get(&id)?.name.to_vec();
                    let attr = opt
                        .attributes
                        .then(|| self.attrs.get(&id).map(|a| a.clone()))
                        .flatten();
                    Some(VectorHit {
                        member,
                        score: 1.0 - f64::from(dist) / 2.0,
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
        let mut raw_hits = if let Some(f) = opt.filter {
            let pred = |id: &u64| self.attrs.get(id).is_some_and(|a| f.matches(a.as_slice()));
            reader.search_ann(&q_enc, k, l_search, Some(&pred))?
        } else {
            reader.search_ann(&q_enc, k, l_search, None)?
        };

        if let Some(values) = tie_query {
            rank_boundary(
                &mut raw_hits,
                opt.count,
                |h| h.1,
                |&(id, _)| {
                    reader
                        .with_bytes(id, |bits| {
                            binary_mismatch(values, &q_emb.data, bits).to_bits()
                        })
                        .unwrap_or(u32::MAX)
                },
            );
        }
        raw_hits.truncate(opt.count);
        let mut hits = Vec::with_capacity(raw_hits.len());
        for (id, dist) in raw_hits {
            let Some((member, l2, range)) = self
                .id_to_member
                .get(&id)
                .map(|r| (r.name.to_vec(), r.l2, r.range))
            else {
                continue;
            };
            let score = if self.enc == Quantization::Binary {
                // The graph already returned the exact Hamming count.
                f64::from(super::encoding::binary_similarity(dist, self.dim))
            } else {
                reader
                    .with_bytes(id, |raw| {
                        let row = Embedding {
                            data: Cow::Borrowed(raw),
                            l2,
                            range,
                        };
                        f64::from(self.enc.similarity(self.dim, &q_emb, &row))
                    })
                    .unwrap_or_else(|| 1.0 - f64::from(dist) / 2.0)
            };
            if score < min_sim {
                continue;
            }
            let attr = opt
                .attributes
                .then(|| self.attrs.get(&id).map(|a| a.clone()))
                .flatten();
            hits.push(VectorHit {
                member,
                score,
                attr,
            });
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        Ok(hits)
    }

    /// Encode canonical self-contained bytes (used only by explicit `DUMP` / `COPY`).
    /// Emits Redis-compatible `VectorSnapshot` when within 64 MiB, falling back to unbounded
    /// `CANONICAL_MAGIC` for huge collections so no 64 MiB set cap is ever re-introduced.
    pub(crate) fn encode_canonical(&self) -> Vec<u8> {
        self.mark_image_materialized();
        if self.len() <= 50_000 {
            type SnapshotRow = (u64, Vec<u8>, Option<Vec<u8>>, Vec<u8>, f32, f32);
            let mut rows: Vec<SnapshotRow> = Vec::with_capacity(self.len());
            self.for_each_row(|id, raw| {
                if let Some(member) = self.id_to_member.get(&id) {
                    let (l2, range) = (member.l2, member.range);
                    let attr = self.attrs.get(&id).map(|a| a.clone());
                    rows.push((id, member.name.to_vec(), attr, raw.to_vec(), l2, range));
                }
            });
            rows.sort_by_key(|r| r.0);
            let cfg = super::VectorSnapshotConfig {
                encoding: self.enc,
                dimensions: self.dim,
                input_dimensions: if self.input_dim != self.dim {
                    self.input_dim
                } else {
                    0
                },
                m: self.m,
                projection: None,
            };
            let nodes: Vec<super::VectorSnapshotNode<'_>> = rows
                .iter()
                .map(|(id, m, a, raw, norm, range)| super::VectorSnapshotNode {
                    id: *id,
                    member: m.as_slice(),
                    attributes: a.as_deref(),
                    vector: raw.as_slice(),
                    norm: *norm,
                    range: *range,
                    links: vec![Vec::new()],
                })
                .collect();
            if let Ok(bytes) = super::encode_vector_snapshot(cfg, &nodes) {
                return bytes;
            }
        }
        let mut out = Vec::new();
        out.extend_from_slice(CANONICAL_MAGIC);
        out.push(CANONICAL_VERSION);
        out.extend_from_slice(&(self.dim as u32).to_le_bytes());
        out.extend_from_slice(&(self.input_dim as u32).to_le_bytes());
        out.extend_from_slice(&(self.m as u32).to_le_bytes());
        out.extend_from_slice(&(self.ef as u32).to_le_bytes());
        out.push(quant_to_u8(self.enc));
        let count_pos = out.len();
        out.extend_from_slice(&0u32.to_le_bytes());
        for &x in &self.start_vec {
            out.extend_from_slice(&x.to_le_bytes());
        }
        let mut n = 0u32;
        self.for_each_row(|id, raw| {
            let Some(member) = self.id_to_member.get(&id) else {
                return;
            };
            let (l2, range) = (member.l2, member.range);
            let emb = Embedding {
                data: Cow::Borrowed(raw),
                l2,
                range,
            };
            let decoded = self.enc.decode(self.dim, &emb);
            let attr = self.attrs.get(&id);
            out.extend_from_slice(&(member.name.len() as u32).to_le_bytes());
            out.extend_from_slice(&member.name);
            for x in decoded {
                out.extend_from_slice(&x.to_le_bytes());
            }
            if let Some(a) = attr {
                out.extend_from_slice(&(a.len() as u32).to_le_bytes());
                out.extend_from_slice(a.as_slice());
            } else {
                out.extend_from_slice(&0u32.to_le_bytes());
            }
            n += 1;
        });
        out[count_pos..count_pos + 4].copy_from_slice(&n.to_le_bytes());
        out
    }

    pub(crate) fn decode_canonical(bytes: &[u8]) -> io::Result<Arc<Self>> {
        if !is_canonical_vector(bytes) || bytes.len() < 26 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid canonical vector header",
            ));
        }
        let ver = bytes[4];
        if ver != CANONICAL_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported canonical vector version",
            ));
        }
        let dim = u32::from_le_bytes(bytes[5..9].try_into().unwrap()) as usize;
        let input_dim = u32::from_le_bytes(bytes[9..13].try_into().unwrap()) as usize;
        let m = u32::from_le_bytes(bytes[13..17].try_into().unwrap()) as usize;
        let ef = u32::from_le_bytes(bytes[17..21].try_into().unwrap()) as usize;
        let enc = u8_to_quant(bytes[21]);
        let count = u32::from_le_bytes(bytes[22..26].try_into().unwrap()) as usize;
        let mut pos = 26;
        let sv_bytes = dim * 4;
        if pos + sv_bytes > bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated start_vec",
            ));
        }
        let start_vec: Vec<f32> = bytes[pos..pos + sv_bytes]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| f32::from_le_bytes(c))
            .collect();
        pos += sv_bytes;
        let nv = Self::new(dim, input_dim, m, ef, enc, &start_vec)?;
        let mut vec_buf = vec![0.0f32; dim];
        for _ in 0..count {
            if pos + 4 > bytes.len() {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "eof member len",
                ));
            }
            let mlen = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            if pos + mlen + dim * 4 + 4 > bytes.len() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "eof member"));
            }
            let member = &bytes[pos..pos + mlen];
            pos += mlen;
            for v in &mut vec_buf {
                *v = f32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap());
                pos += 4;
            }
            let alen = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
            pos += 4;
            if pos + alen > bytes.len() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "eof attr"));
            }
            let attr = (alen > 0).then_some(&bytes[pos..pos + alen]);
            pos += alen;
            // Insert directly in index space (already projected if input_dim != dim)
            nv.vadd_projected(member, &vec_buf, attr)?;
        }
        Ok(nv)
    }

    fn vadd_projected(
        &self,
        member: &[u8],
        projected: &[f32],
        attr: Option<&[u8]>,
    ) -> io::Result<()> {
        let (encoded, l2, range) = encode_vector(self.enc, self.dim, projected)?;
        let id = self.next_id.fetch_add(1, AOrd::Relaxed);
        self.graph()?.insert(id, &encoded)?;
        self.publish_member(member, id);
        self.id_to_member.insert(
            id,
            Member {
                name: member.into(),
                l2,
                range,
            },
        );
        self.meta_bytes
            .fetch_add(member_bytes(member), AOrd::Relaxed);
        if let Some(a) = attr {
            self.attrs.insert(id, a.to_vec());
            self.attr_bytes.fetch_add(a.len() + 32, AOrd::Relaxed);
        }
        self.sync_accounting();
        Ok(())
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
                let attr = self.attrs.get(&id);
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
        deadline: Option<std::time::Instant>,
        no_evict: bool,
    ) -> io::Result<Self> {
        if start_vec.len() != dim * 4 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid start_vec length",
            ));
        }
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
            let threads = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(8)
                .min(self.rows.len().div_ceil(4096))
                .max(1);
            let index = nv.graph()?;
            let build = |part: usize| -> io::Result<()> {
                for i in (part..self.rows.len()).step_by(threads) {
                    index.insert(self.rows[i].0, &raw_to_encoded(self.enc, self.bytes(i))?)?;
                }
                Ok(())
            };
            if threads == 1 {
                build(0)?;
            } else {
                std::thread::scope(|scope| -> io::Result<()> {
                    let mut workers = Vec::new();
                    for part in 1..threads {
                        workers.push(scope.spawn(move || build(part)));
                    }
                    build(0)?;
                    for worker in workers {
                        worker
                            .join()
                            .map_err(|_| io::Error::other("vector rebuild worker failed"))??;
                    }
                    Ok(())
                })?;
            }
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
                nv.attr_bytes.fetch_add(a.len() + 32, AOrd::Relaxed);
                nv.attrs.insert(id, a);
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
                if slot >= UNBOUNDED_LOGICAL_CAP || degree > 4096 || (slot == 0) != (id == 0) {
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
