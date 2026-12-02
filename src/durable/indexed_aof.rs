//! Length-delimited after-images and metadata-only commands. Recovery builds a
//! key/offset index before materializing any native value.
use super::{Operation, codec_error, invalid, restore_entry};
use crate::{Store, journal::Journal};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::HashMap,
    hash::Hash,
    io,
    path::Path,
    time::{Instant, SystemTime},
};

#[derive(Serialize, Deserialize)]
enum Command<K> {
    Put {
        key: K,
        expires_at: Option<SystemTime>,
    },
    Delete {
        key: K,
    },
    SetDeadline {
        key: K,
        expires_at: Option<SystemTime>,
    },
}

struct Location {
    offset: u64,
    len: usize,
    expires_at: Option<SystemTime>,
}

pub(super) fn encode<K: Serialize, V: Serialize>(
    operations: &[Operation<&K, &V>],
) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    for operation in operations {
        match operation {
            Operation::Put {
                key,
                value,
                expires_at,
            } => {
                bytes = postcard::to_extend(
                    &Command::Put {
                        key,
                        expires_at: *expires_at,
                    },
                    bytes,
                )
                .map_err(codec_error)?;
                let length = bytes.len();
                bytes.extend_from_slice(&[0; 8]);
                bytes = postcard::to_extend(value, bytes).map_err(codec_error)?;
                let size = (bytes.len() - length - 8) as u64;
                bytes[length..length + 8].copy_from_slice(&size.to_le_bytes());
            }
            Operation::Delete { key } => {
                bytes =
                    postcard::to_extend(&Command::Delete { key }, bytes).map_err(codec_error)?;
            }
            Operation::SetDeadline { key, expires_at } => {
                bytes = postcard::to_extend(
                    &Command::SetDeadline {
                        key,
                        expires_at: *expires_at,
                    },
                    bytes,
                )
                .map_err(codec_error)?;
            }
        }
    }
    Ok(bytes)
}

pub(super) fn open<K, V>(
    path: &Path,
    inner: &Store<K, V>,
    wall: SystemTime,
    monotonic: Instant,
) -> io::Result<Journal>
where
    K: DeserializeOwned + Eq + Hash,
    V: DeserializeOwned,
{
    let mut index = HashMap::<K, Location>::new();
    let (mut journal, valid_end) = Journal::index_aof(path, |offset, bytes| {
        let mut input = bytes;
        while !input.is_empty() {
            let (command, rest): (Command<K>, _) =
                postcard::take_from_bytes(input).map_err(codec_error)?;
            input = rest;
            match command {
                Command::Put { key, expires_at } => {
                    let (length, value) = input
                        .split_at_checked(8)
                        .ok_or_else(|| invalid("AOF value length is missing"))?;
                    let len = usize::try_from(u64::from_le_bytes(length.try_into().unwrap()))
                        .map_err(|_| invalid("AOF value exceeds the address space"))?;
                    let (_, remaining) = value
                        .split_at_checked(len)
                        .ok_or_else(|| invalid("AOF value crosses its transaction frame"))?;
                    let offset = offset + (bytes.len() - value.len()) as u64;
                    index.insert(
                        key,
                        Location {
                            offset,
                            len,
                            expires_at,
                        },
                    );
                    input = remaining;
                }
                Command::Delete { key } => {
                    index.remove(&key);
                }
                Command::SetDeadline { key, expires_at } => {
                    index
                        .get_mut(&key)
                        .ok_or_else(|| invalid("AOF deadline is missing its preceding value"))?
                        .expires_at = expires_at;
                }
            }
        }
        Ok(())
    })?;
    let mut live: Vec<_> = index
        .into_iter()
        .filter(|(_, loc)| loc.expires_at.is_none_or(|deadline| deadline > wall))
        .collect();
    // Stable decoding order and forward reads without any Ord bound on keys.
    live.sort_unstable_by_key(|(_, loc)| loc.offset);
    let mut buffer = Vec::new();
    for (key, loc) in live {
        buffer.resize(loc.len, 0);
        journal.read_indexed(loc.offset, &mut buffer)?;
        let (value, trailing) = postcard::take_from_bytes(&buffer).map_err(codec_error)?;
        if !trailing.is_empty() {
            return Err(invalid("AOF value contains trailing bytes"));
        }
        restore_entry(inner, key, value, loc.expires_at, wall, monotonic)?;
    }
    journal.finish_open(valid_end)?;
    Ok(journal)
}
