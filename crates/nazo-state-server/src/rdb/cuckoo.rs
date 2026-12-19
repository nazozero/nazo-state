//! RedisBloom MBbloomCF module encodings zero through four.
use super::module::{Module, put_unsigned};
use super::{len, string, string_out};
use nazo_state::native::probabilistic::{Cuckoo, Sketch};
use std::{borrow::Cow, io};

const MODULE: Module = Module("Cuckoo");

const ID: u64 = 0x3016_e5a2_8982_1404;

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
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
        put_unsigned(out, value);
    }
    for layer in filter.filters() {
        put_unsigned(out, (layer.len() / filter.bucket_size as usize) as u64);
        len(out, 5);
        string_out(out, layer);
    }
    len(out, 0);
    Ok(())
}

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let version = id & 1023;
    if !matches(id) || version > 4 {
        return Err("Unsupported Cuckoo RDB encoding version".into());
    }
    let count = usize::try_from(MODULE.unsigned(input)?).map_err(|e| e.to_string())?;
    let buckets = MODULE.unsigned(input)?;
    let items = MODULE.unsigned(input)?;
    let (deleted, bucket_size, iterations, expansion) = if version >= 4 {
        (
            MODULE.unsigned(input)?,
            u32::try_from(MODULE.unsigned(input)?).map_err(|e| e.to_string())?,
            u32::try_from(MODULE.unsigned(input)?).map_err(|e| e.to_string())?,
            u32::try_from(MODULE.unsigned(input)?).map_err(|e| e.to_string())?,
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
            MODULE.unsigned(input)?
        } else {
            buckets
        };
        let size = layer_buckets
            .checked_mul(u64::from(bucket_size))
            .ok_or("Cuckoo filter size overflow")?;
        MODULE.opcode(input, 5)?;
        let bytes = string(input, budget)?;
        if bytes.len() as u64 != size {
            return Err("Invalid Cuckoo subfilter size".into());
        }
        filters.push(Cow::Owned(bytes));
    }
    MODULE.opcode(input, 0)?;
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
#[path = "../../tests/unit/rdb/cuckoo.rs"]
mod tests;
