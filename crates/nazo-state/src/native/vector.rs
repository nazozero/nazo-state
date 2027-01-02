//! Resident vector sets use FLAT and DiskANN. Byte-only operations borrow
//! ordered logical rows without storing a second graph.
pub(crate) mod diskann_store;
mod linking;
#[doc(hidden)]
pub use linking::{Link, Linkers};
mod encoding;
mod filter;
mod image;
mod snapshot;

use super::{Change, MAX_VECTOR_DIMENSIONS, Native, NativeBackend, corrupt, invalid};
pub use encoding::Quantization;
use encoding::{Embedding, Quantization as Encoding};
pub use filter::VectorFilter;
use image::{Config, LogicalImage, View};
pub use snapshot::{
    VectorSnapshot, VectorSnapshotConfig, VectorSnapshotNode, encode_vector_snapshot,
};
use std::{
    cmp::Ordering,
    collections::BinaryHeap,
    hash::{BuildHasher, RandomState},
    io,
};

// FLAT scans may rank by cosine while returning the stored distance.
struct Candidate {
    rank: f32,
    dist: f32,
    id: u64,
}
impl Eq for Candidate {}
impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank.total_cmp(&other.rank)
    }
}
impl Candidate {
    fn finish(heap: BinaryHeap<Self>, cosine: bool) -> Vec<Self> {
        if cosine {
            let mut rows = heap.into_vec();
            rows.sort_unstable_by(|a, b| a.dist.total_cmp(&b.dist));
            rows
        } else {
            heap.into_sorted_vec()
        }
    }

    fn offer(
        heap: &mut BinaryHeap<Self>,
        k: usize,
        opt: &VectorSearch<'_>,
        id: u64,
        rank: f32,
        dist: f32,
        hidden: &[u64],
    ) {
        if heap.len() == k && heap.peek().is_some_and(|worst| rank >= worst.rank)
            || opt.excludes(dist)
            || !hidden.is_empty() && hidden.binary_search(&id).is_ok()
        {
            return;
        }
        let hit = Self { rank, dist, id };
        if heap.len() == k {
            *heap.peek_mut().unwrap() = hit;
        } else {
            heap.push(hit);
        }
    }
}
const VECTOR: u8 = b'v';
const MAX_SET_BYTES: usize = 64 * 1024 * 1024;
const DEFAULT_M: usize = 16;

#[derive(Clone, Copy)]
pub struct VectorAdd<'a> {
    pub quantization: Quantization,
    pub reduce: Option<usize>,
    pub m: usize,
    pub ef: usize,
    pub attr: Option<&'a [u8]>,
}
impl VectorAdd<'_> {
    pub const M_RANGE: std::ops::RangeInclusive<usize> = 4..=4096;
    pub const EF_RANGE: std::ops::RangeInclusive<usize> = 1..=1_000_000;

    // An omitted SETATTR inherits the old value. An explicit empty value clears it.
    pub(crate) fn resolve_attr<T: AsRef<[u8]>>(
        attr: Option<T>,
        previous: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        match attr {
            Some(value) => (!value.as_ref().is_empty()).then_some(value),
            None => previous(),
        }
    }
}
impl Default for VectorAdd<'_> {
    fn default() -> Self {
        Self {
            quantization: Quantization::Q8,
            reduce: None,
            m: DEFAULT_M,
            ef: 200,
            attr: None,
        }
    }
}

