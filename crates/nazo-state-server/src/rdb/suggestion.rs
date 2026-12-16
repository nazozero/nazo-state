//! Redis trietype0 module-object serialization shared by DUMP and replication.
use super::{len, length, string, take};
use nazo_state::native::{Suggestion, encode_suggestions, visit_suggestions};
use std::io;

pub(super) const ID: u64 = 0xb6b8_9eb7_2a5e_d002;

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
}

fn terminated(out: &mut Vec<u8>, value: &[u8]) -> io::Result<()> {
    let size = value
        .len()
        .checked_add(1)
        .ok_or_else(|| io::Error::other("RDB string length overflow"))?;
    len(out, 5);
    len(out, size as u64);
    out.try_reserve(size).map_err(io::Error::other)?;
    out.extend_from_slice(value);
    out.push(0);
    Ok(())
}

pub(super) fn save(raw: &[u8], count: usize, out: &mut Vec<u8>) -> io::Result<()> {
    out.push(7);
    len(out, ID);
    len(out, 2);
    len(out, count as u64);
    let mut written = 0;
    visit_suggestions(raw, |entry| {
        terminated(out, entry.text)?;
        len(out, 4);
        out.extend_from_slice(&entry.score.to_le_bytes());
        terminated(out, entry.payload.unwrap_or_default())?;
        len(out, 2);
        len(out, 0);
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

fn opcode(input: &mut &[u8], expected: usize) -> Result<(), String> {
    if length(input)? == expected {
        Ok(())
    } else {
        Err("Unexpected suggestion RDB opcode".into())
    }
}

fn text(input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    opcode(input, 5)?;
    let mut value = string(input, budget)?;
    if value.pop() != Some(0) {
        return Err("Unterminated suggestion RDB string".into());
    }
    Ok(value)
}

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let version = id & 1023;
    if !matches(id) || version > 2 {
        return Err("Unsupported suggestion RDB encoding version".into());
    }
    opcode(input, 2)?;
    let count = length(input)?;
    if count > input.len() / 10 {
        return Err("Invalid suggestion RDB cardinality".into());
    }
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(count)
        .map_err(|error| error.to_string())?;
    for _ in 0..count {
        let word = text(input, budget)?;
        opcode(input, 4)?;
        let score = f64::from_le_bytes(take(input, 8)?.try_into().unwrap());
        let payload = if version >= 1 {
            Some(text(input, budget)?)
        } else {
            None
        };
        if version >= 2 {
            opcode(input, 2)?;
            length(input)?;
        }
        entries.push((word, score, payload));
    }
    opcode(input, 0)?;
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
