//! Logical vector interchange without re-quantizing members.
use super::{
    MAX_VECTOR_DIMENSIONS, Quantization, VectorInfo, corrupt,
    encoding::Embedding,
    image::{Config, LogicalImage, View, validate_projection},
    random,
};
use std::{borrow::Cow, collections::BTreeSet, io};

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
}

pub struct VectorSnapshot<'a>(View<'a>);

impl<'a> VectorSnapshot<'a> {
    pub fn open(raw: &'a [u8]) -> io::Result<Self> {
        View::open(raw).map(Self)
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
            level: 0,
            attrs: c.attrs,
            uid: c.uid,
            serial: c.serial,
        }
    }

    pub fn node(&self, id: usize) -> io::Result<VectorSnapshotNode<'a>> {
        let row = self.0.row(id)?;
        let Cow::Borrowed(vector) = row.embedding.data else {
            return Err(corrupt());
        };
        Ok(VectorSnapshotNode {
            id: self.0.node_id(id)?,
            member: row.member,
            attributes: row.attr,
            vector,
            norm: row.embedding.l2,
            range: row.embedding.range,
        })
    }
}

/// Preserve member IDs, quantization bytes, norms and projection. Edges are derived.
pub fn encode_vector_snapshot(
    config: VectorSnapshotConfig<'_>,
    nodes: &[VectorSnapshotNode<'_>],
) -> io::Result<Vec<u8>> {
    if !(1..=MAX_VECTOR_DIMENSIONS).contains(&config.dimensions) || !(4..=4096).contains(&config.m)
    {
        return Err(corrupt());
    }
    let mut projection = config.projection;
    validate_projection(
        config.dimensions,
        config.input_dimensions,
        projection.unwrap_or_default(),
    )?;
    if let Some(matrix) = projection {
        if matrix.is_empty() {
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
        if deterministic && config.input_dimensions != config.dimensions {
            projection = None;
        }
    }
    let mut sorted: Vec<_> = nodes.iter().collect();
    sorted.sort_unstable_by_key(|node| node.member);
    if sorted.is_empty() || sorted.windows(2).any(|w| w[0].member == w[1].member) {
        return Err(corrupt());
    }
    let mut ids = BTreeSet::new();
    for node in &sorted {
        if node.id == 0
            || node.id == u64::MAX
            || !ids.insert(node.id)
            || node.vector.len() != config.encoding.bytes(config.dimensions)
        {
            return Err(corrupt());
        }
    }
    let c = Config {
        dim: config.dimensions,
        input_dim: config.input_dimensions,
        enc: config.encoding,
        m: config.m,
        uid: random() >> 1,
        serial: nodes.iter().map(|n| n.id).max().unwrap_or(0),
        attrs: nodes.iter().filter(|n| n.attributes.is_some()).count(),
    };
    let mut image = LogicalImage::new(c, nodes.len(), super::VectorAdd::default().ef, projection)?;
    for row in sorted {
        let e = Embedding {
            data: Cow::Borrowed(row.vector),
            l2: row.norm,
            range: row.range,
        };
        image.push(row.id, row.member, row.attributes, &e)?;
    }
    Ok(image.finish())
}

#[cfg(test)]
#[path = "../../../tests/unit/native/vector/snapshot.rs"]
mod tests;