#[derive(Clone, Copy)]
pub enum VectorQuery<'a> {
    Values(&'a [f32]),
    Element(&'a [u8]),
}

pub struct VectorSearch<'a> {
    pub count: usize,
    pub ef: usize,
    pub truth: bool,
    pub epsilon: f64,
    pub filter: Option<&'a VectorFilter>,
    pub filter_ef: Option<usize>,
    pub attributes: bool,
}
impl VectorSearch<'_> {
    fn cosine_selection(&self, enc: Quantization, len: usize) -> bool {
        enc == Quantization::Q8 && !self.truth && self.filter.is_none() && self.count < len
    }

    // VSIM compares the half-distance and EPSILON as floats. Only the
    // returned similarity is computed in double precision.
    fn excludes(&self, distance: f32) -> bool {
        distance / 2.0 > self.epsilon as f32
    }
}
impl Default for VectorSearch<'_> {
    fn default() -> Self {
        Self {
            count: 10,
            ef: 100,
            truth: false,
            epsilon: 2.0,
            filter: None,
            filter_ef: None,
            attributes: false,
        }
    }
}
pub struct VectorHit {
    pub member: Vec<u8>,
    pub score: f64,
    pub attr: Option<Vec<u8>>,
}
pub struct VectorInfo {
    pub encoding: Quantization,
    pub m: usize,
    pub dim: usize,
    pub input: usize,
    pub count: usize,
    pub level: usize,
    pub attrs: usize,
    pub uid: u64,
    pub serial: u64,
}
pub struct VectorRaw {
    pub encoding: Quantization,
    pub data: Vec<u8>,
    pub norm: f32,
    pub range: f32,
}
impl VectorRaw {
    pub(crate) fn encode(
        encoding: Quantization,
        dim: usize,
        values: &[f32],
        matrix: Option<&[u8]>,
    ) -> io::Result<Self> {
        let row = encoding.encode(&diskann_store::projection(values, dim, matrix))?;
        Ok(Self::from_row(encoding, row))
    }
    fn from_row(encoding: Quantization, row: Embedding<'_>) -> Self {
        Self {
            encoding,
            data: row.data.into_owned(),
            norm: row.l2,
            range: row.range,
        }
    }
    pub(crate) fn into_embedding(self) -> Embedding<'static> {
        Embedding {
            data: self.data.into(),
            l2: self.norm,
            range: self.range,
        }
    }
    pub(crate) fn decode(self, dim: usize) -> Vec<f32> {
        self.encoding.decode(dim, &self.into_embedding())
    }
}

pub(crate) struct PreparedQuery<'a> {
    embedding: Embedding<'a>,
    // Only VALUES has original magnitudes to break a BIN cutoff tie.
    pub(crate) tie: Option<&'a [f32]>,
}

impl<'a> PreparedQuery<'a> {
    pub(crate) fn new(
        query: VectorQuery<'a>,
        dim: usize,
        input: usize,
        enc: Quantization,
        matrix: Option<&[u8]>,
        element: impl FnOnce(&[u8]) -> io::Result<Option<Embedding<'a>>>,
    ) -> io::Result<Self> {
        let mut tie = None;
        let embedding = match query {
            VectorQuery::Element(name) => {
                element(name)?.ok_or_else(|| invalid("ERR element not found in set"))?
            }
            VectorQuery::Values(values) => {
                check_dims(values)?;
                if values.len() == dim {
                    if enc == Quantization::Binary {
                        tie = Some(values);
                    }
                    enc.encode(values)?
                } else if values.len() == input {
                    enc.encode(&diskann_store::projection(values, dim, matrix))?
                } else if input != dim {
                    return Err(projection_mismatch(values.len(), input));
                } else {
                    return Err(dimension_mismatch(values.len(), dim));
                }
            }
        };
        Ok(Self { embedding, tie })
    }

    pub(crate) fn score(&self, dim: usize, row: VectorRaw, opt: &VectorSearch<'_>) -> Option<f64> {
        let distance = row
            .encoding
            .distance(dim, &self.embedding, &row.into_embedding());
        (!opt.excludes(distance)).then(|| encoding::similarity(distance))
    }
    pub(crate) fn limits(&self, opt: &VectorSearch<'_>) -> (usize, usize) {
        let l_search = if opt.filter.is_some() {
            opt.filter_ef
                .unwrap_or(opt.ef.max(opt.count.saturating_mul(4)))
        } else {
            opt.ef.max(opt.count)
        };
        let k = if self.tie.is_some() {
            opt.count.saturating_add(8).min(l_search.max(opt.count))
        } else {
            opt.count
        };
        (k, l_search)
    }
    pub(crate) fn mismatch(&self, values: &[f32], bits: &[u8]) -> u32 {
        diskann_store::binary_mismatch(values, &self.embedding.data, bits).to_bits()
    }
}

pub type VectorNeighbors = Vec<Vec<(Vec<u8>, f64)>>;

