//! Bounded source-only Lua function catalog and Redis FUNCTION2 transport.
use super::{dump, string, string_out, take, verified_dump};
use std::io;

pub(super) const FUNCTION2: u8 = 245;
pub(crate) const KEY: &[u8] = b"\xffFN";
pub(crate) const MAX_LIBRARIES: usize = 8;
pub(crate) const MAX_SOURCE: usize = 32 * 1024;
pub(crate) const MAX_BYTES: usize = MAX_LIBRARIES * MAX_SOURCE;

#[derive(Default)]
pub(super) struct Snapshot(Vec<Vec<u8>>);

impl Snapshot {
    pub(super) fn read(&mut self, body: &mut &[u8], budget: &mut usize) -> Result<(), String> {
        if self.0.len() >= MAX_LIBRARIES {
            return Err("too many Lua function libraries in RDB".into());
        }
        let value = string(body, &mut (*budget).min(MAX_SOURCE))?;
        *budget -= value.len();
        self.0.push(value);
        Ok(())
    }

    pub(super) fn finish(
        self,
        entries: &mut std::collections::BTreeMap<Vec<u8>, nazo_state::Change<Vec<u8>>>,
        protected: &mut std::collections::BTreeSet<Vec<u8>>,
    ) -> Result<(), String> {
        if self.0.is_empty() {
            return Ok(());
        }
        let sources: Vec<_> = self.0.iter().map(Vec::as_slice).collect();
        let catalog = encode(&sources, MAX_LIBRARIES, MAX_BYTES).map_err(|e| e.to_string())?;
        crate::scripting::validate_catalog(&self.0).map_err(|e| e.to_string())?;
        protected.insert(KEY.to_vec());
        if entries
            .insert(KEY.to_vec(), nazo_state::Change::set(catalog))
            .is_some()
        {
            return Err("duplicate Lua function catalog in RDB".into());
        }
        Ok(())
    }
}

pub(super) fn write(row: nazo_state::EntryRef<'_, [u8]>, out: &mut Vec<u8>) -> io::Result<()> {
    if row.expires_at.is_some() || !row.no_evict {
        return Err(io::Error::other("Lua function catalog is not protected"));
    }
    decode(row.value, MAX_LIBRARIES, MAX_BYTES)?;
    let (records, _) = verified_dump(row.value)?;
    out.extend_from_slice(records);
    Ok(())
}

pub(crate) fn encode(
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

pub(crate) fn decode(raw: &[u8], count_limit: usize, mut bytes: usize) -> io::Result<Vec<Vec<u8>>> {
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

#[cfg(test)]
#[path = "../../tests/unit/rdb/function_payload.rs"]
mod tests;
