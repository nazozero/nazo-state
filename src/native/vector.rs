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
            let image = Update::new(v).set_attr(id, (!attr.is_empty()).then_some(attr))?;
            Ok((Change::set(image), true))
        })
    }
    pub fn vgetattr(&self, key: &[u8], name: &[u8]) -> io::Result<Option<Vec<u8>>> {
        self.with_vectors(key, |v| {
            let Some(v) = v else { return Ok(None) };
            let Some(id) = v.find(name)? else {
                return Ok(None);
            };
            Ok(v.row(id)?.attr.map(<[u8]>::to_vec))
        })
    }
    pub fn vemb(&self, key: &[u8], name: &[u8]) -> io::Result<Option<Vec<f32>>> {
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
        self.with_vectors(key, |v| {
            let Some(v) = v else { return Ok(None) };
            let Some(id) = v.find(name)? else {
                return Ok(None);
            };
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
            if opt.count == 0 {
                return Err(invalid("ERR invalid COUNT"));
            }
            if v.count == 0 {
                return Ok(Some(Vec::new()));
            }
            let mut best = BinaryHeap::new();
            let mut collect = |id: usize, row, rank: u32| -> io::Result<()> {
                let row: graph::Row<'_> = row;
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
            if opt.truth {
                for id in 0..v.count {
                    let row = v.row(id)?;
                    let rank = c.rank(&q, &row.embedding);
                    collect(id, row, rank)?;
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
                    collect(id, v.row(id)?, rank)?;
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
mod tests {
    use super::*;
    use crate::ByteStore;

    #[test]
    fn quantized_embeddings_attributes_and_updates() -> io::Result<()> {
        let db = Native::new(ByteStore::new(2));
        assert!(db.vsim(b"k", &[1.0], 1)?.is_empty());
        for (i, encoding) in [Quantization::Float, Quantization::Q8, Quantization::Binary]
            .into_iter()
            .enumerate()
        {
            let key = [i as u8];
            let opt = VectorAdd {
                quantization: encoding,
                attr: Some(br#"{"price":10}"#),
                ..Default::default()
            };
            assert!(db.vadd_with(&key, b"a", &[3.0, -4.0], opt)?);
            assert!(db.vadd_with(&key, b"b", &[-3.0, 4.0], VectorAdd { attr: None, ..opt })?);
            assert_eq!(db.key_type(&key)?, "vectorset");
            assert!(db.get(&key).is_err());
            let raw = db.vemb_raw(&key, b"a")?.unwrap();
            assert_eq!(raw.norm, 5.0);
            assert_eq!(raw.data.len(), encoding.bytes(2));
            let coordinates = db.vemb(&key, b"a")?.unwrap();
            if encoding == Quantization::Binary {
                assert_eq!(coordinates, [1.0, -1.0]);
            } else {
                assert!((coordinates[0] - 3.0).abs() < 0.03);
            }
            let filter = VectorFilter::parse(br#".price in [10, 20] and .price ** 2 == 100"#)?;
            let hits = db
                .vsearch(
                    &key,
                    VectorQuery::Element(b"a"),
                    &VectorSearch {
                        filter: Some(&filter),
                        attributes: true,
                        ..Default::default()
                    },
                )?
                .unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].member, b"a");
            assert!(hits[0].score > 0.99);
            assert_eq!(hits[0].attr.as_deref(), opt.attr);
            assert!(db.vadd_with(&key, b"a", &[f32::NAN, 1.0], opt).is_err());
            assert!(db.vadd_with(&key, b"a", &[0.0], opt).is_err());
            assert!(db.vsetattr(&key, b"a", b"")?);
            assert_eq!(db.vgetattr(&key, b"a")?, None);
            assert!(db.vsim(&key, &[1.0, 1.0], 0).is_err());
            assert!(!db.vrem(&key, b"missing")?);
            assert!(db.vrem(&key, b"a")?);
            assert!(db.vrem(&key, b"b")?);
            assert_eq!(db.key_type(&key)?, "none");
        }
        Ok(())
    }

    #[test]
    fn graph_survives_deletion_replacement_and_projection() -> io::Result<()> {
        let db = Native::new(ByteStore::new(2));
        let opt = VectorAdd {
            m: 4,
            ef: 8,
            reduce: Some(3),
            ..Default::default()
        };
        for i in 0..128u8 {
            db.vadd_with(b"k", &[i], &[f32::from(i), 1.0, -1.0, 3.0], opt)?;
        }
        for i in (0..128u8).step_by(3) {
            assert!(db.vrem(b"k", &[i])?);
        }
        for i in (1..128u8).step_by(3) {
            assert!(!db.vadd_with(b"k", &[i], &[-1.0, f32::from(i), 2.0, -4.0], opt)?);
        }
        let query = [0.2, 0.5, -1.0, 3.0];
        let search = |truth| {
            db.vsearch(
                b"k",
                VectorQuery::Values(&query),
                &VectorSearch {
                    truth,
                    count: 1000,
                    ..Default::default()
                },
            )
        };
        let approximate = search(false)?.unwrap();
        let exact = search(true)?.unwrap();
        assert_eq!(approximate.len(), 85);
        assert!(
            approximate
                .iter()
                .zip(exact)
                .all(|(a, b)| a.member == b.member && a.score == b.score)
        );
        assert_eq!(db.vinfo(b"k")?.unwrap().input, 4);
        for hit in approximate {
            for layer in db.vlinks(b"k", &hit.member)?.unwrap() {
                for (neighbor, _) in layer {
                    assert!(db.visim_neighbor(b"k", &neighbor, &hit.member)?);
                }
            }
        }
        Ok(())
    }
    impl<B: NativeBackend> Native<B> {
        fn visim_neighbor(&self, key: &[u8], neighbor: &[u8], member: &[u8]) -> io::Result<bool> {
            Ok(self
                .vlinks(key, neighbor)?
                .unwrap()
                .iter()
                .flatten()
                .any(|(n, _)| n == member))
        }
    }
}
