//! Hash and set encodings with subkey deadlines, and shared hash templates.
use super::{Change, len, length, listpack, listpack_typed, string, string_out, take, unsigned};
use nazo_state::native::{
    encode_hash_expirations, encode_set_expirations, hash_next_expiration, set_next_expiration,
    visit_hash_fields, visit_set_members,
};
use std::{collections::BTreeMap, io};

const MAX_EXPIRATION: u64 = (1 << 48) - 1;
pub(super) type Templates = BTreeMap<u64, Vec<Vec<u8>>>;

fn header(out: &mut Vec<u8>, count: usize, earliest: Option<u64>, plain: u8, timed: u8) {
    out.push(if earliest.is_some() { timed } else { plain });
    if let Some(at) = earliest {
        out.extend_from_slice(&at.to_le_bytes());
    }
    len(out, count as u64);
}

fn write_expiration(out: &mut Vec<u8>, earliest: Option<u64>, expires: Option<u64>) {
    if let Some(minimum) = earliest {
        len(out, expires.map_or(0, |at| at - minimum + 1));
    }
}

pub(super) fn hash(value: &[u8], count: usize, out: &mut Vec<u8>) -> io::Result<()> {
    let earliest = hash_next_expiration(value)?;
    header(out, count, earliest, 4, 24);
    visit_hash_fields(value, 0, |field, value, expires| {
        write_expiration(out, earliest, expires);
        string_out(out, field);
        string_out(out, value);
        Ok(())
    })?;
    Ok(())
}

pub(super) fn set(value: &[u8], count: usize, out: &mut Vec<u8>) -> io::Result<()> {
    let earliest = set_next_expiration(value)?;
    header(out, count, earliest, 2, 35);
    visit_set_members(Some(value), 0, |member, expires| {
        write_expiration(out, earliest, expires);
        string_out(out, member);
        Ok(())
    })?;
    Ok(())
}

pub(super) fn materialize(change: io::Result<Change<Vec<u8>>>) -> Result<Vec<u8>, String> {
    match change.map_err(|e| e.to_string())? {
        Change::Put { value, .. } => Ok(value),
        _ => Err("empty RDB collection".into()),
    }
}

fn minimum(s: &mut &[u8]) -> Result<u64, String> {
    let at = u64::from_le_bytes(take(s, 8)?.try_into().unwrap());
    if at > MAX_EXPIRATION + 1 {
        return Err("invalid RDB minimum expiration".into());
    }
    Ok(at)
}

fn relative_expiration(s: &mut &[u8], minimum: u64, relative: bool) -> Result<u64, String> {
    let ttl = unsigned(s)?;
    let at = if relative && ttl != 0 {
        ttl.checked_add(minimum)
            .and_then(|at| at.checked_sub(1))
            .ok_or("RDB expiration overflow")?
    } else {
        ttl
    };
    if at > MAX_EXPIRATION {
        return Err("invalid RDB subkey expiration".into());
    }
    Ok(at)
}

fn integer(bytes: &[u8]) -> Result<u64, String> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&v| v <= MAX_EXPIRATION)
        .ok_or_else(|| "invalid RDB subkey expiration".into())
}

fn metadata(op: u8, s: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let relative = op != 22;
    let minimum = if relative { minimum(s)? } else { 0 };
    if op == 35 && minimum > MAX_EXPIRATION {
        return Err("invalid RDB set minimum expiration".into());
    }
    let count = length(s)?;
    let mut fields = Vec::new();
    let mut members = Vec::new();
    for _ in 0..count {
        let at = relative_expiration(s, minimum, relative)?;
        let name = string(s, budget)?;
        if op == 35 {
            members.push((name, at));
        } else {
            fields.push((name, string(s, budget)?, at));
        }
    }
    if op == 35 {
        encode_members(members.iter().map(|(member, at)| (member.as_slice(), *at)))
    } else {
        materialize(encode_hash_expirations(fields.iter().map(
            |(name, value, at)| (name.as_slice(), value.as_slice(), (*at != 0).then_some(*at)),
        )))
    }
}

pub(super) fn encode_members<'a>(
    members: impl IntoIterator<Item = (&'a [u8], u64)>,
) -> Result<Vec<u8>, String> {
    let mut unique = BTreeMap::new();
    for (member, at) in members {
        if unique.insert(member, at).is_some() {
            return Err("duplicate RDB set member".into());
        }
    }
    materialize(encode_set_expirations(&unique))
}

