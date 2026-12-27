//! A vector set stores its search graph, quantized vectors and member directory
//! in one value. Reads borrow that image; a mutation publishes it atomically.
pub(crate) mod diskann_store;
mod linking;
#[doc(hidden)]
pub use linking::{Link, Linkers};
mod encoding;
mod filter;
mod graph;
mod snapshot;

use super::{Change, MAX_VECTOR_DIMENSIONS, Native, NativeBackend, corrupt, invalid};
pub use encoding::Quantization;
use encoding::{Embedding, Quantization as Encoding, project};
pub use filter::VectorFilter;
use graph::{Config, Node, Update, View, pack};
pub use snapshot::{
    VectorSnapshot, VectorSnapshotConfig, VectorSnapshotNode, encode_vector_snapshot,
};
use std::{
    collections::BinaryHeap,
    hash::{BuildHasher, RandomState},
    io,
};

const VECTOR: u8 = b'v';
const MAX_SET_BYTES: usize = 64 * 1024 * 1024;
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum GraphMetric {
    Cosine,
    L2,
    Ip,
}
const DEFAULT_M: usize = 16;

#[derive(Clone, Copy)]
pub struct VectorAdd<'a> {
    pub quantization: Quantization,
    pub reduce: Option<usize>,
    pub m: usize,
    pub ef: usize,
    pub attr: Option<&'a [u8]>,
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
        input_dim: if opt.reduce.is_some() {
            vector.len()
        } else {
            0
        },
        enc: opt.quantization,
        metric: GraphMetric::Cosine,
        m: opt.m,
        uid: random() >> 1,
        serial: 0,
        entry: 0,
        max_level: 0,
        attrs: 0,
    }
}

