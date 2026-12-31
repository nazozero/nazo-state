//! Logical vector interchange without re-quantizing members.
use super::{
    MAX_VECTOR_DIMENSIONS, Quantization, VectorAdd, VectorInfo, corrupt,
    encoding::{Embedding, hadamard},
    image::{Config, LogicalImage, View, projection_bytes, validate_projection},
    random,
};
use std::{borrow::Cow, io};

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

impl VectorSnapshotConfig<'_> {
    /// Size of one quantized row, excluding the norm and range.
    pub fn row_bytes(&self) -> Option<usize> {
        (1..=MAX_VECTOR_DIMENSIONS)
            .contains(&self.dimensions)
            .then(|| self.encoding.bytes(self.dimensions))
    }

    /// Byte length of the expanded projection, or zero for an unprojected set.
    pub fn projection_bytes(&self) -> Option<usize> {
        projection_bytes(self.dimensions, self.input_dimensions)
    }

    /// Stream the default REDUCE matrix in row-major, little-endian order.
    pub fn implicit_projection(&self) -> impl Iterator<Item = [u8; 4]> {
        let input = self.input_dimensions;
        let weight = hadamard(input);
        (0..self.dimensions).flat_map(move |i| (0..input).map(move |j| weight(i, j).to_le_bytes()))
    }
}

pub struct VectorSnapshotNode<'a> {
    /// IDs start at one. An imported maximum of u64::MAX - 1 leaves no ID
    /// for a new or changed embedding.
    pub id: u64,
    pub member: &'a [u8],
    /// An empty slice is present in a snapshot. An explicit empty SETATTR clears it.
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

    /// VINFO reports the effective input dimension and a single logical level.
    /// Use [Self::config] to retain the zero sentinel for an unprojected set.
    pub fn info(&self) -> VectorInfo {
        self.0.info()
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
    let width = config.row_bytes().ok_or_else(corrupt)?;
    if !VectorAdd::M_RANGE.contains(&config.m) || nodes.is_empty() {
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
        if config.input_dimensions != config.dimensions
            && config
                .implicit_projection()
                .eq(matrix.as_chunks::<4>().0.iter().copied())
        {
            projection = None;
        }
    }
    // Native exports already have a strictly ordered member directory.
    let mut sorted: Vec<&VectorSnapshotNode<'_>> = Vec::new();
    if !nodes.is_sorted_by(|a, b| a.member < b.member) {
        sorted.extend(nodes);
        sorted.sort_unstable_by_key(|node| node.member);
        if sorted.windows(2).any(|w| w[0].member == w[1].member) {
            return Err(corrupt());
        }
    }
    let mut increasing_ids = true;
    let mut serial = 0;
    let mut attrs = 0;
    for node in nodes {
        if node.id == 0 || node.id == u64::MAX || node.vector.len() != width {
            return Err(corrupt());
        }
        increasing_ids &= node.id > serial;
        serial = serial.max(node.id);
        attrs += usize::from(node.attributes.is_some());
    }
    // Member order and ID order are independent. Only unordered IDs need
    // a second pass to prove uniqueness, before allocating the image.
    if !increasing_ids {
        let mut ids: Vec<_> = nodes.iter().map(|node| node.id).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err(corrupt());
        }
    }
    let c = Config {
        dim: config.dimensions,
        input_dim: config.input_dimensions,
        enc: config.encoding,
        m: config.m,
        uid: random() >> 1,
        serial,
        attrs,
    };
    let mut image = LogicalImage::new(c, nodes.len(), VectorAdd::default().ef, projection)?;
    for (i, node) in nodes.iter().enumerate() {
        let row = if sorted.is_empty() { node } else { sorted[i] };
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
