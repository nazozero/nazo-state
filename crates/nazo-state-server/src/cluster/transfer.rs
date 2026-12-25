//! Native DB 0 slot images. Transport and ownership changes belong to the caller.
use super::{Engine, slot};
use crate::{database::Database, rdb};
use nazo_state::{TransactionEdit, native::NativeBackend};
use std::{
    io,
    time::{Duration, UNIX_EPOCH},
};

#[cfg(test)]
#[path = "../../tests/unit/cluster/transfer_tests.rs"]
mod tests;

pub(super) const LIMIT: usize = 32 * 1024 * 1024;
const MAGIC: &[u8] = b"NZSLOT01";
const MAX_KEYS: usize = 65_536;
const ROW_HEADER: usize = 4 + 4 + 8 + 1;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid cluster slot image")
}

fn selected(ranges: &[(u16, u16)]) -> io::Result<[bool; 16384]> {
    let mut slots = [false; 16384];
    for &(from, to) in ranges {
        if from > to || to >= 16384 {
            return Err(invalid());
        }
        slots[usize::from(from)..=usize::from(to)].fill(true);
    }
    Ok(slots)
}

pub(super) fn capture(
    db: &impl Engine,
    ranges: &[(u16, u16)],
    previous: Option<&[u8]>,
) -> io::Result<Vec<u8>> {
    let slots = selected(ranges)?;
    let mut bytes = Database::new(db, 0).command_scope(|read| {
        let mut size = MAGIC.len() + 4 + 8;
        let mut rows = Vec::new();
        read.visit_stored_keys(&mut |key| {
            if slots[usize::from(slot(key))]
                && let Some(row) = read.entry(key)
            {
                size = size
                    .saturating_add(ROW_HEADER)
                    .saturating_add(key.len())
                    .saturating_add(row.value.len());
                if size > LIMIT {
                    return Err(io::Error::other("cluster slot image exceeds 32 MiB"));
                }
                if rows.len() == MAX_KEYS {
                    return Err(io::Error::other("slot migration exceeds 65536 keys"));
                }
                rows.push((key.to_vec(), row));
            }
            Ok(())
        })?;
        rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut bytes = Vec::with_capacity(size);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&(rows.len() as u32).to_le_bytes());
        for (key, row) in rows {
            bytes.extend_from_slice(&(key.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&(row.value.len() as u32).to_le_bytes());
            bytes.extend_from_slice(
                &rdb::deadline(row.expires_at)?
                    .unwrap_or(u64::MAX)
                    .to_le_bytes(),
            );
            bytes.push(u8::from(row.no_evict));
            bytes.extend_from_slice(&key);
            bytes.extend_from_slice(row.value);
        }
        Ok((Vec::new(), bytes))
    })?;
    if previous
        .and_then(|image| image.split_last_chunk::<8>())
        .is_some_and(|(body, _)| body == bytes)
    {
        return Ok(Vec::new());
    }
    bytes.extend_from_slice(&rdb::crc64(&bytes).to_le_bytes());
    Ok(bytes)
}

pub(super) fn key_count(image: &[u8]) -> io::Result<i64> {
    let count = u32::from_le_bytes(
        *image
            .strip_prefix(MAGIC)
            .and_then(|s| s.first_chunk::<4>())
            .ok_or_else(invalid)?,
    );
    if count as usize > MAX_KEYS {
        return Err(invalid());
    }
    Ok(count.into())
}

pub(super) struct Prepared<'a> {
    edits: Vec<(&'a [u8], TransactionEdit)>,
}

pub(super) fn prepare<'a>(ranges: &[(u16, u16)], bytes: &'a [u8]) -> io::Result<Prepared<'a>> {
    let slots = selected(ranges)?;
    let (body, checksum) = bytes.split_last_chunk::<8>().ok_or_else(invalid)?;
    if bytes.len() > LIMIT || rdb::crc64(body) != u64::from_le_bytes(*checksum) {
        return Err(invalid());
    }
    let mut count = key_count(body)?;
    let mut rest = &body[MAGIC.len() + 4..];
    let mut edits = Vec::new();

    let mut previous = None;
    while count > 0 {
        count -= 1;
        let header = rest.split_off(..ROW_HEADER).ok_or_else(invalid)?;
        let key_len = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
        let value_len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        let deadline = u64::from_le_bytes(header[8..16].try_into().unwrap());
        let key = rest.split_off(..key_len).ok_or_else(invalid)?;
        let value = rest.split_off(..value_len).ok_or_else(invalid)?;
        if header[16] > 1
            || !slots[usize::from(slot(key))]
            || previous.is_some_and(|last| key <= last)
        {
            return Err(invalid());
        }
        previous = Some(key);
        nazo_state::native::value_type(value)?;
        let expires_at = if deadline == u64::MAX {
            None
        } else {
            Some(
                UNIX_EPOCH
                    .checked_add(Duration::from_millis(deadline))
                    .and_then(|wall| crate::engine::clock().to_instant(wall))
                    .ok_or_else(invalid)?,
            )
        };
        edits.push((
            key,
            TransactionEdit::Put {
                value: value.to_vec(),
                expires_at,
                no_evict: header[16] != 0,
                access: Default::default(),
            },
        ));
    }
    if !rest.is_empty() {
        return Err(invalid());
    }
    Ok(Prepared { edits })
}

impl Prepared<'_> {
    pub(super) fn count(&self) -> i64 {
        self.edits.len() as i64
    }

    pub(super) fn install(self, db: &impl Engine, ranges: &[(u16, u16)]) -> io::Result<()> {
        let db = Database::new(db, 0);
        let now = crate::commands::Adapter::new(&db).native_time_millis();
        let slots = selected(ranges)?;
        let mut edits = self.edits;
        let at = db.command_time();
        edits.retain(|(_, edit)| match edit {
            TransactionEdit::Put {
                expires_at: Some(deadline),
                ..
            } => *deadline > at,
            _ => true,
        });
        let keys: Vec<_> = edits.iter().map(|(key, _)| *key).collect();
        let edits = edits
            .into_iter()
            .map(|(key, edit)| (key.to_vec(), edit))
            .collect();
        db.indexed_scope(now, &keys, |read| {
            read.visit_stored_keys(&mut |key| {
                if slots[usize::from(slot(key))] && read.entry(key).is_some() {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "target slot is not empty",
                    ));
                }
                Ok(())
            })?;
            Ok((edits, ()))
        })?;
        db.barrier()?;
        Ok(())
    }
}
