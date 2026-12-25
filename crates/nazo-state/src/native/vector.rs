//! A vector set stores its search graph, quantized vectors and member directory
//! in one value. Reads borrow that image; a mutation publishes it atomically.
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
#[derive(Clone, Copy)]
pub struct VectorHitRef<'a> {
    pub member: &'a [u8],
    pub score: f64,
    pub attr: Option<&'a [u8]>,
}
pub struct VectorHit {
    pub member: Vec<u8>,
    pub score: f64,
    pub attr: Option<Vec<u8>>,
}
#[derive(Clone, Copy)]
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
pub struct VectorRawRef<'a> {
    pub encoding: Quantization,
    pub data: &'a [u8],
    pub norm: f32,
    pub range: f32,
}
/// Validated native embedding, borrowing the member's encoded coordinates.
pub struct VectorEmbeddingRef<'a> {
    dimension: usize,
    encoding: Quantization,
    embedding: Embedding<'a>,
}

impl VectorEmbeddingRef<'_> {
    pub fn dimension(&self) -> usize {
        self.dimension
    }

    pub fn decode(&self) -> Vec<f32> {
        self.encoding.decode(self.dimension, &self.embedding)
    }

    pub fn raw(&self) -> VectorRawRef<'_> {
        VectorRawRef {
            encoding: self.encoding,
            data: &self.embedding.data,
            norm: self.embedding.l2,
            range: self.embedding.range,
        }
    }

    fn into_raw(self) -> VectorRaw {
        VectorRaw {
            encoding: self.encoding,
            data: self.embedding.data.into_owned(),
            norm: self.embedding.l2,
            range: self.embedding.range,
        }
    }
}
pub type VectorNeighbors = Vec<Vec<(Vec<u8>, f64)>>;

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

/// Sorted member names borrowed from one immutable vector-set snapshot.
pub struct VectorRangeNames<'a> {
    view: Option<View<'a>>,
    indices: std::ops::Range<usize>,
}
impl VectorRangeNames<'_> {
    pub fn len(&self) -> usize {
        self.indices.len()
    }
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}
impl<'a> Iterator for VectorRangeNames<'a> {
    type Item = io::Result<&'a [u8]>;
    fn next(&mut self) -> Option<Self::Item> {
        let index = self.indices.next()?;
        let view = self.view.as_ref()?;
        Some(
            view.sorted_id(index)
                .and_then(|id| view.row(id))
                .map(|row| row.member),
        )
    }
}

