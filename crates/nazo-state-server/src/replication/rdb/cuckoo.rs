//! RedisBloom MBbloomCF module encodings zero through four.
use super::{len, length, string, string_out};
use nazo_state::native::probabilistic::{Cuckoo, Sketch};
use std::{borrow::Cow, io};

const ID: u64 = 0x3016_e5a2_8982_1404;

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
}

fn unsigned(out: &mut Vec<u8>, value: u64) {
    len(out, 2);
    len(out, value);
}

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let Sketch::Cuckoo(filter) = Sketch::open(raw)? else {
        return Err(io::Error::other("Invalid Cuckoo filter"));
    };
    let info = filter.info();
    out.push(7);
    len(out, ID);
    for value in [
        info.filters as u64,
        info.buckets,
        filter.items,
        filter.deleted,
        u64::from(filter.bucket_size),
        u64::from(filter.iterations),
        u64::from(filter.expansion),
    ] {
        unsigned(out, value);
    }
    for layer in filter.filters() {
        unsigned(out, (layer.len() / filter.bucket_size as usize) as u64);
        len(out, 5);
        string_out(out, layer);
    }
    len(out, 0);
    Ok(())
}

fn opcode(input: &mut &[u8], expected: usize) -> Result<(), String> {
    if length(input)? == expected {
        Ok(())
    } else {
        Err("Unexpected Cuckoo RDB opcode".into())
    }
}

fn read_unsigned(input: &mut &[u8]) -> Result<u64, String> {
    opcode(input, 2)?;
    Ok(length(input)? as u64)
}

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let version = id & 1023;
    if !matches(id) || version > 4 {
        return Err("Unsupported Cuckoo RDB encoding version".into());
    }
    let count = usize::try_from(read_unsigned(input)?).map_err(|e| e.to_string())?;
    let buckets = read_unsigned(input)?;
    let items = read_unsigned(input)?;
    let (deleted, bucket_size, iterations, expansion) = if version >= 4 {
        (
            read_unsigned(input)?,
            u32::try_from(read_unsigned(input)?).map_err(|e| e.to_string())?,
            u32::try_from(read_unsigned(input)?).map_err(|e| e.to_string())?,
            u32::try_from(read_unsigned(input)?).map_err(|e| e.to_string())?,
        )
    } else {
        // Historical snapshots used the receiver's module defaults.
        (0, 2, 20, 1)
    };
    if count == 0 || count > u16::MAX as usize || count > input.len() / 3 {
        return Err("Invalid Cuckoo subfilter count".into());
    }
    let overhead = count
        .checked_mul(std::mem::size_of::<Cow<'_, [u8]>>())
        .ok_or("Cuckoo filter size overflow")?;
    *budget = budget
        .checked_sub(overhead)
        .ok_or("Cuckoo filter exceeds decode budget")?;
    let mut filters = Vec::new();
    filters
        .try_reserve_exact(count)
        .map_err(|e| e.to_string())?;
    for _ in 0..count {
        let layer_buckets = if version >= 4 {
            read_unsigned(input)?
        } else {
            buckets
        };
        let size = layer_buckets
            .checked_mul(u64::from(bucket_size))
            .ok_or("Cuckoo filter size overflow")?;
        opcode(input, 5)?;
        let bytes = string(input, budget)?;
        if bytes.len() as u64 != size {
            return Err("Invalid Cuckoo subfilter size".into());
        }
        filters.push(Cow::Owned(bytes));
    }
    opcode(input, 0)?;
    let filter = Cuckoo::from_parts(
        bucket_size,
        iterations,
        expansion,
        buckets,
        items,
        deleted,
        filters,
    )
    .map_err(|e| e.to_string())?;
    Sketch::Cuckoo(filter).encode().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layered_fingerprints_survive_import_and_compaction() {
        let mut before = Cuckoo::new(4, 2, 20, 2).unwrap();
        for i in 0u64..60 {
            before.add(&i.to_le_bytes(), false).unwrap();
        }
        let native = Sketch::Cuckoo(before).encode().unwrap();
        let mut encoded = Vec::new();
        save(&native, &mut encoded).unwrap();
        let mut input = &encoded[1..];
        let id = length(&mut input).unwrap() as u64;
        let raw = load(id, &mut input, &mut (1 << 20)).unwrap();
        assert!(input.is_empty());
        assert_eq!(native, raw);
        let Sketch::Cuckoo(mut before) = Sketch::open(&native).unwrap() else {
            panic!()
        };
        let Sketch::Cuckoo(mut after) = Sketch::open(&raw).unwrap() else {
            panic!()
        };
        for i in 0u64..40 {
            assert_eq!(
                before.count(&i.to_le_bytes()),
                after.count(&i.to_le_bytes())
            );
            assert_eq!(
                before.delete(&i.to_le_bytes()),
                after.delete(&i.to_le_bytes())
            );
        }
        before.compact(true);
        after.compact(true);
        assert_eq!(
            Sketch::Cuckoo(before).encode().unwrap(),
            Sketch::Cuckoo(after).encode().unwrap()
        );
    }
}
