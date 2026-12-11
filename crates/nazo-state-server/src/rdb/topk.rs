//! RedisBloom TopK-TYPE module encoding zero.
use super::{len, length, string, string_out, take};
use nazo_state::native::probabilistic::{Sketch, TopK, TopKMember};
use std::{borrow::Cow, io};

const ID: u64 = 0x4e8a_4af9_360f_1000;

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
}

fn unsigned(out: &mut Vec<u8>, value: u64) {
    len(out, 2);
    len(out, value);
}

pub(super) fn save(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let Sketch::TopK(sketch) = Sketch::open(raw)? else {
        return Err(io::Error::other("Invalid TopK sketch"));
    };
    out.push(7);
    len(out, ID);
    for value in [sketch.k, sketch.width, sketch.depth] {
        unsigned(out, u64::from(value));
    }
    len(out, 4);
    out.extend(sketch.decay.to_le_bytes());
    len(out, 5);
    string_out(out, sketch.counters());
    // The module's 64-bit ABI has fp, itemlen, pointer, count and padding.
    // Its loader ignores pointers and recomputes item lengths. Never export
    // process addresses or padding from our own representation.
    len(out, 5);
    len(out, u64::from(sketch.k) * 24);
    for member in sketch.members() {
        out.extend(member.fingerprint.to_le_bytes());
        let size = member.item.as_ref().map_or(0, |item| item.len());
        out.extend(u32::try_from(size).map_err(io::Error::other)?.to_le_bytes());
        out.extend(0u64.to_le_bytes());
        out.extend(member.count.to_le_bytes());
        out.extend(0u32.to_le_bytes());
    }
    for member in sketch.members() {
        let item = member.item.as_deref().unwrap_or_default();
        len(out, 5);
        len(out, item.len() as u64 + 1);
        // Redis can load binary members, although its strlen-based saver loses
        // the suffix after NUL. Keep the complete member in our exported image.
        out.extend_from_slice(item);
        out.push(0);
    }
    len(out, 0);
    Ok(())
}

fn opcode(input: &mut &[u8], expected: usize) -> Result<(), String> {
    if length(input)? == expected {
        Ok(())
    } else {
        Err("Unexpected TopK RDB opcode".into())
    }
}

fn read_unsigned(input: &mut &[u8]) -> Result<u32, String> {
    opcode(input, 2)?;
    u32::try_from(length(input)?).map_err(|e| e.to_string())
}

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    if !matches(id) || id & 1023 != 0 {
        return Err("Unsupported TopK RDB encoding version".into());
    }
    let k = read_unsigned(input)?;
    let width = read_unsigned(input)?;
    let depth = read_unsigned(input)?;
    opcode(input, 4)?;
    let decay = f64::from_le_bytes(take(input, 8)?.try_into().unwrap());
    if k == 0 || width == 0 || depth == 0 || !(0. < decay && decay <= 1.) {
        return Err("Invalid TopK parameters".into());
    }
    opcode(input, 5)?;
    let counters = string(input, budget)?;
    if (width as usize)
        .checked_mul(depth as usize)
        .and_then(|n| n.checked_mul(8))
        != Some(counters.len())
    {
        return Err("Invalid TopK counter array size".into());
    }
    opcode(input, 5)?;
    let heap = string(input, budget)?;
    let size = heap
        .len()
        .checked_div(k as usize)
        .ok_or("Invalid TopK heap size")?;
    if !matches!(size, 16 | 24) || (k as usize).checked_mul(size) != Some(heap.len()) {
        return Err("Invalid TopK heap size".into());
    }
    let overhead = (k as usize)
        .checked_mul(std::mem::size_of::<TopKMember<'_>>())
        .ok_or("TopK heap size overflow")?;
    *budget = budget
        .checked_sub(overhead)
        .ok_or("TopK heap exceeds decode budget")?;
    let mut members = Vec::new();
    members
        .try_reserve_exact(k as usize)
        .map_err(|e| e.to_string())?;
    for slot in heap.chunks_exact(size) {
        let fingerprint = u32::from_le_bytes(slot[..4].try_into().unwrap());
        let count_at = if size == 24 { 16 } else { 12 };
        let count = u32::from_le_bytes(slot[count_at..count_at + 4].try_into().unwrap());
        opcode(input, 5)?;
        let mut item = string(input, budget)?;
        if item.pop() != Some(0) || item.len() > u32::MAX as usize {
            return Err("Invalid TopK item string".into());
        }
        let item = if item.is_empty() && count == 0 {
            None
        } else {
            Some(Cow::Owned(item))
        };
        members.push(TopKMember {
            item,
            fingerprint,
            count,
        });
    }
    opcode(input, 0)?;
    let sketch = TopK::from_parts(k, width, depth, decay, Cow::Owned(counters), members)
        .map_err(|e| e.to_string())?;
    Sketch::TopK(sketch).encode().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_binary_member_and_counter_state_survive_export() {
        let mut before = TopK::new(4, 32, 3, 1.).unwrap();
        before.add(b"a\0b", 7);
        before.add(b"", 0);
        before.add(b"zero", 0);
        let native = Sketch::TopK(before).encode().unwrap();
        let mut encoded = Vec::new();
        save(&native, &mut encoded).unwrap();
        let mut input = &encoded[1..];
        let id = length(&mut input).unwrap() as u64;
        let raw = load(id, &mut input, &mut (1 << 20)).unwrap();
        assert!(input.is_empty());
        let Sketch::TopK(before) = Sketch::open(&native).unwrap() else {
            panic!()
        };
        let Sketch::TopK(after) = Sketch::open(&raw).unwrap() else {
            panic!()
        };
        assert_eq!(before.counters(), after.counters());
        assert_eq!(before.list(), after.list());
        for item in [b"a\0b".as_slice(), b"", b"zero", b"missing"] {
            assert_eq!(before.contains(item), after.contains(item));
            assert_eq!(before.count(item), after.count(item));
        }
    }
}
