//! Redis FUNCTION DUMP payload transport. Until the catalog is wired, only
//! compatibility tests use this codec; no command advertises it.
use super::{dump, string, string_out, take, verified_dump};
use std::io;

const FUNCTION2: u8 = 245;

pub(super) fn encode(
    sources: &[&[u8]],
    count_limit: usize,
    mut bytes: usize,
) -> io::Result<Vec<u8>> {
    if sources.len() > count_limit {
        return Err(io::Error::other("too many function libraries"));
    }
    let mut records = Vec::new();
    for source in sources {
        bytes = bytes
            .checked_sub(source.len())
            .ok_or_else(|| io::Error::other("function library source budget exceeded"))?;
        records.push(FUNCTION2);
        string_out(&mut records, source);
    }
    Ok(dump(&records))
}

pub(super) fn decode(raw: &[u8], count_limit: usize, mut bytes: usize) -> io::Result<Vec<Vec<u8>>> {
    let (mut records, _version) = verified_dump(raw)?;
    let mut sources = Vec::new();
    while !records.is_empty() {
        if sources.len() == count_limit {
            return Err(io::Error::other("too many function libraries"));
        }
        if take(&mut records, 1).map_err(io::Error::other)? != [FUNCTION2] {
            return Err(io::Error::other("invalid FUNCTION DUMP opcode"));
        }
        sources.push(string(&mut records, &mut bytes).map_err(io::Error::other)?);
    }
    Ok(sources)
}

#[path = "../../tests/unit/rdb/function_payload.rs"]
mod tests;
