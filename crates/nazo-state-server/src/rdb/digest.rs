//! RedisBloom TDIS-TYPE module encoding zero.
use super::len;
use super::module::{Module, put_double, put_unsigned};
use nazo_state::native::probabilistic::{Digest, Sketch};
use std::{borrow::Cow, io};

pub(super) const MODULE: Module = Module("t-digest", ID);

const ID: u64 = 0x4c32_12f9_360f_1000;

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let Sketch::Digest(mut digest) = Sketch::open(raw)? else {
        return Err(io::Error::other("Invalid t-digest"));
    };
    // A database snapshot owns an immutable image. Direct DUMP publishes this
    // representation change separately, before entering this pure encoder.
    digest.compress();
    out.push(7);
    len(out, ID);
    for value in [digest.compression_value(), digest.min, digest.max] {
        put_double(out, value);
    }
    for value in [
        digest.capacity(),
        u64::from(digest.merged),
        0,
        digest.compressions,
    ] {
        put_unsigned(out, value);
    }
    put_double(out, digest.merged_weight as f64);
    put_double(out, 0.);
    for centroid in digest.centroids().as_chunks::<16>().0 {
        put_double(out, f64::from_le_bytes(centroid[..8].try_into().unwrap()));
    }
    for centroid in digest.centroids().as_chunks::<16>().0 {
        put_double(
            out,
            u64::from_le_bytes(centroid[8..].try_into().unwrap()) as f64,
        );
    }
    len(out, 0);
    Ok(())
}

fn read_weight(input: &mut &[u8]) -> Result<u64, String> {
    let weight = MODULE.double(input)?;
    if !weight.is_finite() || weight < 0. || weight >= i64::MAX as f64 || weight.fract() != 0. {
        return Err("Invalid t-digest weight".into());
    }
    Ok(weight as u64)
}

#[cfg(test)]
fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let version = MODULE
        .version(id)
        .ok_or("Unsupported t-digest RDB encoding version")?;
    load_version(version, input, budget)
}

pub(super) fn load_version(
    version: u64,
    input: &mut &[u8],
    budget: &mut usize,
) -> Result<Vec<u8>, String> {
    if version != 0 {
        return Err("Unsupported t-digest RDB encoding version".into());
    }
    let compression = MODULE.double(input)?;
    let min = MODULE.double(input)?;
    let max = MODULE.double(input)?;
    let capacity = MODULE.unsigned(input)?;
    let merged = MODULE.unsigned(input)?;
    let unmerged = MODULE.unsigned(input)?;
    let compressions = MODULE.unsigned(input)?;
    let merged_weight = read_weight(input)?;
    let unmerged_weight = read_weight(input)?;
    if !compression.is_finite()
        || compression <= 0.
        || compression as u64 > (i32::MAX as u64 - 10) / 6
        || capacity != 6 * compression as u64 + 10
        || merged > capacity
        || unmerged != 0
        || unmerged_weight != 0
        || compressions >= i64::MAX as u64
        || !min.is_finite()
        || !max.is_finite()
    {
        return Err("Invalid t-digest metadata".into());
    }
    let count = usize::try_from(merged).map_err(|e| e.to_string())?;
    let size = count.checked_mul(16).ok_or("t-digest size overflow")?;
    *budget = budget
        .checked_sub(size)
        .ok_or("t-digest centroids exceed decode budget")?;
    if count.checked_mul(18).is_none_or(|n| n > input.len()) {
        return Err("Truncated t-digest centroids".into());
    }
    let mut centroids = Vec::new();
    centroids
        .try_reserve_exact(size)
        .map_err(|e| e.to_string())?;
    centroids.resize(size, 0);
    for centroid in centroids.as_chunks_mut::<16>().0 {
        let mean = MODULE.double(input)?;
        if !mean.is_finite() {
            return Err("Invalid t-digest centroid mean".into());
        }
        centroid[..8].copy_from_slice(&mean.to_le_bytes());
    }
    for centroid in centroids.as_chunks_mut::<16>().0 {
        centroid[8..].copy_from_slice(&read_weight(input)?.to_le_bytes());
    }
    MODULE.opcode(input, 0)?;
    let digest = Digest::from_parts(compression, min, max, compressions, Cow::Owned(centroids))
        .map_err(|e| e.to_string())?;
    if digest.merged_weight != merged_weight {
        return Err("Invalid t-digest total weight".into());
    }
    Sketch::Digest(digest).encode().map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../../tests/unit/rdb/digest.rs"]
mod tests;
