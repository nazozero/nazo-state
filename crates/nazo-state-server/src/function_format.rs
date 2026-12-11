//! Pure FUNCTION2 framing for native catalog retention and RDB export.
//! Executing or accepting newly imported library definitions remains a Lua
//! capability: this codec deliberately does not validate Lua source semantics.
use crate::{
    replication::rdb::{crc64, length, lzf, take},
    resp,
};
use std::borrow::Cow;
pub(crate) const CATALOG: &[u8] = b"\xffFN";

pub(crate) fn payload_body(bytes: &[u8]) -> Result<&[u8], String> {
    let Some((body, tail)) = bytes.split_last_chunk::<10>() else {
        return Err("DUMP payload version or checksum are wrong".into());
    };
    if u16::from_le_bytes(tail[..2].try_into().unwrap()) > 17
        || crc64(&bytes[..bytes.len() - 8]) != u64::from_le_bytes(tail[2..].try_into().unwrap())
    {
        return Err("DUMP payload version or checksum are wrong".into());
    }
    Ok(body)
}
pub(crate) fn source<'a>(input: &mut &'a [u8], total: &mut usize) -> Result<Cow<'a, [u8]>, String> {
    if take(input, 1)? != [245] {
        return Err("Invalid opcode in function payload".into());
    }
    let source = if input.first() == Some(&0xc3) {
        take(input, 1)?;
        let compressed = length(input)?;
        let size = length(input)?;
        if size > resp::MAX_BULK - *total {
            return Err("Invalid library size".into());
        }
        Cow::Owned(lzf(take(input, compressed)?, size)?)
    } else {
        let n = length(input)?;
        Cow::Borrowed(take(input, n)?)
    };
    *total = total
        .checked_add(source.len())
        .ok_or("Invalid library size")?;
    if *total > resp::MAX_BULK {
        return Err("Invalid library size".into());
    }
    Ok(source)
}
/// Redis FUNCTION DUMP contains the same FUNCTION2 records as a full RDB,
/// followed by its version and checksum. Validate framing without rerunning
/// library initialization during ordinary replication snapshot scans.
pub(crate) fn rdb_body(bytes: &[u8]) -> Result<&[u8], String> {
    let body = payload_body(bytes)?;
    let mut input = body;
    let mut total = 0;
    while !input.is_empty() {
        source(&mut input, &mut total)?;
    }
    Ok(body)
}