/// The adjacent insertion-order nodes form a protected bidirectional chain at
/// level zero so pruning or deletion cannot disconnect the search graph.
fn chain(nodes: &mut [Node<'_>], id: usize) {
    for n in [
        id.checked_sub(1),
        id.checked_add(1).filter(|&v| v < nodes.len()),
    ]
    .into_iter()
    .flatten()
    {
        if !nodes[id].links[0].contains(&n) {
            nodes[id].links[0].push(n);
        }
        if !nodes[n].links[0].contains(&id) {
            nodes[n].links[0].push(id);
        }
    }
}

fn prune(c: Config, nodes: &mut [Node<'_>], id: usize, level: usize) {
    let cap = c.m * if level == 0 { 2 } else { 1 };
    if nodes[id].links[level].len() <= cap {
        return;
    }
    let mut links = std::mem::take(&mut nodes[id].links[level]);
    links.sort_unstable_by_key(|&n| {
        std::cmp::Reverse((
            level == 0 && n.abs_diff(id) == 1,
            c.rank(&nodes[id].embedding, &nodes[n].embedding),
        ))
    });
    for dropped in links.drain(cap..) {
        nodes[dropped].links[level].retain(|&n| n != id);
    }
    nodes[id].links[level] = links;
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
        self.vadd_metric(key, member, vector, opt, GraphMetric::Cosine)
    }
    pub(super) fn vadd_metric(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: VectorAdd<'_>,
        metric: GraphMetric,
    ) -> io::Result<bool> {
        check_dims(vector)?;
        if !(4..=4096).contains(&opt.m) {
            return Err(invalid("ERR invalid M"));
        }
        if !(1..=1000000).contains(&opt.ef) {
            return Err(invalid("ERR invalid EF"));
        }
        if opt.reduce.is_some_and(|n| n == 0 || n > vector.len()) {
            return Err(invalid("ERR invalid vector specification"));
        }
        if member.len() > MAX_SET_BYTES || opt.attr.is_some_and(|v| v.len() > MAX_SET_BYTES) {
            return Err(invalid("ERR vector set limit exceeded"));
        }
        if metric == GraphMetric::Cosine
            && let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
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
            c.metric = metric;
            if c.enc != opt.quantization {
                return Err(invalid(
                    "ERR asked quantization mismatch with existing vector set",
                ));
            }
            if c.m != opt.m {
                return Err(invalid(
                    "ERR asked M value mismatch with existing vector set",
                ));
            }
            if c.input_dim == 0 && c.dim != vector.len()
                || c.input_dim != 0 && opt.reduce != Some(c.dim)
            {
                return Err(dimension_mismatch(vector.len(), c.dim));
            }
            if c.input_dim == 0 && opt.reduce.is_some() {
                return Err(invalid(
                    "ERR cannot add projection to existing set without projection",
                ));
            }
            if c.input_dim != 0 && vector.len() != c.input_dim {
                return Err(projection_mismatch(vector.len(), c.input_dim));
            }
            let projected;
            let values = if c.input_dim != 0 {
                projected = view
                    .as_ref()
                    .map_or_else(|| project(vector, c.dim), |v| v.project(vector));
                &projected[..]
            } else {
                vector
            };
            let embedding = c.enc.encode(values)?;
            // A mixed transaction can create a set through the byte backend.
            // Publish the same logical image used by COPY so the next resident
            // operation can promote it without inheriting a packed graph.
            if view.is_none() && metric == GraphMetric::Cosine {
                c.serial = 1;
                let attr = opt.attr.filter(|a| !a.is_empty());
                c.attrs = usize::from(attr.is_some());
                let mut image = graph::LogicalImage::new(c, 1, opt.ef)?;
                image.push(1, member, attr, &embedding)?;
                return Ok((Change::set(image.finish()), true));
            }
            let existing = view.as_ref().map(|v| v.find(member)).transpose()?.flatten();
            let old = existing
                .map(|id| view.as_ref().unwrap().row(id))
                .transpose()?;
            let attr = match &old {
                None => opt.attr,
                Some(n) => match opt.attr {
                    None => n.attr,
                    Some(v) => (!v.is_empty()).then_some(v),
                },
            };
            if let Some(v) = &view
                && v.logical_ef.is_some()
            {
                let image = v.edit_logical(member, existing, Some(&embedding), attr)?;
                return Ok((Change::set(image), existing.is_none()));
            }
            let id = existing.unwrap_or_else(|| view.as_ref().map_or(0, |v| v.count));
            let level = old.as_ref().map_or_else(
                || ((random().trailing_zeros() / 2) as usize).min(15),
                |n| n.level,
            );
            let mut links = vec![Vec::new(); level + 1];
            if let Some(view) = &view
                && view.count != 0
            {
                let mut entry = view.descend(&embedding, level)?;
                for layer in (0..=level.min(c.max_level)).rev() {
                    let found =
                        view.search(&embedding, entry, layer, opt.ef.max(opt.m).min(view.count))?;
                    entry = found[0].1;
                    links[layer] = found
                        .into_iter()
                        .map(|(_, n)| n)
                        .filter(|&n| n != id)
                        .take(c.m)
                        .collect();
                }
            }
            let node = Node {
                member,
                attr,
                embedding,
                links,
            };
            let image = if let Some(v) = view {
                Update::new(v).put(id, node)?
            } else {
                c.serial = 1;
                pack(c, &[node])?
            };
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
            let Some(id) = v.find(member)? else {
                return Ok((Change::Keep, false));
            };
            if v.count == 1 {
                return Ok((Change::Delete, true));
            }
            if v.logical_ef.is_some() {
                let image = v.edit_logical(member, Some(id), None, None)?;
                return Ok((Change::set(image), true));
            }
            let mut nodes = v.nodes()?;
            let mut ids = (0..v.count)
                .map(|id| v.node_id(id))
                .collect::<io::Result<Vec<_>>>()?;
            nodes.remove(id);
            ids.remove(id);
            for n in &mut nodes {
                for layer in &mut n.links {
                    layer.retain(|&i| i != id);
                    for i in layer {
                        if *i > id {
                            *i -= 1;
                        }
                    }
                }
            }
            let near = id.min(nodes.len() - 1);
            chain(&mut nodes, near);
            for n in near.saturating_sub(1)..=(near + 1).min(nodes.len() - 1) {
                prune(v.config, &mut nodes, n, 0);
            }
            Ok((
                Change::set(graph::pack_snapshot(
                    v.config,
                    &nodes,
                    v.projection,
                    &ids,
                    false,
                )?),
                true,
            ))
        })
    }
    pub fn vinfo(&self, key: &[u8]) -> io::Result<Option<VectorInfo>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(info) = vb.vec_vinfo(key)?
        {
            return Ok(Some(info));
        }
        self.with_vectors(key, |v| {
            Ok(v.map(|v| {
                let c = v.config;
                VectorInfo {
                    encoding: c.enc,
                    m: c.m,
                    dim: c.dim,
                    input: c.input_dim,
                    count: v.count,
                    level: c.max_level,
                    attrs: c.attrs,
                    uid: c.uid,
                    serial: c.serial,
                }
            }))
        })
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
        self.with_vectors(key, |v| {
            Ok(v.map(|v| v.find(name)).transpose()?.flatten().is_some())
        })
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
            let Some(id) = v.find(name)? else {
                return Ok((Change::Keep, false));
            };
            let attr = (!attr.is_empty()).then_some(attr);
            let image = if v.logical_ef.is_some() {
                v.edit_logical(name, Some(id), Some(&v.row(id)?.embedding), attr)?
            } else {
                Update::new(v).set_attr(id, attr)?
            };
            Ok((Change::set(image), true))
        })
    }
    pub fn vgetattr(&self, key: &[u8], name: &[u8]) -> io::Result<Option<Vec<u8>>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vgetattr(key, name)?
        {
            return Ok(res);
        }
        self.with_vectors(key, |v| {
            let Some(v) = v else { return Ok(None) };
            let Some(id) = v.find(name)? else {
                return Ok(None);
            };
            Ok(v.row(id)?.attr.map(<[u8]>::to_vec))
        })
    }
    pub fn vemb(&self, key: &[u8], name: &[u8]) -> io::Result<Option<Vec<f32>>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vemb(key, name)?
        {
            return Ok(res);
        }
        self.with_vectors(key, |v| {
            let Some(v) = v else { return Ok(None) };
            let Some(id) = v.find(name)? else {
                return Ok(None);
            };
            Ok(Some(
                v.config.enc.decode(v.config.dim, &v.row(id)?.embedding),
            ))
        })
    }
    pub fn vemb_raw(&self, key: &[u8], name: &[u8]) -> io::Result<Option<VectorRaw>> {
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vemb_raw(key, name)?
        {
            return Ok(res);
        }
        self.with_vectors(key, |v| {
            let Some(v) = v else { return Ok(None) };
            let Some(id) = v.find(name)? else {
                return Ok(None);
            };
            let e = v.row(id)?.embedding;
            Ok(Some(VectorRaw {
                encoding: v.config.enc,
                data: e.data.into_owned(),
                norm: e.l2,
                range: e.range,
            }))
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
            let Some(id) = v.find(name)? else {
                return Ok(None);
            };
            if v.logical_ef.is_some() {
                return diskann_store::NativeVector::from_logical_view(&v)?.vlinks(name);
            }
            let row = v.row(id)?;
            let c = v.config;
            (0..=row.level)
                .rev()
                .map(|layer| {
                    row.neighbors(layer)?
                        .iter()
                        .map(|&i| {
                            let other = v.row(u32::from_le_bytes(i) as usize)?;
                            Ok((
                                other.member.to_vec(),
                                f64::from(c.enc.similarity(
                                    c.dim,
                                    &row.embedding,
                                    &other.embedding,
                                )),
                            ))
                        })
                        .collect()
                })
                .collect::<io::Result<_>>()
                .map(Some)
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
        if let Some(vb) = self.0.native_set_store().and_then(|s| s.vector_backend())
            && let Some(res) = vb.vec_vrange(key, start, end, count)?
        {
            return Ok(res);
        }
        self.with_vectors(key, |v| {
            let mut out = Vec::new();
            let Some(v) = v else { return Ok(out) };
            for i in 0..v.count {
                if count >= 0 && out.len() == count as usize {
                    break;
                }
                let name = v.row(v.sorted_id(i)?)?.member;
                if end != b"+" && (name > &end[1..] || name == &end[1..] && end[0] == b'(') {
                    break;
                }
                if start == b"-" || name > &start[1..] || name == &start[1..] && start[0] == b'[' {
                    out.push(name.to_vec());
                }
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
            let mut out = Vec::new();
            let Some(v) = v else { return Ok(out) };
            if v.count == 0 {
                return Ok(out);
            }
            let amount = if count < 0 {
                usize::try_from(count.unsigned_abs()).unwrap_or(usize::MAX)
            } else {
                (count as usize).min(v.count)
            };
            let mut charged = 0usize;
            let mut state = RandomState::new().hash_one(0usize);
            let start = state as usize % v.count;
            for i in 0..amount {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let id = if count < 0 {
                    ((u128::from(state) * v.count as u128) >> 64) as usize
                } else {
                    (start + i) % v.count
                };
                let member = v.row(id)?.member;
                charged = charged.saturating_add(member.len() + std::mem::size_of::<Vec<u8>>());
                if charged > MAX_SET_BYTES {
                    return Err(invalid("ERR reply exceeds service limit"));
                }
                out.push(member.to_vec());
            }
            Ok(out)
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
            let q = match query {
                VectorQuery::Values(vec) => {
                    check_dims(vec)?;
                    if vec.len() == c.dim {
                        c.enc.encode(vec)?
                    } else if vec.len() == c.input_dim {
                        c.enc.encode(&v.project(vec))?
                    } else if c.input_dim != 0 {
                        return Err(projection_mismatch(vec.len(), c.input_dim));
                    } else {
                        return Err(dimension_mismatch(vec.len(), c.dim));
                    }
                }
                VectorQuery::Element(name) => {
                    let id = v
                        .find(name)?
                        .ok_or_else(|| invalid("ERR element not found in set"))?;
                    c.enc.encode(&c.enc.decode(c.dim, &v.row(id)?.embedding))?
                }
            };
            if v.count == 0 {
                return Ok(Some(Vec::new()));
            }
            let scan = opt.truth || v.logical_ef.is_some();
            let mut best = BinaryHeap::new();
            let mut collect = |id: usize, rank: u32| -> io::Result<()> {
                let row = v.row(id)?;
                let distance = if c.metric == GraphMetric::Cosine {
                    let bits = if rank & (1 << 31) == 0 {
                        !rank
                    } else {
                        rank ^ (1 << 31)
                    };
                    -f32::from_bits(bits)
                } else {
                    c.enc.distance(c.dim, &q, &row.embedding)
                };
                if f64::from(distance) / 2.0 > opt.epsilon {
                    return Ok(());
                }
                if scan
                    && let Some(filter) = opt.filter
                    && !row.attr.is_some_and(|attr| filter.matches(attr))
                {
                    return Ok(());
                }
                let hit = (std::cmp::Reverse(rank), row.member, id, distance.to_bits());
                if best.len() < opt.count {
                    best.push(hit);
                } else if hit < *best.peek().unwrap() {
                    *best.peek_mut().unwrap() = hit;
                }
                Ok(())
            };
            if scan {
                for id in 0..v.count {
                    collect(id, c.rank(&q, &v.row(id)?.embedding))?;
                }
            } else {
                let entry = v.descend(&q, 0)?;
                let ef = opt.ef.max(opt.count).min(v.count);
                let candidates = if let Some(filter) = opt.filter {
                    let effort = opt
                        .filter_ef
                        .unwrap_or_else(|| opt.count.saturating_mul(100));
                    v.search_layer(&q, entry, 0, ef, Some(effort), |id| {
                        Ok(v.row(id)?.attr.is_some_and(|attr| filter.matches(attr)))
                    })?
                } else {
                    v.search(&q, entry, 0, ef)?
                };
                for (rank, id) in candidates {
                    collect(id, rank)?;
                }
            }
            let hits = best
                .into_sorted_vec()
                .into_iter()
                .map(|(_, name, id, distance)| {
                    Ok(VectorHit {
                        member: name.to_vec(),
                        score: 1.0 - f64::from(f32::from_bits(distance)) / 2.0,
                        attr: if opt.attributes {
                            v.row(id)?.attr.map(<[u8]>::to_vec)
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
