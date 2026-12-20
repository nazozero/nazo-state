//! Redis-compatible key hash tags and single-database routing validation.
use crate::resp::Args;
use nazo_state::Codec;

pub(crate) fn slot(key: &[u8]) -> u16 {
    let mut hashed = key;
    if let Some(i) = key.iter().position(|b| *b == b'{')
        && let Some(n) = key[i + 1..].iter().position(|b| *b == b'}')
        && n > 0
    {
        hashed = &key[i + 1..i + 1 + n];
    }
    let mut crc = 0_u16;
    for b in hashed {
        crc ^= u16::from(*b) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    crc & 16383
}
pub(crate) fn pattern_slot(pattern: &[u8]) -> Option<u16> {
    let mut start = None;
    let mut empty_tag = false;
    for (i, byte) in pattern.iter().copied().enumerate() {
        match byte {
            b'*' | b'?' | b'[' | b'\\' => return None,
            b'{' if start.is_none() && !empty_tag => start = Some(i),
            b'}' if start.is_some() => {
                let first = start.unwrap();
                if i == first + 1 {
                    start = None;
                    empty_tag = true;
                } else {
                    return Some(slot(&pattern[first..=i]));
                }
            }
            _ => {}
        }
    }
    Some(slot(pattern))
}
pub(crate) fn select_database(raw: &[u8]) -> Result<(), &'static str> {
    let id = nazo_state::DecimalI64::decode(raw)
        .map_err(|_| "-ERR value is not an integer or out of range")?;
    let id = i32::try_from(id)
        .map_err(|_| "-ERR value is out of range, value must between -2147483648 and 2147483647")?;
    if id == 0 {
        Ok(())
    } else {
        Err("-ERR SELECT is not allowed in cluster mode")
    }
}

#[cfg(feature = "cluster")]
pub(crate) fn changes_slots(args: Args<'_>) -> bool {
    args.at(0).eq_ignore_ascii_case(b"CLUSTER")
        && args.get(1).is_some_and(|sub| {
            [
                b"SETSLOT".as_slice(),
                b"ADDSLOTS",
                b"ADDSLOTSRANGE",
                b"DELSLOTS",
                b"DELSLOTSRANGE",
                b"REPLICATE",
                b"RESET",
                b"FORGET",
                b"FAILOVER",
                b"MEET",
                b"SET-CONFIG-EPOCH",
                b"BUMPEPOCH",
                b"FLUSHSLOTS",
                b"SAVECONFIG",
            ]
            .iter()
            .any(|name| sub.eq_ignore_ascii_case(name))
        })
}

#[cfg(not(feature = "cluster"))]
#[inline]
pub(crate) fn changes_slots(_args: Args<'_>) -> bool {
    false
}
