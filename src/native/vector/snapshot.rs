//! Lossless interchange of a vector graph without re-quantizing its members.
use super::{
    GraphMetric, MAX_SET_BYTES, MAX_VECTOR_DIMENSIONS, Quantization, VectorInfo, corrupt,
    encoding::Embedding,
    graph::{Config, Node, View, pack_snapshot},
    random,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Clone, Copy)]
pub struct VectorSnapshotConfig<'a> {
    pub encoding: Quantization,
    pub dimensions: usize,
    pub input_dimensions: usize,
    pub m: usize,
    /// Row-major little-endian float coefficients. None uses the deterministic
    /// Hadamard projection when input_dimensions is nonzero.
    pub projection: Option<&'a [u8]>,
}

pub struct VectorSnapshotNode<'a> {
    pub id: u64,
    pub member: &'a [u8],
    pub attributes: Option<&'a [u8]>,
    pub vector: &'a [u8],
    pub norm: f32,
    pub range: f32,
    /// Each layer contains the persistent identities of its neighbors.
    pub links: Vec<Vec<u64>>,
}

pub struct VectorSnapshot<'a>(View<'a>);

impl<'a> VectorSnapshot<'a> {
    pub fn open(raw: &'a [u8]) -> io::Result<Self> {
        let view = View::open(raw)?;
        if view.config.metric != GraphMetric::Cosine {
            return Err(corrupt());
        }
        Ok(Self(view))
    }

    pub fn config(&self) -> VectorSnapshotConfig<'a> {
        let c = self.0.config;
        VectorSnapshotConfig {
            encoding: c.enc,
            dimensions: c.dim,
            input_dimensions: c.input_dim,
            m: c.m,
            projection: self.0.projection,
        }
    }

    pub fn info(&self) -> VectorInfo {
        let c = self.0.config;
        VectorInfo {
            encoding: c.enc,
            m: c.m,
            dim: c.dim,
            input: c.input_dim,
            count: self.0.count,
            level: c.max_level,
            attrs: c.attrs,
            uid: c.uid,
            serial: c.serial,
        }
    }

    pub fn entry(&self) -> usize {
        self.0.config.entry
    }

    pub fn node(&self, id: usize) -> io::Result<VectorSnapshotNode<'a>> {
        let row = self.0.row(id)?;
        let Cow::Borrowed(vector) = row.embedding.data else {
            return Err(corrupt());
        };
        let links = (0..=row.level)
            .map(|level| {
                row.neighbors(level)?
                    .iter()
                    .map(|id| self.0.node_id(u32::from_le_bytes(*id) as usize))
                    .collect::<io::Result<Vec<_>>>()
            })
            .collect::<io::Result<Vec<_>>>()?;
        Ok(VectorSnapshotNode {
            id: self.0.node_id(id)?,
            member: row.member,
            attributes: row.attr,
            vector,
            norm: row.embedding.l2,
            range: row.embedding.range,
            links,
        })
    }
}

