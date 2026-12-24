//! Redis vectorset module v0 and its HNSW node serialization v0/v1.
use super::len;
use super::module::{Module, put_bytes, put_unsigned};
use nazo_state::native::{
    MAX_VECTOR_DIMENSIONS, Quantization, VectorSnapshot, VectorSnapshotConfig, VectorSnapshotNode,
    encode_vector_snapshot,
};
use std::io;

pub(super) const MODULE: Module = Module("vectorset", ID);

const ID: u64 = 0xbde7_2da2_bb1e_b400;
const MAX_PARAMS: usize = 2 + 17 * (2 + 4096 * 4 + 1) + 1;

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>, max_output: usize) -> io::Result<()> {
    let snapshot = VectorSnapshot::open(raw)?;
    let config = snapshot.config();
    let info = snapshot.info();
    out.push(7);
    len(out, ID);
    put_unsigned(out, config.dimensions as u64);
    put_unsigned(out, info.count as u64);
    put_unsigned(out, config.encoding as u64 | (config.m as u64) << 8);
    put_unsigned(
        out,
        u64::from(config.input_dimensions != 0) | (u64::from(info.attrs != 0) << 1),
    );
    if config.input_dimensions != 0 {
        put_unsigned(out, config.input_dimensions as u64);
        if let Some(matrix) = config.projection {
            put_bytes(out, matrix);
        } else {
            let size = config
                .input_dimensions
                .checked_mul(config.dimensions)
                .and_then(|n| n.checked_mul(4))
                .ok_or_else(|| io::Error::other("Vector projection size overflow"))?;
            if size > crate::resp::MAX_FRAME {
                return Err(io::Error::other("Vector projection exceeds reply limit"));
            }
            len(out, 5);
            len(out, size as u64);
            if size > max_output.saturating_sub(out.len()) {
                return Err(io::Error::other("script dump exceeds reply budget"));
            }
            out.try_reserve(size).map_err(io::Error::other)?;
            let scale = (1.0 / (config.input_dimensions as f64).sqrt()) as f32;
            for i in 0..config.dimensions {
                for j in 0..config.input_dimensions {
                    let coefficient = if (i & j).count_ones().is_multiple_of(2) {
                        scale
                    } else {
                        -scale
                    };
                    out.extend(coefficient.to_le_bytes());
                }
            }
        }
    }
    // Redis chooses the first highest-level node as its entry while loading.
    // Emit the current entry first, preserving the search seed across import.
    for index in std::iter::once(snapshot.entry())
        .filter(|_| info.count != 0)
        .chain((0..info.count).filter(|&index| index != snapshot.entry()))
    {
        let node = snapshot.node(index)?;
        if node.links.len() > 16 {
            return Err(io::Error::other("Vector level exceeds Redis format"));
        }
        put_bytes(out, node.member);
        if info.attrs != 0 {
            put_bytes(out, node.attributes.unwrap_or_default());
        }
        put_bytes(out, node.vector);
        // Node v0 omits cached worst-link hints; Redis recomputes those from
        // the preserved graph. It accepts both node v0 and v1 in module v0.
        let params = 3 + node
            .links
            .iter()
            .map(|layer| 2 + layer.len())
            .sum::<usize>();
        put_unsigned(out, params as u64);
        put_unsigned(out, node.id);
        put_unsigned(out, node.links.len().saturating_sub(1) as u64);
        for (level, links) in node.links.iter().enumerate() {
            put_unsigned(out, links.len() as u64);
            put_unsigned(
                out,
                (config.m * if level == 0 { 2 } else { 1 }).max(links.len()) as u64,
            );
            for &linked in links {
                put_unsigned(out, linked);
            }
        }
        put_unsigned(
            out,
            u64::from(node.norm.to_bits()) | (u64::from(node.range.to_bits()) << 32),
        );
    }
    len(out, 0);
    Ok(())
}

fn parameter_count(input: &mut &[u8], remaining: &mut usize) -> Result<usize, String> {
    *remaining = remaining
        .checked_sub(1)
        .ok_or("Truncated vector node parameters")?;
    MODULE.count(input)
}

struct Node {
    id: u64,
    member: Vec<u8>,
    attributes: Option<Vec<u8>>,
    vector: Vec<u8>,
    norm: f32,
    range: f32,
    links: Vec<Vec<u64>>,
}

#[cfg(test)]
fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let version = MODULE
        .version(id)
        .ok_or("Unsupported vectorset RDB encoding version")?;
    load_version(version, input, budget)
}

