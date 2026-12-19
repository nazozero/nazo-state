//! RedisBloom MBbloom-- module encodings zero through four.
//! Keep the original bit arrays and hash domains; replaying members cannot
//! reproduce false positives or recover data absent from a Bloom filter.
use super::module::{Module, put_double, put_unsigned};
use super::{len, string, string_out};
use nazo_state::native::probabilistic::{Bloom, BloomFilter, Sketch};
use std::{borrow::Cow, io};

const MODULE: Module = Module("Bloom");

const ID: u64 = 0x3016_e5a2_89be_f804;

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
}

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let Sketch::Bloom(filter) = Sketch::open(raw)? else {
        return Err(io::Error::other("Invalid Bloom filter"));
    };
    out.push(7);
    len(out, ID);
    put_unsigned(out, filter.info().items);
    put_unsigned(out, filter.filters().len() as u64);
    put_unsigned(out, u64::from(filter.options()));
    put_unsigned(out, u64::from(filter.expansion));
    for layer in filter.filters() {
        put_unsigned(out, layer.capacity);
        put_double(out, layer.error);
        put_unsigned(out, u64::from(layer.hashes));
        put_double(out, layer.bits_per_element);
        put_unsigned(out, layer.data.len() as u64 * 8);
        put_unsigned(out, u64::from(layer.power));
        len(out, 5);
        string_out(out, &layer.data);
        put_unsigned(out, layer.items);
    }
    len(out, 0);
    Ok(())
}

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let version = id & 1023;
    if !matches(id) || version > 4 {
        return Err("Unsupported Bloom RDB encoding version".into());
    }
    let items = MODULE.unsigned(input)?;
    let count = usize::try_from(MODULE.unsigned(input)?).map_err(|e| e.to_string())?;
    let options = if version >= 2 {
        u32::try_from(MODULE.unsigned(input)?).map_err(|e| e.to_string())?
    } else {
        0
    };
    let expansion = if version >= 4 {
        u32::try_from(MODULE.unsigned(input)?).map_err(|e| e.to_string())?
    } else {
        2
    };
    if count == 0 || count > input.len() / 26 {
        return Err("Invalid Bloom filter count".into());
    }
    let overhead = count
        .checked_mul(std::mem::size_of::<BloomFilter<'_>>())
        .ok_or("Bloom filter size overflow")?;
    *budget = budget
        .checked_sub(overhead)
        .ok_or("Bloom filter exceeds decode budget")?;
    let mut filters = Vec::new();
    filters
        .try_reserve_exact(count)
        .map_err(|e| e.to_string())?;
    let mut total = 0u64;
    for _ in 0..count {
        let capacity = MODULE.unsigned(input)?;
        let error = MODULE.double(input)?;
        let hashes = u32::try_from(MODULE.unsigned(input)?).map_err(|e| e.to_string())?;
        let bits_per_element = MODULE.double(input)?;
        let (bits, power) = if version == 0 {
            let bits = capacity as f64 * bits_per_element;
            if !bits.is_finite() || bits <= 0. || bits >= u64::MAX as f64 {
                return Err("Invalid Bloom bit count".into());
            }
            (bits as u64, 0)
        } else {
            (
                MODULE.unsigned(input)?,
                u8::try_from(MODULE.unsigned(input)?).map_err(|e| e.to_string())?,
            )
        };
        MODULE.opcode(input, 5)?;
        let data = string(input, budget)?;
        if (data.len() as u64).checked_mul(8) != Some(bits) {
            return Err("Invalid Bloom bit count".into());
        }
        let layer_items = MODULE.unsigned(input)?;
        total = total
            .checked_add(layer_items)
            .ok_or("Bloom item count overflow")?;
        filters.push(BloomFilter {
            capacity,
            error,
            items: layer_items,
            hashes,
            bits_per_element,
            power,
            data: Cow::Owned(data),
        });
    }
    MODULE.opcode(input, 0)?;
    if total != items {
        return Err("Invalid Bloom item count".into());
    }
    let filter = Bloom::from_parts(expansion, options, filters).map_err(|e| e.to_string())?;
    Sketch::Bloom(filter).encode().map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../../tests/unit/rdb/bloom.rs"]
mod tests;