/// One random sample sequence over an immutable vector-set snapshot.
pub struct VectorRandomNames<'a> {
    view: Option<View<'a>>,
    remaining: usize,
    state: u64,
    next: usize,
    repeat: bool,
    charged: usize,
}
impl VectorRandomNames<'_> {
    pub fn len(&self) -> usize {
        self.remaining
    }
    pub fn is_empty(&self) -> bool {
        self.remaining == 0
    }
}
impl<'a> Iterator for VectorRandomNames<'a> {
    type Item = io::Result<&'a [u8]>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.charged == 0 && self.remaining > MAX_SET_BYTES / std::mem::size_of::<Vec<u8>>() {
            self.remaining = 0;
            return Some(Err(invalid("ERR reply exceeds service limit")));
        }
        self.remaining = self.remaining.checked_sub(1)?;
        let view = self.view.as_ref()?;
        let id = if self.repeat {
            self.state = self.state.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((u128::from(self.state) * view.count as u128) >> 64) as usize
        } else {
            let id = self.next;
            self.next = if id + 1 == view.count { 0 } else { id + 1 };
            id
        };
        Some(view.row(id).and_then(|row| {
            self.charged = self
                .charged
                .saturating_add(row.member.len() + std::mem::size_of::<Vec<u8>>());
            if self.charged > MAX_SET_BYTES {
                return Err(invalid("ERR reply exceeds service limit"));
            }
            Ok(row.member)
        }))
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
        self.vadd_metric_impl::<false>(key, member, vector, opt, metric, (0, 0))
    }
    pub fn vadd_with_bounded(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: VectorAdd<'_>,
        byte_limit: usize,
        work: usize,
    ) -> io::Result<bool> {
        self.vadd_metric_impl::<true>(
            key,
            member,
            vector,
            opt,
            GraphMetric::Cosine,
            (byte_limit, work),
        )
    }
    fn vadd_metric_impl<const BOUNDED: bool>(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: VectorAdd<'_>,
        metric: GraphMetric,
        (byte_limit, work): (usize, usize),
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
            if BOUNDED {
                let projection = c.input_dim.saturating_mul(c.dim);
                let (nodes, levels) = view.as_ref().map_or((0usize, 1usize), |v| {
                    (v.count, v.config.max_level.saturating_add(1).max(16))
                });
                let degree = c.m.min(nodes.saturating_add(1));
                // Bound the maximum number of visited rows over the graph
                // layers and the affected neighbor-pruning work before the edit.
                let visits = nodes
                    .saturating_mul(levels)
                    .saturating_add(degree.saturating_mul(degree).saturating_mul(levels));
                if visits.saturating_mul(c.dim).saturating_add(projection) > work {
                    return Err(crate::resource_limit("vector update exceeds work budget"));
                }
                let added = member
                    .len()
                    .saturating_add(opt.attr.map_or(0, <[u8]>::len))
                    .saturating_add(c.enc.bytes(c.dim))
                    .saturating_add(degree.saturating_mul(levels).saturating_mul(8))
                    .saturating_add(128);
                let added = if previous.is_none() {
                    added.saturating_add(projection.saturating_mul(4))
                } else {
                    added
                };
                if previous.map_or(0, <[u8]>::len).saturating_add(added) > byte_limit {
                    return Err(crate::resource_limit("vector set exceeds value budget"));
                }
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
            let existing = view.as_ref().map(|v| v.find(member)).transpose()?.flatten();
            let old = existing
                .map(|id| view.as_ref().unwrap().row(id))
                .transpose()?;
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
            let attr = match old {
                None => opt.attr,
                Some(n) => match opt.attr {
                    None => n.attr,
                    Some(v) => (!v.is_empty()).then_some(v),
                },
            };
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
        self.vrem_impl::<false>(key, member, 0, 0)
    }
    pub fn vrem_bounded(
        &self,
        key: &[u8],
        member: &[u8],
        byte_limit: usize,
        work: usize,
    ) -> io::Result<bool> {
        self.vrem_impl::<true>(key, member, byte_limit, work)
    }
    fn vrem_impl<const BOUNDED: bool>(
        &self,
        key: &[u8],
        member: &[u8],
        byte_limit: usize,
        work: usize,
    ) -> io::Result<bool> {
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
            if BOUNDED {
                if bytes.len() > byte_limit {
                    return Err(crate::resource_limit("vector set exceeds value budget"));
                }
                let c = v.config;
                if bytes
                    .len()
                    .saturating_div(4)
                    .saturating_add(c.dim.saturating_mul(c.m.min(v.count)).saturating_mul(6))
                    > work
                {
                    return Err(crate::resource_limit("vector update exceeds work budget"));
                }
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
        self.with_vectors(key, |v| Ok(v.map_or(0, |v| v.count)))
    }
    pub fn vdim(&self, key: &[u8]) -> io::Result<usize> {
        self.with_vectors(key, |v| Ok(v.map_or(0, |v| v.config.dim)))
    }
    pub fn vismember(&self, key: &[u8], name: &[u8]) -> io::Result<bool> {
        self.with_vectors(key, |v| {
            Ok(v.map(|v| v.find(name)).transpose()?.flatten().is_some())
        })
    }
    pub fn vsetattr(&self, key: &[u8], name: &[u8], attr: &[u8]) -> io::Result<bool> {
        self.vsetattr_impl::<false>(key, name, attr, 0)
    }
    pub fn vsetattr_bounded(
        &self,
        key: &[u8],
        name: &[u8],
        attr: &[u8],
        byte_limit: usize,
    ) -> io::Result<bool> {
        self.vsetattr_impl::<true>(key, name, attr, byte_limit)
    }
    fn vsetattr_impl<const BOUNDED: bool>(
        &self,
        key: &[u8],
        name: &[u8],
        attr: &[u8],
        byte_limit: usize,
    ) -> io::Result<bool> {
        self.edit(key, |previous| {
            let Some(bytes) = previous else {
                return Ok((Change::Keep, false));
            };
            let v = View::open(bytes)?;
            let Some(id) = v.find(name)? else {
                return Ok((Change::Keep, false));
            };
            if attr.len() > MAX_SET_BYTES {
                return Err(invalid("ERR vector set limit exceeded"));
            }
            if BOUNDED
                && bytes
                    .len()
                    .saturating_sub(v.row(id)?.attr.map_or(0, <[u8]>::len))
                    .saturating_add(attr.len())
                    > byte_limit
            {
                return Err(crate::resource_limit("vector set exceeds value budget"));
            }
            let image = Update::new(v).set_attr(id, (!attr.is_empty()).then_some(attr))?;
            Ok((Change::set(image), true))
        })
    }
    pub fn vgetattr(&self, key: &[u8], name: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.with_vector_attr(key, name, |value| Ok(value.map(<[u8]>::to_vec)))
    }
    pub fn with_vector_attr<R>(
        &self,
        key: &[u8],
        name: &[u8],
        read: impl FnOnce(Option<&[u8]>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.with_vectors(key, |v| {
            let Some(v) = v else { return read(None) };
            let Some(id) = v.find(name)? else {
                return read(None);
            };
            read(v.row(id)?.attr)
        })
    }
    pub fn vemb(&self, key: &[u8], name: &[u8]) -> io::Result<Option<Vec<f32>>> {
        self.with_vector_embedding(key, name, |embedding| Ok(embedding.map(|e| e.decode())))
    }

    pub fn vemb_raw(&self, key: &[u8], name: &[u8]) -> io::Result<Option<VectorRaw>> {
        self.with_vector_embedding(key, name, |embedding| {
            Ok(embedding.map(VectorEmbeddingRef::into_raw))
        })
    }

    pub fn with_vector_embedding<R>(
        &self,
        key: &[u8],
        name: &[u8],
        read: impl FnOnce(Option<VectorEmbeddingRef<'_>>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.with_vectors(key, |v| {
            let Some(v) = v else { return read(None) };
            let Some(id) = v.find(name)? else {
                return read(None);
            };
            read(Some(VectorEmbeddingRef {
                dimension: v.config.dim,
                encoding: v.config.enc,
                embedding: v.row(id)?.embedding,
            }))
        })
    }
    pub fn vlinks(&self, key: &[u8], name: &[u8]) -> io::Result<Option<VectorNeighbors>> {
        self.with_vector_links(key, name, true, None, |layers| {
            Ok(layers.map(|layers| {
                layers
                    .iter()
                    .map(|links| {
                        links
                            .iter()
                            .map(|hit| (hit.member.to_vec(), hit.score))
                            .collect()
                    })
                    .collect()
            }))
        })
    }

    pub fn with_vector_links<R>(
        &self,
        key: &[u8],
        name: &[u8],
        scores: bool,
        budget: Option<(usize, usize, usize)>,
        read: impl FnOnce(Option<&[Vec<VectorHitRef<'_>>]>) -> io::Result<R>,
    ) -> io::Result<R> {
        match budget {
            Some((items, bytes, units)) => {
                self.vector_links_impl::<true, _>(key, name, scores, (items, bytes, units), read)
            }
            None => self.vector_links_impl::<false, _>(key, name, scores, (0, 0, 0), read),
        }
    }

    fn vector_links_impl<const BOUNDED: bool, R>(
        &self,
        key: &[u8],
        name: &[u8],
        scores: bool,
        (max_items, max_bytes, max_units): (usize, usize, usize),
        read: impl FnOnce(Option<&[Vec<VectorHitRef<'_>>]>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.with_vectors(key, |v| {
            let Some(v) = v else { return read(None) };
            let Some(id) = v.find(name)? else {
                return read(None);
            };
            let row = v.row(id)?;
            let c = v.config;
            let mut items = row.level + 2;
            let mut bytes = items.saturating_mul(8);
            let mut units = 0usize;
            if BOUNDED && items > max_items {
                return Err(crate::resource_limit("command reply exceeds budget"));
            }
            let mut layers = Vec::new();
            for layer in (0..=row.level).rev() {
                let neighbors = row.neighbors(layer)?;
                if BOUNDED {
                    items = items
                        .saturating_add(neighbors.len().saturating_mul(1 + usize::from(scores)));
                    units = units.saturating_add(neighbors.len().saturating_mul(if scores {
                        c.dim
                    } else {
                        1
                    }));
                    if items > max_items || units > max_units {
                        return Err(crate::resource_limit("command reply exceeds budget"));
                    }
                }
                let mut links = Vec::with_capacity(neighbors.len());
                for &i in neighbors {
                    let other = v.row(u32::from_le_bytes(i) as usize)?;
                    if BOUNDED {
                        bytes = bytes.saturating_add(other.member.len()).saturating_add(80);
                        if bytes > max_bytes {
                            return Err(crate::resource_limit("command reply exceeds budget"));
                        }
                    }
                    let score = if scores {
                        f64::from(c.enc.similarity(c.dim, &row.embedding, &other.embedding))
                    } else {
                        0.0
                    };
                    links.push(VectorHitRef {
                        member: other.member,
                        score,
                        attr: None,
                    });
                }
                layers.push(links);
            }
            read(Some(&layers))
        })
    }

    pub fn vrange(
        &self,
        key: &[u8],
        start: &[u8],
        end: &[u8],
        count: i64,
    ) -> io::Result<Vec<Vec<u8>>> {
        self.with_vector_range(key, start, end, count, |rows| {
            let mut result = Vec::with_capacity(rows.len());
            for name in rows {
                result.push(name?.to_vec());
            }
            Ok(result)
        })
    }

    pub fn with_vector_range<R>(
        &self,
        key: &[u8],
        start: &[u8],
        end: &[u8],
        count: i64,
        read: impl FnOnce(VectorRangeNames<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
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
        self.with_vectors(key, |view| {
            let (lo, hi) = if let Some(v) = &view {
                let mut lo = 0;
                let mut hi = v.count;
                if start != b"-" {
                    while lo < hi {
                        let mid = lo.midpoint(hi);
                        let name = v.row(v.sorted_id(mid)?)?.member;
                        if name < &start[1..] || name == &start[1..] && start[0] == b'(' {
                            lo = mid + 1;
                        } else {
                            hi = mid;
                        }
                    }
                }
                let begin = lo;
                hi = if count < 0 {
                    v.count
                } else {
                    v.count.min(begin.saturating_add(count as usize))
                };
                if end != b"+" {
                    while lo < hi {
                        let mid = lo.midpoint(hi);
                        let name = v.row(v.sorted_id(mid)?)?.member;
                        if name < &end[1..] || name == &end[1..] && end[0] == b'[' {
                            lo = mid + 1;
                        } else {
                            hi = mid;
                        }
                    }
                }
                (begin, hi)
            } else {
                (0, 0)
            };
            read(VectorRangeNames {
                view,
                indices: lo..hi,
            })
        })
    }

    pub fn vrandmember(&self, key: &[u8], count: i64) -> io::Result<Vec<Vec<u8>>> {
        self.with_vector_random(key, count, |rows| {
            // A negative count may be enormous; only the distinct sample
            // has a safe count bounded by the existing vector set.
            let mut result = if count < 0 {
                Vec::new()
            } else {
                Vec::with_capacity(rows.len())
            };
            for name in rows {
                result.push(name?.to_vec());
            }
            Ok(result)
        })
    }

    pub fn with_vector_random<R>(
        &self,
        key: &[u8],
        count: i64,
        read: impl FnOnce(VectorRandomNames<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.with_vectors(key, |view| {
            let total = view.as_ref().map_or(0, |v| v.count);
            let amount = if total == 0 {
                0
            } else if count < 0 {
                usize::try_from(count.unsigned_abs()).unwrap_or(usize::MAX)
            } else {
                (count as usize).min(total)
            };
            let state = if amount == 0 {
                0
            } else {
                RandomState::new().hash_one(0usize)
            };
            let start = if total == 0 {
                0
            } else {
                state as usize % total
            };
            read(VectorRandomNames {
                view,
                remaining: amount,
                state,
                next: start,
                repeat: count < 0,
                charged: 0,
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
        self.with_vectors(key, |v| {
            let Some(v) = v else { return Ok(None) };
            let mut work = graph::SearchWork {
                visits: 0,
                units: 0,
                bytes: 0,
            };
            let hits = ranked_search::<false>(&v, query, opt, &mut work)?
                .into_iter()
                .map(|rank| {
                    let hit = ranked_hit(&v, rank, opt.attributes)?;
                    Ok(VectorHit {
                        member: hit.member.to_vec(),
                        score: hit.score,
                        attr: hit.attr.map(<[u8]>::to_vec),
                    })
                })
                .collect::<io::Result<Vec<_>>>()?;
            Ok(Some(hits))
        })
    }
    pub fn with_vector_search<R>(
        &self,
        key: &[u8],
        query: VectorQuery<'_>,
        opt: &VectorSearch<'_>,
        budget: Option<(usize, usize, usize, usize)>,
        read: impl FnOnce(Option<&[VectorHitRef<'_>]>) -> io::Result<R>,
    ) -> io::Result<R> {
        match budget {
            Some((rows, units, bytes, reply)) => self.vector_search_impl::<true, _>(
                key,
                query,
                opt,
                graph::SearchWork {
                    visits: rows,
                    units,
                    bytes,
                },
                reply,
                read,
            ),
            None => self.vector_search_impl::<false, _>(
                key,
                query,
                opt,
                graph::SearchWork {
                    visits: 0,
                    units: 0,
                    bytes: 0,
                },
                0,
                read,
            ),
        }
    }
    fn vector_search_impl<const BOUNDED: bool, R>(
        &self,
        key: &[u8],
        query: VectorQuery<'_>,
        opt: &VectorSearch<'_>,
        mut work: graph::SearchWork,
        reply_limit: usize,
        read: impl FnOnce(Option<&[VectorHitRef<'_>]>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.with_vectors(key, |v| {
            let Some(v) = v else { return read(None) };
            let ranked = ranked_search::<BOUNDED>(&v, query, opt, &mut work)?;
            let mut size = 8usize;
            let hits = ranked
                .into_iter()
                .map(|rank| {
                    let hit = ranked_hit(&v, rank, opt.attributes)?;
                    if BOUNDED {
                        size = size
                            .saturating_add(hit.member.len())
                            .saturating_add(hit.attr.map_or(0, <[u8]>::len))
                            .saturating_add(80);
                        if size > reply_limit {
                            return Err(crate::resource_limit("command reply exceeds budget"));
                        }
                    }
                    Ok(hit)
                })
                .collect::<io::Result<Vec<_>>>()?;
            read(Some(&hits))
        })
    }
}

type RankedHit<'a> = (std::cmp::Reverse<u32>, &'a [u8], usize, u32);

fn ranked_search<'a, const BOUNDED: bool>(
    v: &View<'a>,
    query: VectorQuery<'_>,
    opt: &VectorSearch<'_>,
    work: &mut graph::SearchWork,
) -> io::Result<Vec<RankedHit<'a>>> {
    let c = v.config;
    let q = match query {
        VectorQuery::Values(vec) => {
            check_dims(vec)?;
            if vec.len() == c.dim {
                c.enc.encode(vec)?
            } else if vec.len() == c.input_dim {
                if BOUNDED {
                    work.charge(0, c.dim.saturating_mul(vec.len()), 0)?;
                }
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
    if opt.count == 0 {
        return Err(invalid("ERR invalid COUNT"));
    }
    if v.count == 0 {
        return Ok(Vec::new());
    }
    let mut best = BinaryHeap::new();
    let mut collect = |id: usize, rank: u32, work: &mut graph::SearchWork| -> io::Result<()> {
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
        if opt.truth
            && let Some(filter) = opt.filter
        {
            let Some(attr) = row.attr else { return Ok(()) };
            if BOUNDED {
                work.charge(0, filter.work_bound(attr.len()), attr.len())?;
            }
            if !filter.matches(attr) {
                return Ok(());
            }
        }
        let hit = (std::cmp::Reverse(rank), row.member, id, distance.to_bits());
        if best.len() < opt.count {
            best.push(hit);
        } else if hit < *best.peek().unwrap() {
            *best.peek_mut().unwrap() = hit;
        }
        Ok(())
    };
    if opt.truth {
        for id in 0..v.count {
            if BOUNDED {
                work.charge(1, c.dim, 0)?;
            }
            collect(id, c.rank(&q, &v.row(id)?.embedding), work)?;
        }
    } else {
        let entry = v.descend_impl::<BOUNDED>(&q, 0, work)?;
        let ef = opt.ef.max(opt.count).min(v.count);
        let candidates = if let Some(filter) = opt.filter {
            let effort = opt
                .filter_ef
                .unwrap_or_else(|| opt.count.saturating_mul(100));
            v.search_layer_impl::<BOUNDED>(
                &q,
                entry,
                0,
                (ef, Some(effort)),
                |id, work| {
                    let Some(attr) = v.row(id)?.attr else {
                        return Ok(false);
                    };
                    if BOUNDED {
                        work.charge(0, filter.work_bound(attr.len()), attr.len())?;
                    }
                    Ok(filter.matches(attr))
                },
                work,
            )?
        } else {
            v.search_layer_impl::<BOUNDED>(&q, entry, 0, (ef, None), |_, _| Ok(true), work)?
        };
        for (rank, id) in candidates {
            collect(id, rank, work)?;
        }
    }
    Ok(best.into_sorted_vec())
}

fn ranked_hit<'a>(
    v: &View<'a>,
    (_, member, id, distance): RankedHit<'a>,
    attributes: bool,
) -> io::Result<VectorHitRef<'a>> {
    Ok(VectorHitRef {
        member,
        score: 1.0 - f64::from(f32::from_bits(distance)) / 2.0,
        attr: if attributes { v.row(id)?.attr } else { None },
    })
}

#[cfg(test)]
#[path = "../../tests/unit/native/vector.rs"]
mod tests;