pub(super) fn load_version(
    version: u64,
    input: &mut &[u8],
    budget: &mut usize,
) -> Result<Vec<u8>, String> {
    if version != 0 {
        return Err("Unsupported vectorset RDB encoding version".into());
    }
    let dimensions = MODULE.count(input)?;
    let count = MODULE.count(input)?;
    let hnsw = MODULE.count(input)?;
    let encoding = match hnsw & 255 {
        0 => Quantization::Float,
        1 => Quantization::Q8,
        2 => Quantization::Binary,
        _ => return Err("Invalid vector quantization".into()),
    };
    let m = match (hnsw >> 8) & 65535 {
        0 => 16,
        value => value.min(4096),
    };
    if !(1..=MAX_VECTOR_DIMENSIONS).contains(&dimensions) || count > input.len() / 12 {
        return Err("Invalid vector set dimensions or cardinality".into());
    }
    let flags = MODULE.count(input)?;
    let (input_dimensions, projection) = if flags & 1 != 0 {
        let input_dimensions = MODULE.count(input)?;
        if !(dimensions..=MAX_VECTOR_DIMENSIONS).contains(&input_dimensions) {
            return Err("Invalid vector projection dimensions".into());
        }
        let matrix = MODULE.bytes(input, budget)?;
        let size = input_dimensions
            .checked_mul(dimensions)
            .and_then(|n| n.checked_mul(4))
            .ok_or("Vector projection size overflow")?;
        if matrix.len() != size {
            return Err("Invalid vector projection length".into());
        }
        (input_dimensions, Some(matrix))
    } else {
        (0, None)
    };
    let vector_bytes = match encoding {
        Quantization::Float => dimensions * 4,
        Quantization::Q8 => dimensions,
        Quantization::Binary => dimensions.div_ceil(64) * 8,
    };
    let mut nodes = Vec::new();
    nodes.try_reserve_exact(count).map_err(|e| e.to_string())?;
    for _ in 0..count {
        let member = MODULE.bytes(input, budget)?;
        let attributes = if flags & 2 != 0 {
            Some(MODULE.bytes(input, budget)?)
        } else {
            None
        };
        let vector = MODULE.bytes(input, budget)?;
        if vector.len() != vector_bytes {
            return Err("Invalid vector byte length".into());
        }
        let mut remaining = MODULE.count(input)?;
        if remaining > MAX_PARAMS || remaining > input.len() / 2 {
            return Err("Invalid vector node parameter count".into());
        }
        let id = parameter_count(input, &mut remaining)? as u64;
        let format = parameter_count(input, &mut remaining)? as u64;
        let version = (format >> 24) & 255;
        let level = (format & 255) as usize;
        if version > 1 || level >= 16 {
            return Err("Unsupported vector node format".into());
        }
        let mut links = Vec::new();
        for layer in 0..=level {
            let count = parameter_count(input, &mut remaining)?;
            let capacity = parameter_count(input, &mut remaining)?;
            if count > capacity
                || capacity > m * if layer == 0 { 3 } else { 2 }
                || count > remaining
            {
                return Err("Invalid vector graph degree".into());
            }
            let mut neighbors = Vec::new();
            neighbors
                .try_reserve_exact(count)
                .map_err(|e| e.to_string())?;
            for _ in 0..count {
                neighbors.push(parameter_count(input, &mut remaining)? as u64);
            }
            if version == 1 {
                let worst = parameter_count(input, &mut remaining)? as u32 as usize;
                if count != 0 && worst >= count {
                    return Err("Invalid vector worst-link index".into());
                }
            }
            links.push(neighbors);
        }
        let parameters = parameter_count(input, &mut remaining)? as u64;
        if remaining != 0 {
            return Err("Unexpected vector node parameters".into());
        }
        nodes.push(Node {
            id,
            member,
            attributes,
            vector,
            norm: f32::from_bits(parameters as u32),
            range: f32::from_bits((parameters >> 32) as u32),
            links,
        });
    }
    MODULE.opcode(input, 0)?;
    let borrowed = nodes
        .iter_mut()
        .map(|node| VectorSnapshotNode {
            id: node.id,
            member: &node.member,
            attributes: node.attributes.as_deref(),
            vector: &node.vector,
            norm: node.norm,
            range: node.range,
            links: std::mem::take(&mut node.links),
        })
        .collect::<Vec<_>>();
    encode_vector_snapshot(
        VectorSnapshotConfig {
            encoding,
            dimensions,
            input_dimensions,
            m,
            projection: projection.as_deref(),
        },
        &borrowed,
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../../tests/unit/rdb/vector.rs"]
mod tests;