/// Construct one immutable image from already encoded vectors and graph links.
/// IDs, levels, norms and quantization bytes are retained exactly. Importing a
/// graph never routes through VADD, which would normalize and quantize again.
pub fn encode_vector_snapshot(
    config: VectorSnapshotConfig<'_>,
    nodes: &[VectorSnapshotNode<'_>],
) -> io::Result<Vec<u8>> {
    if !(1..=MAX_VECTOR_DIMENSIONS).contains(&config.dimensions)
        || !(4..=4096).contains(&config.m)
        || (config.input_dimensions != 0
            && !(config.dimensions..=MAX_VECTOR_DIMENSIONS).contains(&config.input_dimensions))
    {
        return Err(corrupt());
    }
    let mut bytes = 64_usize;
    let mut projection = config.projection;
    if let Some(matrix) = config.projection {
        let size = config
            .input_dimensions
            .checked_mul(config.dimensions)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(corrupt)?;
        if config.input_dimensions == 0 || matrix.len() != size {
            return Err(corrupt());
        }
        let scale = (1.0 / (config.input_dimensions as f64).sqrt()) as f32;
        let deterministic = matrix
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .all(|(index, raw)| {
                let row = index / config.input_dimensions;
                let column = index % config.input_dimensions;
                let expected = if (row & column).count_ones().is_multiple_of(2) {
                    scale
                } else {
                    -scale
                };
                *raw == expected.to_le_bytes()
            });
        if deterministic {
            projection = None;
        } else {
            bytes = bytes.checked_add(size).ok_or_else(corrupt)?;
        }
    }
    if bytes > MAX_SET_BYTES {
        return Err(super::invalid("ERR vector set limit exceeded"));
    }
    let mut identities = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (id, node) in nodes.iter().enumerate() {
        if node.id == 0
            || identities.insert(node.id, id).is_some()
            || !names.insert(node.member)
            || node.vector.len() != config.encoding.bytes(config.dimensions)
            || !(1..=16).contains(&node.links.len())
        {
            return Err(corrupt());
        }
        bytes = bytes
            .checked_add(41)
            .and_then(|n| n.checked_add(node.member.len()))
            .and_then(|n| n.checked_add(node.attributes.map_or(0, <[u8]>::len)))
            .and_then(|n| n.checked_add(node.vector.len()))
            .ok_or_else(corrupt)?;
        for (level, links) in node.links.iter().enumerate() {
            if links.len() > config.m * if level == 0 { 3 } else { 2 } {
                return Err(corrupt());
            }
            bytes = bytes
                .checked_add(4)
                .and_then(|n| {
                    links
                        .len()
                        .checked_mul(4)
                        .and_then(|size| n.checked_add(size))
                })
                .ok_or_else(corrupt)?;
        }
        if bytes > MAX_SET_BYTES {
            return Err(super::invalid("ERR vector set limit exceeded"));
        }
    }
    let mut imported = Vec::new();
    imported
        .try_reserve_exact(nodes.len())
        .map_err(io::Error::other)?;
    let mut entry = 0;
    for (id, node) in nodes.iter().enumerate() {
        if node.links.len() > nodes[entry].links.len() {
            entry = id;
        }
        let mut layers = Vec::new();
        for (level, links) in node.links.iter().enumerate() {
            let mut layer = links
                .iter()
                .map(|uid| {
                    let target = *identities.get(uid).ok_or_else(corrupt)?;
                    if target == id || nodes[target].links.len() <= level {
                        return Err(corrupt());
                    }
                    Ok(target)
                })
                .collect::<io::Result<Vec<_>>>()?;
            layer.sort_unstable_by_key(|&target| nodes[target].id);
            if layer.windows(2).any(|pair| pair[0] == pair[1]) {
                return Err(corrupt());
            }
            layers.push(layer);
        }
        imported.push(Node {
            member: node.member,
            attr: node.attributes.filter(|a| !a.is_empty()),
            embedding: Embedding {
                data: Cow::Borrowed(node.vector),
                l2: node.norm,
                range: node.range,
            },
            links: layers,
        });
    }
    // Each directed edge needs its reverse at the same level. Binary lookup
    // in the sorted imported layers avoids quadratic work for dense graphs.
    for (id, node) in imported.iter().enumerate() {
        for (level, links) in node.links.iter().enumerate() {
            for &target in links {
                if imported[target].links[level]
                    .binary_search_by_key(&nodes[id].id, |&other| nodes[other].id)
                    .is_err()
                {
                    return Err(corrupt());
                }
            }
        }
    }
    let ids: Vec<_> = nodes.iter().map(|node| node.id).collect();
    let native = Config {
        dim: config.dimensions,
        input_dim: config.input_dimensions,
        enc: config.encoding,
        metric: GraphMetric::Cosine,
        m: config.m,
        uid: random() >> 1,
        serial: ids.iter().copied().max().unwrap_or(0),
        entry,
        max_level: 0,
        attrs: 0,
    };
    pack_snapshot(native, &imported, projection, &ids, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ByteStore,
        native::{Native, VectorAdd},
    };

    #[test]
    fn imported_projection_and_identities_survive_edits() -> io::Result<()> {
        let matrix: Vec<_> = [1.0_f32, 0.0, 0.0, 0.0, 2.0, 0.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let a: Vec<_> = [1.0_f32, 0.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let b: Vec<_> = [0.0_f32, 1.0]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let config = VectorSnapshotConfig {
            encoding: Quantization::Float,
            dimensions: 2,
            input_dimensions: 3,
            m: 4,
            projection: Some(&matrix),
        };
        let image = encode_vector_snapshot(
            config,
            &[
                VectorSnapshotNode {
                    id: 9,
                    member: b"a",
                    attributes: Some(b"{\"n\":1}"),
                    vector: &a,
                    norm: 1.0,
                    range: 0.0,
                    links: vec![vec![31], vec![]],
                },
                VectorSnapshotNode {
                    id: 31,
                    member: b"b",
                    attributes: None,
                    vector: &b,
                    norm: 2.0,
                    range: 0.0,
                    links: vec![vec![9]],
                },
            ],
        )?;
        let store = ByteStore::new(1);
        store.insert(b"k", &image);
        let db = Native::new(&store);
        assert!(db.vsetattr(b"k", b"a", b"updated")?);
        assert!(db.vadd_with(
            b"k",
            b"c",
            &[3.0, 4.0, 5.0],
            VectorAdd {
                quantization: Quantization::Float,
                reduce: Some(2),
                m: 4,
                ..Default::default()
            }
        )?);
        let vector = db.vemb(b"k", b"c")?.unwrap();
        assert!((vector[0] - 3.0).abs() < 0.000001 && (vector[1] - 8.0).abs() < 0.000001);
        assert_eq!(db.vinfo(b"k")?.unwrap().serial, 32);
        assert!(db.vrem(b"k", b"b")?);
        store.read(b"k", |raw| {
            let snapshot = VectorSnapshot::open(raw.unwrap())?;
            assert_eq!(snapshot.config().projection, Some(matrix.as_slice()));
            let first = snapshot.node(0)?;
            assert_eq!(first.id, 9);
            assert_eq!(first.attributes, Some(b"updated".as_slice()));
            assert_eq!(snapshot.node(1)?.id, 32);
            let nodes = (0..snapshot.info().count)
                .map(|id| snapshot.node(id))
                .collect::<io::Result<Vec<_>>>()?;
            // A post-mutation export still describes a complete reciprocal graph.
            encode_vector_snapshot(snapshot.config(), &nodes)?;
            Ok(())
        })
    }

    #[test]
    fn old_vector_images_migrate_without_requantization() -> io::Result<()> {
        let store = ByteStore::new(1);
        let db = Native::new(&store);
        db.vadd(b"k", b"a", &[3.0, 4.0])?;
        db.vadd(b"k", b"b", &[4.0, 3.0])?;
        let current = store.read(b"k", |raw| raw.unwrap().to_vec());
        let mut legacy = current[..48].to_vec();
        legacy[15] &= 0x7f;
        // The original format has neither the extension length nor node IDs.
        legacy.extend_from_slice(&current[52 + 2 * 8..]);
        let before = db.vemb_raw(b"k", b"a")?.unwrap();
        store.insert(b"k", &legacy);
        assert_eq!(db.vemb_raw(b"k", b"a")?.unwrap().data, before.data);
        db.vsetattr(b"k", b"a", b"yes")?;
        let after = db.vemb_raw(b"k", b"a")?.unwrap();
        assert_eq!(after.data, before.data);
        assert_eq!(after.norm.to_bits(), before.norm.to_bits());
        store.read(b"k", |raw| {
            let snapshot = VectorSnapshot::open(raw.unwrap())?;
            assert_eq!(snapshot.node(0)?.id, 1);
            assert_eq!(snapshot.node(1)?.id, 2);
            Ok(())
        })
    }
}