fn expiring_listpack(
    op: u8,
    s: &mut &[u8],
    budget: &mut usize,
    version: u16,
) -> Result<Vec<u8>, String> {
    if op != 23 {
        minimum(s)?;
    }
    let encoded = string(s, budget)?;
    let entries = listpack_typed(&encoded, version)?.entries;
    if op == 34 {
        let (pairs, remainder) = entries.as_chunks::<2>();
        if !remainder.is_empty() {
            return Err("invalid expiring set listpack count".into());
        }
        let mut previous = 0;
        let mut persistent = false;
        let mut members = Vec::new();
        for [(member, _), (expiry, is_integer)] in pairs {
            if !is_integer {
                return Err("invalid expiring set listpack deadline".into());
            }
            let at = integer(expiry)?;
            if at == 0 {
                persistent = true;
            } else {
                if persistent || at < previous {
                    return Err("unordered expiring set listpack".into());
                }
                previous = at;
            }
            members.push((member.as_slice(), at));
        }
        encode_members(members)
    } else {
        let (triples, remainder) = entries.as_chunks::<3>();
        if !remainder.is_empty() {
            return Err("invalid expiring hash listpack count".into());
        }
        let mut fields = Vec::new();
        for [(field, _), (value, _), (expiry, is_integer)] in triples {
            if !is_integer {
                return Err("invalid expiring hash listpack deadline".into());
            }
            let at = integer(expiry)?;
            fields.push((field.as_slice(), value.as_slice(), (at != 0).then_some(at)));
        }
        materialize(encode_hash_expirations(fields))
    }
}

fn validate_fields(fields: &[Vec<u8>]) -> Result<(), String> {
    if fields.is_empty()
        || fields
            .windows(2)
            .any(|pair| (pair[0].len(), &pair[0]) >= (pair[1].len(), &pair[1]))
    {
        return Err("invalid or unsorted RDB template fields".into());
    }
    Ok(())
}

fn strings(s: &mut &[u8], budget: &mut usize, count: usize) -> Result<Vec<Vec<u8>>, String> {
    if count > s.len() {
        return Err("truncated RDB strings".into());
    }
    let mut values = Vec::new();
    for _ in 0..count {
        values.push(string(s, budget)?);
    }
    Ok(values)
}

pub(super) fn template(
    s: &mut &[u8],
    budget: &mut usize,
    templates: &mut Templates,
) -> Result<(), String> {
    let id = unsigned(s)?;
    let count = length(s)?;
    let fields = strings(s, budget, count)?;
    validate_fields(&fields)?;
    if templates.insert(id, fields).is_some() {
        return Err("duplicate RDB template identifier".into());
    }
    Ok(())
}

fn template_fields(
    s: &mut &[u8],
    budget: &mut usize,
    version: u16,
) -> Result<Vec<Vec<u8>>, String> {
    let fields = match length(s)? {
        0 => listpack(&string(s, budget)?, version)?,
        1 => {
            let count = length(s)?;
            strings(s, budget, count)?
        }
        _ => return Err("unknown RDB template field format".into()),
    };
    validate_fields(&fields)?;
    Ok(fields)
}

fn template_values(
    s: &mut &[u8],
    budget: &mut usize,
    version: u16,
) -> Result<(i64, Vec<Vec<u8>>), String> {
    let raw = string(s, budget)?;
    let mut entries = listpack_typed(&raw, version)?.entries.into_iter();
    let (identifier, is_integer) = entries.next().ok_or("missing RDB template identifier")?;
    if !is_integer {
        return Err("invalid RDB template identifier encoding".into());
    }
    let id = std::str::from_utf8(&identifier)
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .ok_or("invalid RDB template identifier")?;
    Ok((id, entries.map(|(bytes, _)| bytes).collect()))
}

fn template_hash(fields: &[Vec<u8>], values: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    if fields.len() != values.len() {
        return Err("invalid RDB template value count".into());
    }
    materialize(encode_hash_expirations(
        fields
            .iter()
            .zip(values)
            .map(|(field, value)| (field.as_slice(), value.as_slice(), None)),
    ))
}

pub(super) fn decode(
    op: u8,
    s: &mut &[u8],
    budget: &mut usize,
    templates: Option<&Templates>,
    version: u16,
) -> Result<Vec<u8>, String> {
    match op {
        22 | 24 | 35 => metadata(op, s, budget),
        23 | 25 | 34 => expiring_listpack(op, s, budget, version),
        29 | 31 => {
            let fields = template_fields(s, budget, version)?;
            let values = if op == 29 {
                template_values(s, budget, version)?.1
            } else {
                strings(s, budget, fields.len())?
            };
            template_hash(&fields, &values)
        }
        30 | 32 => {
            let templates = templates.ok_or("template references require an RDB snapshot")?;
            let (id, packed_values) = if op == 30 {
                let (id, values) = template_values(s, budget, version)?;
                (
                    u64::try_from(id).map_err(|_| "negative RDB template identifier")?,
                    Some(values),
                )
            } else {
                (unsigned(s)?, None)
            };
            let fields = templates
                .get(&id)
                .ok_or("unknown RDB template identifier")?;
            let values = match packed_values {
                Some(values) => values,
                None => strings(s, budget, fields.len())?,
            };
            template_hash(fields, &values)
        }
        _ => Err("unsupported RDB subkey encoding".into()),
    }
}