#[doc(hidden)]
pub trait DiskAnnBackend {
    fn vec_vadd(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: VectorAdd<'_>,
    ) -> io::Result<Option<bool>>;
    fn vec_vrem(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>>;
    fn vec_vsetattr(&self, key: &[u8], member: &[u8], attr: &[u8]) -> io::Result<Option<bool>>;
    fn vec_vgetattr(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<u8>>>>;
    fn vec_vemb(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<f32>>>>;
    fn vec_vemb_raw(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<VectorRaw>>>;
    fn vec_vlinks(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<VectorNeighbors>>>;
    fn vec_vrange(
        &self,
        key: &[u8],
        start: &[u8],
        end: &[u8],
        count: i64,
    ) -> io::Result<Option<Vec<Vec<u8>>>>;
    fn vec_vrandmember(&self, key: &[u8], count: i64) -> io::Result<Option<Vec<Vec<u8>>>>;
    fn vec_vismember(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>>;
    fn vec_vinfo(&self, key: &[u8]) -> io::Result<Option<VectorInfo>>;
    fn vec_vcard(&self, key: &[u8]) -> io::Result<Option<usize>>;
    fn vec_vdim(&self, key: &[u8]) -> io::Result<Option<usize>>;
    fn vec_vsearch(
        &self,
        key: &[u8],
        query: VectorQuery<'_>,
        opt: &VectorSearch<'_>,
    ) -> io::Result<Option<Option<Vec<VectorHit>>>>;
}

// Public VRANGE validates the two bounds before selecting the storage layout.
fn after_start(name: &[u8], start: &[u8]) -> bool {
    start == b"-" || name > &start[1..] || name == &start[1..] && start[0] == b'['
}
fn past_end(name: &[u8], end: &[u8]) -> bool {
    end != b"+" && (name > &end[1..] || name == &end[1..] && end[0] == b'(')
}

fn random() -> u64 {
    RandomState::new().hash_one(0u64)
}
fn dimension_mismatch(got: usize, dim: usize) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("ERR Vector dimension mismatch - got {got} but set has {dim}"),
    )
}
fn projection_mismatch(got: usize, want: usize) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "ERR Input dimension mismatch for projection - got {got} but projection expects {want}"
        ),
    )
}
fn check_dims(values: &[f32]) -> io::Result<()> {
    if !(1..=MAX_VECTOR_DIMENSIONS).contains(&values.len()) {
        Err(invalid("ERR invalid vector specification"))
    } else {
        Ok(())
    }
}
fn new_config(vector: &[f32], opt: VectorAdd<'_>) -> Config {
    Config {
        dim: opt.reduce.unwrap_or(vector.len()),
        input_dim: if opt.reduce.is_some_and(|dim| dim < vector.len()) {
            vector.len()
        } else {
            0
        },
        enc: opt.quantization,
        m: opt.m,
        uid: random() >> 1,
        serial: 0,
        attrs: 0,
    }
}

impl<B: NativeBackend> Native<B> {
    fn with_vectors<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<View<'_>>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0
            .native_read(key, |bytes| f(bytes.map(View::open).transpose()?))?
    }

