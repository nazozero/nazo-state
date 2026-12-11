//! RedisBloom MBbloom-- module encodings zero through four.
//! Keep the original bit arrays and hash domains; replaying members cannot
//! reproduce false positives or recover data absent from a Bloom filter.
use super::{len, length, string, string_out, take};
use nazo_state::native::probabilistic::{Bloom, BloomFilter, Sketch};
use std::{borrow::Cow, io};

const ID: u64 = 0x3016_e5a2_89be_f804;

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
}

fn unsigned(out: &mut Vec<u8>, value: u64) {
    len(out, 2);
    len(out, value);
}

fn double(out: &mut Vec<u8>, value: f64) {
    len(out, 4);
    out.extend(value.to_le_bytes());
}

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let Sketch::Bloom(filter) = Sketch::open(raw)? else {
        return Err(io::Error::other("Invalid Bloom filter"));
    };
    out.push(7);
    len(out, ID);
    unsigned(out, filter.info().items);
    unsigned(out, filter.filters().len() as u64);
    unsigned(out, u64::from(filter.options()));
    unsigned(out, u64::from(filter.expansion));
    for layer in filter.filters() {
        unsigned(out, layer.capacity);
        double(out, layer.error);
        unsigned(out, u64::from(layer.hashes));
        double(out, layer.bits_per_element);
        unsigned(out, layer.data.len() as u64 * 8);
        unsigned(out, u64::from(layer.power));
        len(out, 5);
        string_out(out, &layer.data);
        unsigned(out, layer.items);
    }
    len(out, 0);
    Ok(())
}

fn opcode(input: &mut &[u8], expected: usize) -> Result<(), String> {
    if length(input)? == expected {
        Ok(())
    } else {
        Err("Unexpected Bloom RDB opcode".into())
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

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let version = id & 1023;
    if !matches(id) || version > 4 {
        return Err("Unsupported Bloom RDB encoding version".into());
    }
    let items = read_unsigned(input)?;
    let count = usize::try_from(read_unsigned(input)?).map_err(|e| e.to_string())?;
    let options = if version >= 2 {
        u32::try_from(read_unsigned(input)?).map_err(|e| e.to_string())?
    } else {
        0
    };
    let expansion = if version >= 4 {
        u32::try_from(read_unsigned(input)?).map_err(|e| e.to_string())?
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
        let capacity = read_unsigned(input)?;
        let error = read_double(input)?;
        let hashes = u32::try_from(read_unsigned(input)?).map_err(|e| e.to_string())?;
        let bits_per_element = read_double(input)?;
        let (bits, power) = if version == 0 {
            let bits = capacity as f64 * bits_per_element;
            if !bits.is_finite() || bits <= 0. || bits >= u64::MAX as f64 {
                return Err("Invalid Bloom bit count".into());
            }
            (bits as u64, 0)
        } else {
            (
                read_unsigned(input)?,
                u8::try_from(read_unsigned(input)?).map_err(|e| e.to_string())?,
            )
        };
        opcode(input, 5)?;
        let data = string(input, budget)?;
        if (data.len() as u64).checked_mul(8) != Some(bits) {
            return Err("Invalid Bloom bit count".into());
        }
        let layer_items = read_unsigned(input)?;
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
    opcode(input, 0)?;
    if total != items {
        return Err("Invalid Bloom item count".into());
    }
    let filter = Bloom::from_parts(expansion, options, filters).map_err(|e| e.to_string())?;
    Sketch::Bloom(filter).encode().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layered_snapshot_retains_false_positives_and_continues_growing() {
        let mut before = Bloom::new(2, 0.04, 2, true).unwrap();
        for i in 0u64..40 {
            before.add(&i.to_le_bytes()).unwrap();
        }
        let native = Sketch::Bloom(before).encode().unwrap();
        let mut encoded = Vec::new();
        save(&native, &mut encoded).unwrap();
        let mut input = &encoded[1..];
        let id = length(&mut input).unwrap() as u64;
        let raw = load(id, &mut input, &mut (1 << 20)).unwrap();
        assert!(input.is_empty());
        assert_eq!(native, raw);
        let Sketch::Bloom(mut before) = Sketch::open(&native).unwrap() else {
            panic!()
        };
        let Sketch::Bloom(mut after) = Sketch::open(&raw).unwrap() else {
            panic!()
        };
        for i in 0u64..200 {
            assert_eq!(
                before.contains(&i.to_le_bytes()),
                after.contains(&i.to_le_bytes())
            );
            assert_eq!(
                before.add(&i.to_le_bytes()).unwrap(),
                after.add(&i.to_le_bytes()).unwrap()
            );
        }
        assert_eq!(before.dump(0), after.dump(0));
        assert_eq!(
            Sketch::Bloom(before).encode().unwrap(),
            Sketch::Bloom(after).encode().unwrap()
        );
    }
}
