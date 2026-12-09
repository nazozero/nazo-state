//! Redis length, LZF and checksum primitives shared by snapshot and FUNCTION payloads.
use crate::resp;
pub(crate) fn crc64(bytes: &[u8]) -> u64 {
    let mut crc = 0_u64;
    for &b in bytes {
        crc ^= u64::from(b);
        for _ in 0..8 {
            crc = (crc >> 1)
                ^ if crc & 1 == 0 {
                    0
                } else {
                    0x95AC_9329_AC4B_C9B5
                };
        }
    }
    crc
}
pub(crate) fn take<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
    let (first, rest) = s.split_at_checked(n).ok_or("Unexpected end of payload")?;
    *s = rest;
    Ok(first)
}
pub(crate) fn length(s: &mut &[u8]) -> Result<usize, String> {
    let x = take(s, 1)?[0];
    match x >> 6 {
        0 => Ok(x as usize),
        1 => Ok(((usize::from(x) & 63) << 8) | usize::from(take(s, 1)?[0])),
        2 if x == 0x80 => Ok(u32::from_be_bytes(take(s, 4)?.try_into().unwrap()) as usize),
        2 if x == 0x81 => usize::try_from(u64::from_be_bytes(take(s, 8)?.try_into().unwrap()))
            .map_err(|e| e.to_string()),
        _ => Err("Invalid RDB length".into()),
    }
}
pub(crate) fn lzf(mut input: &[u8], size: usize) -> Result<Vec<u8>, String> {
    if size > resp::MAX_BULK {
        return Err("Invalid RDB string size".into());
    }
    let mut raw = Vec::new();
    while !input.is_empty() {
        let c = take(&mut input, 1)?[0];
        if c < 32 {
            let n = usize::from(c) + 1;
            if n > size - raw.len() {
                return Err("Invalid LZF literal".into());
            }
            raw.extend_from_slice(take(&mut input, n)?);
        } else {
            let mut n = usize::from(c >> 5);
            if n == 7 {
                n += usize::from(take(&mut input, 1)?[0]);
            }
            n += 2;
            let offset = (usize::from(c & 31) << 8) + usize::from(take(&mut input, 1)?[0]) + 1;
            if offset > raw.len() || n > size - raw.len() {
                return Err("Invalid LZF back-reference".into());
            }
            for _ in 0..n {
                raw.push(raw[raw.len() - offset]);
            }
        }
    }
    if raw.len() != size {
        return Err("Invalid LZF output size".into());
    }
    Ok(raw)
}
use nazo_state::{Change, DatabaseId, native::encode_string};
use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant, UNIX_EPOCH},
};

type Image = BTreeMap<Vec<u8>, Change<Vec<u8>>>;

fn string(s: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let tag = *s.first().ok_or("Missing RDB string")?;
    let result = if tag >> 6 != 3 {
        let n = length(s)?;
        if n > *budget {
            return Err("RDB string budget exceeded".into());
        }
        take(s, n)?.to_vec()
    } else {
        take(s, 1)?;
        match tag & 63 {
            0 => (take(s, 1)?[0] as i8).to_string().into_bytes(),
            1 => i16::from_le_bytes(take(s, 2)?.try_into().unwrap())
                .to_string()
                .into_bytes(),
            2 => i32::from_le_bytes(take(s, 4)?.try_into().unwrap())
                .to_string()
                .into_bytes(),
            3 => {
                let n = length(s)?;
                let size = length(s)?;
                if size > *budget {
                    return Err("RDB decompression budget exceeded".into());
                }
                lzf(take(s, n)?, size)?
            }
            _ => return Err("Unrecognized RDB string encoding".into()),
        }
    };
    *budget = budget
        .checked_sub(result.len())
        .ok_or("RDB string budget exceeded")?;
    Ok(result)
}
fn decode(bytes: &[u8], databases: crate::database::DatabaseLimit) -> Result<(Image, u64), String> {
    let (mut body, footer) = bytes
        .split_last_chunk::<8>()
        .ok_or("truncated RDB checksum")?;
    let expected = u64::from_le_bytes(*footer);
    if expected != 0 && crc64(body) != expected {
        return Err("invalid Redis RDB checksum".into());
    }
    if take(&mut body, 5)? != b"REDIS" {
        return Err("invalid RDB signature".into());
    }
    let version = std::str::from_utf8(take(&mut body, 4)?)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("invalid RDB version")?;
    if !(5..=17).contains(&version) {
        return Err("unsupported RDB version".into());
    }
    let mut entries = BTreeMap::new();
    let mut budget = resp::MAX_BULK;
    let mut effective_db = 0;
    let mut stream_db = 0;
    let mut expires_at = None;
    loop {
        match take(&mut body, 1)?[0] {
            250 => {
                let k = string(&mut body, &mut budget)?;
                let v = string(&mut body, &mut budget)?;
                if k == b"repl-stream-db" {
                    stream_db = databases.select(&v).map_err(str::to_owned)?;
                }
            }
            251 => {
                length(&mut body)?;
                length(&mut body)?;
            }
            254 => {
                effective_db = databases
                    .select(length(&mut body)?.to_string().as_bytes())
                    .map_err(str::to_owned)?;
            }
            op @ (252 | 253) => {
                let ms = if op == 252 {
                    u64::from_le_bytes(take(&mut body, 8)?.try_into().unwrap())
                } else {
                    u64::from(u32::from_le_bytes(take(&mut body, 4)?.try_into().unwrap())) * 1000
                };
                let at = UNIX_EPOCH
                    .checked_add(Duration::from_millis(ms))
                    .and_then(|wall| crate::engine::clock().to_instant(wall))
                    .ok_or("RDB expiration out of range")?;
                expires_at = Some(at);
            }
            248 => {
                length(&mut body)?;
            }
            249 => {
                take(&mut body, 1)?;
            }
            0 => {
                let key = string(&mut body, &mut budget)?;
                let value = string(&mut body, &mut budget)?;
                let at = expires_at.take();
                if at.is_none_or(|d| d > Instant::now()) {
                    let physical = DatabaseId(effective_db).with_key(&key, |k| k.to_vec());
                    if entries
                        .insert(
                            physical,
                            Change::Put {
                                value: encode_string(&value).into_owned(),
                                expires_at: at,
                            },
                        )
                        .is_some()
                    {
                        return Err("duplicate RDB key".into());
                    }
                }
                if entries.len() > nazo_state::MAX_WRITE_KEYS {
                    return Err("full sync exceeds atomic snapshot key limit".into());
                }
            }
            255 if body.is_empty() => return Ok((entries, stream_db)),
            op => return Err(format!("unsupported Redis RDB object or opcode {op}")),
        }
    }
}
pub(super) fn install(
    db: &impl crate::engine::Engine,
    raw: &[u8],
    databases: crate::database::DatabaseLimit,
) -> io::Result<u64> {
    let (mut image, stream_db) = decode(raw, databases).map_err(io::Error::other)?;
    db.visit_live_rows(&mut |k, _| {
        if !image.contains_key(k) {
            image.insert(k.to_vec(), Change::Delete);
        }
        if image.len() > nazo_state::MAX_WRITE_KEYS {
            return Err(io::Error::other(
                "full sync exceeds atomic replacement key limit",
            ));
        }
        Ok(())
    })?;
    let (keys, changes): (Vec<_>, Vec<_>) = image.into_iter().unzip();
    let refs = keys.iter().map(Vec::as_slice).collect::<Vec<_>>();
    db.commit_commands(&refs, |_| {
        Ok((changes.into_iter().map(Into::into).collect(), stream_db))
    })
}