    fn with_vector_row<R>(
        &self,
        key: &[u8],
        name: &[u8],
        read: impl FnOnce(Config, image::Row<'_>) -> R,
    ) -> io::Result<Option<R>> {
        self.with_vectors(key, |view| {
            let Some(view) = view else { return Ok(None) };
            Ok(view.find(name)?.map(|(_, row)| read(view.config, row)))
        })
    }

    pub fn vadd(&self, key: &[u8], member: &[u8], vector: &[f32]) -> io::Result<bool> {
        self.vadd_with(key, member, vector, VectorAdd::default())
    }

    pub fn vadd_with(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: VectorAdd<'_>,
    ) -> io::Result<bool> {
        check_dims(vector)?;
        if !VectorAdd::M_RANGE.contains(&opt.m) {
            return Err(invalid("ERR invalid M"));
        }
        if !VectorAdd::EF_RANGE.contains(&opt.ef) {
            return Err(invalid("ERR invalid EF"));
        }
        if opt.reduce.is_some_and(|n| n == 0 || n > vector.len()) {
            return Err(invalid("ERR invalid vector specification"));
        }
        if member.len() > MAX_SET_BYTES || opt.attr.is_some_and(|v| v.len() > MAX_SET_BYTES) {
            return Err(invalid("ERR vector set limit exceeded"));
        }
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(added) = vb.vec_vadd(key, member, vector, opt)?
        {
            return Ok(added);
        }
        self.edit(key, |previous| {
            let view = previous.map(View::open).transpose()?;
            let mut c = view
                .as_ref()
                .map(|v| v.config)
                .unwrap_or_else(|| new_config(vector, opt));
            diskann_store::check_add(c.dim, c.input_dim.max(c.dim), c.enc, c.m, vector, opt)?;
            let embedding = c.enc.encode(&diskann_store::projection(
                vector,
                c.dim,
                view.as_ref().and_then(|v| v.projection),
            ))?;
            // A mixed transaction can create a set through the byte backend.
            // Publish the same logical image used by COPY so the next resident
            // operation can promote it without inheriting a packed graph.
            let Some(view) = view else {
                c.serial = 1;
                let attr = VectorAdd::resolve_attr(opt.attr, || None);
                c.attrs = usize::from(attr.is_some());
                let mut image = LogicalImage::new(c, 1, opt.ef, None)?;
                image.push(1, member, attr, &embedding)?;
                return Ok((Change::set(image.finish()), true));
            };
            let existing = view.find(member)?;
            let attr = VectorAdd::resolve_attr(opt.attr, || {
                existing.as_ref().and_then(|(_, row)| row.attr)
            });
            let image = view.edit_logical(member, existing.as_ref(), Some(&embedding), attr)?;
            Ok((Change::set(image), existing.is_none()))
        })
    }

    pub fn vrem(&self, key: &[u8], member: &[u8]) -> io::Result<bool> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(removed) = vb.vec_vrem(key, member)?
        {
            return Ok(removed);
        }
        self.edit(key, |previous| {
            let Some(bytes) = previous else {
                return Ok((Change::Keep, false));
            };
            let v = View::open(bytes)?;
            let Some(previous) = v.find(member)? else {
                return Ok((Change::Keep, false));
            };
            if v.count == 1 {
                return Ok((Change::Delete, true));
            }
            let image = v.edit_logical(member, Some(&previous), None, None)?;
            Ok((Change::set(image), true))
        })
    }
    pub fn vinfo(&self, key: &[u8]) -> io::Result<Option<VectorInfo>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(info) = vb.vec_vinfo(key)?
        {
            return Ok(Some(info));
        }
        self.with_vectors(key, |v| Ok(v.map(|v| v.info())))
    }
    pub fn vcard(&self, key: &[u8]) -> io::Result<usize> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(n) = vb.vec_vcard(key)?
        {
            return Ok(n);
        }
        self.with_vectors(key, |v| Ok(v.map_or(0, |v| v.count)))
    }
    pub fn vdim(&self, key: &[u8]) -> io::Result<usize> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(d) = vb.vec_vdim(key)?
        {
            return Ok(d);
        }
        self.with_vectors(key, |v| Ok(v.map_or(0, |v| v.config.dim)))
    }
    pub fn vismember(&self, key: &[u8], name: &[u8]) -> io::Result<bool> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(ok) = vb.vec_vismember(key, name)?
        {
            return Ok(ok);
        }
        Ok(self.with_vector_row(key, name, |_, _| ())?.is_some())
    }
    pub fn vsetattr(&self, key: &[u8], name: &[u8], attr: &[u8]) -> io::Result<bool> {
        if attr.len() > MAX_SET_BYTES {
            return Err(invalid("ERR vector set limit exceeded"));
        }
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(ok) = vb.vec_vsetattr(key, name, attr)?
        {
            return Ok(ok);
        }
        self.edit(key, |previous| {
            let Some(bytes) = previous else {
                return Ok((Change::Keep, false));
            };
            let v = View::open(bytes)?;
            let Some(previous) = v.find(name)? else {
                return Ok((Change::Keep, false));
            };
            let attr = (!attr.is_empty()).then_some(attr);
            let image = v.edit_logical(name, Some(&previous), Some(&previous.1.embedding), attr)?;
            Ok((Change::set(image), true))
        })
    }
    pub fn vgetattr(&self, key: &[u8], name: &[u8]) -> io::Result<Option<Vec<u8>>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vgetattr(key, name)?
        {
            return Ok(res);
        }
        Ok(self
            .with_vector_row(key, name, |_, row| row.attr.map(<[u8]>::to_vec))?
            .flatten())
    }
    pub fn vemb(&self, key: &[u8], name: &[u8]) -> io::Result<Option<Vec<f32>>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vemb(key, name)?
        {
            return Ok(res);
        }
        self.with_vector_row(key, name, |c, row| c.enc.decode(c.dim, &row.embedding))
    }
    pub fn vemb_raw(&self, key: &[u8], name: &[u8]) -> io::Result<Option<VectorRaw>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vemb_raw(key, name)?
        {
            return Ok(res);
        }
        self.with_vector_row(key, name, |c, row| {
            VectorRaw::from_row(c.enc, row.embedding)
        })
    }
    pub fn vlinks(&self, key: &[u8], name: &[u8]) -> io::Result<Option<VectorNeighbors>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vlinks(key, name)?
        {
            return Ok(res);
        }
        self.with_vectors(key, |v| {
            let Some(v) = v else { return Ok(None) };
            if v.find(name)?.is_none() {
                return Ok(None);
            }
            diskann_store::NativeVector::from_logical_view(&v)?.vlinks(name)
        })
    }

    pub fn vrange(
        &self,
        key: &[u8],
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
        if count == 0 {
            // Resolve type, expiry and staged edits without visiting any names.
            self.vcard(key)?;
            return Ok(Vec::new());
        }
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vrange(key, start, end, count)?
        {
            return Ok(res);
        }
        self.with_vectors(key, |v| {
            let mut out = Vec::new();
            let Some(v) = v else { return Ok(out) };
            let first = if start == b"-" {
                0
            } else {
                let (pos, exact) = v.lower_bound(&start[1..])?;
                pos + usize::from(start[0] == b'(' && exact.is_some())
            };
            for i in first..v.count {
                if count >= 0 && out.len() == count as usize {
                    break;
                }
                let name = v.row(i)?.member;
                if past_end(name, end) {
                    break;
                }
                out.push(name.to_vec());
            }
            Ok(out)
        })
    }

    pub fn vrandmember(&self, key: &[u8], count: i64) -> io::Result<Vec<Vec<u8>>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vrandmember(key, count)?
        {
            return Ok(res);
        }
        self.with_vectors(key, |v| {
            let Some(v) = v else { return Ok(Vec::new()) };
            // Sparse swaps preserve the immutable member directory. A single
            // draw and draws with replacement need no map allocation.
            let mut swaps = std::collections::HashMap::new();
            diskann_store::sample_by(v.count, count, |i, j| {
                let id = if count > 1 && i != j {
                    let left = swaps.remove(&i).unwrap_or(i);
                    swaps.insert(j, left).unwrap_or(j)
                } else {
                    swaps.remove(&j).unwrap_or(j)
                };
                Ok(v.row(id)?.member)
            })
        })
    }

    pub fn vsim(
        &self,
        key: &[u8],
        vector: &[f32],
        count: usize,
    ) -> io::Result<Vec<(Vec<u8>, f64)>> {
        self.vsearch(
            key,
            VectorQuery::Values(vector),
            &VectorSearch {
                count,
                ..Default::default()
            },
        )
        .map(|v| {
            v.unwrap_or_default()
                .into_iter()
                .map(|h| (h.member, h.score))
                .collect()
        })
    }
    /// Missing keys are distinguished because RESP3 VSIM uses an empty array
    /// for them even when metadata options would normally produce a map.
    pub fn vsearch(
        &self,
        key: &[u8],
        query: VectorQuery<'_>,
        opt: &VectorSearch<'_>,
    ) -> io::Result<Option<Vec<VectorHit>>> {
        if opt.count == 0 {
            return Err(invalid("ERR invalid COUNT"));
        }
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vsearch(key, query, opt)?
        {
            return Ok(res);
        }
        self.with_vectors(key, |v| {
            let Some(v) = v else { return Ok(None) };
            let c = v.config;
            let q = PreparedQuery::new(
                query,
                c.dim,
                c.input_dim.max(c.dim),
                c.enc,
                v.projection,
                |name| Ok(v.find(name)?.map(|(_, row)| row.embedding)),
            )?;
            let (k, _) = q.limits(opt);
            let cosine = opt.cosine_selection(c.enc, v.count)
                && v.count <= diskann_store::flat_limit(c.enc, c.dim);
            let mut best = BinaryHeap::with_capacity(k.min(v.count));
            for id in 0..v.count {
                let row = v.row(id)?;
                if let Some(filter) = opt.filter
                    && !row.attr.is_some_and(|a| filter.matches(a))
                {
                    continue;
                }
                let (rank, dist) = if cosine {
                    let scale =
                        diskann_store::Q8Scale::new(&row.embedding.data, row.embedding.range);
                    let dot = encoding::q8_dot(&q.embedding.data, &row.embedding.data);
                    scale.scores(dot, q.embedding.range, c.dim)
                } else {
                    let dist = c.enc.distance(c.dim, &q.embedding, &row.embedding);
                    (dist, dist)
                };
                Candidate::offer(&mut best, k, opt, id as u64, rank, dist, &[]);
            }
            let mut rows = Candidate::finish(best, cosine);
            if let Some(values) = q.tie {
                diskann_store::rank_boundary(
                    &mut rows,
                    opt.count,
                    |c| c.dist,
                    |c| {
                        let row = v.row(c.id as usize).expect("already scanned row");
                        q.mismatch(values, &row.embedding.data)
                    },
                );
                rows.truncate(opt.count);
            }
            let hits = rows
                .into_iter()
                .map(|Candidate { id, dist, .. }| {
                    let row = v.row(id as usize)?;
                    Ok(VectorHit {
                        member: row.member.to_vec(),
                        score: encoding::similarity(dist),
                        attr: if opt.attributes {
                            row.attr.map(<[u8]>::to_vec)
                        } else {
                            None
                        },
                    })
                })
                .collect::<io::Result<_>>()?;
            Ok(Some(hits))
        })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/native/vector.rs"]
mod tests;
