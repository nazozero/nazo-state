//! Redis trietype0 module-object serialization shared by DUMP and replication.
use super::len;
use super::module::{Module, put_double, put_terminated, put_unsigned};
use nazo_state::native::{Suggestion, encode_suggestions, visit_suggestions};
use std::io;

pub(super) const MODULE: Module = Module("suggestion", ID);

pub(super) const ID: u64 = 0xb6b8_9eb7_2a5e_d002;

pub(super) fn save(raw: &[u8], count: usize, out: &mut Vec<u8>) -> io::Result<()> {
    out.push(7);
    len(out, ID);
    put_unsigned(out, count as u64);
    let mut written = 0;
    visit_suggestions(raw, |entry| {
        put_terminated(out, entry.text)?;
        put_double(out, entry.score);
        put_terminated(out, entry.payload.unwrap_or_default())?;
        put_unsigned(out, 0);
        written += 1;
        Ok(())
    })?;
    if written != count {
        return Err(io::Error::other(
            "Invalid suggestion dictionary cardinality",
        ));
    }
    len(out, 0);
    Ok(())
}

fn text(input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let mut value = MODULE.bytes(input, budget)?;
    if value.pop() != Some(0) {
        return Err("Unterminated suggestion RDB string".into());
    }
    Ok(value)
}

pub(super) fn load_version(
    version: u64,
    input: &mut &[u8],
    budget: &mut usize,
) -> Result<Vec<u8>, String> {
    if version > 2 {
        return Err("Unsupported suggestion RDB encoding version".into());
    }
    let count = MODULE.count(input)?;
    if count > input.len() / 10 {
        return Err("Invalid suggestion RDB cardinality".into());
    }
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(count)
        .map_err(|error| error.to_string())?;
    for _ in 0..count {
        let word = text(input, budget)?;
        let score = MODULE.double(input)?;
        let payload = if version >= 1 {
            Some(text(input, budget)?)
        } else {
            None
        };
        if version >= 2 {
            MODULE.count(input)?;
        }
        entries.push((word, score, payload));
    }
    MODULE.opcode(input, 0)?;
    let borrowed = entries
        .iter()
        .map(|(text, score, payload)| Suggestion {
            text,
            score: *score,
            payload: payload.as_deref().filter(|value| !value.is_empty()),
        })
        .collect::<Vec<_>>();
    encode_suggestions(&borrowed).map_err(|error| error.to_string())
}
