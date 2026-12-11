//! Redis vectorset module v0 and its HNSW node serialization v0/v1.
use super::{len, length, string, string_out};
use nazo_state::native::{
    MAX_VECTOR_DIMENSIONS, Quantization, VectorSnapshot, VectorSnapshotConfig, VectorSnapshotNode,
    encode_vector_snapshot,
};
use std::io;

const ID: u64 = 0xbde7_2da2_bb1e_b400;
const MAX_PARAMS: usize = 2 + 17 * (2 + 4096 * 4 + 1) + 1;

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
}

fn unsigned(out: &mut Vec<u8>, value: u64) {
    len(out, 2);
    len(out, value);
}

fn bytes(out: &mut Vec<u8>, value: &[u8]) {
    len(out, 5);
    string_out(out, value);
}

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let snapshot = VectorSnapshot::open(raw)?;
    let config = snapshot.config();
    let info = snapshot.info();
    out.push(7);
    len(out, ID);
    unsigned(out, config.dimensions as u64);
    unsigned(out, info.count as u64);
    unsigned(out, config.encoding as u64 | (config.m as u64) << 8);
    unsigned(
        out,
        u64::from(config.input_dimensions != 0) | (u64::from(info.attrs != 0) << 1),
    );
    if config.input_dimensions != 0 {
        unsigned(out, config.input_dimensions as u64);
        if let Some(matrix) = config.projection {
            bytes(out, matrix);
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
        bytes(out, node.member);
        if info.attrs != 0 {
            bytes(out, node.attributes.unwrap_or_default());
        }
        bytes(out, node.vector);
        // Node v0 omits cached worst-link hints; Redis recomputes those from
        // the preserved graph. It accepts both node v0 and v1 in module v0.
        let params = 3 + node
            .links
            .iter()
            .map(|layer| 2 + layer.len())
            .sum::<usize>();
        unsigned(out, params as u64);
        unsigned(out, node.id);
        unsigned(out, node.links.len().saturating_sub(1) as u64);
        for (level, links) in node.links.iter().enumerate() {
            unsigned(out, links.len() as u64);
            unsigned(
                out,
                (config.m * if level == 0 { 2 } else { 1 }).max(links.len()) as u64,
            );
            for &linked in links {
                unsigned(out, linked);
            }
        }
        unsigned(
            out,
            u64::from(node.norm.to_bits()) | (u64::from(node.range.to_bits()) << 32),
        );
    }
    len(out, 0);
    Ok(())
}

fn opcode(input: &mut &[u8], expected: usize) -> Result<(), String> {
    if length(input)? == expected {
        Ok(())
    } else {
        Err("Unexpected vectorset RDB opcode".into())
    }
}
fn number(input: &mut &[u8]) -> Result<usize, String> {
    opcode(input, 2)?;
    length(input)
}
fn blob(input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    opcode(input, 5)?;
    string(input, budget)
}
fn parameter(input: &mut &[u8], remaining: &mut usize) -> Result<u64, String> {
    *remaining = remaining
        .checked_sub(1)
        .ok_or("Truncated vector node parameters")?;
    number(input).map(|value| value as u64)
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

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    if id != ID {
        return Err("Unsupported vectorset RDB encoding version".into());
    }
    let dimensions = number(input)?;
    let count = number(input)?;
    let hnsw = number(input)?;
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
    let flags = number(input)?;
    let input_dimensions = if flags & 1 != 0 { number(input)? } else { 0 };
    let projection = if flags & 1 != 0 {
        if !(dimensions..=MAX_VECTOR_DIMENSIONS).contains(&input_dimensions) {
            return Err("Invalid vector projection dimensions".into());
        }
        let matrix = blob(input, budget)?;
        let size = input_dimensions
            .checked_mul(dimensions)
            .and_then(|n| n.checked_mul(4))
            .ok_or("Vector projection size overflow")?;
        if matrix.len() != size {
            return Err("Invalid vector projection length".into());
        }
        Some(matrix)
    } else {
        None
    };
    let vector_bytes = match encoding {
        Quantization::Float => dimensions * 4,
        Quantization::Q8 => dimensions,
        Quantization::Binary => dimensions.div_ceil(64) * 8,
    };
    let mut nodes = Vec::new();
    nodes.try_reserve_exact(count).map_err(|e| e.to_string())?;
    for _ in 0..count {
        let member = blob(input, budget)?;
        let attributes = if flags & 2 != 0 {
            Some(blob(input, budget)?)
        } else {
            None
        };
        let vector = blob(input, budget)?;
        if vector.len() != vector_bytes {
            return Err("Invalid vector byte length".into());
        }
        let mut remaining = number(input)?;
        if remaining > MAX_PARAMS || remaining > input.len() / 2 {
            return Err("Invalid vector node parameter count".into());
        }
        let id = parameter(input, &mut remaining)?;
        let format = parameter(input, &mut remaining)?;
        let version = (format >> 24) & 255;
        let level = (format & 255) as usize;
        if version > 1 || level >= 16 {
            return Err("Unsupported vector node format".into());
        }
        let mut links = Vec::new();
        for layer in 0..=level {
            let count =
                usize::try_from(parameter(input, &mut remaining)?).map_err(|e| e.to_string())?;
            let capacity =
                usize::try_from(parameter(input, &mut remaining)?).map_err(|e| e.to_string())?;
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
                neighbors.push(parameter(input, &mut remaining)?);
            }
            if version == 1 {
                let worst = parameter(input, &mut remaining)? as u32 as usize;
                if count != 0 && worst >= count {
                    return Err("Invalid vector worst-link index".into());
                }
            }
            links.push(neighbors);
        }
        let parameters = parameter(input, &mut remaining)?;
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
    opcode(input, 0)?;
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
mod tests {
    use super::*;
    use nazo_state::{
        ByteStore,
        native::{Native, VectorAdd},
    };

    #[test]
    fn node_v0_import_preserves_payload_and_rejects_incomplete_objects() {
        for encoding in [Quantization::Float, Quantization::Q8, Quantization::Binary] {
            let store = ByteStore::new(1);
            let native = Native::new(&store);
            native
                .vadd_with(
                    b"k",
                    b"a",
                    &[3.0, -4.0, 1.0],
                    VectorAdd {
                        quantization: encoding,
                        attr: Some(b"{\"n\":1}"),
                        ..Default::default()
                    },
                )
                .unwrap();
            let original = store.read(b"k", |raw| raw.unwrap().to_vec());
            let mut serialized = Vec::new();
            save(&original, &mut serialized).unwrap();
            let mut input = &serialized[1..];
            assert_eq!(length(&mut input).unwrap() as u64, ID);
            let body = input;
            for end in 0..body.len() {
                assert!(load(ID, &mut &body[..end], &mut 10000).is_err());
            }
            let decoded = load(ID, &mut input, &mut 10000).unwrap();
            assert!(input.is_empty());
            let before = VectorSnapshot::open(&original).unwrap().node(0).unwrap();
            let after = VectorSnapshot::open(&decoded).unwrap().node(0).unwrap();
            assert_eq!(before.vector, after.vector);
            assert_eq!(before.norm.to_bits(), after.norm.to_bits());
            assert_eq!(before.range.to_bits(), after.range.to_bits());
            assert_eq!(before.attributes, after.attributes);
            assert_eq!(before.links, after.links);
        }
    }
}
