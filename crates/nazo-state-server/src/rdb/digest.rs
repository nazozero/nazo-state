//! RedisBloom TDIS-TYPE module encoding zero.
use super::{len, length, take};
use nazo_state::native::probabilistic::{Digest, Sketch};
use std::{borrow::Cow, io};

const ID: u64 = 0x4c32_12f9_360f_1000;

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
}

fn unsigned(out: &mut Vec<u8>, value: u64) {
    // SaveSigned uses the same module opcode and bit representation as unsigned.
    len(out, 2);
    len(out, value);
}

fn double(out: &mut Vec<u8>, value: f64) {
    len(out, 4);
    out.extend(value.to_le_bytes());
}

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
        double(out, value);
    }
    for value in [
        digest.capacity(),
        u64::from(digest.merged),
        0,
        digest.compressions,
    ] {
        unsigned(out, value);
    }
    double(out, digest.merged_weight as f64);
    double(out, 0.);
    for centroid in digest.centroids().as_chunks::<16>().0 {
        double(out, f64::from_le_bytes(centroid[..8].try_into().unwrap()));
    }
    for centroid in digest.centroids().as_chunks::<16>().0 {
        double(
            out,
            u64::from_le_bytes(centroid[8..].try_into().unwrap()) as f64,
        );
    }
    len(out, 0);
    Ok(())
}

fn opcode(input: &mut &[u8], expected: usize) -> Result<(), String> {
    if length(input)? == expected {
        Ok(())
    } else {
        Err("Unexpected t-digest RDB opcode".into())
    }
}

fn read_unsigned(input: &mut &[u8]) -> Result<u64, String> {
    opcode(input, 2)?;
    Ok(length(input)? as u64)
}

fn read_double(input: &mut &[u8]) -> Result<f64, String> {
    opcode(input, 4)?;
    Ok(f64::from_le_bytes(take(input, 8)?.try_into().unwrap()))
}

fn read_weight(input: &mut &[u8]) -> Result<u64, String> {
    let weight = read_double(input)?;
    if !weight.is_finite() || weight < 0. || weight >= i64::MAX as f64 || weight.fract() != 0. {
        return Err("Invalid t-digest weight".into());
    }
    Ok(weight as u64)
}

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    if !matches(id) || id & 1023 != 0 {
        return Err("Unsupported t-digest RDB encoding version".into());
    }
    let compression = read_double(input)?;
    let min = read_double(input)?;
    let max = read_double(input)?;
    let capacity = read_unsigned(input)?;
    let merged = read_unsigned(input)?;
    let unmerged = read_unsigned(input)?;
    let compressions = read_unsigned(input)?;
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
        let mean = read_double(input)?;
        if !mean.is_finite() {
            return Err("Invalid t-digest centroid mean".into());
        }
        centroid[..8].copy_from_slice(&mean.to_le_bytes());
    }
    for centroid in centroids.as_chunks_mut::<16>().0 {
        centroid[8..].copy_from_slice(&read_weight(input)?.to_le_bytes());
    }
    opcode(input, 0)?;
    let digest = Digest::from_parts(compression, min, max, compressions, Cow::Owned(centroids))
        .map_err(|e| e.to_string())?;
    if digest.merged_weight != merged_weight {
        return Err("Invalid t-digest total weight".into());
    }
    Sketch::Digest(digest).encode().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_setting_and_centroids_survive_import_and_continued_updates() {
        let mut centroids = Vec::new();
        for (mean, count) in [(-2.5f64, 3u64), (1.25, 7), (8.5, 2)] {
            centroids.extend(mean.to_le_bytes());
            centroids.extend(count.to_le_bytes());
        }
        let digest = Digest::from_parts(2.5, -3., 9., 4, Cow::Owned(centroids)).unwrap();
        let native = Sketch::Digest(digest).encode().unwrap();
        let mut encoded = Vec::new();
        save(&native, &mut encoded).unwrap();
        let mut input = &encoded[1..];
        let id = length(&mut input).unwrap() as u64;
        let restored = load(id, &mut input, &mut (1 << 20)).unwrap();
        assert!(input.is_empty());
        assert_eq!(native, restored);
        let Sketch::Digest(mut original) = Sketch::open(&native).unwrap() else {
            panic!()
        };
        let Sketch::Digest(mut copy) = Sketch::open(&restored).unwrap() else {
            panic!()
        };
        for value in -50..100 {
            original.add(f64::from(value), 1).unwrap();
            copy.add(f64::from(value), 1).unwrap();
        }
        original.compress();
        copy.compress();
        assert_eq!(original.centroids(), copy.centroids());
        assert_eq!(original.compressions, copy.compressions);
        assert_eq!(copy.compression_value(), 2.5);
    }

    #[test]
    fn direct_snapshot_compression_preserves_lifetime_and_watch() -> io::Result<()> {
        use nazo_state::{
            ByteStore, Change,
            native::{Native, NativeBackend},
        };
        use std::time::{Duration, Instant};

        let store = ByteStore::new(2);
        let mut digest = Digest::new(7)?;
        for value in 0..13 {
            digest.add(f64::from(value), 1)?;
        }
        let deadline = Instant::now() + Duration::from_secs(60);
        store.put(b"digest", &Sketch::Digest(digest).encode()?, Some(deadline))?;
        let watches = store.watch_keys(&[b"digest"])?;
        let native = Native::new(&store);
        let snapshot = native.snapshot_read(b"digest", |value| Ok(value.unwrap().to_vec()))?;
        let Sketch::Digest(digest) = Sketch::open(&snapshot)? else {
            panic!()
        };
        assert_eq!(digest.unmerged_weight, 0);
        assert_eq!(digest.compressions, 1);
        assert_eq!(digest.size(), 13);
        assert_eq!(
            native.snapshot_read(b"digest", |value| Ok(value.unwrap().to_vec()))?,
            snapshot
        );
        assert!(watches[0].unchanged_at(Instant::now()));
        assert_eq!(
            store.native_update(b"digest", |entry| (Change::Keep, entry.unwrap().expires_at))?,
            Some(deadline)
        );
        store.put(b"plain", b"bytes", None)?;
        assert_eq!(
            native.snapshot_read(b"plain", |value| Ok(value.unwrap().to_vec()))?,
            b"bytes"
        );
        assert!(native.snapshot_read(b"missing", |value| Ok(value.is_none()))?);
        Ok(())
    }
}
